//! Cheats switched on and off in the running game, from the cheat files on the PS4 (cheats.rs
//! lists and adds them; cheat_files.rs reads what is in one).
//!
//! * `GET /api/ps4/cheats/status?addr=`: the game that runs, and whether cheats are on.
//! * `GET /api/ps4/cheats/get?addr=&title_id=`: a game's cheats, and which are on.
//! * `POST /api/ps4/cheats/toggle {addr, title_id, id, on}`: one of them on or off, now.
//! * `POST /api/ps4/cheats/engine-set {addr, enabled}`: whether what is on is applied by itself.
//! * `POST /api/ps4/cheats/reload {addr}`: what is on is applied again, now.
//!
//! A cheat is applied only to the game in front on the PS4, only when the file is for the version
//! of the game that is installed, and only where the game holds the bytes the file says it does:
//! the helper checks the game and the bytes again itself (payload/src/cheats_mem.c).
//!
//! What is switched on is kept here, per PS4 and game (`cheats-on.json` in the data folder), and
//! applied again when the game starts: with cheats on and one switched on, the PS4 is asked every
//! [`EVERY`] what runs. A game that closes right after its cheats were applied, twice in a row,
//! has them held back until one of them is switched by hand. Not tested on a PS4 yet.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use ps4upload_ava1::{gen, Client};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::cheat_files::{self, Cheat, Loc};
use crate::cheats::{names_in, parse_name, FORMATS, NEXHEN_CHEATS, ROOT};
use crate::{api_err, ava1_err, missing_addr, need_addr, no_client, AppState};

pub const FILE: &str = "cheats-on.json";

const EVERY: Duration = Duration::from_secs(5);
/// How often what is on is looked at again in a game that goes on running.
const AGAIN: Duration = Duration::from_secs(30);
/// And a PS4 that did not answer.
const AWAY: Duration = Duration::from_secs(60);
/// How long a game may take to load the code a cheat changes.
const LOAD: Duration = Duration::from_secs(90);
/// A game that closes this soon after its cheats were applied may have crashed on them.
const SOON: Duration = Duration::from_secs(25);
const STRIKES: u8 = 2;
/// The helper takes 56 KB in one request.
const BODY_MAX: usize = 55 * 1024;

// ------------------------------------------------------------------ What is kept

