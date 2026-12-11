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
//!
//! A build writes `<name>.pkg.partial` beside where the package goes, reads the finished package
//! back file by file against what went in, and only then gives it its name, never over a file
//! that is there (`pkg_rename::rename_no_overwrite`). A failed or stopped build removes its
//! partial file. One build at a time: it uses every core (about half with `gentle`).
//!
//! The PS4 package format and writer are PS5Upload's, following fthdgn-gh/Alembic and
//! maxton/LibOrbisPkg (see `ps4upload-fpkg`). Only packages made with the usual all-zero passcode
//! (fake packages) can be read; an update that holds differences (a delta update) can't be merged.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use axum::extract::{Path as UrlPath, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use ps4upload_fpkg::ps4_pkg::{sfo_text, Ps4Kind};
use ps4upload_fpkg::ps4_pkg_write as ps4w;
use ps4upload_fpkg::source::SourceTree;
use serde::{Deserialize, Serialize};
use serde_json::json;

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
#[derive(Deserialize, Default)]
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

    fn to_json(&self) -> serde_json::Value {
        let output = self.output();
        let free = ps4upload_fpkg::space::free_bytes(&self.output_dir);
        let needed = self.estimate.saturating_add(MARGIN);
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
            "free": free,
            "needed": needed,
            "room": free.is_none_or(|f| f >= needed),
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
    let mut tree = tree;
    let refusal = refusal.or_else(|| ps4w::refusal(tree.as_mut()).map(|why| ("not_a_game", why)));
    let files = tree.files().len();
    let bytes = tree.files().iter().map(|f| f.size).sum();
    let estimate = ps4upload_fpkg::space::estimate(tree.files(), tree.empty_dirs().len());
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
    })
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
}

impl Stage {
    fn of(v: u8) -> Self {
        match v {
            0 => Stage::Write,
            1 => Stage::Hash,
            _ => Stage::Verify,
        }
    }
    fn as_str(self) -> &'static str {
        match self {
            Stage::Write => "write",
            Stage::Hash => "hash",
            Stage::Verify => "verify",
        }
    }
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
}

impl Build {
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
        // Writing and hashing are two thirds of the work, reading back the last third.
        let progress = match (&*fin, stage) {
            (Some(f), _) if f.state == "done" => 1.0,
            (_, Stage::Verify) => 2.0 / 3.0 + part / 3.0,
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
#[derive(Deserialize, Default, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Make {
    /// A PS4 package.
    #[default]
    Pkg,
    /// The game's files, in a folder.
    Folder,
}

#[derive(Deserialize, Default)]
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
}

/// `name`, else `name (2)`…: the first folder name that is free in `dir`.
fn free_folder(dir: &Path, name: &str) -> String {
    let taken = |n: &str| dir.join(n).exists() || dir.join(format!("{n}.partial")).exists();
    if !taken(name) {
        return name.to_string();
    }
    (2..10_000)
        .map(|i| format!("{name} ({i})"))
        .find(|n| !taken(n))
        .unwrap_or_else(|| format!("{name} ({})", now_ms()))
}

