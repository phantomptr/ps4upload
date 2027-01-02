//! Making PS4 packages on this computer (`ps4upload-fpkg`): a game folder or a PS4 fake package
//! made into a PS4 fake package the PS4's installer takes, optionally with its update merged in so
//! one package installs the game at the update's version.
//!
//! * `POST /api/fpkg/inspect` `{source, update?, whole_game?, output_dir?, name?}` → what the
//!   source is, whether a package can be made of it, how big it will be and where it would go
//! * `POST /api/fpkg/build` `{source, update?, whole_game?, output_dir?, name?, keep_both?,
//!   gentle?}` → 202 and the build's status (with its `id`)
//!   With `make: "folder"` the source's files are written out as a game folder instead
//! * `POST /api/fpkg/files` `{source}` → the files inside a package (or game folder)
//! * `GET  /api/fpkg/file?source=&path=` → one of those files
//! * `GET  /api/fpkg/builds` → `{builds:[status…]}`, newest first
//! * `GET  /api/fpkg/builds/{id}` → the status
//! * `POST /api/fpkg/builds/{id}/cancel` → the status; the build stops at its next block
//! * `POST /api/fpkg/languages` `{source, update?, whole_game?}` → the languages the game's file
//!   and folder names name, the largest first; a build's `leave_out_languages` leaves them out
//! * `GET  /api/fpkg/unchecked?dir=` → packages written in full whose check never finished
//! * `POST /api/fpkg/unchecked/finish` `{path}` → 202 and the check's status (a build's)
//! * `POST /api/fpkg/unchecked/delete` `{path}` → `{ok}`: the unchecked package removed
//!
//! A build writes `<name>.pkg.partial` beside where the package goes, reads the finished package
//! back file by file against what went in, and only then gives it its name, never over a file
//! that is there (`pkg_rename::rename_no_overwrite`). A failed or stopped build removes its
//! partial file, except one stopped while it was read back (the build, or the engine, stopped
//! during Verify): that package is whole, and what it should read back as is kept beside it as
//! `<name>.pkg.partial.check`, so it can be checked and named later without building it again
//! (`unchecked`). One build at a time: it uses every core (about half with `gentle`).
//!
//! With a work folder (`work_dir`, see `work_dir.rs`) all of that happens there, in
//! `ps4upload-work/<one folder per output folder>`, and only the finished, checked result goes to
//! the output folder: renamed on the same drive, else copied as the `move` stage, read back in
//! full and then named, never over anything. A move that fails or is stopped keeps the result
//! there, and the same request again only moves it.
//!
//! A game folder (`make: "folder"`) can also be written straight to a saved server
//! (`destination: {"kind":"server","source_id","dir"}`): each file goes there under a `.part`
//! name, is renamed and its size read back, `eboot.bin` and `sce_sys/param.sfo` last, so a folder
//! cut short is never a game. One file at a time passes through this computer's temporary folder
//! on the way.
//!
//! The PS4 package format and writer are PS5Upload's, following fthdgn-gh/Alembic and
//! maxton/LibOrbisPkg (see `ps4upload-fpkg`). Only packages made with the usual all-zero passcode
//! (fake packages) can be read; an update that holds differences (a delta update) can't be merged.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use axum::extract::{Path as UrlPath, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use ps4upload_fpkg::ps4_pkg::{sfo_text, Ps4Kind};
use ps4upload_fpkg::ps4_pkg_write as ps4w;
use ps4upload_fpkg::source::SourceTree;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::sources::pool::{is_transient, Backoff, Remote};
use crate::sources::{RemoteError, RemoteFs};
use crate::{api_err, AppState};

/// Finished builds kept for the app and agents to read how they ended.
const KEEP_FINISHED: Duration = Duration::from_secs(6 * 60 * 60);
/// Kept at most, finished ones first to go.
const MAX_KEPT: usize = 50;
/// Room left over on the drive beyond the package's estimate.
const MARGIN: u64 = 256 << 20;

/// A refusal: status, reason token and words.
type Refusal = (StatusCode, &'static str, String);

fn bad(reason: &'static str, why: impl Into<String>) -> Refusal {
    (StatusCode::BAD_REQUEST, reason, why.into())
}

fn refuse(r: Refusal) -> Response {
    api_err(r.0, r.1, r.2)
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

// ------------------------------------------------------------------------------ what it is

/// What a source is, from its `param.sfo` and, for a package, its header.
#[derive(Debug, Clone, Serialize)]
pub struct Facts {
    /// `game`, `patch` (an update) or `addon`; `other` when the param.sfo says none of them.
    pub kind: &'static str,
    pub title: Option<String>,
    pub title_id: Option<String>,
    pub content_id: Option<String>,
    /// APP_VER (else VERSION).
    pub version: Option<String>,
    /// VERSION: the package's own version.
    pub pkg_version: Option<String>,
    pub category: Option<String>,
    /// A package (not a folder).
    pub package: bool,
    /// An update package that holds differences rather than files: it can't be merged.
    pub delta: bool,
    /// An add-on package with files (false: a licence only).
    pub addon_data: bool,
}

fn is_pkg(p: &Path) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("pkg"))
}

/// A source the request names: an absolute path to a folder or a `.pkg` on this computer.
fn local_source(raw: Option<&str>, what: &str) -> Result<PathBuf, Refusal> {
    let raw = raw.map(str::trim).unwrap_or_default();
    let path = PathBuf::from(raw);
    if raw.is_empty() || !path.is_absolute() {
        return Err(bad(
            "bad_request",
            format!("{what} is the full path of a game folder or a .pkg on this computer"),
        ));
    }
    if path.is_dir() || (path.is_file() && is_pkg(&path)) {
        return Ok(path);
    }
    if path.exists() {
        return Err(bad(
            "bad_request",
            format!("{} is neither a folder nor a .pkg file", path.display()),
        ));
    }
    Err((
        StatusCode::NOT_FOUND,
        "not_found",
        format!("{} is not there", path.display()),
    ))
}

/// The facts of a folder (its `sce_sys/param.sfo`) or a PS4 package (its header).
pub fn facts_of(path: &Path) -> Result<Facts, Refusal> {
    if path.is_dir() {
        let sfo = std::fs::read(path.join("sce_sys/param.sfo")).map_err(|_| {
            bad(
                "not_a_game",
                format!(
                    "{} has no sce_sys/param.sfo: it isn't a PS4 game folder",
                    path.display()
                ),
            )
        })?;
        let params = ps4upload_fpkg::sfo::sfo_params(&sfo).map_err(|e| {
            bad(
                "not_a_game",
                format!("{}: its param.sfo can't be read ({e})", path.display()),
            )
        })?;
        let category = sfo_text(&params, "CATEGORY");
        let kind = category
            .as_deref()
            .and_then(Ps4Kind::of_category)
            .map_or("other", Ps4Kind::as_str);
        return Ok(Facts {
            kind,
            title: sfo_text(&params, "TITLE"),
            title_id: sfo_text(&params, "TITLE_ID"),
            content_id: sfo_text(&params, "CONTENT_ID"),
            version: sfo_text(&params, "APP_VER").or_else(|| sfo_text(&params, "VERSION")),
            pkg_version: sfo_text(&params, "VERSION"),
            category,
            package: false,
            delta: false,
            addon_data: kind == "addon",
        });
    }
    let info = match ps4upload_fpkg::ps4_pkg::peek_path(path) {
        Ok(Some(info)) => info,
        Ok(None) => {
            return Err(bad(
                "not_a_package",
                format!("{} isn't a PS4 package", path.display()),
            ))
        }
        Err(e) => return Err(bad("not_a_package", format!("{}: {e}", path.display()))),
    };
    Ok(Facts {
        kind: info.kind.as_str(),
        title: info.text("TITLE"),
        title_id: Some(info.title_id()).filter(|t| !t.is_empty()),
        content_id: Some(info.content_id.clone()).filter(|c| !c.is_empty()),
        version: info.text("APP_VER").or_else(|| info.text("VERSION")),
        pkg_version: info.text("VERSION"),
        category: info.text("CATEGORY"),
        package: true,
        delta: info.delta,
        addon_data: info.kind == Ps4Kind::Addon && info.has_image,
    })
}

/// Why a package can't be made of a source of this kind alone, before anything is opened: a
/// reason token and words. `None` for a game, or an update with its game or as a whole game.
fn kind_refusal(f: &Facts, update: bool, whole_game: bool) -> Option<(&'static str, String)> {
    match f.kind {
        "game" if whole_game => Some((
            "not_an_update",
            "\"the whole game, dumped with its update installed\" is only for a source whose \
             param.sfo says it is an update; this one is a game already"
                .into(),
        )),
        "game" => None,
        "patch" if update => Some((
            "needs_game",
            "the source is an update: choose the game as the source and this update as the one \
             to merge in"
                .into(),
        )),
        "patch" if whole_game && f.package => Some((
            "update_package",
            "an update package holds only the files the update changed, so it isn't the whole \
             game: choose its game as the source and this update to merge in"
                .into(),
        )),
        "patch" if whole_game => None,
        "patch" => Some((
            "needs_game",
            "this is a PS4 update, which holds only the files it changed: choose its game too, so \
             the update is merged into it and the package is the game at the update's version"
                .into(),
        )),
        "addon" if !f.addon_data => Some((
            "licence",
            "this is a PS4 add-on that is only a licence: it holds no files to make a package of"
                .into(),
        )),
        "addon" => Some((
            "addon",
            "this is a PS4 add-on: only a game can be made into a package here".into(),
        )),
        _ => Some((
            "not_a_game",
            format!(
                "this isn't a PS4 game: its param.sfo says CATEGORY {:?}, where a game says \"gd\"",
                f.category.as_deref().unwrap_or("")
            ),
        )),
    }
}

/// What a request asks to make: the source, the update to merge in, the output.
#[derive(Deserialize, Serialize, Default)]
pub struct InspectBody {
    /// The game: a folder (with sce_sys/param.sfo) or a PS4 fake package, on this computer.
    source: Option<String>,
    /// A PS4 update (a package or folder) to merge into the game: the package is the game at
    /// the update's version.
    #[serde(default)]
    update: Option<String>,
    /// The source is a whole game whose param.sfo says update (dumped with its update
    /// installed): it becomes a package of the game at that version.
    #[serde(default)]
    whole_game: bool,
    /// Where the package goes; the source's own folder by default.
    #[serde(default)]
    output_dir: Option<String>,
    /// The package's file name without `.pkg`; `<CONTENT_ID>-A<APP_VER>-V<VERSION>` by default.
    #[serde(default)]
    name: Option<String>,
    /// Leave these languages' files out (codes as `POST /api/fpkg/languages` lists them: `fr`,
    /// `pt-BR`, …). Only file and folder names are matched; the game may then miss a file it
    /// needs. An unknown code is refused (400).
    #[serde(default)]
    leave_out_languages: Vec<String>,
    /// Where a build writes and reads back before only the finished result goes to `output_dir`,
    /// for example a fast drive when the output folder is on a slow USB drive or a network
    /// share; a full path on this computer. Empty, or the output folder itself: everything
    /// happens in the output folder. Not used for a game folder written to a server.
    #[serde(default)]
    work_dir: Option<String>,
}

/// A request checked: the source tree opened (and merged), with what the app shows.
struct Checked {
    source: PathBuf,
    update: Option<PathBuf>,
    facts: Facts,
    update_facts: Option<Facts>,
    tree: Box<dyn SourceTree>,
    merge: Option<ps4upload_fpkg::ps4_merge::MergeInfo>,
    whole_game: bool,
    files: usize,
    bytes: u64,
    estimate: u64,
    /// Why no package can be made of it (token, words); `None` when one can.
    refusal: Option<(&'static str, String)>,
    output_dir: PathBuf,
    name: String,
    /// The folder's name, when the source's files are written out as one.
    folder_name: String,
    /// What `leave_out_languages` left out: files and bytes.
    left_out: Option<(usize, u64)>,
    /// What is wrong with the game's trophy files, for warnings before the build.
    trophies: Vec<serde_json::Value>,
    /// The work folder asked for (`work_dir`).
    work: Option<PathBuf>,
}

impl Checked {
    fn folder_output(&self) -> PathBuf {
        self.output_dir.join(&self.folder_name)
    }