/// A cheat that is on: which one of which file. Its name is kept too, so another file under the
/// same name is not taken for it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct On {
    file: String,
    index: usize,
    name: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Console {
    addr: String,
    #[serde(default)]
    enabled: bool,
    /// Game → its cheats that are on.
    #[serde(default)]
    on: BTreeMap<String, Vec<On>>,
    /// Games whose cheats are held back.
    #[serde(default)]
    held: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Stored {
    #[serde(default)]
    consoles: BTreeMap<String, Console>,
}

/// How a cheat that is on went in the game that runs now.
#[derive(Clone, Debug, PartialEq)]
struct How {
    /// "applied" | "waiting" | "failed" | "changed"
    state: &'static str,
    /// Why, for "failed": a reason token.
    reason: String,
}

/// A run of a game.
#[derive(Debug)]
struct Run {
    title: String,
    pid: i64,
    since: Instant,
    looked: Option<Instant>,
    /// When cheats were last written by themselves in this run.
    wrote: Option<Instant>,
    how: HashMap<String, How>,
}

#[derive(Debug, Default)]
struct Watch {
    run: Option<Run>,
    /// Not asked before this.
    wait: Option<Instant>,
    /// Quick closes in a row, and of which game.
    strikes: (String, u8),
}

#[derive(Default)]
pub struct Live {
    file: Option<PathBuf>,
    stored: Mutex<Stored>,
    watch: Mutex<HashMap<String, Watch>>,
    /// One change of a game's cheats at a time, the watcher's and the routes'.
    turn: tokio::sync::Mutex<()>,
}

fn key_of(addr: &str) -> String {
    ps4upload_ava1::client::host_of(addr).to_ascii_lowercase()
}

/// A cheat's id in the API: the file's name and its place in it.
fn id_of(file: &str, index: usize) -> String {
    format!("{file}#{index}")
}

fn parse_id(id: &str) -> Option<(&str, usize)> {
    let (file, n) = id.rsplit_once('#')?;
    Some((file, n.parse().ok()?))
}

impl Live {
    pub fn from_data_dir(dir: Option<&Path>) -> Live {
        let file = dir.map(|d| d.join(FILE));
        let stored = file
            .as_ref()
            .and_then(|f| {
                crate::settings_store::read_or_aside(f, &crate::settings_store::CHEATS_ON)
            })
            .unwrap_or_default();
        Live {
            file,
            stored: Mutex::new(stored),
            ..Live::default()
        }
    }

    fn lock(&self) -> MutexGuard<'_, Stored> {
        self.stored.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn watched(&self) -> MutexGuard<'_, HashMap<String, Watch>> {
        self.watch.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn console(&self, addr: &str) -> Console {
        self.lock()
            .consoles
            .get(&key_of(addr))
            .cloned()
            .unwrap_or_default()
    }

    fn change(&self, addr: &str, f: impl FnOnce(&mut Console)) -> std::io::Result<()> {
        let mut all = self.lock();
        let c = all.consoles.entry(key_of(addr)).or_default();
        c.addr = addr.to_string();
        f(c);
        c.on.retain(|_, l| !l.is_empty());
        let Some(file) = &self.file else {
            return Ok(());
        };
        let bytes = serde_json::to_vec(&*all).unwrap_or_default();
        crate::settings_store::write(file, &crate::settings_store::CHEATS_ON, &bytes)
    }

    /// The PS4 at `from` is at `to` now: what is on goes there (console_move.rs). "moved", "none"
    /// (nothing is on) or "refused": `to` has cheats of its own on.
    pub(crate) fn move_console(&self, from: &str, to: &str) -> std::io::Result<&'static str> {
        let (was, now) = (key_of(from), key_of(to));
        {
            let mut all = self.lock();
            if all.consoles.get(&was).is_none_or(|c| c.on.is_empty()) {
                return Ok("none");
            }
            if all.consoles.get(&now).is_some_and(|c| !c.on.is_empty()) {
                return Ok("refused");
            }
            if let Some(c) = all.consoles.remove(&was) {
                all.consoles.insert(now, c);
            }
        }
        self.watched().remove(&was);
        // (Writes the new address into it, and saves.)
        self.change(to, |_| {})?;
        Ok("moved")
    }

    /// Keeps whether a cheat is on. Switching one by hand also ends a hold.
    fn set_on(&self, addr: &str, title: &str, cheat: On, on: bool) -> std::io::Result<()> {
        self.change(addr, |c| {
            let l = c.on.entry(title.to_string()).or_default();
            l.retain(|o| (o.file.as_str(), o.index) != (cheat.file.as_str(), cheat.index));
            if on {
                l.push(cheat);
                c.enabled = true;
            }
            c.held.retain(|t| t != title);
        })
    }

    /// Nothing is switched or applied while this is held (a cheat file is being removed).
    pub(crate) async fn my_turn(&self) -> tokio::sync::MutexGuard<'_, ()> {
        self.turn.lock().await
    }

    /// The files are gone from the PS4: so are their switches. Those of other files stay.
    pub(crate) fn forget(&self, addr: &str, title: &str, files: &[&str]) -> std::io::Result<()> {
        if !self.console(addr).on.contains_key(title) {
            return Ok(());
        }
        self.change(addr, |c| {
            let Some(l) = c.on.get_mut(title) else { return };
            l.retain(|o| !files.contains(&o.file.as_str()));
            if l.is_empty() {
                c.held.retain(|t| t != title);
            }
        })
    }

    /// What became of a cheat in the run of the game that has `pid`.
    fn note(&self, addr: &str, pid: i64, id: String, how: Option<How>) {
        let mut w = self.watched();
        let Some(run) = w
            .get_mut(&key_of(addr))
            .and_then(|w| w.run.as_mut())
            .filter(|r| r.pid == pid)
        else {
            return;
        };
        match how {
            Some(h) => run.how.insert(id, h),
            None => run.how.remove(&id),
        };
    }

    /// Starts the watcher.
    pub fn start(self: &Arc<Self>, st: AppState) {
        let me = self.clone();
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(EVERY).await;
                me.look(&st).await;
            }
        });
    }

    /// One look at every PS4 that has cheats on.
    async fn look(&self, st: &AppState) {
        let Some(c) = st.client.clone() else { return };
        let due: Vec<Console> = {
            let now = Instant::now();
            let w = self.watched();
            self.lock()
                .consoles
                .iter()
                .filter(|(k, c)| {
                    let waits = w.get(*k).and_then(|w| w.wait).is_some_and(|t| now < t);
                    c.enabled && !c.on.is_empty() && !waits
                })
                .map(|(_, c)| c.clone())
                .collect()
        };
        for con in due {
            self.look_at(st, &c, &con).await;
        }
    }

    async fn look_at(&self, st: &AppState, c: &Client, con: &Console) {
        let key = key_of(&con.addr);
        let game = match game_of(c, &con.addr).await {
            Ok(g) if g.supported => g.running,
            _ => {
                self.watched().entry(key).or_default().wait = Some(Instant::now() + AWAY);
                return;
            }
        };
        if self.another_run(&key, &game) {
            let (addr, title) = (con.addr.clone(), self.watched()[&key].strikes.0.clone());
            ps4upload_core::clog!(
                Warn,
                "cheats",
                "{title} closed right after its cheats were applied, twice: held back"
            );
            let _ = self.change(&addr, |c| {
                if !c.held.contains(&title) {
                    c.held.push(title);
                }
            });
        }
        let Some((title, pid)) = game else { return };
        if self.console(&con.addr).held.contains(&title) {
            return;
        }
        let Some(on) = con.on.get(&title).filter(|l| !l.is_empty()) else {
            return;
        };
        // All of them were tried: the game may have put its own bytes back since.
        let again = {
            let mut w = self.watched();
            let Some(run) = w.get_mut(&key).and_then(|w| w.run.as_mut()) else {
                return;
            };
            let waiting = on.iter().any(|o| {
                run.how
                    .get(&id_of(&o.file, o.index))
                    .is_none_or(|h| h.state == "waiting")
            });
            let on_now = on.iter().any(|o| {
                run.how
                    .get(&id_of(&o.file, o.index))
                    .is_some_and(|h| h.state == "applied")
            });
            let due = waiting || (on_now && run.looked.is_none_or(|t| t.elapsed() >= AGAIN));
            if due {
                run.looked = Some(Instant::now());
            }
            due
        };
        if again {
            self.apply_all(st, c, &con.addr, &title, pid, false).await;
        }
    }

    /// Takes in which game runs now. True when the one that ran is the second in a row to close
    /// right after its cheats were applied.
    fn another_run(&self, key: &str, game: &Option<(String, i64)>) -> bool {
        let mut all = self.watched();
        let w = all.entry(key.to_string()).or_default();
        w.wait = None;
        let same = match (&w.run, game) {
            (Some(r), Some((t, p))) => r.pid == *p && r.title == *t,
            (None, None) => true,
            _ => false,
        };
        if same {
            return false;
        }
        let mut hold = false;
        if let Some(r) = w.run.take() {
            if w.strikes.0 != r.title {
                w.strikes = (r.title.clone(), 0);
            }
            match r.wrote {
                Some(t) if t.elapsed() < SOON => {
                    w.strikes.1 += 1;
                    if w.strikes.1 >= STRIKES {
                        w.strikes.1 = 0;
                        hold = true;
                    }
                }
                Some(_) => w.strikes.1 = 0,
                None => {}
            }
        }
        w.run = game.clone().map(|(title, pid)| Run {
            title,
            pid,
            since: Instant::now(),
            looked: None,
            wrote: None,
            how: HashMap::new(),
        });
        hold
    }

    /// Applies every cheat of the game that is on. `fresh`: also those that failed before.
    async fn apply_all(
        &self,
        st: &AppState,
        c: &Client,
        addr: &str,
        title: &str,
        pid: i64,
        fresh: bool,
    ) {
        let _turn = self.turn.lock().await;
        // Read again in our turn: one may just have been switched off.
        let con = self.console(addr);
        let on = con.on.get(title).cloned().unwrap_or_default();
        let files = match game_files(st, c, addr, title).await {
            Ok(f) => f,
            Err(_) => return,
        };
        for o in &on {
            let id = id_of(&o.file, o.index);
            let before = self
                .watched()
                .get(&key_of(addr))
                .and_then(|w| w.run.as_ref())
                .filter(|r| r.pid == pid)
                .map(|r| (r.how.get(&id).cloned(), r.since.elapsed() < LOAD));
            let (was, loading) = before.unwrap_or((None, false));
            let settled = was
                .as_ref()
                .is_some_and(|h| h.state == "failed" || h.state == "changed");
            if settled && !fresh {
                continue;
            }
            let how = match find(&files, &o.file, o.index).filter(|(_, ch)| ch.name == o.name) {
                None => failed("gone"),
                Some((f, _)) if !f.matches => failed("other_version"),
                Some((_, ch)) => match send(c, addr, title, pid, &ch.bytes, true).await {
                    Ok(n) => {
                        if n > 0 {
                            if let Some(r) = self
                                .watched()
                                .get_mut(&key_of(addr))
                                .and_then(|w| w.run.as_mut())
                            {
                                r.wrote = Some(Instant::now());
                            }
                            ps4upload_core::clog!(Info, "cheats", "{title} {id}: applied");
                        }
                        How {
                            state: "applied",
                            reason: String::new(),
                        }
                    }
                    // Worth another look: it is still loading, or could not be asked.
                    Err(No::Away(_)) => return,
                    Err(No::Said(r)) if r == "no_game" || r == "other_game" => return,
                    Err(No::Said(r)) if loading && (r == "not_ready" || r == "unreadable") => How {
                        state: "waiting",
                        reason: r,
                    },
                    // It was in the game, and now neither it nor the original is there.
                    Err(No::Said(r))
                        if r == "mismatch"
                            && was.as_ref().is_some_and(|h| h.state == "applied") =>
                    {
                        How {
                            state: "changed",
                            reason: r,
                        }
                    }
                    Err(No::Said(r)) => failed(&r),
                },
            };
            if was.as_ref() != Some(&how) && how.state == "failed" {
                ps4upload_core::clog!(Info, "cheats", "{title} {id}: {}", how.reason);
            }
            self.note(addr, pid, id, Some(how));
        }
    }
}

