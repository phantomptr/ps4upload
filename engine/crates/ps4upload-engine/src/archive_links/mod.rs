//! Lists of download links the engine works through by itself: `GET/POST /api/archive-links`,
//! `POST /api/archive-links/{id}/cancel|retry|password|remove`.
//!
//! A list holds links to archives, to the parts of one, and to packages. Each link is downloaded
//! to this computer, one at a time; then each archive's packages are unpacked here, and every
//! package is installed through the PS4's queue ([`crate::queue`]), where the PS4 fetches it from
//! this computer as it does any other. The page only shows it.
//!
//! What a client can rely on:
//! - The lists are kept in `<data dir>/archive-links.json`: a reload, a closed browser and an
//!   engine restart lose nothing. A download goes on from its `.partial`; an archive that was being
//!   unpacked is unpacked again from its start.
//! - Downloads need no PS4. What needs one waits until its helper answers; it never fails for that.
//! - An install that ran when the engine stopped is only followed again, and one whose end nobody
//!   saw is not started a second time: `retry` does that. An item the engine had put on the queue
//!   just before it stopped is found there again, by its `tag`.
//! - A game is installed before its updates and add-ons, also when they are in another archive of
//!   the list. One whose game is neither in the list nor on the PS4 is not installed.
//! - A package in parts (`Game_0.pkg`, `Game_1.pkg`…, see [`crate::split_pkg`]) is installed as the
//!   one package it is.
//! - A list writes only into a folder of its own and deletes only files it wrote there: an
//!   archive's once every package of it is seen installed on the PS4, unless the list keeps them.
//!   What an unfinished download left (`<file>.partial`) stays for a retry and goes with its list.
//! - Links lead to the internet only, at every redirect ([`crate::link::list_rule`]).
//! - Links carry keys. They and the archive password are encrypted on disk with the key of the
//!   saved sources, and no answer, log line, error or bug report has them.

mod download;
#[cfg(test)]
mod tests;
mod unpack;

