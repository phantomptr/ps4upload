//! A restore's saves, kept whole: a save on the PS4 is two files (its image and its key), and one
//! half from a backup with the other the PS4's own is no save at all.
//!
//! - Right before a half goes out (the first time and with every Retry) the PS4 is looked at again
//!   ([`guard`]): no game runs, and what is there is still what the safety backup holds, or what
//!   this restore put there. Anything else was played since: it is left alone. Only the key of an
//!   image that is there already goes under a game that was opened meanwhile: without it the save
//!   is no save at all.
//! - The image goes first and its key only once the image is there
//!   ([`crate::transfers::Transfers::add_guarded`]), so the one way left to a mixed save is an
//!   image that arrived and a key that then failed. The PS4's own image goes back then ([`watch`]),
//!   as soon as the PS4 answers and no game runs there.
//! - From before an image is sent until its save is whole, the pair is in
//!   `<data dir>/save-restores.json`. An engine that stopped in between finishes the save when its
//!   PS4 answers again and no game runs, or puts the old one back ([`go_on`]; always when that was
//!   decided before it stopped). When neither can be done, now or
//!   while the engine ran, the entry stays with the reason: `GET /api/ps4/saves/backups` has it in `cut_off`, and Transfers shows a
//!   failed transfer that names the safety backup.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ps4upload_ava1::{classify, gen, Client, UploadError};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::transfers::{Guard, State as T, Transfers};
use crate::AppState;

pub const FILE: &str = "save-restores.json";
/// Why a save was not written: a game runs on the PS4.
pub const GAME_RUNNING: &str = "game_running";
/// Why a save was not written: it is not the one the safety backup holds any more.
pub const SAVE_CHANGED: &str = "save_changed";
/// How often a restore's transfers are looked at.
const TICK: Duration = Duration::from_millis(400);
/// How often a PS4 that did not answer is asked again.
const ASK_AGAIN: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 10 });
/// How often in a row, before it is asked only every [`ASK_SELDOM`].
const ASK_OFTEN: u32 = 60;
const ASK_SELDOM: Duration = Duration::from_secs(60);
/// How often what makes a save whole again is tried by itself.
const TRIES: u8 = 3;
/// A restore that could not be settled is shown this long.
const SHOWN_MS: u64 = 30 * 24 * 3600 * 1000;
/// One that still waits for its PS4 (or for a game to close) after this long is shown too.
const WAITS_LONG_MS: u64 = 3600 * 1000;

/// One of a save's two files, in the backup being restored and in the safety backup.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Half {
    pub new: PathBuf,
    /// There when the PS4 had one.
    pub old: PathBuf,
    /// Their BLAKE3; none when there is no such file (or it could not be read).
    #[serde(default)]
    pub new_hash: Option<String>,
    #[serde(default)]
    pub old_hash: Option<String>,
}

/// What a file on the PS4 is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum At {
    /// The backup's.
    New,
    /// The one it had before (or none, as before).
    Old,
    /// Neither: written since.
    Other,
}

/// A save a restore puts back.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pair {
    pub id: String,
    pub addr: String,
    pub title_id: String,
    pub user: String,
    /// The save's name.
    pub save: String,
    /// Its folder on the PS4.
    pub dest: String,
    pub image: Half,
    pub key: Half,
    /// The safety backup's folder.
    pub safety: PathBuf,
    /// Unix ms.
    #[serde(default)]
    pub at_ms: u64,
    /// Its key did not arrive, so the image from before goes back: also after a restart, where the
    /// person was told so already.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub going_back: bool,
    /// Why it could be neither finished nor undone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
}

impl Pair {
    fn image_on_ps4(&self) -> String {
        format!("{}/sdimg_{}", self.dest, self.save)
    }

    fn key_on_ps4(&self) -> String {
        format!("{}/{}.bin", self.dest, self.save)
    }