fn failed(reason: &str) -> How {
    How {
        state: "failed",
        reason: reason.to_string(),
    }
}

// ------------------------------------------------------------------ The helper

struct Game {
    supported: bool,
    running: Option<(String, i64)>,
}

async fn helper(
    c: &Client,
    addr: &str,
    method: u16,
    body: &[u8],
) -> Result<Value, ava1::Ava1Error> {
    let r = c
        .call(addr, method, body, ps4upload_ava1::CALL_TIMEOUT)
        .await?;
    Ok(serde_json::from_slice(&r).unwrap_or_default())
}

async fn game_of(c: &Client, addr: &str) -> Result<Game, ava1::Ava1Error> {
    let v = helper(c, addr, gen::METHOD_CHEATS_STATUS, b"{}").await?;
    let title = v["game_title_id"].as_str().unwrap_or_default();
    let running = v["game_running"] == true && crate::games::title_id_ok(title);
    Ok(Game {
        supported: v["ok"] == true && v["supported"] == true,
        running: running.then(|| (title.to_string(), v["game_pid"].as_i64().unwrap_or(0))),
    })
}

enum No {
    /// The helper was not reached, or does not know the call.
    Away(ava1::Ava1Error),
    /// A reason token: the helper's (cheats_mem.h), or "bad_cheat" / "too_big".
    Said(String),
}