use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::{Path as UrlPath, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::queue::{named_console, Status as ItemStatus, GAME_NOT_INSTALLED};
use crate::sources::store::{load_or_create_key, open_sealed, replace_private, seal};
use crate::{api_err, AppState};
use download::{Download, Failure, Known, Progress};

pub const FILE: &str = "archive-links.json";
/// The folder in the data folder the lists download into, each into one of its own.
const FOLDER: &str = "links";
const MAX_LINKS: usize = 200;
/// Lists kept per PS4 once nothing works on them.
const MAX_ENDED: usize = 20;
/// A download that fails is tried this often: a server's hiccup, or a network that is not up yet
/// when a NAS starts. Each try goes on from what arrived.
const TRIES: u32 = 3;
/// The steps of a list that are kept for a bug report: the last ones.
const STEPS_KEPT: usize = 40;
/// The longest line a step is written as.
const STEP_CHARS: usize = 300;

/// The PS4 has this package already.
const ALREADY: &str = "already_installed";
/// It was handed over, and nobody saw it installed.
const NOT_SEEN: &str = "not_verified";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Status {
    #[default]
    Waiting,
    Running,
    /// A RAR wants a password, or another one.
    NeedsPassword,
    Done,
    /// A package only: the PS4 took it, and whether it installed could not be seen.
    Unverified,
    /// A package only: the PS4 has it already.
    Skipped,
    Failed,
    Cancelled,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Link {
    id: String,
    /// The link, encrypted. Never shown.
    sealed: Option<String>,
    #[serde(skip)]
    url: Option<String>,
    status: Status,
    /// The file's name in the list's folder, known once its server said what it is.
    name: Option<String>,
    #[serde(default)]
    written: u64,
    #[serde(default)]
    total: u64,
    #[serde(default)]
    modified: u64,
    error: Option<String>,
    code: Option<String>,
    /// Someone stopped it while it ran. Kept, so that a restart does not start it again.
    #[serde(default)]
    cancel: bool,
    /// Downloaded, used, and deleted again.
    #[serde(default)]
    gone: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Package {
    /// Its file, below its unit's folder; of a package in parts the first one.
    file: String,
    /// The other files of a package in parts.
    #[serde(default)]
    parts: Vec<String>,
    #[serde(default)]
    size: u64,
    status: Status,
    /// The install, in the PS4's queue.
    queue_item: Option<String>,
    /// The tag its item on the queue is added with, written down before that.
    #[serde(default)]
    ticket: Option<String>,
    #[serde(default)]
    title_id: String,
    #[serde(default)]
    title: String,
    /// 0 a game, 1 an update, 2 an add-on.
    #[serde(default)]
    tier: u8,
    #[serde(default)]
    version: String,
    message: Option<String>,
    code: Option<String>,
    /// The PS4's own code, when it refused or failed the install.
    #[serde(default)]
    ps4_code: Option<String>,
    /// What the checks before the install warned of: `space`, `firmware`.
    #[serde(default)]
    warned: Vec<String>,
}

/// One archive (all its parts), or packages that came as links of their own.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Unit {
    id: String,
    /// The archive's first part, in the list's folder; `None` for packages.
    archive: Option<String>,
    status: Status,
    /// `unpack`, `check` or `install`.
    #[serde(default)]
    stage: String,
    /// The files it installs from, below its folder: what is unpacked from the archive, or the
    /// packages. Written down before the first of them is.
    #[serde(default)]
    files: Vec<String>,
    #[serde(default)]
    unpacked: bool,
    /// The packages were looked at: their order is the one to install in.
    #[serde(default)]
    checked: bool,
    #[serde(default)]
    packages: Vec<Package>,
    #[serde(default)]
    done_bytes: u64,
    #[serde(default)]
    total_bytes: u64,
    error: Option<String>,
    code: Option<String>,
    /// Someone stopped it while it ran. Kept, so that a restart does not go on with it.
    #[serde(default)]
    cancel: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct List {
    id: String,
    /// The PS4's host, lower case, and its address as given.
    console: String,
    addr: String,
    added_at_ms: u64,
    /// Unpack and install as well; otherwise the files are only downloaded.
    install: bool,
    /// The files stay once everything is installed.
    #[serde(default)]
    keep: bool,
    /// The list's own folder on this computer.
    folder: PathBuf,
    #[serde(default)]
    sealed_password: Option<String>,
    #[serde(skip)]
    password: Option<String>,
    links: Vec<Link>,
    #[serde(default)]
    units: Vec<Unit>,
    /// The downloads were sorted into units.
    #[serde(default)]
    planned: bool,
    /// Nothing is started any more until a retry.
    #[serde(default)]
    stopped: bool,
    /// What the list as a whole failed with.
    code: Option<String>,
    /// Its last steps, as they were written to the log: when, and what. Not kept over a restart
    /// (the log file has them).
    #[serde(skip)]
    steps: VecDeque<(u64, String)>,
}

fn now_ms() -> u64 {
    crate::logs::now_ms()
}

fn new_id() -> String {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).expect("the system's random source");
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn leaf(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// `text` as one line of at most [`STEP_CHARS`] characters.
fn one_line(text: &str) -> String {
    let flat: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    match flat.char_indices().nth(STEP_CHARS) {
        Some((at, _)) => format!("{}…", &flat[..at]),
        None => flat,
    }
}

/// One step of a list: a line of the engine's log and, with its time, one of the list's last
/// steps. Only what the caller passes is written: a link or a password is never passed.
fn step(list: &mut List, warn: bool, text: &str) {
    let text = one_line(text);
    let tag: String = list.id.chars().take(8).collect();
    if warn {
        ps4upload_core::clog!(Warn, "links", "{tag}: {text}");
    } else {
        ps4upload_core::clog!(Info, "links", "{tag}: {text}");
    }
    list.steps.push_back((now_ms(), text));
    while list.steps.len() > STEPS_KEPT {
        list.steps.pop_front();
    }
}

/// The set a RAR's part belongs to (lower case), and whether it is the first of it. `a.rar` (with
/// `a.r00`…) and `a.part1.rar` are two sets, whatever their names share: the files of one are
/// deleted once it is installed.
fn rar_part(name: &str) -> Option<(String, bool)> {
    let name = name.to_ascii_lowercase();
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if let Some(stem) = name.strip_suffix(".rar") {
        return Some(match stem.rsplit_once(".part") {
            Some((set, n)) if digits(n) => {
                (format!("{set}.part"), n.trim_start_matches('0') == "1")
            }
            _ => (stem.to_string(), true),
        });
    }
    // `.r00`, `.r01`… and `.s00` after `.r99`.
    let (set, ending) = name.rsplit_once('.')?;
    let old = ending.len() == 3 && ending.starts_with(|c: char| ('r'..='z').contains(&c));
    (old && digits(&ending[1..])).then(|| (set.to_string(), false))
}

/// A file an unpack can start from: a zip, a 7z, a tar, and the first (or only) part of a RAR.
fn is_first_volume(name: &str) -> bool {
    match rar_part(name) {
        Some((_, first)) => first,
        None => ps4upload_ava1::archive::Format::of(Path::new(name)).is_some(),
    }
}

fn is_archive_part(name: &str) -> bool {
    rar_part(name).is_some() || is_first_volume(name)
}

fn is_package_file(name: &str) -> bool {
    crate::split_pkg::is_package_name(name) || crate::split_pkg::named_as_later_part(name)
}

/// What kind of archive a file is, by its name: for a step and for a bug report.
fn kind_of(archive: &str) -> &'static str {
    ps4upload_ava1::archive::Format::of(Path::new(archive)).map_or("archive", |f| f.as_str())
}

/// `rel` below `base`; `None` for one that would leave it.
fn below(base: &Path, rel: &str) -> Option<PathBuf> {
    let names = crate::browser_upload::safe_relpath(rel)?;
    (names.join("/") == rel).then(|| names.iter().fold(base.to_path_buf(), |d, n| d.join(n)))
}

/// Deletes the files a list wrote below `base`, and the folders they leave empty, `base` too. A
/// file somebody else put there stays, and its folder with it. False when one could not go.
fn delete_own(base: &Path, files: &[String]) -> bool {
    let mut all = true;
    for path in files.iter().filter_map(|f| below(base, f)) {
        match std::fs::remove_file(&path) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => all = false,
        }
        for dir in path.ancestors().skip(1).take_while(|d| d.starts_with(base)) {
            if std::fs::remove_dir(dir).is_err() {
                break;
            }
        }
    }
    let _ = std::fs::remove_dir(base);
    all
}

impl Unit {
    /// The folder its files are below.
    fn base(&self, list: &Path) -> PathBuf {
        match self.archive {
            Some(_) => list.join(format!("unpacked-{}", &self.id[..self.id.len().min(8)])),
            None => list.to_path_buf(),
        }
    }

    /// The downloaded files it was made of.
    fn downloads<'a>(&'a self, links: &'a [Link]) -> impl Iterator<Item = &'a str> + 'a {
        let set = self.archive.as_deref().and_then(rar_part).map(|(s, _)| s);
        let names = links
            .iter()
            .filter(|l| l.status == Status::Done && !l.gone)
            .filter_map(|l| l.name.as_deref());
        names.filter(move |name| match (&self.archive, &set) {
            (Some(_), Some(set)) => rar_part(name).is_some_and(|(s, _)| s == *set),
            (Some(archive), None) => archive == name,
            (None, _) => self.files.iter().any(|f| f == name),
        })
    }
}

enum Next {
    Link(String),
    Plan,
    Unit(String),
    End,
}

impl List {
    fn link(&mut self, id: &str) -> Option<&mut Link> {
        self.links.iter_mut().find(|l| l.id == id)
    }

    fn unit(&mut self, id: &str) -> Option<&mut Unit> {
        self.units.iter_mut().find(|u| u.id == id)
    }

    fn next(&self) -> Next {
        if self.stopped {
            return Next::End;
        }
        if let Some(l) = self.links.iter().find(|l| l.status == Status::Waiting) {
            return Next::Link(l.id.clone());
        }
        // An archive with a part missing is not half unpacked: someone retries the part, or
        // cancels it.
        let failed = self.links.iter().any(|l| l.status == Status::Failed);
        if failed || !self.links.iter().any(|l| l.status == Status::Done) || !self.install {
            return Next::End;
        }
        if !self.planned {
            return Next::Plan;
        }
        let waiting = || self.units.iter().filter(|u| u.status == Status::Waiting);
        if let Some(u) = waiting().find(|u| !self.waits(u)) {
            return Next::Unit(u.id.clone());
        }
        // Each of the rest waits for another one. When one of those is with a person (a
        // password), they wait on. Otherwise they wait in a ring: the first goes on.
        if self.units.iter().any(|u| u.status == Status::NeedsPassword) {
            return Next::End;
        }
        let first = waiting().next();
        first.map_or(Next::End, |u| Next::Unit(u.id.clone()))
    }

    /// Whether a unit has to let another go first: one that has the game an update or add-on of
    /// this one is for, or whose packages are not read yet and may have it.
    fn waits(&self, u: &Unit) -> bool {
        if !u.checked {
            return false;
        }
        let own = |title: &str| {
            u.packages
                .iter()
                .any(|b| b.tier == 0 && b.title_id == title)
        };
        let wanted: Vec<&str> = u
            .packages
            .iter()
            .filter(|p| p.status == Status::Waiting && p.tier > 0 && !p.title_id.is_empty())
            .map(|p| p.title_id.as_str())
            .filter(|title| !own(title))
            .collect();
        let has_it = |b: &Package| {
            let to_come = matches!(b.status, Status::Waiting | Status::Running);
            b.tier == 0 && to_come && wanted.contains(&b.title_id.as_str())
        };
        let open = |v: &Unit| {
            matches!(
                v.status,
                Status::Waiting | Status::Running | Status::NeedsPassword
            )
        };
        !wanted.is_empty()
            && self
                .units
                .iter()
                .filter(|v| v.id != u.id && open(v))
                .any(|v| !v.checked || v.packages.iter().any(has_it))
    }

    /// Sorts what was downloaded into archives and packages. Again after a retried link: what is
    /// there stays.
    fn plan(&mut self) {
        self.planned = true;
        self.code = None;
        let done = |l: &&Link| l.status == Status::Done && !l.gone;
        let names: Vec<String> = self
            .links
            .iter()
            .filter(done)
            .filter_map(|l| l.name.clone())
            .collect();
        let mut packages = Vec::new();
        for name in &names {
            let known = self
                .units
                .iter()
                // The files of an archive's unit came out of it: a download may be called the same.
                .any(|u| match &u.archive {
                    Some(archive) => archive == name,
                    None => u.files.contains(name),
                });
            if known {
                continue;
            }
            if is_package_file(name) {
                packages.push(name.clone());
            } else if is_first_volume(name) {
                self.units.push(Unit {
                    id: new_id(),
                    archive: Some(name.clone()),
                    ..Unit::default()
                });
            }
        }
        // A part that came late belongs to the package that waited for it.
        let has_part = |u: &Unit, part: &str| {
            u.archive.is_none()
                && crate::split_pkg::named_as_later_part(part)
                && u.files
                    .iter()
                    .any(|f| crate::split_pkg::named_with(f, part))
        };
        packages.retain(|part| {
            let of = self.units.iter_mut().find(|u| has_part(u, part));
            of.map(|u| u.files.push(part.clone())).is_none()
        });
        if !packages.is_empty() {
            self.units.push(Unit {
                id: new_id(),
                files: packages,
                ..Unit::default()
            });
        }
        let begun = |set: &str| {
            let first = |n: &String| rar_part(n).is_some_and(|(s, first)| first && s == set);
            names.iter().any(first)
        };
        let headless = |n: &String| rar_part(n).is_some_and(|(set, first)| !first && !begun(&set));
        if names.iter().any(headless) {
            self.code = Some("no_first_part".to_string());
        } else if self.units.is_empty() {
            self.code = Some("nothing_to_install".to_string());
        }
    }

    /// Whether a driver still has something to do here.
    fn busy(&self, driven: bool) -> bool {
        driven
            && !(self.stopped
                && self.links.iter().all(|l| l.status != Status::Running)
                && self.units.iter().all(|u| u.status != Status::Running))
    }

    fn state(&self, active: bool, waits: bool) -> &'static str {
        let any = |s| {
            self.links.iter().any(|l| l.status == s) || self.units.iter().any(|u| u.status == s)
        };
        if active {
            return if waits { "waiting_console" } else { "running" };
        }
        if any(Status::NeedsPassword) && !self.stopped {
            "needs_password"
        } else if any(Status::Failed) || self.code.is_some() {
            "failed"
        } else if self.stopped || any(Status::Cancelled) || !any(Status::Done) {
            "cancelled"
        } else {
            "done"
        }
    }

    /// Whether a downloaded or unpacked file of it is still here.
    fn has_files(&self) -> bool {
        self.links.iter().any(|l| l.name.is_some() && !l.gone)
    }

    fn view(&self, active: bool, waits: bool) -> Value {
        let links: Vec<Value> = self
            .links
            .iter()
            .map(|l| {
                json!({
                    "id": l.id, "name": l.name, "status": l.status, "written": l.written,
                    "total": l.total, "error": l.error, "code": l.code, "deleted": l.gone,
                })
            })
            .collect();
        let units: Vec<Value> = self
            .units
            .iter()
            .map(|u| {
                let packages: Vec<Value> = u
                    .packages
                    .iter()
                    .map(|p| {
                        json!({
                            "name": leaf(&p.file), "title": p.title, "title_id": p.title_id,
                            "kind": KINDS[usize::from(p.tier.min(2))], "version": p.version,
                            "size": p.size, "files": 1 + p.parts.len(), "status": p.status,
                            "message": p.message, "code": p.code, "ps4_code": p.ps4_code,
                            "warned": p.warned,
                        })
                    })
                    .collect();
                json!({
                    "id": u.id, "name": u.archive, "status": u.status, "stage": u.stage,
                    "done_bytes": u.done_bytes, "total_bytes": u.total_bytes,
                    "packages": packages, "error": u.error, "code": u.code,
                })
            })
            .collect();
        json!({
            "id": self.id, "console": self.console, "added_at_ms": self.added_at_ms,
            "install": self.install, "keep": self.keep, "folder": self.folder,
            "has_files": self.has_files(), "state": self.state(active, waits), "active": active,
            "code": self.code, "links": links, "units": units,
        })
    }
}

const KINDS: [&str; 3] = ["game", "update", "addon"];

/// Why a unit went no further.
enum Halt {
    Cancelled,
    Password(String),
    Failed(String, String),
    /// Another archive of the list goes first: this one waits for its turn again.
    Later,
}

impl From<Failure> for Halt {
    fn from(f: Failure) -> Halt {
        use ps4upload_ava1::archive::{PASSWORD_REQUIRED, PASSWORD_WRONG};
        match f.code {
            "stopped" => Halt::Cancelled,
            PASSWORD_REQUIRED | PASSWORD_WRONG => Halt::Password(f.code.to_string()),
            code => Halt::Failed(code.to_string(), f.said),
        }
    }
}

#[derive(Default)]
struct Book {
    lists: Vec<List>,
    /// Lists of the file this engine cannot read (a newer one wrote them): written back as they
    /// were.
    not_read: Vec<Value>,
    /// Lists with a driver.
    drivers: HashSet<String>,
    /// Lists whose driver waits for the PS4.
    waits: HashSet<String>,
}

impl Book {
    fn list(&mut self, id: &str) -> Option<&mut List> {
        self.lists.iter_mut().find(|l| l.id == id)
    }

    fn view(&self, list: &List) -> Value {
        list.view(
            list.busy(self.drivers.contains(&list.id)),
            self.waits.contains(&list.id),
        )
    }
}