    /// Whether a game folder can be written from it: anything but a folder as it is.
    fn can_folder(&self) -> bool {
        self.facts.package || self.merge.is_some()
    }

    fn output(&self) -> PathBuf {
        self.output_dir.join(format!("{}.pkg", self.name))
    }

    /// The folder a build of it works in, when a work folder other than the output folder is
    /// asked for (nothing is made).
    fn job_dir(&self) -> Option<PathBuf> {
        let work = self.work.as_ref()?.to_string_lossy().into_owned();
        crate::work_dir::job_dir_for(Some(&work), &self.output_dir)
    }

    /// A package of its name written in full and never checked, in the output folder or in the
    /// work folder.
    fn unchecked(&self) -> bool {
        let file = format!("{}.pkg.partial", self.name);
        unchecked_list(&self.output_dir.join(&file)).is_some()
            || self
                .job_dir()
                .is_some_and(|j| unchecked_list(&j.join(&file)).is_some())
    }

    fn to_json(&self) -> serde_json::Value {
        let output = self.output();
        let free = ps4upload_fpkg::space::free_bytes(&self.output_dir);
        let needed = self.estimate.saturating_add(MARGIN);
        let work = self.job_dir().and(self.work.as_deref());
        let work_free = work.and_then(ps4upload_fpkg::space::free_bytes);
        json!({
            "source": self.source,
            "update": self.update,
            "whole_game": self.whole_game,
            "kind": self.facts.kind,
            "title": self.merge.as_ref().and_then(|m| m.title.clone()).or_else(|| self.facts.title.clone()),
            "title_id": self.facts.title_id,
            "content_id": self.facts.content_id,
            "version": self.merge.as_ref().map(|m| m.update_version.clone()).or_else(|| self.facts.version.clone()),
            "category": self.facts.category,
            "package": self.facts.package,
            "delta": self.facts.delta,
            "addon_data": self.facts.addon_data,
            "update_facts": self.update_facts,
            "merge": self.merge,
            "files": self.files,
            "bytes": self.bytes,
            "estimate": self.estimate,
            "can_build": self.refusal.is_none(),
            "why": self.refusal.as_ref().map(|r| r.1.clone()),
            "why_code": self.refusal.as_ref().map(|r| r.0),
            "output_dir": self.output_dir,
            "name": self.name,
            "output": output,
            "output_exists": output.exists(),
            "can_folder": self.can_folder(),
            "folder_output": self.folder_output(),
            "folder_exists": self.folder_output().exists(),
            "unchecked": self.unchecked(),
            "left_out_files": self.left_out.map(|l| l.0),
            "left_out_bytes": self.left_out.map(|l| l.1),
            "trophy_warnings": self.trophies,
            "free": free,
            "needed": needed,
            "work_dir": work,
            "work_free": work_free,
            // With a work folder, the build needs room there and its result in the output folder.
            "room": free.is_none_or(|f| f >= needed) && work_free.is_none_or(|f| f >= needed),
        })
    }
}

/// Characters a file name can't hold on Windows, macOS or Linux.
fn plain_name(raw: &str) -> Option<String> {
    let name = raw.trim().trim_end_matches(".pkg").trim();
    let ok = !name.is_empty()
        && name.len() <= 180
        && name != "."
        && name != ".."
        && !name.ends_with('.')
        && !name
            .chars()
            .any(|c| c.is_control() || "/\\:*?\"<>|".contains(c));
    ok.then(|| name.to_string())
}

/// `<CONTENT_ID>-A<APP_VER>-V<VERSION>`, the usual name of a fake package, from what the
/// package will say; the source's own name when the content ID is missing or not plain.
fn default_name(
    content_id: Option<&str>,
    app_ver: Option<&str>,
    version: Option<&str>,
    source: &Path,
) -> String {
    let digits = |v: Option<&str>| -> String {
        let d: String = v
            .unwrap_or("")
            .chars()
            .filter(char::is_ascii_digit)
            .collect();
        if d.is_empty() {
            "0100".into()
        } else {
            d
        }
    };
    match content_id.filter(|c| {
        !c.is_empty()
            && c.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    }) {
        Some(c) => format!("{c}-A{}-V{}", digits(app_ver), digits(version)),
        None => source
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .and_then(|s| plain_name(&s))
            .unwrap_or_else(|| "ps4-game".into()),
    }
}

/// Opens and checks what a request asks for (blocking: run off the async threads).
fn check(b: &InspectBody) -> Result<Checked, Refusal> {
    let source = local_source(b.source.as_deref(), "source")?;
    let update = match b.update.as_deref().map(str::trim).filter(|u| !u.is_empty()) {
        Some(u) => Some(local_source(Some(u), "update")?),
        None => None,
    };
    let whole_game = b.whole_game && update.is_none();
    let facts = facts_of(&source)?;
    let update_facts = match &update {
        Some(u) => {
            let f = facts_of(u)?;
            if f.kind != "patch" {
                return Err(bad(
                    "not_an_update",
                    format!(
                        "{} isn't a PS4 update (its param.sfo says CATEGORY {:?})",
                        u.display(),
                        f.category.as_deref().unwrap_or("")
                    ),
                ));
            }
            if f.delta {
                return Err(bad(
                    "delta_update",
                    format!(
                        "{} is an update that holds differences from the version before it, \
                         not whole files: it can't be merged into the game",
                        u.display()
                    ),
                ));
            }
            Some(f)
        }
        None => None,
    };
    let early = kind_refusal(&facts, update.is_some(), whole_game);
    let mut merge = None;
    let (tree, refusal): (Box<dyn SourceTree>, _) = match (&early, &update) {
        (Some((code, why)), _) if *code == "licence" || *code == "not_a_game" => {
            return Err(bad(code, format!("{}: {why}", source.display())));
        }
        (Some(_), _) => (
            ps4upload_fpkg::source::open(&source).map_err(|e| bad("unreadable", e.to_string()))?,
            early.clone(),
        ),
        (None, Some(u)) => {
            let merged = ps4upload_fpkg::ps4_merge::open(&source, u)
                .map_err(|e| bad("not_a_pair", e.to_string()))?;
            merge = Some(merged.info().clone());
            (Box::new(merged) as Box<dyn SourceTree>, None)
        }
        (None, None) if whole_game => {
            let tree = ps4upload_fpkg::source::open(&source)
                .map_err(|e| bad("unreadable", e.to_string()))?;
            let game = ps4upload_fpkg::ps4_merge::Ps4WholeGame::new(tree)
                .map_err(|e| bad("not_an_update", e.to_string()))?;
            (Box::new(game) as Box<dyn SourceTree>, None)
        }
        (None, None) => (
            ps4upload_fpkg::source::open(&source).map_err(|e| bad("unreadable", e.to_string()))?,
            None,
        ),
    };
    let all_files = tree.files().len();
    let all_bytes: u64 = tree.files().iter().map(|f| f.size).sum();
    let (mut tree, _) = ps4upload_fpkg::languages::without(tree, &b.leave_out_languages)
        .map_err(|e| bad("bad_request", e))?;
    let refusal = refusal.or_else(|| ps4w::refusal(tree.as_mut()).map(|why| ("not_a_game", why)));
    let files = tree.files().len();
    let bytes: u64 = tree.files().iter().map(|f| f.size).sum();
    let left_out = (!b.leave_out_languages.is_empty())
        .then(|| (all_files - files, all_bytes.saturating_sub(bytes)));
    let trophies = trophy_warnings(tree.as_mut());
    let estimate = ps4upload_fpkg::space::estimate(tree.files(), tree.empty_dirs().len());
    let work =
        crate::work_dir::resolve(b.work_dir.as_deref()).map_err(|e| bad("bad_request", e))?;
    let output_dir = match b
        .output_dir
        .as_deref()
        .map(str::trim)
        .filter(|d| !d.is_empty())
    {
        Some(d) => {
            let d = PathBuf::from(d);
            if !d.is_absolute() {
                return Err(bad(
                    "bad_request",
                    "output_dir is the full path of a folder on this computer",
                ));
            }
            d
        }
        None => source.parent().map(Path::to_path_buf).ok_or_else(|| {
            bad(
                "bad_request",
                "the source has no folder above it: give output_dir",
            )
        })?,
    };
    let name = match b.name.as_deref().filter(|n| !n.trim().is_empty()) {
        Some(n) => plain_name(n).ok_or_else(|| {
            bad(
                "bad_request",
                "name can't hold / \\ : * ? \" < > |, end in a dot or be longer than 180 bytes",
            )
        })?,
        None => {
            let version = merge
                .as_ref()
                .map(|m| m.update_version.clone())
                .or_else(|| facts.version.clone());
            // The update's param.sfo is the merged package's.
            let pkg_version = update_facts
                .as_ref()
                .map_or(facts.pkg_version.clone(), |u| u.pkg_version.clone());
            default_name(
                facts.content_id.as_deref(),
                version.as_deref(),
                pkg_version.as_deref(),
                &source,
            )
        }
    };
    // `CUSA12345-app`, as a dump of it is called; or the name asked for.
    let folder_name = match b.name.as_deref().and_then(plain_name) {
        Some(n) => n,
        None => {
            let end = match facts.kind {
                "patch" => "patch",
                "addon" => "ac",
                _ => "app",
            };
            let id = facts.title_id.as_deref().and_then(plain_name);
            format!("{}-{end}", id.as_deref().unwrap_or(&name))
        }
    };
    Ok(Checked {
        source,
        update,
        facts,
        update_facts,
        tree,
        merge,
        whole_game,
        files,
        bytes,
        estimate,
        refusal,
        output_dir,
        name,
        folder_name,
        left_out,
        trophies,
        work,
    })
}

/// The game's trophy files that can stop it at start ("The data is corrupted"): one that is no
/// readable trophy file (`unreadable`, it may be encrypted), the extra copy a dump adds that the
/// package leaves out (`extra`), or a count that doesn't match the trophy sets `npbind.dat`
/// names (`mismatch`, with both lists).
fn trophy_warnings(tree: &mut dyn SourceTree) -> Vec<serde_json::Value> {
    use ps4upload_fpkg::ps4_merge::{is_trophy_file, is_trp};
    use ps4upload_fpkg::ps4_trophy::{check, TrophyFiles};
    let paths: Vec<String> = tree
        .files()
        .iter()
        .filter(|f| is_trophy_file(&f.path))
        .map(|f| f.path.clone())
        .collect();
    let mut out: Vec<serde_json::Value> = paths
        .into_iter()
        .filter(|p| !is_trp(tree, p))
        .map(|p| json!({ "kind": "unreadable", "path": p }))
        .collect();
    match check(tree) {
        TrophyFiles::Match => {}
        TrophyFiles::Extra(path) => out.push(json!({ "kind": "extra", "path": path })),
        TrophyFiles::Mismatch { ids, files } => {
            out.push(json!({ "kind": "mismatch", "ids": ids, "files": files }))
        }
    }
    out
}

/// `POST /api/fpkg/inspect`: what the source is and what a build would make of it; nothing is
/// written. Not a PS4 game or package: 400 with a reason (`not_a_game`, `not_a_package`,
/// `licence`, `not_an_update`, `delta_update`, `not_a_pair`, `unreadable`).
pub async fn inspect(Json(b): Json<InspectBody>) -> Response {
    match tokio::task::spawn_blocking(move || check(&b).map(|c| c.to_json())).await {
        Ok(Ok(v)) => Json(v).into_response(),
        Ok(Err(r)) => refuse(r),
        Err(e) => api_err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            format!("the check stopped: {e}"),
        ),
    }
}

// ------------------------------------------------------------------------------ builds

/// The stage a build is in.
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
enum Stage {
    Write = 0,
    Hash = 1,
    Verify = 2,
    /// The checked result copied from the work folder to the output folder (another drive).
    Move = 3,
}

impl Stage {
    fn of(v: u8) -> Self {
        match v {
            0 => Stage::Write,
            1 => Stage::Hash,
            3 => Stage::Move,
            _ => Stage::Verify,
        }
    }
    fn as_str(self) -> &'static str {
        match self {
            Stage::Write => "write",
            Stage::Hash => "hash",
            Stage::Verify => "verify",
            Stage::Move => "move",
        }
    }
}