/// What the helper takes: `<module>:<offset>:<on>:<off>;...` (`a` for an address).
fn wire(locs: &[Loc]) -> String {
    let hex = |b: &[u8]| b.iter().map(|b| format!("{b:02x}")).collect::<String>();
    locs.iter()
        .map(|l| {
            let m = l.module.map_or("a".to_string(), |m| m.to_string());
            format!("{m}:{:x}:{}:{}", l.offset, hex(&l.on), hex(&l.off))
        })
        .collect::<Vec<_>>()
        .join(";")
}

/// Changes the bytes in the game: how many places changed (0: it was that way already).
async fn send(
    c: &Client,
    addr: &str,
    title: &str,
    pid: i64,
    bytes: &Result<Vec<Loc>, &'static str>,
    on: bool,
) -> Result<u64, No> {
    let Ok(locs) = bytes else {
        return Err(No::Said("bad_cheat".into()));
    };
    let body =
        json!({ "title_id": title, "pid": pid, "on": u8::from(on), "w": wire(locs) }).to_string();
    if body.len() > BODY_MAX {
        return Err(No::Said("too_big".into()));
    }
    let v = helper(c, addr, gen::METHOD_CHEATS_TOGGLE, body.as_bytes())
        .await
        .map_err(No::Away)?;
    if v["ok"] == true {
        return Ok(v["changed"].as_u64().unwrap_or(0));
    }
    let err = v["err"].as_str().unwrap_or("failed");
    Err(No::Said(
        if err == "bad_request" {
            "bad_cheat"
        } else {
            err
        }
        .to_string(),
    ))
}

/// Filler bytes: a code cave, where nothing of the game runs.
fn is_cave(l: &Loc) -> bool {
    l.off.iter().all(|b| *b == 0xcc) || l.off.iter().all(|b| *b == 0)
}

fn overlap(a: &Loc, b: &Loc) -> bool {
    a.module == b.module
        && a.offset < b.offset.saturating_add(b.on.len() as u64)
        && b.offset < a.offset.saturating_add(a.on.len() as u64)
}

/// What turning a cheat off puts back: all but a code cave another cheat that stays on uses too
/// (its jumps would run into the filler).
fn off_locs(locs: &[Loc], others: &[Loc]) -> Vec<Loc> {
    locs.iter()
        .filter(|l| !(is_cave(l) && others.iter().any(|o| overlap(l, o))))
        .cloned()
        .collect()
}

// ------------------------------------------------------------------ The files

struct GameFile {
    name: String,
    version: String,
    /// It is for the version of the game that is installed.
    matches: bool,
    cheats: Result<Vec<Cheat>, &'static str>,
}