    fn name(&self) -> String {
        format!("{} of {} for user {}", self.save, self.title_id, self.user)
    }

    fn same_save(&self, o: &Pair) -> bool {
        let host = ps4upload_ava1::client::host_of;
        host(&self.addr).eq_ignore_ascii_case(&host(&o.addr))
            && self.dest == o.dest
            && self.save == o.save
    }
}

// ---- the file ----

/// One read or save of the file at a time.
static TURN: Mutex<()> = Mutex::new(());

fn all(dir: &Path) -> Vec<Pair> {
    crate::settings_store::read_kept_or_aside(&dir.join(FILE)).unwrap_or_default()
}

fn edit(dir: Option<&Path>, f: impl FnOnce(&mut Vec<Pair>)) -> std::io::Result<()> {
    let Some(dir) = dir else { return Ok(()) };
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let before = all(dir);
    let mut now = before.clone();
    f(&mut now);
    if now == before {
        return Ok(());
    }
    crate::settings_store::write_atomic(&dir.join(FILE), &serde_json::to_vec(&now)?)
}

/// `p` is under way: it takes the place of an earlier restore of the same save.
pub(crate) fn put(dir: Option<&Path>, p: &Pair) -> std::io::Result<()> {
    edit(dir, |l| {
        l.retain(|o| o.id != p.id && !o.same_save(p));
        l.push(p.clone());
    })
}

fn settled(dir: Option<&Path>, id: &str) {
    if let Err(e) = edit(dir, |l| l.retain(|o| o.id != id)) {
        ps4upload_core::clog!(Warn, "saves", "cannot save {FILE}: {e}");
    }
}

/// Takes the address `p`'s PS4 has now ([`move_console`]). False when `p` is no longer in the file:
/// it is settled, or the save was restored again meanwhile and that one counts.
fn follow(dir: Option<&Path>, p: &mut Pair) -> bool {
    let Some(dir) = dir else { return true };
    let Some(there) = all(dir).into_iter().find(|o| o.id == p.id) else {
        return false;
    };
    p.addr = there.addr;
    true
}

/// The PS4 at `from` is at `to` now (console_move.rs).
pub fn move_console(dir: &Path, from: &str, to: &str) -> std::io::Result<()> {
    let host = ps4upload_ava1::client::host_of;
    edit(Some(dir), |l| {
        for p in l.iter_mut() {
            if host(&p.addr).eq_ignore_ascii_case(&host(from)) {
                p.addr = to.to_string();
            }
        }
    })
}

/// The games with a save that may be half of a backup on the PS4 at `addr`: no backup is made of
/// them meanwhile.
pub fn titles_under_way(dir: Option<&Path>, addr: &str) -> Vec<String> {
    let host = ps4upload_ava1::client::host_of(addr);
    dir.map(all)
        .unwrap_or_default()
        .into_iter()
        .filter(|p| p.problem.is_none())
        .filter(|p| ps4upload_ava1::client::host_of(&p.addr).eq_ignore_ascii_case(&host))
        .map(|p| p.title_id)
        .collect()
}

/// The restores that could be neither finished nor undone, or not yet after an hour, for the app:
/// `{title_id, user, save, console, safety_backup, at_ms, why}`.
pub fn cut_off(dir: Option<&Path>) -> Vec<Value> {
    let now = crate::logs::now_ms();
    dir.map(all)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|p| {
            let waits = now.saturating_sub(p.at_ms) > WAITS_LONG_MS;
            let why = p.problem.or_else(|| {
                waits.then(|| "it goes on when the PS4 answers and no game runs there".to_string())
            })?;
            Some(json!({
                "title_id": p.title_id,
                "user": p.user,
                "save": p.save,
                "console": p.addr,
                "safety_backup": p.safety.display().to_string(),
                "at_ms": p.at_ms,
                "why": why,
            }))
        })
        .collect()
}

// ---- looking at the files ----