/// A build made in a work folder (`work_dir`): its result is named there, then goes to `output`.
struct InWork {
    /// The result's name in the work folder.
    built: PathBuf,
    /// Its per-output folder there (`work_dir::job_dir`).
    dir: PathBuf,
    /// Copied to the output folder (it is on another drive), not renamed.
    moves: bool,
    /// The request's (`work_dir::fingerprint`), noted beside the result before it moves, so the
    /// same request again only moves a result whose move failed.
    fingerprint: Option<String>,
    /// Only moves a result an earlier run made and checked.
    move_only: bool,
}

/// How a build ended.
struct Finished {
    /// `done`, `failed` or `cancelled`.
    state: &'static str,
    error: Option<String>,
    size: Option<u64>,
    files: Option<usize>,
    took: Duration,
    at: Instant,
}

/// One build.
pub struct Build {
    pub id: String,
    /// `pkg`, or `folder` when the source's files are written out.
    make: &'static str,
    source: PathBuf,
    update: Option<PathBuf>,
    output: PathBuf,
    partial: PathBuf,
    /// The saved server a game folder is written to (`output` is then a path on it).
    server: Option<String>,
    /// Nothing is removed when it fails: a check of an unchecked package, or the move of a
    /// result an earlier run made.
    keeps: bool,
    title: Option<String>,
    content_id: Option<String>,
    version: Option<String>,
    started: Instant,
    started_ms: u64,
    /// The files' bytes, which the write and the read-back each go through once.
    bytes: u64,
    stage: AtomicU8,
    done: AtomicU64,
    total: AtomicU64,
    cancel: AtomicBool,
    finished: Mutex<Option<Finished>>,
    /// Made in a work folder; `None`: in the output folder.
    work: Option<InWork>,
}

impl Build {
    /// Where the result is named once it reads back the same: `output`, or its name in the work
    /// folder.
    fn built(&self) -> &Path {
        self.work.as_ref().map_or(&self.output, |w| &w.built)
    }

    fn moves(&self) -> bool {
        self.work.as_ref().is_some_and(|w| w.moves)
    }

    fn running(&self) -> bool {
        self.finished
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_none()
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    /// `{id, state, stage, done, total, progress, source, update, output, title, content_id,
    /// version, started_ms, elapsed_ms, size?, files?, error?}`.
    pub fn status(&self) -> serde_json::Value {
        let stage = Stage::of(self.stage.load(Ordering::Relaxed));
        let (done, total) = (
            self.done.load(Ordering::Relaxed),
            self.total.load(Ordering::Relaxed),
        );
        let fin = self.finished.lock().unwrap_or_else(|e| e.into_inner());
        let part = if total > 0 {
            (done as f64 / total as f64).min(1.0)
        } else {
            0.0
        };
        // Writing and hashing are two thirds of the work, reading back the last third. A copy
        // to another drive takes the last quarter, and is all of a move of an earlier result.
        let move_only = self.work.as_ref().is_some_and(|w| w.move_only);
        let progress = match (&*fin, stage) {
            (Some(f), _) if f.state == "done" => 1.0,
            (_, Stage::Move) if move_only => part,
            (_, Stage::Move) => 0.75 + part / 4.0,
            (_, Stage::Verify) if self.moves() => 0.5 + part / 4.0,
            (_, Stage::Verify) => 2.0 / 3.0 + part / 3.0,
            _ if self.moves() => part / 2.0,
            _ => part * 2.0 / 3.0,
        };
        let mut v = json!({
            "id": self.id,
            "make": self.make,
            "state": fin.as_ref().map_or("running", |f| f.state),
            "stage": stage.as_str(),
            "done": done,
            "total": total,
            "progress": (progress * 1000.0).round() / 1000.0,
            "bytes": self.bytes,
            "source": self.source,
            "update": self.update,
            "output": self.output,
            "server": self.server,
            "moves": self.moves(),
            "title": self.title,
            "content_id": self.content_id,
            "version": self.version,
            "started_ms": self.started_ms,
            "elapsed_ms": fin.as_ref().map_or(self.started.elapsed(), |f| f.took).as_millis() as u64,
        });
        if let Some(f) = &*fin {
            if let Some(e) = &f.error {
                v["error"] = e.clone().into();
            }
            // Stopped while it was read back: the whole package waits to be checked.
            if f.state != "done"
                && self.make == "pkg"
                && self.server.is_none()
                && check_path(&self.partial).is_file()
            {
                if let Ok(m) = std::fs::metadata(&self.partial) {
                    v["unchecked"] = json!({ "path": self.partial, "bytes": m.len() });
                }
            }
            if let Some(s) = f.size {
                v["size"] = s.into();
            }
            if let Some(n) = f.files {
                v["files"] = n.into();
            }
        }
        v
    }

    fn finish(&self, f: Finished) {
        *self.finished.lock().unwrap_or_else(|e| e.into_inner()) = Some(f);
    }
}

/// The builds this engine knows of.
#[derive(Default)]
pub struct Builds {
    /// Held while a build is checked and started: a second one asked for meanwhile waits, then
    /// is told one runs, and never clears the first one's file away.
    starting: tokio::sync::Mutex<()>,
    by_id: Mutex<HashMap<String, Arc<Build>>>,
    seq: AtomicU64,
}

impl Builds {
    fn prune(map: &mut HashMap<String, Arc<Build>>) {
        map.retain(|_, b| {
            b.finished
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .as_ref()
                .is_none_or(|f| f.at.elapsed() < KEEP_FINISHED)
        });
        while map.len() > MAX_KEPT {
            let oldest = map
                .values()
                .filter(|b| !b.running())
                .min_by_key(|b| b.started_ms)
                .map(|b| b.id.clone());
            match oldest {
                Some(id) => {
                    map.remove(&id);
                }
                None => break,
            }
        }
    }

    pub fn find(&self, id: &str) -> Option<Arc<Build>> {
        self.by_id
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(id)
            .cloned()
    }

    /// Newest first.
    pub fn list(&self) -> Vec<Arc<Build>> {
        let mut map = self.by_id.lock().unwrap_or_else(|e| e.into_inner());
        Self::prune(&mut map);
        let mut all: Vec<_> = map.values().cloned().collect();
        all.sort_by(|a, b| b.started_ms.cmp(&a.started_ms).then(b.id.cmp(&a.id)));
        all
    }

    /// Whether a package is being made.
    pub fn any_running(&self) -> bool {
        self.running().is_some()
    }

    fn running(&self) -> Option<Arc<Build>> {
        self.by_id
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .values()
            .find(|b| b.running())
            .cloned()
    }
}

/// What a build makes of its source.
#[derive(Deserialize, Serialize, Default, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Make {
    /// A PS4 package.
    #[default]
    Pkg,
    /// The game's files, in a folder.
    Folder,
}

#[derive(Deserialize, Serialize, Default)]
pub struct BuildBody {
    #[serde(flatten)]
    what: InspectBody,
    /// When a file of the package's name is in the output folder, name it ` (2)` (and so on)
    /// instead of refusing with 409 `exists`.
    #[serde(default)]
    keep_both: bool,
    /// Use less of this computer: about half the cores, at low priority.
    #[serde(default)]
    gentle: bool,
    /// `pkg` (the default), or `folder`: the files of a package written out as a game folder.
    #[serde(default)]
    make: Make,
    /// Where a game folder goes: `{"kind":"local"}` (the default: `output_dir` on this computer)
    /// or `{"kind":"server","source_id":…,"dir":…}`, a folder on a saved server. A package is
    /// always made on this computer.
    #[serde(default)]
    destination: Option<Destination>,
}

/// Where a build's game folder goes.
#[derive(Deserialize, Serialize, Clone, PartialEq, Eq, Debug)]
#[serde(tag = "kind", rename_all = "lowercase")]
enum Destination {
    Local,
    Server { source_id: String, dir: String },
}

/// `name`, else `name (2)`…: the first folder name that is free in each of `dirs` (the output
/// folder, and the work folder's).
fn free_folder(dirs: &[&Path], name: &str) -> String {
    let taken = |n: &str| {
        dirs.iter()
            .any(|d| d.join(n).exists() || d.join(format!("{n}.partial")).exists())
    };
    if !taken(name) {
        return name.to_string();
    }
    (2..10_000)
        .map(|i| format!("{name} ({i})"))
        .find(|n| !taken(n))
        .unwrap_or_else(|| format!("{name} ({})", now_ms()))
}

/// `name`, else `name (2)`, `name (3)`… : the first whose `.pkg` and `.pkg.partial` are free in
/// each of `dirs` (the output folder, and the work folder's).
fn free_name(dirs: &[&Path], name: &str) -> String {
    let taken = |n: &str| {
        dirs.iter().any(|d| {
            d.join(format!("{n}.pkg")).exists() || d.join(format!("{n}.pkg.partial")).exists()
        })
    };
    if !taken(name) {
        return name.to_string();
    }
    (2..10_000)
        .map(|i| format!("{name} ({i})"))
        .find(|n| !taken(n))
        .unwrap_or_else(|| format!("{name} ({})", now_ms()))
}