fn find<'a>(files: &'a [GameFile], file: &str, index: usize) -> Option<(&'a GameFile, &'a Cheat)> {
    let f = files.iter().find(|f| f.name == file)?;
    Some((f, f.cheats.as_ref().ok()?.get(index)?))
}

async fn read_file(c: &Client, addr: &str, path: &str) -> Result<Vec<u8>, ava1::Ava1Error> {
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
            .await?;
        out.extend_from_slice(&r.data);
        if r.eof != 0 || r.data.is_empty() || out.len() as u64 >= cheat_files::FILE_MAX {
            return Ok(out);
        }
    }
}

/// The game's cheat files on the PS4, read, with the version of the game that is installed.
async fn game_files(
    st: &AppState,
    c: &Client,
    addr: &str,
    title: &str,
) -> Result<Vec<GameFile>, Box<Response>> {
    let games = crate::games::installed(st, c, addr).await?;
    let version = games
        .iter()
        .find(|g| g.title_id == title)
        .map(|g| g.version.clone())
        .unwrap_or_default();
    let mut dirs: Vec<String> = FORMATS
        .iter()
        .map(|f| format!("{ROOT}/cheats/{f}"))
        .collect();
    dirs.push(NEXHEN_CHEATS.to_string());
    let mut out: Vec<GameFile> = Vec::new();
    for dir in dirs {
        let mut names = names_in(c, addr, &dir)
            .await
            .map_err(|e| Box::new(ava1_err(&e)))?;
        names.sort();
        for name in names {
            let Some(p) = parse_name(&name) else { continue };
            let Some(v) = p.version.filter(|_| p.title_id == title) else {
                continue;
            };
            if out.iter().any(|f| f.name == name) {
                continue;
            }
            let data = read_file(c, addr, &format!("{dir}/{name}"))
                .await
                .map_err(|e| Box::new(ava1_err(&e)))?;
            out.push(GameFile {
                name,
                matches: !version.is_empty() && v == version,
                version: v,
                cheats: cheat_files::parse(&p.format, &data),
            });
        }
    }
    Ok(out)
}

/// Whether a cheat of `file` (of any file, for None) is on in the game that runs now. Without its
/// file it could not be taken out of the game any more.
pub(crate) async fn on_in_game(
    st: &AppState,
    c: &Client,
    addr: &str,
    title: &str,
    file: Option<&str>,
) -> Result<bool, Box<Response>> {
    let mut on = st
        .cheats_live
        .console(addr)
        .on
        .remove(title)
        .unwrap_or_default();
    on.retain(|o| file.is_none_or(|f| f == o.file));
    if on.is_empty() {
        return Ok(false);
    }
    let game = game_of(c, addr).await.map_err(|e| Box::new(ava1_err(&e)))?;
    if game.running.is_none_or(|(t, _)| t != title) {
        return Ok(false);
    }
    // One that is not in its file any more shows no switch to turn off.
    let files = game_files(st, c, addr, title).await?;
    Ok(on
        .iter()
        .any(|o| find(&files, &o.file, o.index).is_some_and(|(_, ch)| ch.name == o.name)))
}

// ------------------------------------------------------------------ The routes

#[derive(Deserialize)]
pub struct AddrArg {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
}

#[derive(Deserialize)]
pub struct GetArg {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    title_id: Option<String>,
}

/// `GET /api/ps4/cheats/status?addr=` → `{supported, enabled, game_running, game_title_id,
/// game_pid, held}`: the game in front on the PS4, whether cheats can be switched there, whether
/// what is on is applied by itself (`enabled`), and whether this game's are held back.
pub async fn status(State(st): State<AppState>, Query(q): Query<AddrArg>) -> Response {
    let Some(addr) = need_addr(q.addr) else {
        return missing_addr();
    };
    let Some(c) = st.client.clone() else {
        return no_client();
    };
    let g = match game_of(&c, &addr).await {
        Ok(g) => g,
        Err(e) => return ava1_err(&e),
    };
    let con = st.cheats_live.console(&addr);
    let (title, pid) = g.running.clone().unwrap_or_default();
    Json(json!({
        "supported": g.supported,
        "enabled": con.enabled,
        "game_running": g.running.is_some(),
        "game_title_id": title,
        "game_pid": pid,
        "held": !title.is_empty() && con.held.contains(&title),
    }))
    .into_response()
}