/// A local file's BLAKE3, hex.
async fn hash_here(p: &Path) -> std::io::Result<String> {
    let p = p.to_path_buf();
    tokio::task::spawn_blocking(move || {
        let mut h = blake3::Hasher::new();
        std::io::copy(&mut std::fs::File::open(&p)?, &mut h)?;
        Ok(h.finalize().to_hex().to_string())
    })
    .await
    .map_err(std::io::Error::other)?
}

/// A half as the restore starts. The backup's own file may turn out unreadable later: its transfer
/// says so. The safety backup's was just written: not being able to read it is an error.
pub async fn half(new: PathBuf, old: PathBuf) -> std::io::Result<Half> {
    let old_hash = if old.is_file() {
        Some(hash_here(&old).await?)
    } else {
        None
    };
    Ok(Half {
        new_hash: hash_here(&new).await.ok(),
        old_hash,
        new,
        old,
    })
}

/// A PS4 file's BLAKE3, hex; none when it is not there.
async fn hash_there(c: &Client, addr: &str, path: &str) -> Result<Option<String>, ava1::Ava1Error> {
    let mut h = blake3::Hasher::new();
    let mut at = 0u64;
    loop {
        let r = match c
            .fs_read_flags(addr, path, at, gen::FS_READ_MAX, gen::FSR_UNSAFE)
            .await
        {
            Ok(r) => r,
            Err(e) if at == 0 && crate::is_missing(&e) => return Ok(None),
            Err(e) => return Err(e),
        };
        h.update(&r.data);
        at += r.data.len() as u64;
        if r.eof != 0 || r.data.is_empty() {
            return Ok(Some(h.finalize().to_hex().to_string()));
        }
    }
}

async fn look(c: &Client, addr: &str, path: &str, h: &Half) -> Result<At, ava1::Ava1Error> {
    let there = hash_there(c, addr, path).await?;
    let new = match &h.new_hash {
        Some(n) => Some(n.clone()),
        None => hash_here(&h.new).await.ok(),
    };
    Ok(if there.is_some() && there == new {
        At::New
    } else if there == h.old_hash {
        At::Old
    } else {
        At::Other
    })
}

fn refuse(reason: &'static str, message: impl Into<String>) -> UploadError {
    UploadError {
        reason,
        message: message.into(),
        source: None,
    }
}

fn no_answer(e: &ava1::Ava1Error) -> UploadError {
    let f = classify(e);
    refuse(f.reason, f.message)
}

/// Whether a game or app runs on the PS4. (A helper that cannot say never got this far: the
/// restore asks before anything else.)
async fn game_runs(c: &Client, addr: &str) -> Result<bool, ava1::Ava1Error> {
    let r = c
        .call(
            addr,
            gen::METHOD_APP_LIFECYCLE,
            br#"{"op":"running"}"#,
            ps4upload_ava1::CALL_TIMEOUT,
        )
        .await?;
    let v: Value = serde_json::from_slice(&r).unwrap_or_default();
    Ok(v.get("running") != Some(&Value::Bool(false)))
}

fn refuse_game() -> UploadError {
    refuse(
        GAME_RUNNING,
        "a game runs on the PS4 now and may have its save open: nothing was written. Close it, \
         then retry",
    )
}

/// What each file is on the PS4 now, by its path there; refused when one of them is neither the
/// backup's nor the one from before.
async fn known(c: &Client, addr: &str, files: &[(String, &Half)]) -> Result<Vec<At>, UploadError> {
    let mut out = Vec::new();
    for (path, h) in files {
        let at = look(c, addr, path, h).await.map_err(|e| no_answer(&e))?;
        if at == At::Other {
            return Err(refuse(
                SAVE_CHANGED,
                "this save changed on the PS4 after the restore was asked for (the game was played), \
                 so it was left alone. Start the restore again to replace it",
            ));
        }
        out.push(at);
    }
    Ok(out)
}