/// `POST /api/fpkg/build`: checks the request as `inspect` does, then makes the package in the
/// background: 202 with the build's status. Refused before anything is written: what `inspect`
/// refuses (400), a package that can't be made of the source (400 with its `why_code` as the
/// reason), too little room where it goes (507 `no_space`), a file of its name already there
/// (409 `exists`, unless `keep_both`) and another build running (409 `busy`, with its `id`).
/// With `work_dir`, the room is needed there too, and a work folder inside the game (or update)
/// folder is refused (400 `bad_request`); a result of the same request whose move failed earlier
/// is only moved (a job in the `move` stage).
pub async fn build(State(st): State<AppState>, Json(mut b): Json<BuildBody>) -> Response {
    let _starting = st.fpkg.starting.lock().await;
    if let Some(running) = st.fpkg.running() {
        let mut v = json!({
            "error": "a package is being made already: wait for it or stop it",
            "reason": "busy",
        });
        v["id"] = running.id.clone().into();
        return (StatusCode::CONFLICT, Json(v)).into_response();
    }
    let server = match b.destination.clone() {
        Some(Destination::Server { source_id, dir }) => {
            if b.make != Make::Folder {
                return api_err(
                    StatusCode::BAD_REQUEST,
                    "bad_request",
                    "only a game folder can be written straight to a server: a package is made \
                     on this computer",
                );
            }
            let id = source_id.trim().to_string();
            if id.is_empty() {
                return api_err(StatusCode::BAD_REQUEST, "bad_request", "choose a server");
            }
            Some((id, crate::saves_server::clean_folder(&dir)))
        }
        _ => None,
    };
    if let Some((id, dir)) = &server {
        // Asked of the user's local file picker only: the server is reached before anything
        // starts, so a wrong password or a folder that can't be written says so now.
        if let Err(r) = server_ready(id, dir).await {
            return *r;
        }
    }
    // A game folder written to a server is written there file by file: no work folder.
    if server.is_some() {
        b.what.work_dir = None;
    }
    let checked = match tokio::task::spawn_blocking(move || {
        check(&b.what).map(|c| {
            // Only a build in a work folder is ever found again by its request.
            let fingerprint = c.work.is_some().then(|| crate::work_dir::fingerprint(&b));
            (c, b.keep_both, b.gentle, b.make, fingerprint)
        })
    })
    .await
    {
        Ok(Ok(c)) => c,
        Ok(Err(r)) => return refuse(r),
        Err(e) => {
            return api_err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal",
                format!("the check stopped: {e}"),
            )
        }
    };
    let (mut c, keep_both, gentle, make_what, fingerprint) = checked;
    let folder = make_what == Make::Folder;
    if let Some((id, dir)) = server {
        return build_to_server(&st, c, id, dir, keep_both, gentle).await;
    }
    if folder {
        if !c.can_folder() {
            return api_err(
                StatusCode::BAD_REQUEST,
                "bad_request",
                "the source is a folder already",
            );
        }
    } else if let Some((code, why)) = c.refusal.take() {
        return api_err(StatusCode::BAD_REQUEST, code, why);
    }
    // A work folder: the build writes and reads back there, and only its result goes to the
    // output folder. The output folder itself as the work folder is none.
    let place = match c.work.clone() {
        Some(work) => {
            let out = c.output_dir.clone();
            let sources: Vec<PathBuf> = std::iter::once(c.source.clone())
                .chain(c.update.clone())
                .collect();
            let prepared = tokio::task::spawn_blocking(move || {
                let sources: Vec<&Path> = sources.iter().map(PathBuf::as_path).collect();
                crate::work_dir::prepare(&work, &out, &sources)
            })
            .await;
            match prepared {
                Ok(Ok(place)) => place,
                Ok(Err(why)) => return api_err(StatusCode::BAD_REQUEST, "bad_request", why),
                Err(e) => {
                    return api_err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "internal",
                        format!("the work folder could not be made ready: {e}"),
                    )
                }
            }
        }
        None => None,
    };
    let fingerprint = place.as_ref().and(fingerprint);
    // This request's result, made and checked by an earlier run whose move failed: only moved.
    if let (Some(p), Some(fp)) = (&place, &fingerprint) {
        let (dir, fp, out) = (p.dir.clone(), fp.clone(), c.output_dir.clone());
        let kept = tokio::task::spawn_blocking(move || kept_build(&dir, &fp, &out))
            .await
            .unwrap_or(Ok(None));
        match kept {
            Ok(Some(k)) => return move_kept(&st, &c, p, fingerprint.clone(), k),
            Ok(None) => {}
            Err(why) => return api_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", why),
        }
    }
    let build_dir = place
        .as_ref()
        .map_or_else(|| c.output_dir.clone(), |p| p.dir.clone());
    let needed = if folder { c.bytes } else { c.estimate }.saturating_add(MARGIN);
    // Room where it is made, and for a result copied to another drive, there too.
    let room_in = std::iter::once(&build_dir)
        .chain(place.as_ref().filter(|p| p.moves).map(|_| &c.output_dir));
    for dir in room_in {
        if let Some(why) = shortfall(dir, needed) {
            return api_err(StatusCode::INSUFFICIENT_STORAGE, "no_space", why);
        }
    }
    if keep_both {
        let out = c.output_dir.clone();
        let dirs: Vec<&Path> = std::iter::once(out.as_path())
            .chain(place.as_ref().map(|p| p.dir.as_path()))
            .collect();
        c.name = free_name(&dirs, &c.name);
        c.folder_name = free_folder(&dirs, &c.folder_name);
    }
    let file = if folder {
        c.folder_name.clone()
    } else {
        format!("{}.pkg", c.name)
    };
    let output = c.output_dir.join(&file);
    let built = build_dir.join(&file);
    if output.exists() {
        return api_err(
            StatusCode::CONFLICT,
            "exists",
            format!(
                "{} is there already: it is never replaced. Choose another name or folder",
                output.display()
            ),
        );
    }
    if let Err(e) = std::fs::create_dir_all(&build_dir) {
        return api_err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            format!("{} can't be made: {e}", build_dir.display()),
        );
    }
    // Another request's result at its name in the work folder, or one an earlier run left
    // without a note, goes: nothing there is the user's to clear.
    if let Some(fp) = &fingerprint {
        let (at, fp) = (built.clone(), fp.clone());
        match tokio::task::spawn_blocking(move || crate::work_dir::clear_other(&at, &fp)).await {
            Ok(Ok(())) => {}
            Ok(Err(why)) => return api_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", why),
            Err(e) => {
                return api_err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "internal",
                    format!("the work folder: {e}"),
                )
            }
        }
    }
    let partial = crate::work_dir::partial_of(&built);
    // A package written in full whose check never finished is kept until the user checks or
    // deletes it (`unchecked`), in the work folder or in the output folder.
    let in_the_way = (!folder)
        .then(|| {
            [partial.clone(), crate::work_dir::partial_of(&output)]
                .into_iter()
                .find(|p| unchecked_list(p).is_some())
        })
        .flatten();
    if let Some(waiting) = in_the_way {
        return api_err(
            StatusCode::CONFLICT,
            "unchecked",
            format!(
                "{} was written in full but never checked: check it or delete it first",
                waiting.display()
            ),
        );
    }
    // Our own leftover from a build that never finished (the engine was closed): no build of
    // this engine writes it now (one at a time), so it goes.
    if !folder && partial.is_file() {
        let _ = std::fs::remove_file(&partial);
    }
    // A folder of that name is never emptied: it may hold something else.
    let made = if folder {
        std::fs::create_dir(&partial).map(|()| None)
    } else {
        std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&partial)
            .map(Some)
    };
    let file = match made {
        Ok(f) => f,
        Err(e) => {
            return api_err(
                StatusCode::CONFLICT,
                if e.kind() == std::io::ErrorKind::AlreadyExists {
                    "exists"
                } else {
                    "internal"
                },
                format!("{} can't be written: {e}", partial.display()),
            )
        }
    };

    let id = format!(
        "pkg-{}-{}",
        now_ms(),
        st.fpkg.seq.fetch_add(1, Ordering::Relaxed)
    );
    let job = Arc::new(Build {
        id: id.clone(),
        make: if folder { "folder" } else { "pkg" },
        source: c.source.clone(),
        update: c.update.clone(),
        output: output.clone(),
        partial: partial.clone(),
        server: None,
        keeps: false,
        title: c
            .merge
            .as_ref()
            .and_then(|m| m.title.clone())
            .or_else(|| c.facts.title.clone()),
        content_id: c.facts.content_id.clone(),
        version: c
            .merge
            .as_ref()
            .map(|m| m.update_version.clone())
            .or_else(|| c.facts.version.clone()),
        started: Instant::now(),
        started_ms: now_ms(),
        bytes: c.bytes,
        stage: AtomicU8::new(Stage::Write as u8),
        done: AtomicU64::new(0),
        total: AtomicU64::new(c.bytes),
        cancel: AtomicBool::new(false),
        finished: Mutex::new(None),
        work: place.map(|p| InWork {
            built: built.clone(),
            dir: p.dir,
            moves: p.moves,
            fingerprint,
            move_only: false,
        }),
    });
    {
        let mut map = st.fpkg.by_id.lock().unwrap_or_else(|e| e.into_inner());
        // Checked again under the lock: two requests at once never both start.
        if let Some(running) = map.values().find(|b| b.running()) {
            let mut v = json!({
                "error": "a package is being made already: wait for it or stop it",
                "reason": "busy",
            });
            v["id"] = running.id.clone().into();
            drop(file);
            let _ = if folder {
                std::fs::remove_dir(&partial)
            } else {
                std::fs::remove_file(&partial)
            };
            return (StatusCode::CONFLICT, Json(v)).into_response();
        }
        Builds::prune(&mut map);
        map.insert(id.clone(), job.clone());
    }
    ps4upload_core::clog!(
        Info,
        "fpkg",
        "making {} from {}{}{} ({} files, {} bytes)",
        output.display(),
        c.source.display(),
        c.update
            .as_ref()
            .map(|u| format!(" with the update {}", u.display()))
            .unwrap_or_default(),
        job.work
            .as_ref()
            .map(|w| format!(", in the work folder {}", w.dir.display()))
            .unwrap_or_default(),
        c.files,
        c.bytes
    );
    let run = job.clone();
    let tree = c.tree;
    std::thread::spawn(move || {
        ps4upload_fpkg::workshop::set_gentle(gentle);
        // What earlier runs left in the work folder, never this build's own.
        if let Some(w) = &run.work {
            crate::work_dir::sweep_for(Some(&w.dir), Some(&run.partial));
        }
        // A panic in the writer still ends the build (as failed), so the next one can start.
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
            ps4upload_fpkg::workshop::on_job_thread(move || match file {
                Some(file) => make(&run, tree, file),
                None => make_folder(&run, tree),
            })
        }))
        .unwrap_or_else(|_| {
            Err(ps4upload_fpkg::Error::Format(
                "the package writer stopped on an internal error".into(),
            ))
        });
        finish(&job, outcome);
    });
    (
        StatusCode::ACCEPTED,
        Json(st.fpkg.find(&id).map_or(json!({"id": id}), |b| b.status())),
    )
        .into_response()
}

/// Why `dir` can't take `needed` bytes, in words; `None` when it can (or the system doesn't say).
fn shortfall(dir: &Path, needed: u64) -> Option<String> {
    let free = ps4upload_fpkg::space::free_bytes(dir)?;
    (free < needed).then(|| {
        format!(
            "{} has {:.1} GiB free and about {:.1} GiB is needed",
            dir.display(),
            free as f64 / (1u64 << 30) as f64,
            needed as f64 / (1u64 << 30) as f64
        )
    })
}

/// A result this request made and checked earlier in the work folder `dir`, still to be moved:
/// its path, note, bytes and files. One whose name is now taken in `out` is removed (it can't go
/// there): the request is then built anew, or refused for the name as without a work folder.
type Kept = (PathBuf, crate::work_dir::Note, u64, u64);

fn kept_build(dir: &Path, fingerprint: &str, out: &Path) -> Result<Option<Kept>, String> {
    let Some((built, note)) = crate::work_dir::find_same(dir, fingerprint) else {
        return Ok(None);
    };
    if out
        .join(built.file_name().unwrap_or_default())
        .symlink_metadata()
        .is_ok()
    {
        crate::work_dir::discard(&built, "its name is taken in the output folder")?;
        return Ok(None);
    }
    let (bytes, files) =
        crate::work_dir::measure(&built).map_err(|e| format!("{}: {e}", built.display()))?;
    Ok(Some((built, note, bytes, files)))
}

/// A job that only moves `kept`, this request's result an earlier run made and checked, to the
/// output folder: reported as the `move` stage. Nothing is built again.
fn move_kept(
    st: &AppState,
    c: &Checked,
    place: &crate::work_dir::Place,
    fingerprint: Option<String>,
    (built, note, bytes, files): Kept,
) -> Response {
    if let Some(why) = place
        .moves
        .then(|| shortfall(&c.output_dir, bytes.saturating_add(MARGIN)))
        .flatten()
    {
        return api_err(StatusCode::INSUFFICIENT_STORAGE, "no_space", why);
    }
    let output = c.output_dir.join(built.file_name().unwrap_or_default());
    let id = format!(
        "pkg-{}-{}",
        now_ms(),
        st.fpkg.seq.fetch_add(1, Ordering::Relaxed)
    );
    let job = Arc::new(Build {
        id: id.clone(),
        make: if built.is_dir() { "folder" } else { "pkg" },
        source: c.source.clone(),
        update: c.update.clone(),
        output: output.clone(),
        partial: crate::work_dir::partial_of(&built),
        server: None,
        keeps: true,
        title: c
            .merge
            .as_ref()
            .and_then(|m| m.title.clone())
            .or_else(|| c.facts.title.clone()),
        content_id: note.content_id.or_else(|| c.facts.content_id.clone()),
        version: c
            .merge
            .as_ref()
            .map(|m| m.update_version.clone())
            .or_else(|| c.facts.version.clone()),
        started: Instant::now(),
        started_ms: now_ms(),
        bytes,
        stage: AtomicU8::new(Stage::Move as u8),
        done: AtomicU64::new(0),
        total: AtomicU64::new(bytes),
        cancel: AtomicBool::new(false),
        finished: Mutex::new(None),
        work: Some(InWork {
            built: built.clone(),
            dir: place.dir.clone(),
            moves: place.moves,
            fingerprint,
            move_only: true,
        }),
    });
    {
        let mut map = st.fpkg.by_id.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(running) = map.values().find(|b| b.running()) {
            return busy_response(running);
        }
        Builds::prune(&mut map);
        map.insert(id.clone(), job.clone());
    }
    ps4upload_core::clog!(
        Info,
        "fpkg",
        "{} was made and checked by an earlier run; moving it to {}",
        built.display(),
        output.display()
    );
    let run = job.clone();
    std::thread::spawn(move || {
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            move_to_output(&run)?;
            Ok(Made {
                size: bytes,
                files: files as usize,
            })
        }))
        .unwrap_or_else(|_| {
            Err(ps4upload_fpkg::Error::Format(
                "the move stopped on an internal error".into(),
            ))
        });
        finish(&job, outcome);
    });
    (
        StatusCode::ACCEPTED,
        Json(st.fpkg.find(&id).map_or(json!({"id": id}), |b| b.status())),
    )
        .into_response()
}