/// `GET /api/ps4/cheats/get?addr=&title_id=` → `{title_id, mods: [{id, file, name, desc, type,
/// on, made_for, other_version, applied?, applied_reason?, error?}], failed: [files]}`: what the
/// game's cheat files hold. `other_version`: for another version than the one installed, so it
/// cannot be switched on; `applied` ("applied", "waiting", "failed", "changed"): how one that is
/// on went in the game that runs; `error`: it cannot be read; `failed`: files that cannot.
pub async fn get(State(st): State<AppState>, Query(q): Query<GetArg>) -> Response {
    let Some(addr) = need_addr(q.addr) else {
        return missing_addr();
    };
    let title = q.title_id.unwrap_or_default();
    if !crate::games::title_id_ok(&title) {
        return bad_title();
    }
    let Some(c) = st.client.clone() else {
        return no_client();
    };
    let files = match game_files(&st, &c, &addr, &title).await {
        Ok(f) => f,
        Err(r) => return *r,
    };
    let on = st
        .cheats_live
        .console(&addr)
        .on
        .remove(&title)
        .unwrap_or_default();
    let how: HashMap<String, How> = st
        .cheats_live
        .watched()
        .get(&key_of(&addr))
        .and_then(|w| w.run.as_ref())
        .filter(|r| r.title == title)
        .map(|r| r.how.clone())
        .unwrap_or_default();
    let mut mods = Vec::new();
    for f in &files {
        for (i, ch) in f.cheats.iter().flatten().enumerate() {
            let id = id_of(&f.name, i);
            let is_on = on
                .iter()
                .any(|o| o.file == f.name && o.index == i && o.name == ch.name);
            let mut m = json!({
                "id": id,
                "file": f.name,
                "name": ch.name,
                "desc": ch.hint,
                "type": if ch.button { "button" } else { "checkbox" },
                "on": is_on,
                "made_for": f.version,
                "other_version": !f.matches,
            });
            if let Err(e) = &ch.bytes {
                m["error"] = json!(e);
            }
            if let Some(h) = how.get(&id).filter(|_| is_on) {
                m["applied"] = json!(h.state);
                if !h.reason.is_empty() {
                    m["applied_reason"] = json!(h.reason);
                }
            }
            mods.push(m);
        }
    }
    let bad: Vec<&str> = files
        .iter()
        .filter(|f| f.cheats.is_err())
        .map(|f| f.name.as_str())
        .collect();
    Json(json!({ "title_id": title, "mods": mods, "failed": bad })).into_response()
}

fn bad_title() -> Response {
    api_err(
        StatusCode::BAD_REQUEST,
        "bad_request",
        "title_id is like CUSA12345",
    )
}

#[derive(Deserialize)]
pub struct ToggleBody {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    title_id: Option<String>,
    /// The cheat, as `cheats/get` names it.
    id: Option<String>,
    #[serde(default = "yes")]
    on: bool,
}

fn yes() -> bool {
    true
}

