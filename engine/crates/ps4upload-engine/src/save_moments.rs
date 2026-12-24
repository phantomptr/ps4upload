//! What a save backup was: the game's own words for the save, a picture and how long the game had
//! been played, so the moment to go back to can be picked by looking instead of by date.
//!
//! All of it is read from the PS4 right after a backup is made, and none of it opens the save,
//! which is encrypted:
//! - the words and the icon are in files the PS4 keeps apart from the saves, in
//!   `/user/home/<user>/savedata_meta/user/<title id>/`: `<name>.sfo` (MAINTITLE, SUBTITLE,
//!   DETAIL) and `<name>_icon0.png`, sometimes only as the system's `sce_bu_` copies. Minion on
//!   the PS4 names games from the same files (payload/src/minion_saves.c). That a game's newest
//!   words are always there is NOT yet confirmed on a PS4 by this project;
//! - a screenshot of the game from around then is a better picture than the icon, which many
//!   games never change (captures.rs: where the PS4 keeps them);
//! - the play time is what this engine counted (play_history.rs).
//!
//! It is kept beside the backups on this computer, never in one: `<the game's folder>/.moments/`
//! has `<backup>.json` and the pictures, named after what they show, so an icon that never changes
//! is kept once. A backup's own folder stays as it was, and with it all that is done with one
//! (put back, sent to a server, copied to a PS4 drive, read by an older version). Nothing is
//! written to the PS4. A moment is looked for once the backup is whole, on the side and with a
//! limit on the time: it can't fail a backup or hold one up. What can't be read is left out.