/// A result made in a work folder goes to the output folder: renamed, or on another drive copied
/// and read back in full. Noted first, so a move that fails keeps the result there for the same
/// request to move; one whose name was taken meanwhile is removed. Nothing to do without one.
fn move_to_output(job: &Build) -> Result<(), ps4upload_fpkg::Error> {
    let Some(w) = &job.work else {
        return Ok(());
    };
    if let Some(fp) = &w.fingerprint {
        crate::work_dir::note_request(&w.built, fp, job.content_id.as_deref());
    }
    if w.moves {
        job.stage.store(Stage::Move as u8, Ordering::Relaxed);
        job.done.store(0, Ordering::Relaxed);
        if let Ok((bytes, _)) = crate::work_dir::measure(&w.built) {
            job.total.store(bytes, Ordering::Relaxed);
        }
    }
    crate::work_dir::place(&w.built, &job.output, true, &job.cancel, &mut |done, of| {
        job.done.store(done, Ordering::Relaxed);
        job.total.store(of, Ordering::Relaxed);
    })
    .map_err(ps4upload_fpkg::Error::Format)?;
    ps4upload_core::clog!(
        Info,
        "fpkg",
        "{} {} to {}",
        if w.moves { "copied" } else { "moved" },
        w.built.display(),
        job.output.display()
    );
    Ok(())
}

/// What a build made: its size and how many files it holds.
struct Made {
    size: u64,
    files: usize,
}

/// Where a file of the tree goes under `root`: never outside it.
fn inside(root: &Path, path: &str) -> Result<PathBuf, ps4upload_fpkg::Error> {
    let rel = Path::new(path);
    let plain = !path.contains('\\')
        && rel
            .components()
            .all(|c| matches!(c, std::path::Component::Normal(_)));
    if path.is_empty() || !plain {
        return Err(ps4upload_fpkg::Error::Format(format!(
            "the package names a file outside itself: {path}"
        )));
    }
    Ok(root.join(rel))
}

/// Writes the source's files out as a folder, then gives it its name.
fn make_folder(job: &Build, mut tree: Box<dyn SourceTree>) -> Result<Made, ps4upload_fpkg::Error> {
    use std::io::Write;
    const PIECE: u64 = 4 << 20;
    let files = tree.files().to_vec();
    let mut done = 0u64;
    for dir in tree.empty_dirs().to_vec() {
        std::fs::create_dir_all(inside(&job.partial, dir.trim_matches('/'))?)?;
    }
    for f in &files {
        let to = inside(&job.partial, &f.path)?;
        if let Some(dir) = to.parent() {
            std::fs::create_dir_all(dir)?;
        }
        // `create_new`: two names that differ by case only are one file on some drives.
        let mut out = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&to)?;
        let mut at = 0u64;
        while at < f.size {
            if job.cancel.load(Ordering::Relaxed) {
                return Err(ps4upload_fpkg::Error::Cancelled);
            }
            let want = (f.size - at).min(PIECE) as usize;
            let b = tree.read_range(&f.path, at, want)?;
            if b.len() != want {
                return Err(ps4upload_fpkg::Error::Format(format!(
                    "{} is cut short",
                    f.path
                )));
            }
            out.write_all(&b)?;
            at += want as u64;
            done += want as u64;
            job.done.store(done, Ordering::Relaxed);
        }
        out.flush()?;
    }
    for at in [&job.output, job.built()] {
        if at.exists() {
            return Err(ps4upload_fpkg::Error::Format(format!(
                "{} appeared while the folder was made: it is never replaced",
                at.display()
            )));
        }
    }
    std::fs::rename(&job.partial, job.built())?;
    move_to_output(job)?;
    Ok(Made {
        size: done,
        files: files.len(),
    })
}

/// Writes, reads back and names the package; the partial file is removed on any failure.
fn make(
    job: &Build,
    mut tree: Box<dyn SourceTree>,
    mut file: std::fs::File,
) -> Result<Made, ps4upload_fpkg::Error> {
    let image = std::cell::Cell::new(0u64);
    let written = ps4w::write(
        tree.as_mut(),
        &mut file,
        &ps4w::Options::default(),
        &mut |step, done, of| {
            let stage = match step {
                ps4w::Step::Write => {
                    image.set(of);
                    Stage::Write
                }
                ps4w::Step::Hash => Stage::Hash,
            };
            job.stage.store(stage as u8, Ordering::Relaxed);
            // One bar for both: the image is written, then hashed.
            let (done, of) = match stage {
                Stage::Write => (done, of.saturating_mul(2)),
                _ => (
                    image.get().saturating_add(done),
                    image.get().saturating_add(of),
                ),
            };
            job.done.store(done, Ordering::Relaxed);
            job.total.store(of, Ordering::Relaxed);
        },
        &job.cancel,
    )?;
    ps4upload_fpkg::durable::sync_all(&file)?;
    drop(file);
    tree.release();
    job.stage.store(Stage::Verify as u8, Ordering::Relaxed);
    job.done.store(0, Ordering::Relaxed);
    // Kept until the package is named: a check stopped from here on can be finished later.
    if let Err(e) = keep_unchecked(
        &job.partial,
        &Unchecked {
            list: written.read_back_list(),
            output: job.built().to_path_buf(),
            target: job.work.as_ref().map(|_| job.output.clone()),
            fingerprint: job.work.as_ref().and_then(|w| w.fingerprint.clone()),
            title: job.title.clone(),
            version: job.version.clone(),
        },
    ) {
        ps4upload_core::clog!(
            Warn,
            "fpkg",
            "{}: what it should read back as could not be kept beside it: {e}",
            job.partial.display()
        );
    }
    ps4w::read_back(
        &job.partial,
        &written,
        &mut |done, of| {
            job.done.store(done, Ordering::Relaxed);
            job.total.store(of, Ordering::Relaxed);
        },
        &job.cancel,
    )?;
    name_checked(job)?;
    ps4upload_core::clog!(
        Info,
        "fpkg",
        "{}: read back the same; licence {}, keystone {}",
        job.built().display(),
        if written.made_licence { "made" } else { "kept" },
        if written.made_keystone {
            "made"
        } else {
            "kept"
        }
    );
    move_to_output(job)?;
    Ok(Made {
        size: written.size,
        files: written.files.len(),
    })
}

/// Gives a package that read back the same its name (in the work folder, when it is made in
/// one), never over a file that is there.
fn name_checked(job: &Build) -> Result<(), ps4upload_fpkg::Error> {
    crate::pkg_rename::rename_no_overwrite(&job.partial, job.built()).map_err(|e| {
        if e.kind() == std::io::ErrorKind::AlreadyExists {
            ps4upload_fpkg::Error::Format(format!(
                "{} appeared while the package was made: it is never replaced",
                job.built().display()
            ))
        } else {
            ps4upload_fpkg::Error::Io(e)
        }
    })?;
    let _ = std::fs::remove_file(check_path(&job.partial));
    Ok(())
}

fn finish(job: &Build, outcome: Result<Made, ps4upload_fpkg::Error>) {
    let took = job.started.elapsed();
    let f = match outcome {
        Ok(w) => {
            ps4upload_core::clog!(
                Info,
                "fpkg",
                "made {} ({} bytes, {} files) in {:?}",
                job.output.display(),
                w.size,
                w.files,
                took
            );
            Finished {
                state: "done",
                error: None,
                size: Some(w.size),
                files: Some(w.files),
                took,
                at: Instant::now(),
            }
        }
        Err(e) => {
            let cancelled =
                matches!(e, ps4upload_fpkg::Error::Cancelled) || job.cancel.load(Ordering::Relaxed);
            // A package written in full and stopped while it was read back is whole: it is kept
            // to be checked later. A check asked for by the user removes nothing.
            let keep = job.keeps
                || (job.make == "pkg"
                    && cancelled
                    && Stage::of(job.stage.load(Ordering::Relaxed)) == Stage::Verify
                    && unchecked_list(&job.partial).is_some());
            if job.server.is_some() || keep {
                // A server's files are its own run's to remove (`make_folder_on_server`).
            } else if job.make == "folder" {
                // The partial folder was made empty by this build: all in it is its own.
                let _ = std::fs::remove_dir_all(&job.partial);
            } else {
                let _ = std::fs::remove_file(&job.partial);
                let _ = std::fs::remove_file(check_path(&job.partial));
            }
            // Leftovers of this or an earlier run in the work folder, never one kept to be
            // checked or moved.
            if let Some(w) = &job.work {
                crate::work_dir::sweep_for(Some(&w.dir), None);
            }
            ps4upload_core::clog!(
                Warn,
                "fpkg",
                "{} {}: {e}",
                job.output.display(),
                if cancelled { "stopped" } else { "failed" }
            );
            // A stopped move says where the checked result was kept.
            let moving = Stage::of(job.stage.load(Ordering::Relaxed)) == Stage::Move;
            // And one whose files could not be removed from the server says that.
            let left = job.server.is_some() && !matches!(e, ps4upload_fpkg::Error::Cancelled);
            Finished {
                state: if cancelled { "cancelled" } else { "failed" },
                error: (!cancelled || moving || left).then(|| e.to_string()),
                size: None,
                files: None,
                took,
                at: Instant::now(),
            }
        }
    };
    job.finish(f);
}

// ------------------------------------------------------------------------------ unchecked

/// What is kept beside a package written in full until it is checked and named.
#[derive(Serialize, Deserialize)]
pub(crate) struct Unchecked {
    pub(crate) list: ps4w::ReadBackList,
    /// The name it gets once it reads back the same (in the work folder, when it was made in
    /// one: then `target` is where it goes after).
    pub(crate) output: PathBuf,
    /// Where it goes once named, when it was made in a work folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) target: Option<PathBuf>,
    /// The request that made it (`work_dir::fingerprint`), noted beside it before it moves.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) fingerprint: Option<String>,
    #[serde(default)]
    pub(crate) title: Option<String>,
    #[serde(default)]
    pub(crate) version: Option<String>,
}

/// `<name>.pkg.partial.check` beside `<name>.pkg.partial`.
pub(crate) fn check_path(partial: &Path) -> PathBuf {
    let mut name = partial.as_os_str().to_owned();
    name.push(".check");
    PathBuf::from(name)
}

/// Keeps `u` beside the package written in full at `partial`.
pub(crate) fn keep_unchecked(partial: &Path, u: &Unchecked) -> std::io::Result<()> {
    ps4upload_fpkg::durable::write(check_path(partial), serde_json::to_vec(u)?)
}

/// Whether `path` is named as a build's unchecked package is: `<name>.pkg.partial`.
fn is_partial_name(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.len() > 12 && n.to_ascii_lowercase().ends_with(".pkg.partial"))
}

/// Whether `partial` is a package written in full that waits to be checked.
pub(crate) fn is_unchecked(partial: &Path) -> bool {
    unchecked_list(partial).is_some()
}

/// The list kept beside `partial`, when it is an unchecked package: written in full (the list is
/// kept only then), still there, and to be named in the same folder.
fn unchecked_list(partial: &Path) -> Option<Unchecked> {
    if !is_partial_name(partial) || !partial.is_file() {
        return None;
    }
    let bytes = std::fs::read(check_path(partial)).ok()?;
    let u: Unchecked = serde_json::from_slice(&bytes).ok()?;
    (u.output.parent() == partial.parent() && is_pkg(&u.output)).then_some(u)
}

#[derive(Deserialize)]
pub struct UncheckedQuery {
    /// A folder on this computer: its full path.
    dir: Option<String>,
    /// The work folder builds into `dir` use: its packages for `dir` are listed too.
    work_dir: Option<String>,
}

/// `GET /api/fpkg/unchecked?dir=&work_dir=` → `{packages:[{path, bytes, output, title,
/// version}]}`: the packages in `dir` (and, with `work_dir`, in the work folder's folder for
/// `dir`) a build wrote in full and never checked (it, or the engine, stopped while it read them
/// back). `output` is where each goes once checked. Not the one a build is working on now.
pub async fn unchecked(State(st): State<AppState>, Query(q): Query<UncheckedQuery>) -> Response {
    let dir = PathBuf::from(q.dir.as_deref().map(str::trim).unwrap_or_default());
    if !dir.is_absolute() {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "dir is the full path of a folder on this computer",
        );
    }
    let job = crate::work_dir::job_dir_for(q.work_dir.as_deref(), &dir);
    let busy = st.fpkg.running().map(|b| b.partial.clone());
    let found = tokio::task::spawn_blocking(move || {
        let mut out = Vec::new();
        for dir in std::iter::once(dir).chain(job) {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for e in entries.flatten() {
                let path = e.path();
                if Some(&path) == busy.as_ref() {
                    continue;
                }
                if let Some(u) = unchecked_list(&path) {
                    let bytes = e.metadata().map(|m| m.len()).unwrap_or(0);
                    out.push(json!({
                        "path": path,
                        "bytes": bytes,
                        "output": u.target.unwrap_or(u.output),
                        "title": u.title,
                        "version": u.version,
                    }));
                }
            }
        }
        out.sort_by(|a, b| a["path"].as_str().cmp(&b["path"].as_str()));
        out
    })
    .await
    .unwrap_or_default();
    Json(json!({ "packages": found })).into_response()
}