/// `POST /api/ps4/cheats/toggle {addr, title_id, id, on}` → `{ok:true, changed}`: switches a
/// cheat on or off in the running game. It must be the game in front on the PS4 (409 `no_game` or
/// `other_game`), in the version the cheat is for (409 `other_version`), holding the bytes the
/// cheat expects (409 `mismatch`); then all of it is applied, or nothing is. Off also works for one
/// that has nothing in the game (`changed` 0).
pub async fn toggle(State(st): State<AppState>, Json(b): Json<ToggleBody>) -> Response {
    let Some(addr) = need_addr(b.addr) else {
        return missing_addr();
    };
    let title = b.title_id.unwrap_or_default();
    if !crate::games::title_id_ok(&title) {
        return bad_title();
    }
    let id = b.id.unwrap_or_default();
    let Some((file, index)) = parse_id(&id) else {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "id is a cheat's id, as cheats/get has it",
        );
    };
    // A report has to tell "it was refused" from "it is in the game and does nothing".
    let refused = |why: &str| {
        ps4upload_core::clog!(Info, "cheats", "{title} {id}: not switched, {why}");
        refused(why)
    };
    let Some(c) = st.client.clone() else {
        return no_client();
    };
    let live = st.cheats_live.clone();
    let _turn = live.turn.lock().await;
    let game = match game_of(&c, &addr).await {
        Ok(g) => g,
        Err(e) => return ava1_err(&e),
    };
    if !game.supported {
        return refused("not_supported");
    }
    let pid = match game.running {
        Some((t, pid)) if t == title => pid,
        Some(_) => return refused("other_game"),
        None => return refused("no_game"),
    };
    let files = match game_files(&st, &c, &addr, &title).await {
        Ok(f) => f,
        Err(r) => return *r,
    };
    let Some((f, ch)) = find(&files, file, index) else {
        return api_err(
            StatusCode::NOT_FOUND,
            "not_found",
            "that cheat is not on the PS4 any more",
        );
    };
    let cheat = On {
        file: file.to_string(),
        index,
        name: ch.name.clone(),
    };
    let on = b.on || ch.button;
    let sent = if !f.matches {
        // For another version: nothing of it is in this game, and nothing goes in.
        if on {
            return refused("other_version");
        }
        Ok(0)
    } else if on {
        send(&c, &addr, &title, pid, &ch.bytes, true).await
    } else {
        let others: Vec<Loc> = live
            .console(&addr)
            .on
            .get(&title)
            .into_iter()
            .flatten()
            .filter(|o| (o.file.as_str(), o.index) != (file, index))
            .filter_map(|o| find(&files, &o.file, o.index))
            .filter_map(|(_, ch)| ch.bytes.as_ref().ok())
            .flatten()
            .cloned()
            .collect();
        let locs = ch.bytes.as_ref().map(|l| off_locs(l, &others));
        match locs {
            // All of it is shared with one that stays on, or it cannot be read: not in the game.
            Err(_) => Ok(0),
            Ok(l) if l.is_empty() => Ok(0),
            // One the PS4 can't take can't have gone in either: only its switch goes off.
            Ok(l) => match send(&c, &addr, &title, pid, &Ok(l), false).await {
                Err(No::Said(r)) if r == "bad_cheat" || r == "too_big" => Ok(0),
                r => r,
            },
        }
    };
    let changed = match sent {
        Ok(n) => n,
        Err(No::Away(e)) => return ava1_err(&e),
        Err(No::Said(r)) => return refused(&r),
    };
    let name = if ch.name.is_empty() { &id } else { &ch.name };
    let word = match (ch.button, on) {
        (true, _) => "applied",
        (_, true) => "on",
        _ => "off",
    };
    ps4upload_core::clog!(
        Info,
        "cheats",
        "{title} {id}: {word}, {changed} place(s) changed"
    );
    if !ch.button {
        if let Err(e) = live.set_on(&addr, &title, cheat, on) {
            return api_err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "not_saved",
                format!("It is {word} in the game, but that could not be saved: {e}"),
            );
        }
        let how = on.then(|| How {
            state: "applied",
            reason: String::new(),
        });
        // The watcher may not have seen this run of the game yet.
        live.another_run(&key_of(&addr), &Some((title.clone(), pid)));
        live.note(&addr, pid, id.clone(), how);
    }
    crate::messages::show(&c, &addr, &format!("{name}: {word}")).await;
    Json(json!({ "ok": true, "changed": changed })).into_response()
}

/// Why a cheat was not switched.
fn refused(reason: &str) -> Response {
    let text = match reason {
        "not_supported" => {
            return api_err(
                StatusCode::NOT_IMPLEMENTED,
                "unsupported",
                "Cheats can't be switched on this PS4's system version.",
            )
        }
        "no_game" => "No game is running on the PS4. Start the game, then switch its cheats.",
        "other_game" => "Another game is running on the PS4.",
        "other_version" => "This cheat is for another version of the game.",
        "mismatch" => "This cheat doesn't match the game: nothing was changed.",
        "not_ready" => "The game is still loading. Try again in a moment.",
        "unreadable" => "The PS4 didn't let this part of the game be read: nothing was changed.",
        "write_failed" => "The PS4 didn't take the change: the game is as it was.",
        "write_lost" => {
            "The PS4 took only part of the change, and it could not be undone. Restart the game."
        }
        "too_big" => "This cheat changes too much at once.",
        "bad_cheat" => "This cheat can't be used: something in its file is missing.",
        _ => "The PS4 didn't switch that cheat.",
    };
    api_err(StatusCode::CONFLICT, reason, text)
}

#[derive(Deserialize)]
pub struct EngineBody {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    enabled: Option<bool>,
}

/// `POST /api/ps4/cheats/engine-set {addr, enabled}` → `{ok:true, enabled}`: whether the cheats
/// that are on are applied by themselves when their game starts. Off takes nothing out of a game
/// that runs.
pub async fn engine_set(State(st): State<AppState>, Json(b): Json<EngineBody>) -> Response {
    let Some(addr) = need_addr(b.addr) else {
        return missing_addr();
    };
    let Some(enabled) = b.enabled else {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "enabled is true or false",
        );
    };
    match st.cheats_live.change(&addr, |c| c.enabled = enabled) {
        Ok(()) => Json(json!({ "ok": true, "enabled": enabled })).into_response(),
        Err(e) => api_err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            format!("that could not be saved: {e}"),
        ),
    }
}