use std::collections::BTreeSet;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::extract::{Query, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use ps4upload_ava1::{gen, Client};
use serde::{Deserialize, Serialize};

use crate::saves::{Save, TitleSaves, HOME};
use crate::saves_auto::{self, Version};
use crate::{api_err, captures, walk, AppState};

/// The folder beside a game's backups.
const DIR: &str = ".moments";
/// A screenshot this long before the save (or this little after it) shows the same moment.
const SHOT_BEFORE_SECS: u64 = 2 * 3600;
const SHOT_AFTER_SECS: u64 = 10 * 60;
/// Details written this much later than the save are of a later save.
const LATER_SECS: u64 = 10 * 60;
/// The largest picture read from the PS4, and how wide or high it is kept.
const PICTURE_MAX: u64 = 8 << 20;
const PICTURE_SIDE: u32 = 480;
/// The largest details file, moment file and kept picture that are read.
const SFO_MAX: u64 = 64 << 10;
const MOMENT_MAX: u64 = 16 << 10;
const KEPT_MAX: u64 = 2 << 20;
/// The longest description, in characters.
const WORDS_MAX: usize = 140;
/// The PS4 gets this long to answer everything for one backup.
const WHOLE: Duration = Duration::from_secs(60);
const PART: Duration = Duration::from_secs(20);

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Moment {
    /// What the game says about the save.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub words: Option<String>,
    /// When the game wrote the save (Unix seconds, the PS4's clock; 0: not known).
    #[serde(default)]
    pub saved_at: u64,
    /// How long the game had been played by then, as this engine counted it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub play_secs: Option<u64>,
    /// The picture's name, for `GET /api/ps4/saves/backups/picture`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<String>,
    /// The picture is a screenshot, not the save's icon.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub screenshot: bool,
}

// ── The words ───────────────────────────────────────────────────────────

/// Text of a game as it can be shown: one line, no control characters, none that turn the text
/// around them, nothing that was not text. It is still a stranger's text.
fn clean(s: &str) -> String {
    // Broken bytes: one can be a letter cut in half at the end of its field; more is not text.
    if s.chars().filter(|c| *c == '\u{fffd}').count() > 1 {
        return String::new();
    }
    let turns = |c: char| matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    let plain: String = s
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .filter(|c| *c != '\u{fffd}' && *c != '\u{feff}' && !turns(*c))
        .collect();
    plain.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// At most [`WORDS_MAX`] characters.
fn cut(s: String) -> String {
    if s.chars().count() <= WORDS_MAX {
        return s;
    }
    let short: String = s.chars().take(WORDS_MAX - 1).collect();
    format!("{}…", short.trim_end())
}

fn letters(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// What the game says about the save `name` in its details: its title, then its subtitle and
/// detail when they add something. One that only repeats the save's file name says nothing.
fn words_of(sfo: &[u8], name: &str) -> Option<String> {
    let keys = crate::library::parse_sfo(sfo)?;
    let mut parts: Vec<String> = Vec::new();
    for key in ["MAINTITLE", "SUBTITLE", "DETAIL"] {
        let v = keys.get(key).map(|v| clean(v)).unwrap_or_default();
        let same = letters(&v);
        if same.is_empty() || same == letters(name) || parts.iter().any(|p| letters(p) == same) {
            continue;
        }
        parts.push(v);
    }
    (!parts.is_empty()).then(|| cut(parts.join(" · ")))
}

// ── Reading the PS4 ─────────────────────────────────────────────────────

/// The save a backup is told by: the one written last. The system's own memory save and its spare
/// copies say nothing about the game, and count only when there is nothing else.
fn newest_save(titles: &[TitleSaves]) -> Option<(&str, &Save)> {
    let system = |s: &Save| s.name.contains("sce_sdmemory") || s.name.starts_with("sce_bu_");
    titles
        .iter()
        .flat_map(|t| t.saves.iter().map(|s| (t.user.as_str(), s)))
        .filter(|(_, s)| s.complete)
        .max_by_key(|(_, s)| (!system(s), s.mtime))
}

/// A small file of the PS4; None when it is not there, is empty or is larger than `max`.
async fn read(c: &Client, addr: &str, path: &str, max: u64) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    loop {
        let r = c
            .fs_read_flags(
                addr,
                path,
                out.len() as u64,
                gen::FS_READ_MAX,
                gen::FSR_UNSAFE,
            )
            .await
            .ok()?;
        out.extend_from_slice(&r.data);
        if out.len() as u64 > max {
            return None;
        }
        if r.eof != 0 || r.data.is_empty() {
            return (!out.is_empty()).then_some(out);
        }
    }
}

/// The picture as it is kept: a small JPEG made here, whatever the PS4's file was. None when it
/// does not open.
fn small(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut r = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(256 << 20);
    r.limits(limits);
    let img = r.decode().ok()?;
    let img = if img.width() > PICTURE_SIDE || img.height() > PICTURE_SIDE {
        img.thumbnail(PICTURE_SIDE, PICTURE_SIDE)
    } else {
        img
    };
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 82)
        .encode_image(&img.to_rgb8())
        .ok()?;
    Some(out)
}

async fn picture_at(c: &Client, addr: &str, path: &str) -> Option<Vec<u8>> {
    let bytes = read(c, addr, path, PICTURE_MAX).await?;
    tokio::task::spawn_blocking(move || small(&bytes))
        .await
        .ok()?
}

/// The words for the save `name`, and its icon.
async fn details(
    c: &Client,
    addr: &str,
    user: &str,
    title_id: &str,
    save: &Save,
) -> (Option<String>, Option<String>) {
    let dir = format!("{HOME}/{user}/savedata_meta/user/{title_id}");
    let files = walk::list_all(c, addr, &dir).await.unwrap_or_default();
    let own = save.name.strip_prefix("sce_bu_").unwrap_or(&save.name);
    let find = |end: &str, max: u64| {
        [format!("{own}{end}"), format!("sce_bu_{own}{end}")]
            .iter()
            .find_map(|n| files.iter().find(|f| f.name == *n))
            .filter(|f| f.is_file() && f.size <= max)
            // Of a later save: the game went on, or an older save was put back meanwhile.
            .filter(|f| save.mtime.is_none_or(|m| f.mtime <= m + LATER_SECS))
            .map(|f| walk::join(&dir, &f.name))
    };
    let words = match find(".sfo", SFO_MAX) {
        Some(p) => read(c, addr, &p, SFO_MAX).await,
        None => None,
    };
    (
        words.and_then(|b| words_of(&b, own)),
        find("_icon0.png", PICTURE_MAX),
    )
}

/// The screenshot closest to when the save was written, of those near enough.
fn shot_near(shots: &[(String, u64, u64)], saved_at: u64) -> Option<&(String, u64, u64)> {
    let near = saved_at.saturating_sub(SHOT_BEFORE_SECS)..=saved_at.saturating_add(SHOT_AFTER_SECS);
    shots
        .iter()
        .filter(|(_, _, at)| near.contains(at))
        .min_by_key(|(_, _, at)| at.abs_diff(saved_at))
}

async fn screenshot(c: &Client, addr: &str, title_id: &str, saved_at: u64) -> Option<Vec<u8>> {
    let shots = captures::photos_of(c, addr, title_id).await;
    let (path, _, _) = shot_near(&shots, saved_at)?;
    // The PS4's own small copy, a few kilobytes; else the screenshot.
    if let Some(p) = captures::small_copy(path) {
        if let Some(b) = picture_at(c, addr, &p).await {
            return Some(b);
        }
    }
    picture_at(c, addr, path).await
}

/// Everything about the newest save of a backup as the PS4 has it now, and its picture.
async fn look(
    c: &Client,
    addr: &str,
    user: &str,
    title_id: &str,
    save: &Save,
) -> (Moment, Option<Vec<u8>>) {
    let (words, icon) = tokio::time::timeout(PART, details(c, addr, user, title_id, save))
        .await
        .unwrap_or_default();
    let mut m = Moment {
        words,
        saved_at: save.mtime.unwrap_or(0),
        ..Moment::default()
    };
    let shot = match save.mtime {
        Some(at) => tokio::time::timeout(PART, screenshot(c, addr, title_id, at))
            .await
            .unwrap_or_default(),
        None => None,
    };
    m.screenshot = shot.is_some();
    let picture = match (shot, icon) {
        (Some(s), _) => Some(s),
        (None, Some(p)) => tokio::time::timeout(PART, picture_at(c, addr, &p))
            .await
            .unwrap_or_default(),
        (None, None) => None,
    };
    (m, picture)
}

// ── A save seen before ──────────────────────────────────────────────────

/// An earlier backup with the very same save.
enum Twin {
    /// Its moment is this one's.
    Known(Moment, Option<Vec<u8>>),
    /// The save was put back from it, and nothing is known of it: what the PS4 has beside the
    /// save, and the last screenshots, are of what was played before that.
    PutBack,
}

/// When the backup `v` says its save was written.
fn written_at(v: &Version, user: &str, name: &str) -> Option<u64> {
    let m = std::fs::read(Path::new(&v.folder).join("backup.json")).ok()?;
    let m: serde_json::Value = serde_json::from_slice(&m).ok()?;
    let title = m["titles"].as_array()?.iter().find(|t| t["user"] == user)?;
    let save = title["saves"].as_array()?;
    save.iter().find(|s| s["name"] == name)?["mtime"].as_u64()
}

/// Whether two files begin alike: a look at 64 KB of each, before all of both is read.
fn begin_alike(a: &Path, b: &Path) -> bool {
    let start = |p: &Path| {
        let mut out = Vec::new();
        let f = std::fs::File::open(p).ok()?;
        f.take(64 << 10).read_to_end(&mut out).ok()?;
        Some(out)
    };
    start(a).is_some_and(|a| start(b) == Some(a))
}

/// Looks for `folder`'s save in the other backups of its game.
fn twin(all: &[Version], folder: &Path, user: &str, save: &Save) -> Option<Twin> {
    let file = |f: &Path| f.join(user).join(format!("sdimg_{}", save.name));
    let mine = file(folder);
    let size = mine.metadata().ok()?.len();
    let (mut other_date, mut same_date) = (false, false);
    for v in all.iter().filter(|v| Path::new(&v.folder) != folder) {
        let theirs = file(Path::new(&v.folder));
        let same = theirs.metadata().is_ok_and(|m| m.len() == size)
            && begin_alike(&mine, &theirs)
            && saves_auto::same_file(&mine, &theirs).unwrap_or(false);
        if !same {
            continue;
        }
        if let Some(m) = tell(Path::new(&v.folder)) {
            let picture = m.picture.as_deref().and_then(|p| {
                let dir = Path::new(&v.folder).parent()?.join(DIR);
                read_here(&dir.join(p), KEPT_MAX)
            });
            return Some(Twin::Known(m, picture));
        }
        // The game wrote it then, or it was put on the PS4 later.
        if written_at(v, user, &save.name) == save.mtime {
            same_date = true;
        } else {
            other_date = true;
        }
    }
    (other_date && !same_date).then_some(Twin::PutBack)
}

// ── Keeping them ────────────────────────────────────────────────────────

/// One change of the moments at a time.
static KEEPING: Mutex<()> = Mutex::new(());

/// The moments' folder of the backup `folder`, and its name there.
fn place(folder: &Path) -> Option<(PathBuf, String)> {
    let name = folder.file_name()?.to_str()?;
    Some((folder.parent()?.join(DIR), format!("{name}.json")))
}

/// A file of at most `max` bytes on this computer.
fn read_here(path: &Path, max: u64) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let f = std::fs::File::open(path).ok()?;
    f.take(max + 1).read_to_end(&mut out).ok()?;
    (out.len() as u64 <= max).then_some(out)
}