/// [`known`], and refused while a game runs.
async fn still_ours(
    c: &Client,
    addr: &str,
    files: &[(String, &Half)],
) -> Result<Vec<At>, UploadError> {
    if game_runs(c, addr).await.map_err(|e| no_answer(&e))? {
        return Err(refuse_game());
    }
    known(c, addr, files).await
}

/// What the PS4 has of `p`, its image and its key. None: not to be told yet, or nothing may be
/// written yet (the PS4 is away, or a game runs).
async fn on_ps4(c: &Client, p: &Pair) -> Option<(At, At)> {
    if !matches!(game_runs(c, &p.addr).await, Ok(false)) {
        return None;
    }
    let image = look(c, &p.addr, &p.image_on_ps4(), &p.image).await.ok()?;
    let key = look(c, &p.addr, &p.key_on_ps4(), &p.key).await.ok()?;
    Some((image, key))
}

/// The look right before a file with no other half in the backup goes to `path`.
pub fn guard_file(c: &Arc<Client>, addr: &str, path: String, h: Half) -> Guard {
    let (c, addr) = (c.clone(), addr.to_string());
    Arc::new(move || {
        let (c, addr, path, h) = (c.clone(), addr.clone(), path.clone(), h.clone());
        Box::pin(async move { still_ours(&c, &addr, &[(path, &h)]).await.map(|_| ()) })
    })
}

/// The look right before a file goes to `path`, where there must be none (or this very file, with
/// Retry). No game is asked about: `path` is on a USB drive.
pub(crate) fn guard_new(c: &Arc<Client>, addr: &str, path: String, h: Half) -> Guard {
    let (c, addr) = (c.clone(), addr.to_string());
    Arc::new(move || {
        let (c, addr, path, h) = (c.clone(), addr.clone(), path.clone(), h.clone());
        Box::pin(async move {
            match look(&c, &addr, &path, &h)
                .await
                .map_err(|e| no_answer(&e))?
            {
                At::Other => Err(refuse(
                    "exists",
                    format!("{path} is there already: nothing was written"),
                )),
                At::New | At::Old => Ok(()),
            }
        })
    })
}

/// The look right before one of `p`'s files goes out. Before its image (`key` false) the pair is
/// written down; its key goes only next to the backup's image, and then under a game too when the
/// old key is still there: no game can read a save that is half of each.
pub(crate) fn guard(c: &Arc<Client>, dir: Option<PathBuf>, p: &Pair, key: bool) -> Guard {
    let (c, p) = (c.clone(), p.clone());
    Arc::new(move || {
        let (c, dir, p) = (c.clone(), dir.clone(), p.clone());
        Box::pin(async move {
            let files = [(p.image_on_ps4(), &p.image), (p.key_on_ps4(), &p.key)];
            if key {
                let game = game_runs(&c, &p.addr).await.map_err(|e| no_answer(&e))?;
                let at = known(&c, &p.addr, &files).await?;
                if at[0] != At::New {
                    return Err(refuse(
                        SAVE_CHANGED,
                        "this save's image on the PS4 is not the backup's any more, so its key was \
                         not sent. Start the restore again",
                    ));
                }
                if game && at[1] != At::Old {
                    return Err(refuse_game());
                }
                return Ok(());
            }
            still_ours(&c, &p.addr, &files).await?;
            put(dir.as_deref(), &p).map_err(|e| {
                refuse(
                    "internal",
                    format!("the restore could not be written down, so nothing was sent: {e}"),
                )
            })
        })
    })
}

// ---- sending and watching ----

/// A pair's transfers.
pub struct Sent {
    pub image_id: String,
    pub key_id: String,
    pair: Pair,
    /// The transfer that puts the PS4's own image back.
    back: Option<String>,
    /// The image did not arrive: when the PS4 is next asked what it has.
    next_look: Option<Instant>,
    /// Half of the save is there: when the PS4 is next asked, and how often the transfer that
    /// makes it whole was tried again.
    next_try: Option<Instant>,
    tries: u8,
}