#[derive(Serialize, Deserialize)]
struct Stored {
    version: u32,
    lists: Vec<Value>,
}

/// How often a list looks, and how long it waits between two tries of a download.
#[derive(Clone, Copy)]
struct Timing {
    tick: Duration,
    again: Duration,
}

/// The lists. Lives in [`AppState`].
pub struct ArchiveLinks {
    /// The data folder; `None` keeps the lists in memory only.
    dir: Option<PathBuf>,
    key: Option<[u8; 32]>,
    book: Mutex<Book>,
    /// One download at a time, whoever's list it is.
    turn: tokio::sync::Mutex<()>,
    saving: Mutex<()>,
    timing: Timing,
    /// Where links may lead (tests have their servers on this computer).
    rule: fn() -> crate::link::Rule,
}

impl Default for ArchiveLinks {
    fn default() -> Self {
        ArchiveLinks::from_data_dir(None)
    }
}

impl ArchiveLinks {
    /// The lists of the running engine, as its data folder has them.
    pub fn from_data_dir(dir: Option<&Path>) -> ArchiveLinks {
        let timing = Timing {
            tick: Duration::from_secs(1),
            again: Duration::from_secs(30),
        };
        Self::build(dir, timing, crate::link::list_rule)
    }

    /// For tests: short waits, and links to servers on this computer.
    #[cfg(test)]
    pub(crate) fn quick(dir: Option<&Path>) -> ArchiveLinks {
        let timing = Timing {
            tick: Duration::from_millis(20),
            again: Duration::from_millis(40),
        };
        Self::build(dir, timing, crate::link::any_rule)
    }

    fn build(dir: Option<&Path>, timing: Timing, rule: fn() -> crate::link::Rule) -> Self {
        let stored = dir
            .and_then(|d| crate::settings_store::read_kept_or_aside::<Stored>(&d.join(FILE)))
            .map(|s| s.lists)
            .unwrap_or_default();
        // Made with the first list, not before: a key nobody needs is no file to look after.
        let key = dir.filter(|_| !stored.is_empty()).and_then(key_in);
        let (mut lists, not_read) =
            crate::settings_store::split_known::<List>("lists of links", stored);
        let open = |sealed: &Option<String>| {
            let bytes = open_sealed(key.as_ref()?, sealed.as_ref()?)?;
            String::from_utf8(bytes).ok()
        };
        for list in &mut lists {
            list.password = open(&list.sealed_password);
            for link in &mut list.links {
                link.url = open(&link.sealed);
                // What ran goes on, unless someone had stopped it: that stays stopped.
                if link.status == Status::Running {
                    link.status = after_restart(&mut link.cancel);
                }
            }
            for unit in &mut list.units {
                if unit.status == Status::Running {
                    unit.status = after_restart(&mut unit.cancel);
                }
            }
        }
        ArchiveLinks {
            dir: dir.map(Path::to_path_buf),
            key,
            book: Mutex::new(Book {
                lists,
                not_read,
                ..Book::default()
            }),
            turn: tokio::sync::Mutex::new(()),
            saving: Mutex::new(()),
            timing,
            rule,
        }
    }

    /// Goes on with every list that has something left to do. The items a cancelled archive left
    /// waiting on the queue go first, before anything runs: the engine stopped before they could.
    pub(crate) async fn go_on(st: &AppState) {
        let me = &st.archive_links;
        REPORTED.get_or_init(|| Arc::clone(me));
        let (mut ids, mut leftover) = (Vec::new(), Vec::new());
        for list in &mut me.book().lists {
            ids.push(list.id.clone());
            let units = list.units.iter_mut();
            let ended = units.filter(|u| u.status == Status::Cancelled);
            for p in ended.flat_map(|u| &mut u.packages) {
                if p.status == Status::Running || p.status == Status::Waiting {
                    let tagged = || p.ticket.as_deref().and_then(|t| st.queue.tagged(t));
                    leftover.extend(p.queue_item.clone().or_else(tagged));
                    p.status = Status::Cancelled;
                }
            }
        }
        for item in leftover {
            st.queue.take_off(&item).await;
        }
        for id in ids {
            Self::kick(st, &id);
        }
    }

    fn book(&self) -> MutexGuard<'_, Book> {
        self.book.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Writes one [`step`] of list `id`. Not while the lists are held.
    fn note(&self, id: &str, warn: bool, text: &str) {
        if let Some(list) = self.book().list(id) {
            step(list, warn, text);
        }
    }

    /// What this computer does for a list now, for whoever keeps it awake: its id, what it is
    /// about, and how far. A list that waits for its PS4, or whose install the queue shows, is not
    /// here.
    pub(crate) fn working(&self) -> Vec<(String, String, u64, u64)> {
        let book = self.book();
        let mut out = Vec::new();
        for l in &book.lists {
            if !book.drivers.contains(&l.id) || book.waits.contains(&l.id) {
                continue;
            }
            let link = l.links.iter().find(|k| k.status == Status::Running);
            let unit = l
                .units
                .iter()
                .find(|u| u.status == Status::Running && u.stage != "install");
            if let Some(k) = link {
                let name = k.name.clone().unwrap_or_default();
                out.push((l.id.clone(), name, k.written, k.total));
            } else if let Some(u) = unit {
                let name = u.archive.clone().unwrap_or_default();
                out.push((l.id.clone(), name, u.done_bytes, u.total_bytes));
            }
        }
        out
    }

    /// The PS4s a list is installing on: its downloads are there, and an archive or package of it is
    /// at work or comes next. Between two of them no install runs, and one is about to. With each
    /// the queue items its running packages have: one that is paused there holds the list.
    pub(crate) fn installing_on(&self) -> Vec<(String, Vec<String>)> {
        let book = self.book();
        let at_it = book.lists.iter().filter(|l| {
            let next = |u: &Unit| matches!(u.status, Status::Running | Status::Waiting);
            l.install && l.planned && book.drivers.contains(&l.id) && l.units.iter().any(next)
        });
        let items = |l: &List| {
            let all = l.units.iter().flat_map(|u| &u.packages);
            let running = all.filter(|p| p.status == Status::Running);
            running.filter_map(|p| p.queue_item.clone()).collect()
        };
        at_it
            .map(|l| (ps4upload_ava1::client::host_of(&l.addr), items(l)))
            .collect()
    }

    /// Whether a list of the PS4 at `addr` has something left to do or to retry.
    pub(crate) fn has_unfinished(&self, addr: &str) -> bool {
        let key = host(addr);
        let book = self.book();
        let open = |l: &&List| l.console == key && l.state(false, false) != "done";
        book.lists.iter().any(|l| open(&l))
    }

    /// The PS4 at `from` is at `to` now: its lists install there (console_move.rs).
    pub(crate) fn move_console(&self, from: &str, to: &str) {
        let (was, now) = (host(from), host(to));
        for list in self.book().lists.iter_mut().filter(|l| l.console == was) {
            list.console = now.clone();
            list.addr = to.to_string();
        }
        self.save_now();
    }

    fn save_now(&self) {
        let Some(dir) = &self.dir else { return };
        // Taken before the lists are read: the last save has the newest state.
        let _one = self.saving.lock().unwrap_or_else(|e| e.into_inner());
        let lists = {
            let book = self.book();
            let known = book.lists.iter().map(|l| json!(l));
            known.chain(book.not_read.iter().cloned()).collect()
        };
        let written = serde_json::to_vec_pretty(&Stored { version: 1, lists })
            .map_err(anyhow::Error::from)
            .and_then(|bytes| replace_private(&dir.join(FILE), &bytes));
        if let Err(e) = written {
            ps4upload_core::clog!(Warn, "links", "cannot keep the lists of links: {e}");
        }
    }

    async fn save(self: &Arc<Self>) {
        let me = Arc::clone(self);
        let _ = tokio::task::spawn_blocking(move || me.save_now()).await;
    }

    fn seal(&self, plain: &str) -> Option<String> {
        let key = self.key.or_else(|| key_in(self.dir.as_deref()?))?;
        seal(&key, plain.as_bytes()).ok()
    }

    /// Makes sure list `id` is being worked on, when it has something to do.
    fn kick(st: &AppState, id: &str) {
        {
            let mut book = st.archive_links.book();
            let more = book
                .list(id)
                .is_some_and(|l| !matches!(l.next(), Next::End));
            if !more || !book.drivers.insert(id.to_string()) {
                return;
            }
        }
        let driver = Driver {
            st: st.clone(),
            id: id.to_string(),
            finished: AtomicBool::new(false),
        };
        tokio::spawn(async move { driver.drive().await });
    }
}

fn host(addr: &str) -> String {
    ps4upload_ava1::client::host_of(addr).to_ascii_lowercase()
}

/// The key of the saved sources, which the links are encrypted with too.
pub(crate) fn key_in(dir: &Path) -> Option<[u8; 32]> {
    load_or_create_key(&dir.join("sources.key"))
        .map_err(|e| {
            ps4upload_core::clog!(
                Warn,
                "links",
                "links and archive passwords are not kept over a restart: {e}"
            );
        })
        .ok()
}

fn after_restart(cancel: &mut bool) -> Status {
    match std::mem::take(cancel) {
        true => Status::Cancelled,
        false => Status::Waiting,
    }
}

/// Works through one list. One that does not reach its end (a panic) gives the list up when it is
/// dropped; one that did gave it up in [`Self::drive`], and a new driver may own the list by now.
struct Driver {
    st: AppState,
    id: String,
    finished: AtomicBool,
}

impl Drop for Driver {
    fn drop(&mut self) {
        if self.finished.load(Ordering::Relaxed) {
            return;
        }
        let mut book = self.st.archive_links.book();
        book.drivers.remove(&self.id);
        book.waits.remove(&self.id);
    }
}

impl Driver {
    fn links(&self) -> &Arc<ArchiveLinks> {
        &self.st.archive_links
    }