/// Whether `name` is one of the pictures kept here (and so only a name, never a path).
fn is_picture(name: &str) -> bool {
    name.strip_suffix(".jpg").is_some_and(|stem| {
        stem.len() == 32 && stem.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    })
}

fn keep(folder: &Path, mut m: Moment, picture: Option<Vec<u8>>) -> std::io::Result<()> {
    let Some((dir, name)) = place(folder) else {
        return Ok(());
    };
    let _one = KEEPING.lock().unwrap_or_else(|e| e.into_inner());
    // Removed meanwhile.
    if !folder.join("backup.json").is_file() {
        return Ok(());
    }
    m.picture = None;
    if let Some(bytes) = picture {
        let file = format!("{}.jpg", &crate::payload_catalog::sha256_hex(&bytes)[..32]);
        let to = dir.join(&file);
        if !to.is_file() {
            crate::settings_store::write_atomic(&to, &bytes)?;
        }
        m.picture = Some(file);
    }
    crate::settings_store::write_atomic(&dir.join(name), &serde_json::to_vec(&m)?)?;
    sweep(&dir)
}

/// Removes the moments of backups that are gone, whoever removed them (an older version, the
/// user), and the pictures none of the others shows. Anything unclear stays.
fn sweep(dir: &Path) -> std::io::Result<()> {
    let Some(title_dir) = dir.parent() else {
        return Ok(());
    };
    let (mut pictures, mut shown, mut left) = (Vec::new(), BTreeSet::new(), 0);
    for e in std::fs::read_dir(dir)? {
        let e = e?;
        let name = e.file_name().to_string_lossy().into_owned();
        if is_picture(&name) {
            pictures.push(name);
        } else if let Some(backup) = name.strip_suffix(".json") {
            let there = std::fs::symlink_metadata(title_dir.join(backup));
            if there.is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound) {
                std::fs::remove_file(e.path())?;
                continue;
            }
            left += 1;
            let m = serde_json::from_slice::<Moment>(&std::fs::read(e.path())?);
            shown.extend(m.unwrap_or_default().picture);
        }
    }
    for p in pictures.iter().filter(|p| !shown.contains(*p)) {
        std::fs::remove_file(dir.join(p))?;
    }
    if left == 0 {
        // Only when nothing else is in it.
        let _ = std::fs::remove_dir(dir);
    }
    Ok(())
}