impl Sent {
    fn new(image_id: String, key_id: String, pair: Pair) -> Sent {
        Sent {
            image_id,
            key_id,
            pair,
            back: None,
            next_look: Some(Instant::now()),
            next_try: None,
            tries: 0,
        }
    }

    /// Whether the PS4 may be asked again now; the next time is [`ASK_AGAIN`] later.
    fn due(&mut self) -> bool {
        if self.next_try.is_some_and(|at| Instant::now() < at) {
            return false;
        }
        self.next_try = Some(Instant::now() + ASK_AGAIN);
        true
    }
}

/// Queues `p`'s two files.
pub fn send(
    transfers: &Arc<Transfers>,
    c: &Arc<Client>,
    dir: Option<&Path>,
    p: Pair,
) -> std::io::Result<Sent> {
    let add = |f: &Path, needs: Option<&str>| {
        transfers.add_guarded(
            c.clone(),
            p.addr.clone(),
            f.to_path_buf(),
            p.dest.clone(),
            needs,
            guard(c, dir.map(Path::to_path_buf), &p, needs.is_some()),
        )
    };
    let image_id = add(&p.image.new, None)?;
    let key_id = add(&p.key.new, Some(&image_id))?;
    Ok(Sent::new(image_id, key_id, p))
}

/// Watches a restore's saves until each is whole, undone or gone from the list.
pub async fn watch(
    transfers: Arc<Transfers>,
    c: Arc<Client>,
    dir: Option<PathBuf>,
    mut pairs: Vec<Sent>,
) {
    while !pairs.is_empty() {
        tokio::time::sleep(TICK).await;
        let mut left = Vec::with_capacity(pairs.len());
        for mut p in pairs {
            if tend(&transfers, &c, dir.as_deref(), &mut p).await {
                left.push(p);
            }
        }
        pairs = left;
    }
}