    async fn drive(&self) {
        loop {
            let next = {
                let mut book = self.links().book();
                let next = book.list(&self.id).map_or(Next::End, |l| l.next());
                if matches!(next, Next::End) {
                    // Under the lock: a retry from now on starts a new driver.
                    book.drivers.remove(&self.id);
                    book.waits.remove(&self.id);
                    self.finished.store(true, Ordering::Relaxed);
                }
                next
            };
            match next {
                Next::End => break,
                Next::Link(link) => self.download(&link).await,
                Next::Plan => {
                    let sorted = self.with_list(|l| {
                        l.plan();
                        (l.units.len(), l.code.clone())
                    });
                    if let Some((units, code)) = sorted {
                        self.note(&format!(
                            "the downloads are sorted: {units} archive(s) or set(s) of packages{}",
                            code.map_or_else(String::new, |c| format!(" ({c})"))
                        ));
                    }
                }
                Next::Unit(unit) => self.run_unit(&unit).await,
            }
            self.links().save().await;
        }
        // Why it stops here: done, or what it waits for (a person, a retry).
        if let Some(state) = self.with_list(|l| l.state(false, false)) {
            self.note(&format!("nothing more to do by itself: {state}"));
        }
        self.links().save().await;
    }

    fn note(&self, text: &str) {
        self.links().note(&self.id, false, text);
    }

    fn warn(&self, text: &str) {
        self.links().note(&self.id, true, text);
    }

    fn with_list<T>(&self, f: impl FnOnce(&mut List) -> T) -> Option<T> {
        self.links().book().list(&self.id).map(f)
    }

    fn with_unit<T>(&self, unit: &str, f: impl FnOnce(&mut Unit) -> T) -> Option<T> {
        self.with_list(|l| l.unit(unit).map(f)).flatten()
    }

    fn with_link<T>(&self, link: &str, f: impl FnOnce(&mut Link) -> T) -> Option<T> {
        self.with_list(|l| l.link(link).map(f)).flatten()
    }

    fn with_package(&self, unit: &str, at: usize, f: impl FnOnce(&mut Package)) {
        self.with_unit(unit, |u| u.packages.get_mut(at).map(f));
    }

    async fn tick(&self) {
        tokio::time::sleep(self.links().timing.tick).await;
    }

    fn folder(&self) -> PathBuf {
        self.with_list(|l| l.folder.clone()).unwrap_or_default()
    }

    fn addr(&self) -> String {
        self.with_list(|l| l.addr.clone()).unwrap_or_default()
    }

    // ── Downloads ────────────────────────────────────────────────────────────

    async fn download(&self, link: &str) {
        let me = Arc::clone(self.links());
        let _turn = loop {
            if self.link_cancelled(link) {
                return self.end_link(link, Status::Cancelled, None);
            }
            match me.turn.try_lock() {
                Ok(turn) => break turn,
                Err(_) => self.tick().await,
            }
        };
        let place = self.with_list(|l| {
            let at = l.links.iter().position(|k| k.id == link).unwrap_or(0);
            (at + 1, l.links.len())
        });
        let (at, count) = place.unwrap_or_default();
        let which = format!("download {at} of {count}");
        let mut last = Failure::default();
        for attempt in 1..=TRIES {
            if attempt > 1 {
                let until = tokio::time::Instant::now() + me.timing.again;
                while tokio::time::Instant::now() < until && !self.link_cancelled(link) {
                    self.tick().await;
                }
            }
            if self.link_cancelled(link) {
                return self.end_link(link, Status::Cancelled, None);
            }
            match self.try_download(link, at).await {
                Ok(()) => {
                    let bytes = self.with_link(link, |l| l.written).unwrap_or(0);
                    self.note(&format!("{which}: done, {bytes} bytes"));
                    return self.end_link(link, Status::Done, None);
                }
                Err(f) if f.code == "stopped" => {
                    self.note(&format!("{which}: stopped, what arrived is kept"));
                    return self.end_link(link, Status::Cancelled, None);
                }
                Err(f) => {
                    let more = f.again && attempt < TRIES;
                    let next = if more { "tried again" } else { "given up" };
                    self.warn(&format!("{which}: {next} ({}): {}", f.code, f.said));
                    last = f;
                    if !more {
                        break;
                    }
                }
            }
        }
        self.end_link(link, Status::Failed, Some(last));
    }

    /// Cancelled, or no longer waiting for this download at all.
    fn link_cancelled(&self, link: &str) -> bool {
        self.with_link(link, |l| {
            l.cancel || !matches!(l.status, Status::Waiting | Status::Running)
        })
        .unwrap_or(true)
    }

    fn end_link(&self, link: &str, status: Status, why: Option<Failure>) {
        self.with_link(link, |l| {
            l.status = status;
            l.code = why.as_ref().map(|f| f.code.to_string());
            l.error = why.map(|f| f.said);
            l.cancel = false;
        });
    }

    async fn try_download(&self, link: &str, place: usize) -> Result<(), Failure> {
        let job = self.with_list(|l| {
            let taken = l
                .links
                .iter()
                .filter(|k| k.id != link)
                .filter_map(|k| k.name.clone())
                .collect();
            let folder = l.folder.clone();
            let k = l.link(link)?;
            k.status = Status::Running;
            Some(Download {
                url: k.url.clone()?,
                place,
                rule: (self.links().rule)(),
                folder,
                known: k.name.clone().map(|name| Known {
                    name,
                    size: k.total,
                    modified: k.modified,
                }),
                taken,
            })
        });
        let Some(job) = job.flatten() else {
            return Err(Failure::new(
                "link_not_kept",
                "the link was not kept over a restart: add it again",
            ));
        };
        let p = Arc::new(Progress::default());
        let work = Arc::clone(&p);
        let mut run = tokio::task::spawn_blocking(move || job.run(&work));
        let mut told = false;
        let show = |p: &Progress| {
            let file = p.file.lock().unwrap_or_else(|e| e.into_inner()).clone();
            let Some(file) = file else { return false };
            self.with_link(link, |l| {
                l.name = Some(file.name);
                l.modified = file.modified;
                l.total = file.size;
                l.written = p.done.load(Ordering::Relaxed);
            });
            true
        };
        loop {
            tokio::select! {
                end = &mut run => {
                    show(&p);
                    return end.unwrap_or_else(|e| Err(Failure::new("internal", e.to_string())));
                }
                () = self.tick() => {
                    // Written down as soon as it is known: a restart goes on with this file.
                    if show(&p) && !std::mem::replace(&mut told, true) {
                        self.links().save().await;
                    }
                    if self.link_cancelled(link) {
                        p.stop.store(true, Ordering::Relaxed);
                    }
                }
            }
        }
    }

    // ── Archives and packages ────────────────────────────────────────────────

    /// What a unit is called in a step: by its place in the list and its kind, not by its file's
    /// name.
    fn label(&self, unit: &str) -> String {
        let place = self.with_list(|l| {
            let at = l.units.iter().position(|u| u.id == unit)?;
            Some((at + 1, l.units[at].archive.as_deref().map(kind_of)))
        });
        match place.flatten() {
            Some((at, Some(kind))) => format!("archive {at} ({kind})"),
            _ => "the packages that came as links".to_string(),
        }
    }

    async fn run_unit(&self, unit: &str) {
        self.with_unit(unit, |u| {
            u.status = Status::Running;
            (u.error, u.code) = (None, None);
        });
        let label = self.label(unit);
        let ended = self.unit_steps(unit).await;
        self.links().book().waits.remove(&self.id);
        match &ended {
            Ok(()) => self.note(&format!("{label}: done")),
            Err(Halt::Cancelled) => self.note(&format!("{label}: stopped")),
            Err(Halt::Password(code)) => {
                self.note(&format!("{label}: asks for a password ({code})"));
            }
            Err(Halt::Failed(code, why)) => {
                self.warn(&format!("{label}: failed ({code}): {why}"));
            }
            Err(Halt::Later) => self.note(&format!(
                "{label}: steps back: another archive has, or may have, the game of one of its \
                 packages"
            )),
        }
        self.with_unit(unit, |u| {
            let stopped = std::mem::take(&mut u.cancel);
            (u.status, u.code, u.error) = match ended {
                Ok(()) => (Status::Done, None, None),
                Err(Halt::Cancelled) => (Status::Cancelled, None, None),
                Err(Halt::Password(code)) => (Status::NeedsPassword, Some(code), None),
                Err(Halt::Failed(code, e)) => (Status::Failed, Some(code), Some(e)),
                // Stopped by someone just as it stepped back: it does not come back.
                Err(Halt::Later) if stopped => (Status::Cancelled, None, None),
                Err(Halt::Later) => (Status::Waiting, None, None),
            };
        });
    }

    /// The unit as it is now, unless someone stopped it.
    fn snapshot(&self, unit: &str) -> Result<Unit, Halt> {
        self.with_unit(unit, |u| u.clone())
            .filter(|u| !u.cancel)
            .ok_or(Halt::Cancelled)
    }

    async fn unit_steps(&self, unit: &str) -> Result<(), Halt> {
        let u = self.snapshot(unit)?;
        if let Some(archive) = &u.archive {
            let base = u.base(&self.folder());
            let there = |f: &String| below(&base, f).is_some_and(|p| p.is_file());
            // Needed again only while a package of it is still to install.
            let whole = u.unpacked && u.files.iter().all(there);
            if !whole {
                self.unpack(unit, archive).await?;
            }
        }
        if !self.snapshot(unit)?.checked {
            self.check(unit).await?;
            // An update or add-on whose game another archive has, or may have: that one first.
            let waits = self.with_list(|l| {
                let this = l.units.iter().find(|u| u.id == unit);
                this.is_some_and(|u| l.waits(u))
            });
            if waits.unwrap_or(false) {
                return Err(Halt::Later);
            }
        }
        self.install_all(unit).await?;
        self.clear_up(unit).await;
        Ok(())
    }