/// The backup `folder` was removed: what was kept about it goes too.
pub(crate) fn forget(folder: &Path) {
    if let Some((dir, _)) = place(folder).filter(|(d, _)| d.is_dir()) {
        let _one = KEEPING.lock().unwrap_or_else(|e| e.into_inner());
        if let Err(e) = sweep(&dir) {
            ps4upload_core::clog!(Debug, "saves", "{}: {e}", dir.display());
        }
    }
}

/// What is known about the backup `folder`. The files are checked as if someone else had written
/// them: the folder can be a shared one.
pub(crate) fn tell(folder: &Path) -> Option<Moment> {
    let (dir, name) = place(folder)?;
    let mut m: Moment = serde_json::from_slice(&read_here(&dir.join(name), MOMENT_MAX)?).ok()?;
    m.words = m.words.map(|w| cut(clean(&w))).filter(|w| !w.is_empty());
    m.picture = m.picture.filter(|p| is_picture(p));
    m.screenshot &= m.picture.is_some();
    Some(m)
}

/// Whether `folder` is where the lists look for backups: `<dir>/<game>/<backup>`, or with a
/// user's folder between. Nothing is kept or read anywhere else.
fn in_the_lists(dirs: &[PathBuf], folder: &Path) -> bool {
    let name = |p: &Path| p.file_name().and_then(|n| n.to_str()).map(String::from);
    let game = folder.parent().filter(|_| name(folder).is_some());
    let Some(game) =
        game.filter(|g| name(g).is_some_and(|n| saves_auto::title_of_folder(&n).is_some()))
    else {
        return false;
    };
    let above = game.parent();
    let user = above.filter(|a| name(a).is_some_and(|n| saves_auto::is_user_folder(&n)));
    let is_dir = |p: Option<&Path>| p.is_some_and(|p| dirs.iter().any(|d| d == p));
    is_dir(above) || is_dir(user.and_then(Path::parent))
}