#[derive(Deserialize)]
pub struct UncheckedBody {
    /// The unchecked package: `<name>.pkg.partial`, its full path.
    path: Option<String>,
}

/// The unchecked package a request names, with its list; refused in words otherwise.
fn named_unchecked(path: Option<&str>) -> Result<(PathBuf, Unchecked), Refusal> {
    let path = PathBuf::from(path.map(str::trim).unwrap_or_default());
    if !path.is_absolute() {
        return Err(bad(
            "bad_request",
            "path is the full path of a .pkg.partial on this computer",
        ));
    }
    match unchecked_list(&path) {
        Some(u) => Ok((path, u)),
        None => Err((
            StatusCode::NOT_FOUND,
            "not_found",
            format!(
                "{} is not a package that was written in full and waits to be checked",
                path.display()
            ),
        )),
    }
}

fn busy_response(running: &Build) -> Response {
    let mut v = json!({
        "error": "a package is being made already: wait for it or stop it",
        "reason": "busy",
    });
    v["id"] = running.id.clone().into();
    (StatusCode::CONFLICT, Json(v)).into_response()
}

/// `POST /api/fpkg/unchecked/finish {path}` → 202 and the check's status, followed as a build's
/// (`/api/fpkg/builds/{id}`): the package is read back against what was written and, when it
/// reads the same, named. Nothing is built again. When it fails the package is kept as it was:
/// only the user's Delete removes it. 409 `busy` while a build runs; 409 `exists` when a file of
/// its name is there.
pub async fn finish_unchecked(
    State(st): State<AppState>,
    Json(b): Json<UncheckedBody>,
) -> Response {
    if let Some(running) = st.fpkg.running() {
        return busy_response(&running);
    }
    let (partial, u) = match named_unchecked(b.path.as_deref()) {
        Ok(x) => x,
        Err(r) => return refuse(r),
    };
    // Made in a work folder: named there, then moved to where it goes.
    let target = u.target.clone().unwrap_or_else(|| u.output.clone());
    for at in [&target, &u.output] {
        if at.exists() {
            return api_err(
                StatusCode::CONFLICT,
                "exists",
                format!(
                    "{} is there already: it is never replaced. Delete or move it first",
                    at.display()
                ),
            );
        }
    }
    let work = match (&u.target, partial.parent(), target.parent()) {
        (Some(_), Some(dir), Some(out)) => {
            let (from, to) = (dir.to_path_buf(), out.to_path_buf());
            let moves = tokio::task::spawn_blocking(move || {
                std::fs::create_dir_all(&to).is_ok() && !crate::work_dir::rename_works(&from, &to)
            })
            .await
            .unwrap_or(false);
            Some(InWork {
                built: u.output.clone(),
                dir: dir.to_path_buf(),
                moves,
                fingerprint: u.fingerprint.clone(),
                move_only: false,
            })
        }
        _ => None,
    };
    let total: u64 = u.list.files.iter().map(|f| f.size).sum();
    let id = format!(
        "pkg-{}-{}",
        now_ms(),
        st.fpkg.seq.fetch_add(1, Ordering::Relaxed)
    );
    let job = Arc::new(Build {
        id: id.clone(),
        make: "pkg",
        source: partial.clone(),
        update: None,
        output: target,
        partial: partial.clone(),
        server: None,
        keeps: true,
        title: u.title.clone(),
        content_id: Some(u.list.content_id.clone()),
        version: u.version.clone(),
        started: Instant::now(),
        started_ms: now_ms(),
        bytes: total,
        stage: AtomicU8::new(Stage::Verify as u8),
        done: AtomicU64::new(0),
        total: AtomicU64::new(total),
        cancel: AtomicBool::new(false),
        finished: Mutex::new(None),
        work,
    });
    {
        let mut map = st.fpkg.by_id.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(running) = map.values().find(|b| b.running()) {
            return busy_response(running);
        }
        Builds::prune(&mut map);
        map.insert(id.clone(), job.clone());
    }
    ps4upload_core::clog!(
        Info,
        "fpkg",
        "checking {}, written earlier",
        partial.display()
    );
    let run = job.clone();
    std::thread::spawn(move || {
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            ps4w::read_back_list(
                &run.partial,
                &u.list,
                &mut |done, of| {
                    run.done.store(done, Ordering::Relaxed);
                    run.total.store(of, Ordering::Relaxed);
                },
                &run.cancel,
            )?;
            name_checked(&run)?;
            move_to_output(&run)?;
            let size = std::fs::metadata(&run.output).map(|m| m.len()).unwrap_or(0);
            Ok(Made {
                size,
                files: u.list.files.len(),
            })
        }))
        .unwrap_or_else(|_| {
            Err(ps4upload_fpkg::Error::Format(
                "the check stopped on an internal error".into(),
            ))
        });
        finish(&job, outcome);
    });
    (
        StatusCode::ACCEPTED,
        Json(st.fpkg.find(&id).map_or(json!({"id": id}), |b| b.status())),
    )
        .into_response()
}

/// `POST /api/fpkg/unchecked/delete {path}` → `{ok:true}`: the unchecked package and what was
/// kept beside it are removed. Only such a package: never another file.
pub async fn delete_unchecked(
    State(st): State<AppState>,
    Json(b): Json<UncheckedBody>,
) -> Response {
    let (partial, _) = match named_unchecked(b.path.as_deref()) {
        Ok(x) => x,
        Err(r) => return refuse(r),
    };
    if st.fpkg.running().is_some_and(|r| r.partial == partial) {
        return api_err(
            StatusCode::CONFLICT,
            "busy",
            "it is being checked: stop the check first",
        );
    }
    if let Err(e) = std::fs::remove_file(&partial) {
        return api_err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            format!("{} can't be removed: {e}", partial.display()),
        );
    }
    let _ = std::fs::remove_file(check_path(&partial));
    ps4upload_core::clog!(
        Info,
        "fpkg",
        "removed {} (never checked)",
        partial.display()
    );
    Json(json!({ "ok": true })).into_response()
}

// ------------------------------------------------------------------------------ languages

/// `POST /api/fpkg/languages {source, update?, whole_game?}` → `{languages:[{code, name, files,
/// bytes, examples}], total_bytes}`: the languages the game's file and folder names name, the
/// largest first. Only names are read. Refused as `inspect` refuses.
pub async fn languages(Json(mut b): Json<InspectBody>) -> Response {
    b.leave_out_languages.clear();
    let found = tokio::task::spawn_blocking(move || {
        check(&b).map(|c| {
            json!({
                "languages": ps4upload_fpkg::languages::find(c.tree.files()),
                "total_bytes": c.bytes,
            })
        })
    })
    .await;
    match found {
        Ok(Ok(v)) => Json(v).into_response(),
        Ok(Err(r)) => refuse(r),
        Err(e) => api_err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            format!("the check stopped: {e}"),
        ),
    }
}

// ------------------------------------------------------------------------------ to a server

/// The files a game starts from: written last, once every other file is there.
fn starts_from(path: &str) -> bool {
    path.eq_ignore_ascii_case("eboot.bin") || path.eq_ignore_ascii_case("sce_sys/param.sfo")
}

/// `dir` and `name` as one server path.
fn server_join(dir: &str, name: &str) -> String {
    format!("{}/{name}", dir.trim_end_matches('/'))
}

/// The saved server reached and the folder on it made, before a build starts.
async fn server_ready(id: &str, dir: &str) -> Result<(), Box<Response>> {
    let r = crate::sources::pool::global().map_err(|e| {
        Box::new(api_err(
            StatusCode::SERVICE_UNAVAILABLE,
            "internal",
            e.to_string(),
        ))
    })?;
    let dir = dir.to_string();
    r.pool
        .with_fs(&r.store, id, |fs| {
            let dir = dir.clone();
            async move { crate::sources::create_dir_all(&*fs, &dir).await }
        })
        .await
        .map_err(|e| {
            Box::new(match e {
                crate::sources::RemoteError::UnknownConnection(_) => api_err(
                    StatusCode::NOT_FOUND,
                    "not_found",
                    "that server is not saved any more: choose another",
                ),
                other => api_err(
                    StatusCode::BAD_GATEWAY,
                    "server",
                    format!("the server can't be written to: {other}"),
                ),
            })
        })
}

/// A game folder written straight to a saved server: checked as a local one is, then written in
/// the background (`make_folder_on_server`).
async fn build_to_server(
    st: &AppState,
    mut c: Checked,
    id: String,
    dir: String,
    keep_both: bool,
    gentle: bool,
) -> Response {
    if !c.can_folder() {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "the source is a folder already",
        );
    }
    // One file at a time passes through this computer: room for the largest.
    let temp = std::env::temp_dir();
    let largest = c.tree.files().iter().map(|f| f.size).max().unwrap_or(0);
    if let Some(free) = ps4upload_fpkg::space::free_bytes(&temp) {
        if free < largest.saturating_add(MARGIN) {
            return api_err(
                StatusCode::INSUFFICIENT_STORAGE,
                "no_space",
                format!(
                    "each file passes through {} on its way to the server: it has {:.1} GiB \
                     free and the largest file needs {:.1} GiB",
                    temp.display(),
                    free as f64 / (1u64 << 30) as f64,
                    largest as f64 / (1u64 << 30) as f64
                ),
            );
        }
    }
    let r = match crate::sources::pool::global() {
        Ok(r) => r,
        Err(e) => return api_err(StatusCode::SERVICE_UNAVAILABLE, "internal", e.to_string()),
    };
    // The first free name there, as a folder on this computer gets one with `keep_both`.
    let base = c.folder_name.clone();
    let taken = r
        .pool
        .with_fs(&r.store, &id, |fs| {
            let (dir, base) = (dir.clone(), base.clone());
            async move {
                let mut name = base.clone();
                let mut n = 2;
                loop {
                    // Only "not there" is a free name: a server that can't say isn't.
                    match fs.stat(&server_join(&dir, &name)).await {
                        Ok(_) => {}
                        Err(crate::sources::RemoteError::NotFound(_)) => break,
                        Err(e) => return Err(e),
                    }
                    if !keep_both || n > 999 {
                        return Ok(Err(name));
                    }
                    name = format!("{base} ({n})");
                    n += 1;
                }
                Ok(Ok(name))
            }
        })
        .await;
    match taken {
        Ok(Ok(name)) => c.folder_name = name,
        Ok(Err(name)) => {
            return api_err(
                StatusCode::CONFLICT,
                "exists",
                format!(
                    "{} is on the server already: it is never replaced. Choose another folder",
                    server_join(&dir, &name)
                ),
            )
        }
        Err(e) => {
            return api_err(
                StatusCode::BAD_GATEWAY,
                "server",
                format!("the server can't be read: {e}"),
            )
        }
    }
    let output = server_join(&dir, &c.folder_name);
    let job_id = format!(
        "pkg-{}-{}",
        now_ms(),
        st.fpkg.seq.fetch_add(1, Ordering::Relaxed)
    );
    let job = Arc::new(Build {
        id: job_id.clone(),
        make: "folder",
        source: c.source.clone(),
        update: c.update.clone(),
        output: PathBuf::from(&output),
        partial: PathBuf::from(&output),
        server: Some(id.clone()),
        keeps: false,
        title: c
            .merge
            .as_ref()
            .and_then(|m| m.title.clone())
            .or_else(|| c.facts.title.clone()),
        content_id: c.facts.content_id.clone(),
        version: c
            .merge
            .as_ref()
            .map(|m| m.update_version.clone())
            .or_else(|| c.facts.version.clone()),
        started: Instant::now(),
        started_ms: now_ms(),
        bytes: c.bytes,
        stage: AtomicU8::new(Stage::Write as u8),
        done: AtomicU64::new(0),
        total: AtomicU64::new(c.bytes.saturating_mul(2)),
        cancel: AtomicBool::new(false),
        finished: Mutex::new(None),
        work: None,
    });
    {
        let mut map = st.fpkg.by_id.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(running) = map.values().find(|b| b.running()) {
            return busy_response(running);
        }
        Builds::prune(&mut map);
        map.insert(job_id.clone(), job.clone());
    }
    ps4upload_core::clog!(
        Info,
        "fpkg",
        "writing {} on server {id} from {} ({} files, {} bytes)",
        output,
        c.source.display(),
        c.files,
        c.bytes
    );
    let handle = tokio::runtime::Handle::current();
    let run = job.clone();
    let tree = c.tree;
    std::thread::spawn(move || {
        ps4upload_fpkg::workshop::set_gentle(gentle);
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            make_folder_on_server(&run, tree, &handle, &r, &id)
        }))
        .unwrap_or_else(|_| {
            Err(ps4upload_fpkg::Error::Format(
                "writing the folder stopped on an internal error".into(),
            ))
        });
        finish(&job, outcome);
    });
    (
        StatusCode::ACCEPTED,
        Json(
            st.fpkg
                .find(&job_id)
                .map_or(json!({"id": job_id}), |b| b.status()),
        ),
    )
        .into_response()
}