    /// Runs `work` off the async threads and shows how far it is; a cancel of the unit stops it.
    async fn blocking<T: Send + 'static>(
        &self,
        unit: &str,
        work: impl FnOnce(&Progress) -> Result<T, Failure> + Send + 'static,
    ) -> Result<T, Halt> {
        let p = Arc::new(Progress::default());
        let own = Arc::clone(&p);
        let mut run = tokio::task::spawn_blocking(move || work(&own));
        let show = || {
            self.with_unit(unit, |u| {
                u.done_bytes = p.done.load(Ordering::Relaxed);
                u.total_bytes = p.total.load(Ordering::Relaxed);
            })
        };
        loop {
            tokio::select! {
                end = &mut run => {
                    show();
                    let end = end.unwrap_or_else(|e| Err(Failure::new("internal", e.to_string())));
                    return end.map_err(Halt::from);
                }
                () = self.tick() => {
                    show();
                    if self.snapshot(unit).is_err() {
                        p.stop.store(true, Ordering::Relaxed);
                    }
                }
            }
        }
    }

    async fn unpack(&self, unit: &str, archive: &str) -> Result<(), Halt> {
        let folder = self.folder();
        let u = self.snapshot(unit)?;
        let (path, base) = (folder.join(archive), u.base(&folder));
        self.with_unit(unit, |u| u.stage = "unpack".to_string());
        let own = self.with_list(|l| l.password.clone()).flatten();
        let saved = Arc::clone(&self.st.archive_passwords);
        // What an earlier try left is unpacked again from the start.
        let (left, at) = (u.files.clone(), base.clone());
        let read = path.clone();
        let listed = self
            .blocking(unit, move |p| {
                delete_own(&at, &left);
                // The list's own first, then the saved ones.
                let password = saved.first_that_opens(&read, own, &p.stop);
                if p.stopped() {
                    return Err(Failure::stopped());
                }
                unpack::list(&read, password, p)
            })
            .await?;
        self.note(&format!(
            "{}: unpacks {} file(s), {} bytes",
            self.label(unit),
            listed.rels().len(),
            listed.bytes()
        ));
        self.with_unit(unit, |u| {
            u.files = listed.rels();
            (u.unpacked, u.checked) = (false, false);
        });
        self.links().save().await;
        self.blocking(unit, move |p| listed.unpack(&path, &base, p))
            .await?;
        self.with_unit(unit, |u| u.unpacked = true);
        self.links().save().await;
        Ok(())
    }

    /// Reads what each package is, for the order: the games, then updates, then add-ons. The later
    /// files of a package in parts go in with its first. What an earlier run installed stays.
    async fn check(&self, unit: &str) -> Result<(), Halt> {
        self.with_unit(unit, |u| u.stage = "check".to_string());
        let u = self.snapshot(unit)?;
        let base = u.base(&self.folder());
        let (files, at) = (u.files.clone(), base.clone());
        let found = self
            .blocking(unit, move |_| Ok(packages_among(&at, &files)))
            .await?;
        let mut packages = Vec::new();
        for mut p in found {
            let old = u.packages.iter().find(|o| o.file == p.file);
            if let Some(old) = old.filter(|o| o.status != Status::Waiting) {
                packages.push(old.clone());
                continue;
            }
            if p.status == Status::Waiting {
                self.snapshot(unit)?;
                let path = base.join(&p.file).to_string_lossy().into_owned();
                read_into(&mut p, crate::library::any_package(&self.st, &path).await);
            }
            packages.push(p);
        }
        packages.sort_by(|a, b| {
            let version = |p: &Package| -> Vec<u32> {
                let parts = p.version.split('.');
                parts.map(|n| n.parse().unwrap_or(0)).collect()
            };
            (a.tier, &a.title_id, version(a), &a.file).cmp(&(
                b.tier,
                &b.title_id,
                version(b),
                &b.file,
            ))
        });
        let read: Vec<String> = packages.iter().map(found_as).collect();
        self.note(&format!(
            "{}: {} package(s): {}",
            self.label(unit),
            packages.len(),
            read.join("; ")
        ));
        self.with_unit(unit, |u| {
            u.packages = packages;
            u.checked = true;
        });
        self.links().save().await;
        Ok(())
    }

    /// Returns once the PS4's helper answers. A PS4 that is off is waited for.
    async fn console_there(&self, unit: &str) -> Result<(), Halt> {
        loop {
            self.snapshot(unit)?;
            let there = self.st.queue.console_there(&self.addr()).await;
            self.waits(!there);
            if there {
                return Ok(());
            }
            self.tick().await;
        }
    }

    /// Notes that the list waits for the PS4, or no longer does: once when that changes.
    fn waits(&self, waiting: bool) {
        let changed = {
            let mut book = self.links().book();
            match waiting {
                true => book.waits.insert(self.id.clone()),
                false => book.waits.remove(&self.id),
            }
        };
        if changed && waiting {
            self.note("waits for the PS4: its helper does not answer");
        } else if changed {
            self.note("the PS4 answers again: goes on");
        }
    }

    async fn install_all(&self, unit: &str) -> Result<(), Halt> {
        self.with_unit(unit, |u| u.stage = "install".to_string());
        let base = self.snapshot(unit)?.base(&self.folder());
        for at in 0..self.snapshot(unit)?.packages.len() {
            let p = self.snapshot(unit)?.packages[at].clone();
            if !matches!(p.status, Status::Waiting | Status::Running) {
                continue;
            }
            let src = base.join(&p.file).to_string_lossy().into_owned();
            let name = leaf(&p.file);
            // On the queue from before a restart, also when the engine stopped before it knew.
            let tagged = || p.ticket.as_deref().and_then(|t| self.st.queue.tagged(t));
            let item = match p.queue_item.clone().or_else(tagged) {
                Some(item) => item,
                None => {
                    self.console_there(unit).await?;
                    if let Some((status, code, said)) = self.not_now(unit, at, &src).await {
                        let said = said.unwrap_or_default();
                        self.warn(&format!("{name}: not installed ({code}): {said}"));
                        self.end_package(unit, at, status, Some(code), Some(said));
                        self.links().save().await;
                        continue;
                    }
                    // Written down before the item is added: an engine that stops in between
                    // finds the item by it, and does not add another.
                    let ticket = new_id();
                    self.with_package(unit, at, |p| p.ticket = Some(ticket.clone()));
                    self.links().save().await;
                    self.snapshot(unit)?;
                    let added = self.st.queue.install_as(&self.addr(), &src, &ticket).await;
                    added.map_err(|e| Halt::Failed("not_queued".to_string(), e))?
                }
            };
            self.with_package(unit, at, |p| {
                p.queue_item = Some(item.clone());
                p.status = Status::Running;
            });
            self.links().save().await;
            let end = match self.follow(unit, &item).await {
                Ok(end) => end,
                Err(halt) => {
                    self.end_package(unit, at, Status::Cancelled, None, None);
                    return Err(halt);
                }
            };
            self.with_package(unit, at, |p| p.ps4_code = end.ps4_code.clone());
            let (status, code, said) = match (end.status, end.code.as_deref()) {
                (ItemStatus::Done, _) => self.seen(&src, end.started_at_ms).await,
                (_, Some(ALREADY)) => (Status::Skipped, Some(ALREADY.to_string()), None),
                _ => (Status::Failed, end.code, end.error),
            };
            let line = format!(
                "{name}: {status:?} ({}): {}",
                code.as_deref().unwrap_or("installed"),
                said.as_deref().unwrap_or("")
            );
            match status {
                Status::Failed => self.warn(&line),
                _ => self.note(&line),
            }
            self.end_package(unit, at, status, code, said);
            self.links().save().await;
        }
        let u = self.snapshot(unit)?;
        match u.packages.iter().find(|p| p.status == Status::Failed) {
            Some(bad) => Err(Halt::Failed(
                "not_installed".to_string(),
                bad.message.clone().unwrap_or_default(),
            )),
            None => Ok(()),
        }
    }

    fn end_package(
        &self,
        unit: &str,
        at: usize,
        status: Status,
        code: Option<String>,
        said: Option<String>,
    ) {
        self.with_package(unit, at, |p| {
            (p.status, p.code, p.message) = (status, code, said.filter(|s| !s.is_empty()));
        });
    }

    /// Why a package does not go on the queue: the checks the app makes before an install, with
    /// nobody there to answer them. What is only a warning is kept with the package.
    async fn not_now(
        &self,
        unit: &str,
        at: usize,
        src: &str,
    ) -> Option<(Status, String, Option<String>)> {
        let p = self.with_unit(unit, |u| u.packages.get(at).cloned())??;
        let game = self
            .with_list(|l| {
                let all = l.units.iter().flat_map(|u| &u.packages);
                all.filter(|b| b.tier == 0 && b.title_id == p.title_id)
                    .map(|b| b.status)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let no_game = |why: &str| {
            Some((
                Status::Failed,
                GAME_NOT_INSTALLED.to_string(),
                Some(format!("the game this belongs to ({}) {why}", p.title_id)),
            ))
        };
        let put = |s: &Status| matches!(s, Status::Done | Status::Unverified | Status::Skipped);
        let came = game.iter().any(put);
        if p.tier > 0 && !came && game.contains(&Status::Failed) {
            return no_game("did not install");
        }
        let found = crate::preflight::check_one(&self.st, &self.addr(), src).await?;
        let warns = |name: &str| {
            let of = found.checks.iter().find(|c| c.check == name);
            of.is_some_and(|c| c.state == "warn")
        };
        if warns("package") {
            let code = if found.reason.is_empty() {
                "not_a_package"
            } else {
                found.reason
            };
            return Some((Status::Failed, code.to_string(), Some(found.why)));
        }
        if warns("installed") {
            return Some((Status::Skipped, ALREADY.to_string(), None));
        }
        // (One that just went in with this list may not be in the PS4's list of games yet.)
        if warns("base_game") && !came {
            return no_game("is not on the PS4");
        }
        let warned: Vec<String> = ["space", "firmware"]
            .into_iter()
            .filter(|name| warns(name))
            .map(String::from)
            .collect();
        self.with_package(unit, at, |p| p.warned = warned);
        None
    }

    /// Follows a queue item to its end, unless it was cancelled or taken off the queue. A cancel of
    /// the unit takes it off; a running install goes on, as the PS4 does.
    async fn follow(&self, unit: &str, item: &str) -> Result<crate::queue::Item, Halt> {
        loop {
            let Some(now) = self.st.queue.item(item) else {
                return Err(Halt::Cancelled);
            };
            match now.status {
                ItemStatus::Cancelled => return Err(Halt::Cancelled),
                ItemStatus::Done | ItemStatus::Failed | ItemStatus::Interrupted => return Ok(now),
                ItemStatus::Queued | ItemStatus::Running | ItemStatus::Paused => {}
            }
            self.waits(
                now.status == ItemStatus::Queued && self.st.queue.waits_for_console(&now.addr),
            );
            let figure = |name: &str| {
                let p = now.progress.as_ref();
                p.and_then(|p| p[name].as_u64()).unwrap_or(0)
            };
            let cancelled = self.with_unit(unit, |u| {
                u.done_bytes = figure("transferred");
                u.total_bytes = figure("length");
                u.cancel
            });
            if cancelled.unwrap_or(true) && self.st.queue.take_off(item).await {
                return Err(Halt::Cancelled);
            }
            self.tick().await;
        }
    }

    /// Whether the package at `src` is installed, once the PS4 said it has all of it: the install's
    /// own last step looks for its folder there ([`crate::install_runs`]).
    async fn seen(
        &self,
        src: &str,
        since: Option<u64>,
    ) -> (Status, Option<String>, Option<String>) {
        let unsure = |why: Option<String>| (Status::Unverified, Some(NOT_SEEN.to_string()), why);
        let (addr, since) = (self.addr(), since.unwrap_or(0));
        loop {
            let is_it = |r: &crate::install_runs::Run| {
                r.src == src && host(&r.addr) == host(&addr) && r.started_at_ms >= since
            };
            let recent = crate::install_runs::recent();
            let mut run = recent.into_iter().rev().find(&is_it);
            if let (None, Some(dir)) = (&run, &self.st.data_dir) {
                // Ended just before a restart.
                let kept = crate::install_runs::read_history(dir, &addr, 50);
                run = kept.into_iter().find(is_it);
            }
            match run {
                None => return unsure(None),
                Some(r) if r.state == "running" => self.tick().await,
                Some(r) if r.state == "done" && r.verified.is_some() => {
                    return (Status::Done, None, None)
                }
                Some(r) => return unsure(r.error),
            }
        }
    }

    /// Deletes what the list downloaded and unpacked for a unit, once the PS4 has every package of
    /// it and nothing else reads them.
    async fn clear_up(&self, unit: &str) {
        let of = self.with_list(|l| {
            let u = l.units.iter().find(|u| u.id == unit)?;
            let installed = u.packages.iter().all(|p| p.status == Status::Done);
            let names: Vec<String> = u.downloads(&l.links).map(String::from).collect();
            (installed && !l.keep && !u.packages.is_empty()).then(|| {
                let base = u.archive.is_some().then(|| u.base(&l.folder));
                (l.folder.clone(), names, base, u.files.clone())
            })
        });
        let Some((folder, names, base, unpacked)) = of.flatten() else {
            return;
        };
        let mut paths: Vec<PathBuf> = names.iter().map(|n| folder.join(n)).collect();
        if let Some(base) = &base {
            paths.extend(unpacked.iter().map(|f| base.join(f)));
        }
        if in_use(&self.st, &paths) {
            self.note("installed; its files stay: something else still reads them");
            return;
        }
        // The package server has no use for them any more.
        let served = self.st.pkg_host.list();
        let ours = |s: &&crate::pkg_host::Served| paths.iter().any(|p| *p == Path::new(&s.src));
        let ids: Vec<String> = served.iter().filter(ours).map(|s| s.id.clone()).collect();
        self.st.pkg_host.stop(&ids);
        let gone = names.clone();
        let deleted = tokio::task::spawn_blocking(move || {
            let whole = base.is_none_or(|b| delete_own(&b, &unpacked));
            delete_own(&folder, &names) && whole
        })
        .await
        .unwrap_or(false);
        if !deleted {
            self.warn("installed, but not every file of it could be deleted from this computer");
            return;
        }
        self.with_list(|l| {
            for k in &mut l.links {
                k.gone |= k.name.as_ref().is_some_and(|n| gone.contains(n));
            }
        });
        self.note("installed: its files were deleted from this computer");
    }
}

/// Whether something but the list itself still reads one of `paths`: a transfer or a queue item
/// that is not done, or an install the PS4 may go on with.
fn in_use(st: &AppState, paths: &[PathBuf]) -> bool {
    use crate::transfers::State as T;
    // Also a folder that holds one.
    let reads = |src: &str| {
        let src = Path::new(src);
        !src.as_os_str().is_empty() && paths.iter().any(|p| p.starts_with(src))
    };
    let item_reads = |i: &crate::queue::Item| {
        let field = |f: &str| i.request[f].as_str().is_some_and(reads);
        !matches!(i.status, ItemStatus::Done | ItemStatus::Cancelled)
            && (field("src") || field("archive"))
    };
    st.transfers
        .list()
        .iter()
        .any(|t| !matches!(t.state, T::Done | T::Cancelled) && reads(&t.src))
        || st.queue.items().iter().any(item_reads)
        || st
            .pkg_host
            .sources_in_use(Duration::ZERO)
            .iter()
            .any(|s| reads(s))
}

/// The packages among `files` (below `base`): each with the files that go in with it. A later part
/// whose first is not there has failed. Blocking.
fn packages_among(base: &Path, files: &[String]) -> Vec<Package> {
    let (later, firsts): (Vec<&String>, Vec<&String>) = files
        .iter()
        .partition(|f| crate::split_pkg::is_later_file(&base.join(f)));
    let mut out = Vec::new();
    let mut used: HashSet<PathBuf> = HashSet::new();
    for file in firsts {
        let head = base.join(file);
        let folder = file.strip_suffix(leaf(file)).unwrap_or("");
        let parts = crate::split_pkg::parts_of(&head).unwrap_or_default();
        used.extend(parts.iter().map(|(p, _)| p.clone()));
        let parts = parts.iter().skip(1).filter_map(|(p, _)| p.file_name());
        out.push(Package {
            file: file.clone(),
            parts: parts
                .map(|n| format!("{folder}{}", n.to_string_lossy()))
                .collect(),
            ..Package::default()
        });
    }
    let orphans = later.into_iter().filter(|f| !used.contains(&base.join(f)));
    out.extend(orphans.map(|file| Package {
        file: file.clone(),
        status: Status::Failed,
        code: Some("later_part".to_string()),
        message: Some(crate::split_pkg::LATER_PART.to_string()),
        ..Package::default()
    }));
    out
}

/// What was read of a package, put into it.
fn read_into(p: &mut Package, read: Result<crate::library::Package, String>) {
    let bad = |p: &mut Package, code: &str, why: String| {
        p.status = Status::Failed;
        p.code = Some(code.to_string());
        p.message = Some(why);
    };
    let what = match read {
        Ok(what) => what,
        Err(why) => return bad(p, "not_a_package", why),
    };
    p.tier = match what.kind.as_str() {
        "update" => 1,
        "addon" => 2,
        _ => 0,
    };
    p.size = what.size;
    p.title_id = what.title_id;
    p.title = what.title;
    p.version = what.version;
    if what.content_type.is_empty() {
        let why = "the PS4's installer doesn't take this kind of package";
        bad(p, "unsupported", why.to_string());
    } else if what.incomplete {
        let why = "this package is not whole: a part of it is missing, or its download broke off";
        bad(p, "incomplete", why.to_string());
    }
}

/// What a package was found to be, for a step.
fn found_as(p: &Package) -> String {
    let name = leaf(&p.file);
    if let Some(code) = &p.code {
        return format!("{name}: {code}");
    }
    let parts = match p.parts.len() {
        0 => String::new(),
        n => format!(", with {n} more part(s)"),
    };
    let kind = KINDS[usize::from(p.tier.min(2))];
    format!("{name}: {kind} {} {}{parts}", p.title_id, p.version)
}

// ─── Routes ──────────────────────────────────────────────────────────────────

fn no_such_list() -> Response {
    api_err(
        StatusCode::NOT_FOUND,
        "no_such_list",
        "no such list or entry",
    )
}

fn bad(why: impl Into<String>) -> Response {
    api_err(StatusCode::BAD_REQUEST, "bad_request", why)
}

#[derive(Deserialize)]
pub struct ListQuery {
    #[serde(default, alias = "addr", alias = "host")]
    console: Option<String>,
}

/// `GET /api/archive-links?console=` → `{lists}`: the lists of links of one PS4, or of all, each
/// `{id, console, added_at_ms, install, keep, folder, has_files, state, active, code?, links,
/// units}`. `state` is `running`, `waiting_console`, `needs_password`, `failed`, `cancelled` or
/// `done`. A link is `{id, name?, status, written, total, error?, code?, deleted}`: the address
/// itself is never given out. A unit is an archive, or the packages that came as links of their own
/// (without a name): `{id, name?, status, stage, done_bytes, total_bytes, packages: [{name, title,
/// title_id, kind, version, size, files, status, message?, code?, ps4_code?, warned}], error?, code?}`.
pub async fn list(State(st): State<AppState>, Query(q): Query<ListQuery>) -> Response {
    let wanted = q
        .console
        .filter(|c| !c.trim().is_empty())
        .and_then(|c| named_console(Some(c)))
        .map(|(_, key)| key);
    let book = st.archive_links.book();
    let lists: Vec<Value> = book
        .lists
        .iter()
        .filter(|l| wanted.as_ref().is_none_or(|key| l.console == *key))
        .map(|l| book.view(l))
        .collect();
    Json(json!({ "lists": lists })).into_response()
}

#[derive(Deserialize)]
pub struct AddBody {
    #[serde(default, alias = "console", alias = "host")]
    addr: Option<String>,
    /// http(s) links: to archives, to every part of one, or to packages.
    links: Vec<String>,
    /// Unpack and install as well.
    #[serde(default)]
    install: bool,
    /// A `.rar`'s password.
    #[serde(default)]
    password: Option<String>,
    /// The files stay on this computer once everything is installed.
    #[serde(default)]
    keep: bool,
    /// A folder on this computer to download into (the list makes one of its own there). Left out:
    /// the engine's data folder.
    #[serde(default)]
    folder: Option<String>,
}

/// `POST /api/archive-links {addr, links, install?, password?, keep?, folder?}` → 201 with the new
/// list. The engine downloads the links one after another and, with `install`, unpacks the archives
/// on this computer and installs the packages, waiting for the PS4 when it is off. Without `keep`
/// what it downloaded is deleted once the PS4 has it installed. Links lead to the internet only.
pub async fn add(State(st): State<AppState>, Json(b): Json<AddBody>) -> Response {
    let Some((addr, console)) = named_console(b.addr) else {
        return crate::missing_addr();
    };
    let mut urls: Vec<String> = Vec::new();
    for (at, link) in b.links.iter().enumerate() {
        let link = link.trim();
        // Named by its place: the link itself may carry a key.
        if !crate::link::is_link(link) || link.contains(char::is_whitespace) {
            let e = format!("link {} is not an http(s) link", at + 1);
            return api_err(StatusCode::BAD_REQUEST, "bad_link", e);
        }
        if !urls.iter().any(|u| u == link) {
            urls.push(link.to_string());
        }
    }
    if urls.is_empty() || urls.len() > MAX_LINKS {
        return bad(format!("links holds 1 to {MAX_LINKS} http(s) links"));
    }
    if b.install {
        // The PS4 fetches the packages from this device, which Tailscale does not carry.
        let what = "Installing from this device";
        if let Some(r) = crate::tailnet_api::home_only(&addr, what).await {
            return r;
        }
    }
    let id = new_id();
    let folder = match b.folder.as_deref().map(str::trim).filter(|f| !f.is_empty()) {
        Some(f) if !Path::new(f).is_absolute() => {
            return bad("folder must be a full path on this computer")
        }
        Some(f) if !Path::new(f).is_dir() => {
            let e = format!("{f} is not a folder on this computer");
            return api_err(StatusCode::NOT_FOUND, "not_found", e);
        }
        Some(f) => Path::new(f).join(format!("ps4upload-links-{}", &id[..8])),
        None => match &st.data_dir {
            Some(dir) => dir.join(FOLDER).join(&id),
            None => return crate::shared_prefs::no_folder(),
        },
    };
    let links = Arc::clone(&st.archive_links);
    let password = b.password.filter(|p| !p.is_empty());
    let mut list = List {
        id: id.clone(),
        console: console.clone(),
        addr,
        added_at_ms: now_ms(),
        install: b.install,
        keep: b.keep,
        folder,
        sealed_password: password.as_deref().and_then(|p| links.seal(p)),
        password,
        links: urls
            .into_iter()
            .map(|url| Link {
                id: new_id(),
                sealed: links.seal(&url),
                url: Some(url),
                ..Link::default()
            })
            .collect(),
        ..List::default()
    };
    let added = format!(
        "added for {console}: {} link(s), install: {}, keep: {}",
        list.links.len(),
        list.install,
        list.keep
    );
    step(&mut list, false, &added);
    let gone = {
        let mut book = links.book();
        // The oldest lists nothing works on go past the limit, but not one that left files here:
        // it is the only one that says where they are.
        let ended: Vec<String> = book
            .lists
            .iter()
            .filter(|l| l.console == console && !book.drivers.contains(&l.id) && !l.has_files())
            .map(|l| l.id.clone())
            .collect();
        let over = ended.len().saturating_sub(MAX_ENDED);
        let all = std::mem::take(&mut book.lists);
        let (gone, kept): (Vec<List>, Vec<List>) =
            all.into_iter().partition(|l| ended[..over].contains(&l.id));
        book.lists = kept;
        book.lists.push(list);
        gone
    };
    forget_files(gone, false).await;
    // Kept before anything runs.
    links.save().await;
    ArchiveLinks::kick(&st, &id);
    answer(&links, &id, StatusCode::CREATED)
}

/// Deletes what the lists `gone` left on this computer: of the unfinished downloads and unpacks
/// always, since nothing goes on from them; the finished downloads only with `all`. False when a
/// file could not go.
async fn forget_files(gone: Vec<List>, all: bool) -> bool {
    tokio::task::spawn_blocking(move || {
        let mut whole = true;
        for list in &gone {
            for u in list.units.iter().filter(|u| u.archive.is_some()) {
                if all || !u.unpacked {
                    whole &= delete_own(&u.base(&list.folder), &u.files);
                }
            }
            let mut files = Vec::new();
            for k in list.links.iter().filter(|k| !k.gone) {
                let Some(name) = &k.name else { continue };
                if k.status != Status::Done {
                    let part = download::partial(&list.folder, name);
                    files.extend(part.file_name().map(|n| n.to_string_lossy().into_owned()));
                } else if all {
                    files.push(name.clone());
                }
            }
            whole &= delete_own(&list.folder, &files);
        }
        whole
    })
    .await
    .unwrap_or(false)
}

fn answer(links: &ArchiveLinks, id: &str, status: StatusCode) -> Response {
    let book = links.book();
    let view = book.lists.iter().find(|l| l.id == id).map(|l| book.view(l));
    match view {
        Some(view) => (status, Json(view)).into_response(),
        None => no_such_list(),
    }
}

/// A route's body, which may be left out.
fn body_of<T: Default + serde::de::DeserializeOwned>(bytes: &Bytes) -> Result<T, Box<Response>> {
    if bytes.iter().all(u8::is_ascii_whitespace) {
        return Ok(T::default());
    }
    serde_json::from_slice(bytes).map_err(|e| Box::new(bad(format!("bad body: {e}"))))
}

#[derive(Default, Deserialize)]
pub struct ItemBody {
    /// A link or a unit; left out, the whole list.
    #[serde(default)]
    item: Option<String>,
}

/// Runs `on_link` and `on_unit` for the named item, or for all, then `whole`. False when there is
/// none.
fn each(
    links: &ArchiveLinks,
    id: &str,
    item: Option<&str>,
    mut on_link: impl FnMut(&mut Link, &Path),
    mut on_unit: impl FnMut(&mut Unit),
    whole: impl FnOnce(&mut List),
) -> bool {
    let mut book = links.book();
    let Some(list) = book.list(id) else {
        return false;
    };
    let is = |id: &str| item.is_none_or(|want| want == id);
    let mut hit = item.is_none();
    let folder = list.folder.clone();
    for link in list.links.iter_mut().filter(|l| is(&l.id)) {
        hit = true;
        on_link(link, &folder);
    }
    for unit in list.units.iter_mut().filter(|u| is(&u.id)) {
        hit = true;
        on_unit(unit);
    }
    if hit {
        whole(list);
    }
    hit
}

/// `POST /api/archive-links/{id}/cancel {item?}` → the list. Stops one link or archive, or the
/// whole list. What a download had fetched stays for a retry until the list is removed; finished
/// files stay. An archive whose missing part is cancelled goes on without it. An install the PS4 is
/// busy with is not stopped, only what comes after it, also over a restart.
pub async fn cancel(
    State(st): State<AppState>,
    UrlPath(id): UrlPath<String>,
    bytes: Bytes,
) -> Response {
    let item = match body_of::<ItemBody>(&bytes) {
        Ok(b) => b.item,
        Err(r) => return *r,
    };
    let links = Arc::clone(&st.archive_links);
    let all = item.is_none();
    let hit = each(
        &links,
        &id,
        item.as_deref(),
        |l, _| match l.status {
            Status::Running => l.cancel = true,
            Status::Done => {}
            _ => {
                l.status = Status::Cancelled;
                (l.error, l.code) = (None, None);
            }
        },
        |u| match u.status {
            Status::Running => u.cancel = true,
            Status::Done => {}
            _ => {
                u.status = Status::Cancelled;
                (u.error, u.code) = (None, None);
            }
        },
        |l| l.stopped |= all,
    );
    if !hit {
        return no_such_list();
    }
    let what = if all { "the whole list" } else { "one entry" };
    links.note(&id, false, &format!("cancel: {what}"));
    ArchiveLinks::kick(&st, &id);
    links.save().await;
    answer(&links, &id, StatusCode::OK)
}

/// `POST /api/archive-links/{id}/retry {item?}` → the list. What failed or was cancelled runs again:
/// one link or archive, or all of them. Downloads go on from what arrived; installed packages stay
/// as they are, and so do those that were handed to the PS4 without being seen installed.
pub async fn retry(
    State(st): State<AppState>,
    UrlPath(id): UrlPath<String>,
    bytes: Bytes,
) -> Response {
    let item = match body_of::<ItemBody>(&bytes) {
        Ok(b) => b.item,
        Err(r) => return *r,
    };
    let links = Arc::clone(&st.archive_links);
    // What is installed needs its files no more, whoever deleted them.
    let used: HashSet<String> = {
        let mut book = links.book();
        let list = book.list(&id);
        list.map_or_else(HashSet::new, |l| {
            let done = l.units.iter().filter(|u| u.status == Status::Done);
            done.flat_map(|u| u.downloads(&l.links))
                .map(String::from)
                .collect()
        })
    };
    let link_again = std::cell::Cell::new(false);
    let mut old_items = Vec::new();
    let hit = each(
        &links,
        &id,
        item.as_deref(),
        |l, folder| {
            let missing = || {
                let Some(name) = &l.name else { return true };
                !l.gone && !used.contains(name) && !folder.join(name).is_file()
            };
            let again = match l.status {
                Status::Failed | Status::Cancelled => true,
                // Its file was deleted by someone.
                Status::Done => missing(),
                _ => false,
            };
            if again {
                l.status = Status::Waiting;
                (l.error, l.code) = (None, None);
                link_again.set(true);
            }
        },
        |u| {
            if !matches!(
                u.status,
                Status::Failed | Status::Cancelled | Status::NeedsPassword
            ) {
                return;
            }
            u.status = Status::Waiting;
            u.checked = false;
            // A package that came out damaged (the computer lost power, say): out of the archive again.
            let damaged = ["not_a_package", "incomplete"];
            let bad = |c: &Option<String>| c.as_deref().is_some_and(|c| damaged.contains(&c));
            if bad(&u.code) || u.packages.iter().any(|p| bad(&p.code)) {
                u.unpacked = false;
            }
            (u.error, u.code) = (None, None);
            for p in &mut u.packages {
                if matches!(p.status, Status::Failed | Status::Cancelled) {
                    p.status = Status::Waiting;
                    (p.message, p.code, p.ps4_code) = (None, None, None);
                    old_items.extend(p.queue_item.take());
                    p.ticket = None;
                }
            }
        },
        |l| {
            l.stopped = false;
            if link_again.get() {
                l.planned = false;
                l.code = None;
            }
        },
    );
    if !hit {
        return no_such_list();
    }
    let what = if item.is_none() {
        "the whole list"
    } else {
        "one entry"
    };
    links.note(&id, false, &format!("retry: {what}"));
    // The ended tries leave the PS4's queue: the new ones take their place there. One that someone
    // started again from the queue runs, and is followed instead.
    for old in old_items {
        if !st.queue.take_off(&old).await {
            let src = st.queue.item(&old).map(|i| i.request["src"].clone());
            follow_again(&links, &id, &old, src.as_ref().and_then(Value::as_str));
        }
    }
    ArchiveLinks::kick(&st, &id);
    links.save().await;
    answer(&links, &id, StatusCode::OK)
}

/// The package at `src` of list `id` goes in with the queue item `item`, which runs.
fn follow_again(links: &ArchiveLinks, id: &str, item: &str, src: Option<&str>) {
    let mut book = links.book();
    let Some((list, src)) = book.list(id).zip(src) else {
        return;
    };
    let folder = list.folder.clone();
    for u in &mut list.units {
        let base = u.base(&folder);
        for p in &mut u.packages {
            if base.join(&p.file) == Path::new(src) {
                p.queue_item = Some(item.to_string());
                p.status = Status::Running;
            }
        }
    }
}

#[derive(Deserialize)]
pub struct PasswordBody {
    password: String,
    /// Save it with the archive passwords too, unless every archive that asks refuses it.
    #[serde(default)]
    remember: bool,
}

/// `POST /api/archive-links/{id}/password {password, remember?}` → the list. For the `.rar`s of the
/// list that ask for one: they go on with it, and ask again when it is not theirs. With `remember`
/// it is saved for other archives too (`/api/archive-passwords`), unless they all refuse it.
pub async fn password(
    State(st): State<AppState>,
    UrlPath(id): UrlPath<String>,
    Json(b): Json<PasswordBody>,
) -> Response {
    let links = Arc::clone(&st.archive_links);
    if b.remember {
        let asking: Vec<PathBuf> = {
            let mut book = links.book();
            let list = book.list(&id);
            list.map_or_else(Vec::new, |l| {
                let asks = l.units.iter().filter(|u| u.status == Status::NeedsPassword);
                asks.filter_map(|u| Some(l.folder.join(u.archive.as_ref()?)))
                    .collect()
            })
        };
        // The answer is the list: a password that was not saved is asked for the next time.
        if !asking.is_empty() {
            let _ = st.archive_passwords.remember(&b.password, asking).await;
        }
    }
    let sealed = links.seal(&b.password);
    let known = each(
        &links,
        &id,
        None,
        |_, _| {},
        |u| {
            if u.status == Status::NeedsPassword {
                u.status = Status::Waiting;
                u.code = None;
            }
        },
        |l| {
            l.sealed_password = sealed;
            l.password = Some(b.password).filter(|p| !p.is_empty());
        },
    );
    if !known {
        return no_such_list();
    }
    links.note(&id, false, "a password was given");
    ArchiveLinks::kick(&st, &id);
    links.save().await;
    answer(&links, &id, StatusCode::OK)
}

#[derive(Default, Deserialize)]
pub struct RemoveBody {
    /// Delete the files it downloaded and unpacked too.
    #[serde(default)]
    files: bool,
}

/// `POST /api/archive-links/{id}/remove {files?}` → `{removed: true, id, folder, files_left}`.
/// Forgets a list nothing works on (else 409 `list_running`). What an unfinished download of it left
/// goes; its finished files stay in `folder`, or are deleted with `files: true` (409 `in_use` while
/// an upload or install still reads one).
pub async fn remove(
    State(st): State<AppState>,
    UrlPath(id): UrlPath<String>,
    bytes: Bytes,
) -> Response {
    let body = match body_of::<RemoveBody>(&bytes) {
        Ok(b) => b,
        Err(r) => return *r,
    };
    let links = Arc::clone(&st.archive_links);
    let busy = || {
        api_err(
            StatusCode::CONFLICT,
            "list_running",
            "this list is being worked on: cancel it first",
        )
    };
    if body.files {
        let paths = {
            let mut book = links.book();
            if book.drivers.contains(&id) {
                return busy();
            }
            let Some(l) = book.list(&id) else {
                return no_such_list();
            };
            let names = l.links.iter().filter_map(|k| k.name.as_ref());
            let mut paths: Vec<PathBuf> = names.map(|n| l.folder.join(n)).collect();
            for u in l.units.iter().filter(|u| u.archive.is_some()) {
                let base = u.base(&l.folder);
                paths.extend(u.files.iter().map(|f| base.join(f)));
            }
            paths
        };
        if in_use(&st, &paths) {
            return api_err(
                StatusCode::CONFLICT,
                "in_use",
                "an upload or install still reads these files",
            );
        }
    }
    let gone = {
        let mut book = links.book();
        let Some(at) = book.lists.iter().position(|l| l.id == id) else {
            return no_such_list();
        };
        if book.drivers.contains(&id) {
            return busy();
        }
        book.lists.remove(at)
    };
    let tag: String = id.chars().take(8).collect();
    ps4upload_core::clog!(Info, "links", "{tag}: removed (its files: {})", body.files);
    let (folder, had) = (gone.folder.clone(), gone.has_files());
    let deleted = forget_files(vec![gone], body.files).await;
    links.save().await;
    Json(json!({
        "removed": true, "id": id, "folder": folder,
        "files_left": had && !(body.files && deleted) && folder.exists(),
    }))
    .into_response()
}

// ─── Bug reports ─────────────────────────────────────────────────────────────

/// The lists a bug report reads: those of the running engine.
static REPORTED: OnceLock<Arc<ArchiveLinks>> = OnceLock::new();

impl ArchiveLinks {
    /// What a bug report shows of the lists: states, counts, the words they failed with, and each
    /// list's last steps. No link, no password, no file name but a package's own; an archive is its
    /// kind.
    fn summary(&self) -> Value {
        const SHOWN: usize = 20;
        let short = |text: &Option<String>| text.as_deref().map(one_line);
        let now = now_ms();
        let book = self.book();
        let lists = book.lists.iter().map(|l| {
            let count = |s: Status| l.links.iter().filter(|k| k.status == s).count();
            let failed: Vec<_> = l.links.iter().filter_map(|k| k.code.clone()).collect();
            let units = l.units.iter().take(SHOWN).map(|u| {
                let packages = u.packages.iter().take(SHOWN).map(|p| {
                    json!({
                        "name": leaf(&p.file), "status": p.status, "kind": p.tier,
                        "parts": p.parts.len(), "on_queue": p.queue_item.is_some(),
                        "code": p.code, "said": short(&p.message), "warned": p.warned,
                    })
                });
                json!({
                    "kind": u.archive.as_deref().map_or("packages", kind_of), "status": u.status,
                    "stage": u.stage, "unpacked": u.unpacked, "checked": u.checked,
                    "code": u.code, "said": short(&u.error), "package_count": u.packages.len(),
                    "packages": packages.collect::<Vec<_>>(),
                })
            });
            let steps = l
                .steps
                .iter()
                .map(|(at, text)| json!({ "ago_s": now.saturating_sub(*at) / 1000, "step": text }));
            let active = l.busy(book.drivers.contains(&l.id));
            json!({
                "id": l.id.chars().take(8).collect::<String>(), "console": l.console,
                "age_s": now.saturating_sub(l.added_at_ms) / 1000, "install": l.install,
                "keep": l.keep, "state": l.state(active, book.waits.contains(&l.id)),
                "code": l.code,
                "links": {
                    "count": l.links.len(), "done": count(Status::Done),
                    "failed": count(Status::Failed), "cancelled": count(Status::Cancelled),
                    "bytes": l.links.iter().map(|k| k.written).sum::<u64>(), "codes": failed,
                },
                "units": units.collect::<Vec<_>>(), "steps": steps.collect::<Vec<_>>(),
            })
        });
        json!({ "lists": lists.collect::<Vec<_>>() })
    }
}

/// The running engine's lists for a bug report ([`ArchiveLinks::summary`]).
pub(crate) fn diag_summary() -> Value {
    REPORTED
        .get()
        .map_or_else(|| json!({ "lists": [] }), |l| l.summary())
}