/// `POST /api/ps4/cheats/reload {addr}` → `{ok:true, title_id}`: applies the cheats that are on
/// to the running game again, also one that failed before and a game whose cheats are held back.
pub async fn reload(State(st): State<AppState>, Json(b): Json<AddrArg>) -> Response {
    let Some(addr) = need_addr(b.addr) else {
        return missing_addr();
    };
    let Some(c) = st.client.clone() else {
        return no_client();
    };
    let game = match game_of(&c, &addr).await {
        Ok(g) => g,
        Err(e) => return ava1_err(&e),
    };
    if !game.supported {
        return refused("not_supported");
    }
    let Some((title, pid)) = game.running else {
        return refused("no_game");
    };
    let live = st.cheats_live.clone();
    let _ = live.change(&addr, |c| c.held.retain(|t| *t != title));
    live.another_run(&key_of(&addr), &Some((title.clone(), pid)));
    live.apply_all(&st, &c, &addr, &title, pid, true).await;
    Json(json!({ "ok": true, "title_id": title })).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn loc(module: Option<u32>, offset: u64, off: &[u8]) -> Loc {
        Loc {
            module,
            offset,
            on: vec![0x90; off.len()],
            off: off.to_vec(),
        }
    }

    #[test]
    fn what_the_helper_is_sent() {
        let l = [
            loc(Some(0), 0x1a2b, &[0x74, 5]),
            loc(None, 0x40_0000, &[0]),
            loc(Some(3), 1, &[0xcc]),
        ];
        assert_eq!(wire(&l), "0:1a2b:9090:7405;a:400000:90:00;3:1:90:cc");
    }

    #[test]
    fn a_shared_cave_stays_when_one_is_turned_off() {
        let cave = loc(Some(0), 0x100, &[0xcc; 8]);
        let jump = loc(Some(0), 0x10, &[0x74, 5]);
        let mine = [jump.clone(), cave.clone()];
        assert_eq!(off_locs(&mine, &[]).len(), 2);
        assert_eq!(off_locs(&mine, &[loc(Some(0), 0x107, &[0xcc; 4])]), [jump]);
        // Beside it, or in another module: not shared.
        assert_eq!(off_locs(&mine, &[loc(Some(0), 0x108, &[0xcc; 4])]).len(), 2);
        assert_eq!(off_locs(&mine, &[loc(None, 0x100, &[0xcc; 4])]).len(), 2);
    }

    #[test]
    fn ids() {
        assert_eq!(
            parse_id("CUSA00001_01.00.json#12"),
            Some(("CUSA00001_01.00.json", 12))
        );
        for bad in ["", "x", "x#", "x#-1", "x#a"] {
            assert_eq!(parse_id(bad), None, "{bad}");
        }
    }

    #[test]
    fn what_is_on_is_kept() {
        let dir = crate::test_tmp::temp_path(format!("ps4upload-cheats-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let live = Live::from_data_dir(Some(&dir));
        let o = |i| On {
            file: "CUSA00001_01.00.json".into(),
            index: i,
            name: format!("c{i}"),
        };
        live.set_on("10.0.0.2:9130", "CUSA00001", o(0), true)
            .unwrap();
        live.set_on("10.0.0.2", "CUSA00001", o(1), true).unwrap();
        live.set_on("10.0.0.2", "CUSA00001", o(0), false).unwrap();
        live.change("10.0.0.2", |c| c.held.push("CUSA00001".into()))
            .unwrap();
        let c = Live::from_data_dir(Some(&dir)).console("10.0.0.2");
        assert!(c.enabled);
        assert_eq!(c.on["CUSA00001"], [o(1)]);
        assert_eq!(c.held, ["CUSA00001"]);
        // Switching one by hand ends the hold.
        live.set_on("10.0.0.2", "CUSA00001", o(1), false).unwrap();
        let c = live.console("10.0.0.2");
        assert!(c.held.is_empty() && c.on.is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_game_that_closes_on_its_cheats_twice_is_held() {
        let live = Live::default();
        let wrote = |live: &Live| {
            live.watched()
                .get_mut("k")
                .unwrap()
                .run
                .as_mut()
                .unwrap()
                .wrote = Some(Instant::now())
        };
        let game = |pid| Some(("CUSA00001".to_string(), pid));
        assert!(!live.another_run("k", &game(1)));
        wrote(&live);
        assert!(!live.another_run("k", &game(1)), "it still runs");
        assert!(!live.another_run("k", &None), "once may be anything");
        assert!(!live.another_run("k", &game(2)));
        // One that closes with nothing applied says nothing.
        assert!(!live.another_run("k", &None));
        assert!(!live.another_run("k", &game(3)));
        wrote(&live);
        assert!(live.another_run("k", &None), "twice");
        assert_eq!(live.watched()["k"].strikes.0, "CUSA00001");
    }
}