/// A backup whose moment is to be looked for.
struct FreshBackup {
    c: Arc<Client>,
    addr: String,
    user: String,
    title_id: String,
    save: Save,
    folder: PathBuf,
    dirs: Vec<PathBuf>,
}

/// None for one that no list shows, or that has no save in it.
fn fresh_backup(
    st: &AppState,
    addr: &str,
    title_id: &str,
    titles: &[TitleSaves],
    folder: &Path,
) -> Option<FreshBackup> {
    let (user, save) = newest_save(titles)?;
    let dirs = saves_auto::backup_dirs(st);
    in_the_lists(&dirs, folder).then_some(FreshBackup {
        c: st.client.clone()?,
        addr: addr.to_string(),
        user: user.to_string(),
        title_id: title_id.to_string(),
        save: save.clone(),
        folder: folder.to_path_buf(),
        dirs,
    })
}

impl FreshBackup {
    /// [`twin`], among the backups there are now. An error: it took too long to say.
    async fn before(&self) -> Result<Option<Twin>, String> {
        let (dirs, tid) = (self.dirs.clone(), self.title_id.clone());
        let (folder, user, save) = (self.folder.clone(), self.user.clone(), self.save.clone());
        let look = tokio::task::spawn_blocking(move || {
            let all = saves_auto::versions_in(&dirs, Some(&tid));
            twin(&all, &folder, &user, &save)
        });
        match tokio::time::timeout(PART, look).await {
            Ok(r) => r.map_err(|e| e.to_string()),
            Err(_) => Err("reading the other backups took too long".into()),
        }
    }