/// One step on the saved server `id`. When the connection is what failed, it is done again on a new
/// sign-in: at once, then after each of the waits a read gets too. The session is the pool's at
/// each step, so one the server closed while a large file was read or sent is not used again.
fn on_server<T, F, Fut>(
    handle: &tokio::runtime::Handle,
    r: &Remote,
    id: &str,
    cancel: &AtomicBool,
    step: F,
) -> Result<T, RemoteError>
where
    F: Fn(Arc<dyn RemoteFs>) -> Fut,
    Fut: std::future::Future<Output = Result<T, RemoteError>>,
{
    handle.block_on(async {
        let mut last = r.pool.with_fs(&r.store, id, &step).await;
        for wait in Backoff::standard().0 {
            match &last {
                Err(e) if is_transient(e) && !cancel.load(Ordering::Relaxed) => {}
                _ => break,
            }
            tokio::time::sleep(wait).await;
            last = r.pool.with_fs(&r.store, id, &step).await;
        }
        last
    })
}

/// Sends `temp` to the server as `part`.
fn send_part(
    handle: &tokio::runtime::Handle,
    r: &Remote,
    id: &str,
    cancel: &AtomicBool,
    temp: &Path,
    part: &str,
) -> Result<u64, RemoteError> {
    let again = std::cell::Cell::new(false);
    on_server(handle, r, id, cancel, |fs| {
        let again = again.replace(true);
        async move {
            if again {
                // What the try that broke off left is in the way of some servers' writes.
                let _ = fs.remove_file(part).await;
            }
            fs.put_file(part, temp).await
        }
    })
}

/// Names `part`, whole there with `size` bytes, `to`. Never over a file that is there.
fn name_part(
    handle: &tokio::runtime::Handle,
    r: &Remote,
    id: &str,
    cancel: &AtomicBool,
    (part, to): (&str, &str),
    size: u64,
) -> Result<(), RemoteError> {
    let again = std::cell::Cell::new(false);
    on_server(handle, r, id, cancel, |fs| {
        let again = again.replace(true);
        async move {
            // The try before may have named it, with only the server's answer lost.
            if again
                && matches!(fs.stat(part).await, Err(RemoteError::NotFound(_)))
                && fs.stat(to).await.is_ok_and(|e| !e.is_dir && e.size == size)
            {
                return Ok(());
            }
            fs.rename(part, to).await
        }
    })
}

/// Removes `written` from the server. False when some may still be there: a server that is away
/// is not asked for each of thousands of files.
fn remove_written(
    handle: &tokio::runtime::Handle,
    r: &Remote,
    id: &str,
    written: &[String],
) -> bool {
    let mut all = true;
    for p in written.iter().rev() {
        let gone = handle.block_on(
            r.pool
                .with_fs(&r.store, id, |fs| async move { fs.remove_file(p).await }),
        );
        match gone {
            Ok(()) | Err(RemoteError::NotFound(_)) => {}
            Err(e) => {
                all = false;
                if is_transient(&e) {
                    break;
                }
            }
        }
    }
    all
}

/// Writes the source's files to the folder `job.output` on the server: each through a temporary
/// file on this computer, under a `.part` name there, renamed and its size read back;
/// `eboot.bin` and `sce_sys/param.sfo` last. A connection lost on the way is made again. On a
/// failure or a stop the files it wrote there are removed (the folders stay); when they can't
/// be, the error says so.
fn make_folder_on_server(
    job: &Build,
    mut tree: Box<dyn SourceTree>,
    handle: &tokio::runtime::Handle,
    r: &Remote,
    id: &str,
) -> Result<Made, ps4upload_fpkg::Error> {
    use std::io::Write;
    const PIECE: u64 = 4 << 20;
    let root = job.output.to_string_lossy().into_owned();
    let say = |e: RemoteError| ps4upload_fpkg::Error::Format(e.to_string());
    let make_dir = |dir: &str| {
        on_server(handle, r, id, &job.cancel, |fs| async move {
            crate::sources::create_dir_all(&*fs, dir).await
        })
        .map_err(say)
    };
    let temp = std::env::temp_dir().join(format!("ps4upload-{}.part", job.id));
    let mut written: Vec<String> = Vec::new();
    let mut files = tree.files().to_vec();
    // The files a game starts from go last: a folder cut short is never a game.
    files.sort_by_key(|f| starts_from(&f.path));
    let mut run = || -> Result<Made, ps4upload_fpkg::Error> {
        make_dir(&root)?;
        for d in tree.empty_dirs().to_vec() {
            let d = d.trim_matches('/');
            inside(Path::new("/"), d)?;
            make_dir(&format!("{root}/{d}"))?;
        }
        let mut made = std::collections::HashSet::new();
        let mut done = 0u64;
        for f in &files {
            inside(Path::new("/"), &f.path)?;
            if let Some((parent, _)) = f.path.rsplit_once('/') {
                if made.insert(parent.to_string()) {
                    make_dir(&format!("{root}/{parent}"))?;
                }
            }
            // The file, read out of the source into the temporary file.
            let mut out = std::fs::File::create(&temp)?;
            let mut at = 0u64;
            while at < f.size {
                if job.cancel.load(Ordering::Relaxed) {
                    return Err(ps4upload_fpkg::Error::Cancelled);
                }
                let want = (f.size - at).min(PIECE) as usize;
                let b = tree.read_range(&f.path, at, want)?;
                if b.len() != want {
                    return Err(ps4upload_fpkg::Error::Format(format!(
                        "{} is cut short",
                        f.path
                    )));
                }
                out.write_all(&b)?;
                at += want as u64;
                done += want as u64;
                job.done.store(done, Ordering::Relaxed);
            }
            out.flush()?;
            drop(out);
            if job.cancel.load(Ordering::Relaxed) {
                return Err(ps4upload_fpkg::Error::Cancelled);
            }
            let to = format!("{root}/{}", f.path);
            let part = format!("{to}.part");
            written.push(part.clone());
            let sent = send_part(handle, r, id, &job.cancel, &temp, &part).map_err(say)?;
            // A name asked for may be there though the answer never came: `to` is this run's to
            // remove from here on, unless the server says the name was taken.
            let named = name_part(handle, r, id, &job.cancel, (&part, &to), sent);
            if !matches!(named, Err(RemoteError::Exists(_))) {
                written.push(to.clone());
            }
            named.map_err(say)?;
            let there = on_server(handle, r, id, &job.cancel, |fs| {
                let to = to.as_str();
                async move { fs.stat(to).await }
            })
            .map_err(say)?;
            if there.size != f.size || sent != f.size {
                return Err(ps4upload_fpkg::Error::Format(format!(
                    "{to} is {} bytes on the server where {} were written",
                    there.size, f.size
                )));
            }
            done += f.size;
            job.done.store(done, Ordering::Relaxed);
        }
        Ok(Made {
            size: files.iter().map(|f| f.size).sum(),
            files: files.len(),
        })
    };
    let outcome = run();
    let _ = std::fs::remove_file(&temp);
    match outcome {
        Err(e) if !remove_written(handle, r, id, &written) => {
            Err(ps4upload_fpkg::Error::Format(format!(
                "{e}. Some files are still in {root} on the server: delete that folder there \
                 before you try again"
            )))
        }
        outcome => outcome,
    }
}

/// Files listed for a package at most.
const MAX_LISTED: usize = 50_000;
/// A file read out of a package through the API at most.
const MAX_FILE: u64 = 512 << 20;

#[derive(Deserialize)]
pub struct FilesBody {
    /// A game folder or a PS4 package on this computer: its full path.
    source: Option<String>,
}

/// `POST /api/fpkg/files` `{source}` → `{files:[{path, size}], count, bytes, empty_dirs,
/// truncated}`: what a package (or game folder) holds. Only packages made with the usual
/// all-zero passcode can be read: 400 `unreadable` for another.
pub async fn files(Json(b): Json<FilesBody>) -> Response {
    let read = tokio::task::spawn_blocking(move || {
        let source = local_source(b.source.as_deref(), "source")?;
        let tree =
            ps4upload_fpkg::source::open(&source).map_err(|e| bad("unreadable", e.to_string()))?;
        let all = tree.files();
        let listed: Vec<_> = all
            .iter()
            .take(MAX_LISTED)
            .map(|f| json!({ "path": f.path, "size": f.size }))
            .collect();
        Ok::<_, Refusal>(json!({
            "files": listed,
            "count": all.len(),
            "bytes": all.iter().map(|f| f.size).sum::<u64>(),
            "empty_dirs": tree.empty_dirs(),
            "truncated": all.len() > MAX_LISTED,
        }))
    })
    .await;
    match read {
        Ok(Ok(v)) => Json(v).into_response(),
        Ok(Err(r)) => refuse(r),
        Err(e) => api_err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            format!("reading stopped: {e}"),
        ),
    }
}

#[derive(Deserialize)]
pub struct FileQuery {
    source: Option<String>,
    path: Option<String>,
}

/// `GET /api/fpkg/file?source=&path=` → one file of a package (or game folder), as a file to
/// save. Not in it: 404 `not_found`; more than 512 MiB: 400 `too_big` (make a folder instead).
pub async fn file(axum::extract::Query(q): axum::extract::Query<FileQuery>) -> Response {
    let read = tokio::task::spawn_blocking(move || {
        let source = local_source(q.source.as_deref(), "source")?;
        let path = q.path.unwrap_or_default();
        let mut tree =
            ps4upload_fpkg::source::open(&source).map_err(|e| bad("unreadable", e.to_string()))?;
        // Only a name the listing has: never a path of the caller's making.
        let Some(f) = tree.files().iter().find(|f| f.path == path).cloned() else {
            return Err((
                StatusCode::NOT_FOUND,
                "not_found",
                format!("{path} is not in {}", source.display()),
            ));
        };
        if f.size > MAX_FILE {
            return Err(bad(
                "too_big",
                format!(
                    "{path} is too big to read by itself: make a folder of the package instead"
                ),
            ));
        }
        let bytes = tree
            .read(&path)
            .map_err(|e| bad("unreadable", e.to_string()))?;
        Ok::<_, Refusal>((path, bytes))
    })
    .await;
    match read {
        Ok(Ok((path, bytes))) => {
            let name: String = path
                .rsplit('/')
                .next()
                .unwrap_or_default()
                .chars()
                .map(|c| {
                    if c.is_ascii_graphic() && !"\"\\".contains(c) {
                        c
                    } else {
                        '_'
                    }
                })
                .collect();
            (
                [
                    (
                        axum::http::header::CONTENT_TYPE,
                        "application/octet-stream".to_string(),
                    ),
                    (
                        axum::http::header::CONTENT_DISPOSITION,
                        format!("attachment; filename=\"{name}\""),
                    ),
                ],
                bytes,
            )
                .into_response()
        }
        Ok(Err(r)) => refuse(r),
        Err(e) => api_err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            format!("reading stopped: {e}"),
        ),
    }
}