/// `name`, else `name (2)`, `name (3)`… : the first whose `.pkg` and `.pkg.partial` are free.
fn free_name(dir: &Path, name: &str) -> String {
    let taken = |n: &str| {
        dir.join(format!("{n}.pkg")).exists() || dir.join(format!("{n}.pkg.partial")).exists()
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
pub async fn build(State(st): State<AppState>, Json(b): Json<BuildBody>) -> Response {
    if let Some(running) = st.fpkg.running() {
        let mut v = json!({
            "error": "a package is being made already: wait for it or stop it",
            "reason": "busy",
        });
        v["id"] = running.id.clone().into();
        return (StatusCode::CONFLICT, Json(v)).into_response();
    }
    let checked = match tokio::task::spawn_blocking(move || {
        check(&b.what).map(|c| (c, b.keep_both, b.gentle, b.make))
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
    let (mut c, keep_both, gentle, make_what) = checked;
    let folder = make_what == Make::Folder;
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
    let needed = if folder { c.bytes } else { c.estimate }.saturating_add(MARGIN);
    if let Some(free) = ps4upload_fpkg::space::free_bytes(&c.output_dir) {
        if free < needed {
            return api_err(
                StatusCode::INSUFFICIENT_STORAGE,
                "no_space",
                format!(
                    "{} has {:.1} GiB free and about {:.1} GiB is needed",
                    c.output_dir.display(),
                    free as f64 / (1u64 << 30) as f64,
                    needed as f64 / (1u64 << 30) as f64
                ),
            );
        }
    }
    if keep_both {
        c.name = free_name(&c.output_dir, &c.name);
        c.folder_name = free_folder(&c.output_dir, &c.folder_name);
    }
    let output = if folder {
        c.folder_output()
    } else {
        c.output()
    };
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
    if let Err(e) = std::fs::create_dir_all(&c.output_dir) {
        return api_err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            format!("{} can't be made: {e}", c.output_dir.display()),
        );
    }
    let partial = if folder {
        c.output_dir.join(format!("{}.partial", c.folder_name))
    } else {
        c.output_dir.join(format!("{}.pkg.partial", c.name))
    };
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
        "making {} from {}{} ({} files, {} bytes)",
        output.display(),
        c.source.display(),
        c.update
            .as_ref()
            .map(|u| format!(" with the update {}", u.display()))
            .unwrap_or_default(),
        c.files,
        c.bytes
    );
    let run = job.clone();
    let tree = c.tree;
    std::thread::spawn(move || {
        ps4upload_fpkg::workshop::set_gentle(gentle);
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
    if job.output.exists() {
        return Err(ps4upload_fpkg::Error::Format(format!(
            "{} appeared while the folder was made: it is never replaced",
            job.output.display()
        )));
    }
    std::fs::rename(&job.partial, &job.output)?;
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
    file.sync_all()?;
    drop(file);
    tree.release();
    job.stage.store(Stage::Verify as u8, Ordering::Relaxed);
    job.done.store(0, Ordering::Relaxed);
    ps4w::read_back(
        &job.partial,
        &written,
        &mut |done, of| {
            job.done.store(done, Ordering::Relaxed);
            job.total.store(of, Ordering::Relaxed);
        },
        &job.cancel,
    )?;
    crate::pkg_rename::rename_no_overwrite(&job.partial, &job.output).map_err(|e| {
        if e.kind() == std::io::ErrorKind::AlreadyExists {
            ps4upload_fpkg::Error::Format(format!(
                "{} appeared while the package was made: it is never replaced",
                job.output.display()
            ))
        } else {
            ps4upload_fpkg::Error::Io(e)
        }
    })?;
    ps4upload_core::clog!(
        Info,
        "fpkg",
        "{}: read back the same; licence {}, keystone {}",
        job.output.display(),
        if written.made_licence { "made" } else { "kept" },
        if written.made_keystone {
            "made"
        } else {
            "kept"
        }
    );
    Ok(Made {
        size: written.size,
        files: written.files.len(),
    })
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
            // The partial folder was made empty by this build: all in it is its own.
            let _ = if job.make == "folder" {
                std::fs::remove_dir_all(&job.partial)
            } else {
                std::fs::remove_file(&job.partial)
            };
            let cancelled =
                matches!(e, ps4upload_fpkg::Error::Cancelled) || job.cancel.load(Ordering::Relaxed);
            ps4upload_core::clog!(
                Warn,
                "fpkg",
                "{} {}: {e}",
                job.output.display(),
                if cancelled { "stopped" } else { "failed" }
            );
            Finished {
                state: if cancelled { "cancelled" } else { "failed" },
                error: (!cancelled).then(|| e.to_string()),
                size: None,
                files: None,
                took,
                at: Instant::now(),
            }
        }
    };
    job.finish(f);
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
        let dir = std::env::temp_dir().join(format!("ps4upload-fpkg-names-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(free_name(&dir, "g"), "g");
        std::fs::write(dir.join("g.pkg"), b"x").unwrap();
        std::fs::write(dir.join("g (2).pkg.partial"), b"x").unwrap();
        assert_eq!(free_name(&dir, "g"), "g (3)");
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