/// One look at a pair. False when there is nothing more to watch.
async fn tend(
    transfers: &Arc<Transfers>,
    c: &Arc<Client>,
    dir: Option<&Path>,
    p: &mut Sent,
) -> bool {
    if let Some(back) = p.back.clone() {
        return match transfers.get(&back).map(|t| t.state) {
            Some(T::Done) => {
                settled(dir, &p.pair.id);
                false
            }
            // A game was opened, or the PS4 went away: the image goes back once it can.
            Some(T::Failed) => again(transfers, c, dir, p, &back).await,
            Some(T::Cancelled) => {
                say_stuck(dir, p);
                true
            }
            Some(_) => true,
            None => {
                say_stuck(dir, p);
                false
            }
        };
    }
    let (Some(image), Some(key)) = (transfers.get(&p.image_id), transfers.get(&p.key_id)) else {
        say_stuck(dir, p);
        return false;
    };
    let ended = |s: T| matches!(s, T::Failed | T::Cancelled);
    if key.state == T::Done {
        settled(dir, &p.pair.id);
        return false;
    }
    if image.state != T::Done {
        if !ended(image.state) {
            p.next_look = Some(Instant::now());
            return true;
        }
        // It did not arrive, as far as is known: the last answer can be what was lost.
        if p.next_look.is_none_or(|at| Instant::now() < at) {
            return true;
        }
        match look(c, &p.pair.addr, &p.pair.image_on_ps4(), &p.pair.image).await {
            Ok(At::New) if p.pair.image.new_hash != p.pair.image.old_hash => {
                p.next_look = Some(Instant::now() + ASK_AGAIN);
            }
            Ok(_) => {
                settled(dir, &p.pair.id);
                p.next_look = None;
                return true;
            }
            Err(_) => {
                follow(dir, &mut p.pair);
                p.next_look = Some(Instant::now() + ASK_AGAIN);
                return true;
            }
        }
    } else if !ended(key.state) {
        return true;
    }
    if p.pair.image.old_hash.is_none() {
        // The PS4 had no such save before: nothing to put back. The key completes it.
        if key.state == T::Cancelled {
            say_stuck(dir, p);
            return true;
        }
        // (It follows an image that is tried again.)
        let id = if image.state == T::Done {
            p.key_id.clone()
        } else {
            p.image_id.clone()
        };
        return again(transfers, c, dir, p, &id).await;
    }
    if !p.due() {
        return true;
    }
    // The key can be there all the same, as the image above. It is not known until the PS4 says so:
    // the old image next to the backup's key would be no save either.
    match look(c, &p.pair.addr, &p.pair.key_on_ps4(), &p.pair.key).await {
        Ok(At::New) => {
            settled(dir, &p.pair.id);
            return false;
        }
        Ok(_) => {}
        Err(_) => {
            follow(dir, &mut p.pair);
            return true;
        }
    }
    let why = key.error.unwrap_or_else(|| "it was cancelled".into());
    // Written down before anything is sent, as the restore itself was.
    p.pair.going_back = true;
    let kept = edit(dir, |l| {
        for o in l.iter_mut().filter(|o| o.id == p.pair.id) {
            o.going_back = true;
        }
    });
    if let Err(e) = kept {
        ps4upload_core::clog!(Warn, "saves", "cannot save {FILE}: {e}");
    }
    let back = put_back(transfers, c, &p.pair);
    let said = match &back {
        Ok(id) => format!(
            "this save's key did not arrive ({why}), so the image the PS4 had before is going back \
             (transfer {id}). Restore the backup again when that is done"
        ),
        Err(e) => format!(
            "this save's key did not arrive ({why}), and the image the PS4 had before could not be \
             sent back ({e}): it is in {}",
            p.pair.image.old.display()
        ),
    };
    ps4upload_core::clog!(Warn, "saves", "restore into {}: {said}", p.pair.dest);
    // Neither half is tried again: the backup's image alone, over the one that went back, would be
    // half a save once more. (One that arrived is done, and stays so.)
    transfers.void(&p.image_id, said.clone());
    transfers.void(&p.key_id, said);
    match back {
        Ok(id) => {
            p.back = Some(id);
            p.next_try = None;
            true
        }
        Err(_) => {
            say_stuck(dir, p);
            false
        }
    }
}

/// The transfer `id`, the one that makes `p` whole, failed: it is tried again, [`TRIES`] times,
/// once the PS4 answers and no game runs there. False when there is nothing more to watch.
async fn again(
    transfers: &Arc<Transfers>,
    c: &Arc<Client>,
    dir: Option<&Path>,
    p: &mut Sent,
    id: &str,
) -> bool {
    // Said already: only the person's Retry is waited for.
    if p.pair.problem.is_some() || !p.due() {
        return true;
    }
    if !follow(dir, &mut p.pair) {
        return false;
    }
    match on_ps4(c, &p.pair).await {
        None => true,
        Some((At::New, At::New) | (At::Old, At::Old)) => {
            settled(dir, &p.pair.id);
            false
        }
        Some((At::New, At::Old)) if p.tries < TRIES => {
            p.tries += 1;
            let host = ps4upload_ava1::client::host_of;
            let moved = transfers
                .get(id)
                .is_some_and(|t| !host(&t.addr).eq_ignore_ascii_case(&host(&p.pair.addr)));
            if !moved {
                transfers.retry(c.clone(), id);
                return true;
            }
            // The PS4 has another address since: one that goes there takes its place.
            transfers.void(id, format!("this PS4 is at {} now", p.pair.addr));
            let new = if p.back.is_some() {
                put_back(transfers, c, &p.pair)
            } else {
                transfers.add_guarded(
                    c.clone(),
                    p.pair.addr.clone(),
                    p.pair.key.new.clone(),
                    p.pair.dest.clone(),
                    None,
                    guard(c, dir.map(Path::to_path_buf), &p.pair, true),
                )
            };
            match new {
                Ok(new) if p.back.is_some() => p.back = Some(new),
                Ok(new) => p.key_id = new,
                Err(_) => {
                    say_stuck(dir, p);
                    return false;
                }
            }
            true
        }
        Some(_) => {
            say_stuck(dir, p);
            true
        }
    }
}