fn unknown() -> Response {
    api_err(
        StatusCode::NOT_FOUND,
        "not_found",
        "no such build (finished builds are kept for 6 hours, and none survive an engine restart)",
    )
}

/// `GET /api/fpkg/builds`: every build this engine knows of, newest first.
pub async fn list(State(st): State<AppState>) -> Response {
    let builds: Vec<_> = st.fpkg.list().iter().map(|b| b.status()).collect();
    Json(json!({ "builds": builds })).into_response()
}

/// `GET /api/fpkg/builds/{id}`
pub async fn status(State(st): State<AppState>, UrlPath(id): UrlPath<String>) -> Response {
    match st.fpkg.find(&id) {
        Some(b) => Json(b.status()).into_response(),
        None => unknown(),
    }
}

/// `POST /api/fpkg/builds/{id}/cancel`: the build stops at its next block and removes its
/// partial file; a finished build is left as it is.
pub async fn cancel(State(st): State<AppState>, UrlPath(id): UrlPath<String>) -> Response {
    match st.fpkg.find(&id) {
        Some(b) => {
            if b.running() {
                b.cancel();
            }
            Json(b.status()).into_response()
        }
        None => unknown(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_plain_and_never_paths() {
        assert_eq!(plain_name(" Game.pkg ").as_deref(), Some("Game"));
        assert_eq!(plain_name("a/b"), None);
        assert_eq!(plain_name(".."), None);
        assert_eq!(plain_name("x."), None);
        assert_eq!(plain_name(""), None);
        assert_eq!(plain_name(&"n".repeat(181)), None);
        let src = Path::new("/games/My Game.pkg");
        assert_eq!(
            default_name(
                Some("UP0102-CUSA33878_00-SLUS007480000000"),
                Some("01.01"),
                Some("01.00"),
                src
            ),
            "UP0102-CUSA33878_00-SLUS007480000000-A0101-V0100"
        );
        assert_eq!(default_name(Some("../x"), None, None, src), "My Game");
        assert_eq!(default_name(None, None, None, Path::new("/")), "ps4-game");
    }

    #[test]
    fn a_taken_name_gets_a_number() {
        let dir =
            crate::test_tmp::temp_path(format!("ps4upload-fpkg-names-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(free_name(&[&dir], "g"), "g");
        std::fs::write(dir.join("g.pkg"), b"x").unwrap();
        std::fs::write(dir.join("g (2).pkg.partial"), b"x").unwrap();
        assert_eq!(free_name(&[&dir], "g"), "g (3)");
        // A name in use in the work folder is skipped too.
        let work = dir.join("work");
        std::fs::create_dir_all(&work).unwrap();
        std::fs::write(work.join("g (3).pkg"), b"x").unwrap();
        assert_eq!(free_name(&[&dir, &work], "g"), "g (4)");
        assert_eq!(free_folder(&[&dir, &work], "g (3).pkg"), "g (3).pkg (2)");
        std::fs::remove_dir_all(&dir).ok();
    }

    /// A build as `build` starts one, writing to `output`.
    fn job(output: &str, server: Option<&str>) -> Build {
        Build {
            id: "pkg-test".into(),
            make: "folder",
            source: PathBuf::from("/games/g.pkg"),
            update: None,
            output: PathBuf::from(output),
            partial: PathBuf::from(output),
            server: server.map(String::from),
            keeps: false,
            title: None,
            content_id: None,
            version: None,
            started: Instant::now(),
            started_ms: 0,
            bytes: 0,
            stage: AtomicU8::new(0),
            done: AtomicU64::new(0),
            total: AtomicU64::new(0),
            cancel: AtomicBool::new(false),
            finished: Mutex::new(None),
            work: None,
        }
    }

    #[test]
    fn a_game_folder_goes_to_a_server_with_what_it_starts_from_last() {
        use crate::sources::store::{conn, Protocol, Secret};
        let root =
            crate::test_tmp::temp_path(format!("ps4upload-fpkg-server-{}", std::process::id()));
        for (p, n) in [
            ("eboot.bin", 3000usize),
            ("sce_sys/param.sfo", 40),
            ("data/a.bin", 5000),
            ("data/deep/b.bin", 7),
        ] {
            let f = root.join(p);
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, vec![9u8; n]).unwrap();
        }
        let rt = tokio::runtime::Runtime::new().unwrap();
        let mem = Arc::new(crate::sources::MemFs::new(&[]));
        let r = crate::sources::pool::testing::remote_with_shared(mem.clone(), None);
        let id = r
            .store
            .add(conn("NAS", Protocol::Smb), Secret::None)
            .unwrap()
            .conn
            .id;
        let tree = ps4upload_fpkg::source::open(&root).unwrap();
        let made = make_folder_on_server(
            &job("/games/CUSA00001-app", Some("nas")),
            tree,
            rt.handle(),
            &r,
            &id,
        )
        .unwrap();
        assert_eq!((made.files, made.size), (4, 8047));
        for (p, n) in [
            ("eboot.bin", 3000),
            ("sce_sys/param.sfo", 40),
            ("data/a.bin", 5000),
            ("data/deep/b.bin", 7),
        ] {
            let got = rt
                .block_on(mem.stat(&format!("/games/CUSA00001-app/{p}")))
                .unwrap();
            assert_eq!(got.size, n, "{p}");
        }
        // No `.part` left on the server.
        let listed = rt.block_on(mem.walk("/games/CUSA00001-app", 100)).unwrap();
        assert_eq!(listed.len(), 4, "{listed:?}");
        assert!(starts_from("eboot.bin") && starts_from("sce_sys/param.sfo"));
        assert!(!starts_from("data/eboot.bin"));
        assert_eq!(server_join("/games/", "x"), "/games/x");
        assert_eq!(server_join("", "x"), "/x");

        // Stopped: what it wrote there is removed again.
        let stopped = job("/games/CUSA00001-app (2)", Some("nas"));
        stopped.cancel();
        let tree = ps4upload_fpkg::source::open(&root).unwrap();
        assert!(matches!(
            make_folder_on_server(&stopped, tree, rt.handle(), &r, &id),
            Err(ps4upload_fpkg::Error::Cancelled)
        ));
        let left = rt
            .block_on(mem.walk("/games/CUSA00001-app (2)", 100))
            .unwrap_or_default();
        assert!(left.is_empty(), "{left:?}");

        // A connection lost while a file is sent, and an answer lost after one was named: the
        // folder is still made, whole.
        let run = |dir: &str| {
            let tree = ps4upload_fpkg::source::open(&root).unwrap();
            make_folder_on_server(&job(dir, Some("nas")), tree, rt.handle(), &r, &id)
        };
        mem.fail_next_writes(1);
        mem.lose_next_rename();
        assert_eq!(run("/games/lost").unwrap().files, 4);
        let listed = rt.block_on(mem.walk("/games/lost", 100)).unwrap();
        assert_eq!(listed.len(), 4, "{listed:?}");
        assert!(listed.iter().all(|(p, _)| !p.ends_with(".part")));

        // A name taken there is refused, stays as it is, and nothing else is left.
        mem.add(&[("/games/taken/eboot.bin", b"theirs")]);
        assert!(run("/games/taken").is_err());
        let listed = rt.block_on(mem.walk("/games/taken", 100)).unwrap();
        assert_eq!(listed.len(), 1, "{listed:?}");
        assert_eq!(listed[0].1.size, 6);
        std::fs::remove_dir_all(&root).ok();
    }

    /// Files that can't be removed from a server that is away are said to be there still, also
    /// for a build that was stopped.
    #[test]
    fn what_stays_on_a_server_is_said() {
        use crate::sources::store::{conn, Protocol, Secret};
        let rt = tokio::runtime::Runtime::new().unwrap();
        let mem = Arc::new(crate::sources::MemFs::new(&[
            ("/g/a", b"a"),
            ("/g/b", b"b"),
        ]));
        let r = crate::sources::pool::testing::remote_with_shared(mem.clone(), None);
        let id = r
            .store
            .add(conn("NAS", Protocol::Smb), Secret::None)
            .unwrap()
            .conn
            .id;
        let written = ["/g/a".to_string(), "/g/b".into(), "/g/gone".into()];
        mem.fail_next_writes(2);
        assert!(!remove_written(rt.handle(), &r, &id, &written));
        assert!(remove_written(rt.handle(), &r, &id, &written));
        assert!(rt.block_on(mem.stat("/g/a")).is_err());

        let stopped = job("/games/x", Some("nas"));
        stopped.cancel();
        finish(
            &stopped,
            Err(ps4upload_fpkg::Error::Format(
                "files are still there".into(),
            )),
        );
        let v = stopped.status();
        assert_eq!(v["state"], "cancelled");
        assert_eq!(v["error"], "files are still there");
    }

    #[test]
    fn only_a_builds_own_unchecked_package_is_named_as_one() {
        assert!(is_partial_name(Path::new("/o/Game.pkg.partial")));
        assert!(is_partial_name(Path::new("/o/G.PKG.PARTIAL")));
        assert!(!is_partial_name(Path::new("/o/.pkg.partial")));
        assert!(!is_partial_name(Path::new("/o/Game.pkg")));
        assert!(!is_partial_name(Path::new("/o/notes.txt.partial")));
        assert_eq!(
            check_path(Path::new("/o/g (2).pkg.partial")),
            Path::new("/o/g (2).pkg.partial.check")
        );
        assert_eq!(
            crate::work_dir::partial_of(Path::new("/o/g.pkg")),
            Path::new("/o/g.pkg.partial")
        );
        // A file named like one but with nothing kept beside it is not offered.
        let dir =
            crate::test_tmp::temp_path(format!("ps4upload-fpkg-unchecked-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("g.pkg.partial");
        std::fs::write(&p, b"x").unwrap();
        assert!(unchecked_list(&p).is_none());
        // One kept for a name in another folder is not either.
        let u = Unchecked {
            list: ps4w::ReadBackList {
                content_id: "X".into(),
                files: Vec::new(),
                empty_dirs: Vec::new(),
            },
            output: PathBuf::from("/elsewhere/g.pkg"),
            target: None,
            fingerprint: None,
            title: None,
            version: None,
        };
        keep_unchecked(&p, &u).unwrap();
        assert!(unchecked_list(&p).is_none());
        keep_unchecked(
            &p,
            &Unchecked {
                output: dir.join("g.pkg"),
                ..u
            },
        )
        .unwrap();
        assert!(unchecked_list(&p).is_some());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_file_of_a_package_never_leaves_its_folder() {
        let root = Path::new("/out/CUSA00001-app.partial");
        assert_eq!(
            inside(root, "sce_sys/param.sfo").unwrap(),
            root.join("sce_sys/param.sfo")
        );
        for p in ["../x", "a/../../x", "/etc/x", "", "a\\..\\x", "."] {
            assert!(inside(root, p).is_err(), "{p}");
        }
    }

    #[test]
    fn each_kind_is_told_what_to_do() {
        let f = |kind: &'static str, package: bool, addon_data: bool| Facts {
            kind,
            title: None,
            title_id: None,
            content_id: None,
            version: None,
            pkg_version: None,
            category: None,
            package,
            delta: false,
            addon_data,
        };
        assert!(kind_refusal(&f("game", true, false), false, false).is_none());
        assert_eq!(
            kind_refusal(&f("game", true, false), false, true)
                .unwrap()
                .0,
            "not_an_update"
        );
        assert_eq!(
            kind_refusal(&f("patch", true, false), false, false)
                .unwrap()
                .0,
            "needs_game"
        );
        assert_eq!(
            kind_refusal(&f("patch", true, false), false, true)
                .unwrap()
                .0,
            "update_package"
        );
        assert!(kind_refusal(&f("patch", false, false), false, true).is_none());
        assert_eq!(
            kind_refusal(&f("addon", true, false), false, false)
                .unwrap()
                .0,
            "licence"
        );
        assert_eq!(
            kind_refusal(&f("addon", true, true), false, false)
                .unwrap()
                .0,
            "addon"
        );
        assert_eq!(
            kind_refusal(&f("other", false, false), false, false)
                .unwrap()
                .0,
            "not_a_game"
        );
    }
}