    /// Looks at the moment on the side, one backup after another, and keeps it.
    fn later(self, st: &AppState, before: Option<Result<Option<Twin>, String>>) {
        static ONE: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
        let play = Arc::clone(&st.play);
        tokio::spawn(async move {
            // As it is now: the backup may wait for its turn while the game is played on.
            let ps4 = self.c.session(&self.addr).await.ok();
            let ps4 = ps4.map(|s| saves_auto::ps4_id(&s.peer_key()));
            let played = ps4.and_then(|id| play.total_secs(&id, &self.title_id));
            let _turn = ONE.acquire().await;
            let noted = tokio::time::timeout(WHOLE, self.note(before, played)).await;
            if let Err(e) = noted.unwrap_or_else(|_| Err("the PS4 took too long".into())) {
                ps4upload_core::clog!(
                    Info,
                    "saves",
                    "{}: what it shows is not known: {e}",
                    self.folder.display()
                );
            }
        });
    }

    async fn note(
        &self,
        before: Option<Result<Option<Twin>, String>>,
        played: Option<u64>,
    ) -> Result<(), String> {
        let before = match before {
            Some(b) => b?,
            None => self.before().await?,
        };
        let (m, picture) = match before {
            Some(Twin::Known(m, picture)) => (m, picture),
            Some(Twin::PutBack) => return Ok(()),
            None => {
                let (mut m, picture) =
                    look(&self.c, &self.addr, &self.user, &self.title_id, &self.save).await;
                m.play_secs = played;
                (m, picture)
            }
        };
        if m.words.is_none() && m.play_secs.is_none() && picture.is_none() {
            return Ok(());
        }
        let folder = self.folder.clone();
        tokio::task::spawn_blocking(move || keep(&folder, m, picture))
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())
    }
}

/// Called once the backup `folder` of `titles` is whole: its moment is looked for on the side. The
/// backup is done, whatever comes of this.
pub(crate) fn note_later(
    st: &AppState,
    addr: &str,
    title_id: &str,
    titles: &[TitleSaves],
    folder: &Path,
) {
    if let Some(m) = fresh_backup(st, addr, title_id, titles, folder) {
        m.later(st, None);
    }
}

/// [`note_later`] for a backup after which older ones are removed (`remove`): the one this save
/// was put back from can be among them, so that is looked for first. A look at the start of each.
pub(crate) async fn note_then(
    st: &AppState,
    addr: &str,
    title_id: &str,
    titles: &[TitleSaves],
    folder: &Path,
    remove: impl FnOnce(),
) {
    let m = fresh_backup(st, addr, title_id, titles, folder);
    let before = match &m {
        Some(m) => Some(m.before().await),
        None => None,
    };
    remove();
    if let Some(m) = m {
        m.later(st, before);
    }
}

#[derive(Deserialize)]
pub struct PictureQuery {
    /// The backup's `folder`, as `GET /api/ps4/saves/backups` gives it.
    folder: Option<String>,
    /// Its `moment.picture` there.
    name: Option<String>,
}

/// `GET /api/ps4/saves/backups/picture?folder=&name=`: the picture of a save backup's moment (a
/// small JPEG), as the list of backups names it. Not one of them: 404 `not_found`.
pub async fn picture(State(st): State<AppState>, Query(q): Query<PictureQuery>) -> Response {
    let folder = PathBuf::from(q.folder.unwrap_or_default());
    let name = q.name.unwrap_or_default();
    let known = is_picture(&name) && in_the_lists(&saves_auto::backup_dirs(&st), &folder);
    let bytes = match place(&folder).filter(|_| known) {
        Some((dir, _)) => {
            let read = move || read_here(&dir.join(name), KEPT_MAX);
            tokio::task::spawn_blocking(read).await.ok().flatten()
        }
        None => None,
    };
    // Only what it says it is, whoever put it there.
    match bytes.filter(|b| b.starts_with(b"\xff\xd8\xff")) {
        Some(bytes) => (
            [
                (header::CONTENT_TYPE, "image/jpeg"),
                (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
                // Its name is made from what it shows: it never changes.
                (
                    header::CACHE_CONTROL,
                    "private, max-age=31536000, immutable",
                ),
            ],
            bytes,
        )
            .into_response(),
        None => api_err(StatusCode::NOT_FOUND, "not_found", "no such picture"),
    }
}

#[cfg(test)]
#[path = "save_moments_tests.rs"]
mod tests;