/// `p` could be neither finished nor undone: that is kept and said, once. (No longer under way, the
/// game's saves are backed up again.) A Retry of its transfer still counts.
fn say_stuck(dir: Option<&Path>, p: &mut Sent) {
    if dir.is_none() || p.pair.problem.is_some() || !follow(dir, &mut p.pair) {
        return;
    }
    let why = format!(
        "The restore of the save {} was cut off, and it could be neither finished nor undone: the \
         save on the PS4 may not load. Restore it again. What the PS4 had before is in {}",
        p.pair.name(),
        p.pair.safety.display()
    );
    p.pair.problem = Some(why.clone());
    let kept = edit(dir, |l| {
        for o in l.iter_mut().filter(|o| o.id == p.pair.id) {
            o.problem = Some(why.clone());
        }
    });
    if let Err(e) = kept {
        ps4upload_core::clog!(Warn, "saves", "cannot save {FILE}: {e}");
    }
    ps4upload_core::clog!(Warn, "saves", "{why}");
    crate::events::notify("warn", "restore_cut_off", Some(&p.pair.addr), &why);
}

/// The look right before the image the PS4 had goes back: over the backup's image, next to its own
/// key only, and not under a game.
fn guard_back(c: &Arc<Client>, p: &Pair) -> Guard {
    let (c, p) = (c.clone(), p.clone());
    Arc::new(move || {
        let (c, p) = (c.clone(), p.clone());
        Box::pin(async move {
            let files = [(p.image_on_ps4(), &p.image), (p.key_on_ps4(), &p.key)];
            let at = still_ours(&c, &p.addr, &files).await?;
            if at[1] == At::New && p.key.new_hash != p.key.old_hash {
                return Err(refuse(
                    SAVE_CHANGED,
                    "this save's key on the PS4 is the backup's, so the image from before was not \
                     put next to it",
                ));
            }
            Ok(())
        })
    })
}

/// Queues the image the PS4 had before ([`guard_back`]).
fn put_back(transfers: &Arc<Transfers>, c: &Arc<Client>, p: &Pair) -> std::io::Result<String> {
    transfers.add_guarded(
        c.clone(),
        p.addr.clone(),
        p.image.old.clone(),
        p.dest.clone(),
        None,
        guard_back(c, p),
    )
}

// ---- after the engine stopped ----

/// Finishes the restores an earlier engine was in the middle of, each once its PS4 answers and no
/// game runs there.
pub fn go_on(st: &AppState) {
    let (Some(dir), Some(c)) = (st.data_dir.clone(), st.client.clone()) else {
        return;
    };
    let now = crate::logs::now_ms();
    let old = |p: &Pair| {
        p.problem.is_some() && (now.saturating_sub(p.at_ms) > SHOWN_MS || !p.safety.is_dir())
    };
    if let Err(e) = edit(Some(&dir), |l| l.retain(|p| !old(p))) {
        ps4upload_core::clog!(Warn, "saves", "cannot save {FILE}: {e}");
    }
    let mut left = all(&dir);
    for p in left.iter().filter(|p| p.problem.is_some()) {
        show(st, &c, p);
    }
    left.retain(|p| p.problem.is_none());
    if left.is_empty() {
        return;
    }
    ps4upload_core::clog!(
        Info,
        "saves",
        "{} save(s) were being restored when the engine stopped",
        left.len()
    );
    let st = st.clone();
    tokio::spawn(async move {
        let mut asked = 0u32;
        while !left.is_empty() {
            let mut wait = Vec::new();
            for p in left {
                // Restored again meanwhile: that one counts.
                let there = all(&dir).into_iter().find(|o| o.id == p.id);
                if let Some(p) = there {
                    if !settle(&st, &c, &dir, &p).await {
                        wait.push(p);
                    }
                }
            }
            left = wait;
            if !left.is_empty() {
                asked = asked.saturating_add(1);
                tokio::time::sleep(if asked < ASK_OFTEN {
                    ASK_AGAIN
                } else {
                    ASK_SELDOM
                })
                .await;
            }
        }
    });
}

/// One save an earlier engine left. False: not yet (the PS4 is away, or a game runs).
async fn settle(st: &AppState, c: &Arc<Client>, dir: &Path, p: &Pair) -> bool {
    let Some((image, key)) = on_ps4(c, p).await else {
        return false;
    };
    let name = p.name();
    let readable = |h: &Half| {
        let (f, want) = (h.new.clone(), h.new_hash.clone());
        async move { want.is_some() && hash_here(&f).await.ok() == want }
    };
    let undo = || {
        ps4upload_core::clog!(Info, "saves", "restore: {name} is undone");
        put_back(&st.transfers, c, p)
            .map(|id| Sent {
                back: Some(id),
                ..Sent::new(String::new(), String::new(), p.clone())
            })
            .map_err(Some)
    };
    let sent = match (image, key) {
        (At::New, At::New) => {
            ps4upload_core::clog!(Info, "saves", "restore: {name} was whole");
            settled(Some(dir), &p.id);
            return true;
        }
        (At::Old, At::Old) => {
            ps4upload_core::clog!(Info, "saves", "restore: {name} was not started");
            settled(Some(dir), &p.id);
            return true;
        }
        (At::Other, _) | (_, At::Other) => Err(None),
        (At::New, _) if p.going_back && p.image.old.is_file() => undo(),
        _ if readable(&p.image).await && readable(&p.key).await => {
            ps4upload_core::clog!(Info, "saves", "restore: {name} goes on");
            send(&st.transfers, c, Some(dir), p.clone()).map_err(Some)
        }
        // The backup is gone: the save from before goes back.
        (At::New, _) if p.image.old.is_file() => undo(),
        _ => Err(None),
    };
    match sent {
        Ok(sent) => {
            let dir = Some(dir.to_path_buf());
            tokio::spawn(watch(st.transfers.clone(), c.clone(), dir, vec![sent]));
        }
        Err(e) => {
            let mut p = p.clone();
            let more = e
                .map(|e: std::io::Error| format!(" ({e})"))
                .unwrap_or_default();
            p.problem = Some(format!(
                "The app stopped while the save {name} was being restored, and it could be neither \
                 finished nor undone{more}: the save on the PS4 may not load. The one from before the \
                 restore is in {}",
                p.safety.display()
            ));
            if let Err(e) = put(Some(dir), &p) {
                ps4upload_core::clog!(Warn, "saves", "cannot save {FILE}: {e}");
            }
            show(st, c, &p);
        }
    }
    true
}

/// Shows `p`, which could not be settled, where the person looks for a restore: in Transfers.
fn show(st: &AppState, c: &Arc<Client>, p: &Pair) {
    let why = p.problem.clone().unwrap_or_default();
    ps4upload_core::clog!(Warn, "saves", "{why}");
    crate::events::notify("warn", "restore_cut_off", Some(&p.addr), &why);
    let (addr, src) = (p.addr.clone(), p.image.old.clone());
    st.transfers
        .add_failed(c.clone(), addr, src, p.dest.clone(), why);
}

/// Whether uploads to the PS4 run or wait: a save put behind them would go over what is played
/// meanwhile.
pub fn uploads_on(st: &AppState, addr: &str) -> bool {
    st.transfers.busy_on(addr) || st.queue.uploads_on(addr)
}
