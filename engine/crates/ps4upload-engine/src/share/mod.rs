//! Share: saves, screenshots and clips, cheats and a note, sent to a friend. The sender picks what
//! to share and gets a link (and its QR code); the friend opens it in PS4Upload, sees what is
//! offered and accepts some of it; the sender is asked, "<name> asks for: …", and allows or
//! declines; only then do the files go, straight from one computer to the other.
//!
//! **What can be shared**: one user's saves of a game (the PS4's own encrypted image and key, as
//! `saves/backup` copies them), captures, cheat and patch files, a note. Never a game, an app or
//! a package: no kind of item holds one ([`manifest::ItemKind::takes`], asked on both sides).
//!
//! **The connection**: the link names a room on the signalling hub, the sender's DTLS
//! fingerprint, the hub, and the sender's page on the home network as a hint (only when this
//! engine listens there). No secret: the room only lets someone ask. The hub introduces the two
//! sides (join_net/hub.rs, a room of [`Kind::Share`]); the data goes over a WebRTC data channel
//! labelled `"share"`, DTLS-encrypted, ICE choosing the home network, then Tailscale, then the
//! internet. With the hub out of reach the sender's own engine introduces a receiver on the same
//! network (the LAN hint, `/api/join/signal`); the fingerprint is checked there too, and the home
//! network's own link names it as well. `/api/share/ws` is the browser page's, and an app's from
//! before 0.0.36. [`wire`] has the messages; [`client`] the receiving side's connection.
//!
//! **What the friend can read**: only the files on the lists of the items they accepted, by
//! item id and path, each checked again when served ([`manifest`]).
//!
//! **What a friend can write**: only into a new folder on this computer, after the owner accepts.
//! Nothing reaches a PS4 until the owner then asks for it, item by item ([`apply`]).
//!
//! **The link's life** ([`machine`]): it expires (24 h by default, 1 min to 7 days) and is one-use
//! by default (the first Allow uses it up; an allowed friend can still reconnect with the token
//! the Allow gave and carry on where the files stopped). Cancel stops everything at once.
//!
//! **Routes** (this computer only, but `/share` and `/api/share/ws`):
//! * `POST /api/share` make a share; `GET /api/share` shares, receives and history;
//!   `GET /api/share/{id}`; `POST /api/share/{id}/decide {request, allow}`;
//!   `DELETE /api/share/{id}` cancels.
//! * `POST /api/share/receive {link, name}` opens a link; `GET /api/share/receive/{id}`;
//!   `POST /api/share/receive/{id}/accept {items, dest?}`; `DELETE /api/share/receive/{id}`;
//!   `POST /api/share/receive/{id}/use-save {addr, user, item}`;
//!   `POST /api/share/receive/{id}/use-cheats {addr, item}`;
//!   `GET /api/share/receive/{id}/data/{item}` a note's text, or a game's controls.
//!
//! **Diagnostics**: what is shown is in memory and read when asked; one log line per share
//! event (category `together`), nothing periodic, nothing on the hub. History is a small file.
//!
//! None of this was tried on a PS4 yet.

pub(crate) mod apply;
pub(crate) mod build;
pub(crate) mod client;
pub(crate) mod machine;
pub(crate) mod manifest;
pub(crate) mod wire;

#[cfg(test)]
mod tests;

use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::extract::ws::WebSocketUpgrade;
use axum::extract::{ConnectInfo, Path as AxPath, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::sync::{mpsc, watch};

use crate::join_net::Kind;
use crate::AppState;
use build::build_all;
use machine::{Machine, ReqState, ShareState};
use manifest::{Item, ItemKind};
use wire::{RxCmd, RxEnd, RxShared};

/// How long a link works unless the sender chooses.
pub(crate) const DEFAULT_TTL: Duration = Duration::from_secs(24 * 3600);
const MIN_TTL: Duration = Duration::from_secs(60);
const MAX_TTL: Duration = Duration::from_secs(7 * 24 * 3600);
/// Shares kept at once (ended ones go first).
const MAX_SHARES: usize = 32;
/// Receives kept at once.
const MAX_RECEIVES: usize = 16;
/// History entries kept.
const HISTORY_MAX: usize = 100;
/// Reconnects a receive makes after its connection dropped mid-way.
const RECONNECTS: u32 = 3;
/// One try at connecting, every step of it: whatever the hub a link names keeps saying.
const CONNECT_MAX: Duration = Duration::from_secs(120);
const NOTE_MAX: usize = 2000;

fn bad(code: StatusCode, err: impl Into<String>) -> Response {
    (code, Json(json!({"error": err.into()}))).into_response()
}

fn now_ms() -> u64 {
    wire::now_ms()
}

fn event(v: Value) {
    crate::events::bus().publish("share", None, v.to_string());
}

// ── The sending side's shares ───────────────────────────────────────────────────────────────────

pub(crate) struct Entry {
    pub id: String,
    pub from: String,
    pub title: String,
    pub title_id: Option<String>,
    pub created_ms: u64,
    pub items: Arc<Vec<Item>>,
    pub m: Machine,
    /// The room on the hub (None when invites work only on the home network, or no hub).
    room: Option<crate::join_net::hub::Room>,
    /// Internet invites were turned off since: the room leaves the hub, and only the home
    /// network's link still works.
    net_off: Arc<AtomicBool>,
    /// The room's name when there is no hub room.
    lan_room: String,
    /// The engine's page on the home network (`http://192.168.1.10:19310/share`).
    lan: Option<String>,
    /// Files made for the share (a save's zip), gone when it ends.
    staging: Option<PathBuf>,
    changed: watch::Sender<u64>,
    /// When each request started sending, for the activity and the history.
    started: Vec<(u64, u64)>,
    /// Requests whose ending went into the history.
    recorded: Vec<u64>,
}

impl Entry {
    fn room_id(&self) -> String {
        self.room
            .as_ref()
            .map(|r| r.id())
            .unwrap_or_else(|| self.lan_room.clone())
    }

    fn leave_internet(&mut self) {
        self.net_off.store(true, Ordering::Relaxed);
        self.bump();
    }

    fn bump(&self) {
        self.changed.send_modify(|n| *n += 1);
    }

    /// The link, and the home network's.
    fn links(&self) -> (Option<String>, Option<String>, &'static str) {
        let room = self.room_id();
        let fp = crate::join_net::fingerprint();
        let lan_link = self.lan.as_ref().map(|l| match &fp {
            Some(fp) => format!("{l}#room={room}&fp={fp}"),
            None => format!("{l}#room={room}"),
        });
        let net = self.room.as_ref().and_then(|r| {
            if r.offline() || self.net_off.load(Ordering::Relaxed) {
                return None;
            }
            let fp = fp.as_ref()?;
            let hub = crate::join_net::hub_host(r.url())?;
            let mut s = format!(
                "{}#room={room}&fp={fp}&hub={hub}",
                crate::join_net::Kind::Share.page()
            );
            if let Some(l) = &self.lan {
                s.push_str("&lan=");
                s.push_str(&crate::join_net::pct(l));
            }
            Some(s)
        });
        let works = if net.is_some() { "anywhere" } else { "wifi" };
        (net.or(lan_link.clone()), lan_link, works)
    }

    fn json(&mut self, now: Instant) -> Value {
        let state = self.m.tick(now);
        let (url, lan_url, works) = self.links();
        let names = |wants: &[String]| -> Vec<String> {
            wants
                .iter()
                .filter_map(|w| {
                    self.items
                        .iter()
                        .find(|i| &i.id == w)
                        .map(|i| i.name.clone())
                })
                .collect()
        };
        let requests: Vec<Value> = self
            .m
            .requests
            .iter()
            .map(|r| {
                json!({
                    "request": r.rid,
                    "name": r.name,
                    "wants": r.wants,
                    "wants_names": names(&r.wants),
                    "state": r.state.word(),
                    "bytes_done": r.bytes_done,
                    "bytes_total": r.bytes_total,
                    "why": r.why,
                    "asked_s_ago": now.saturating_duration_since(r.asked_at).as_secs(),
                })
            })
            .collect();
        json!({
            "id": self.id,
            "state": state.word(),
            "from": self.from,
            "title": self.title,
            "title_id": self.title_id,
            "one_use": self.m.one_use,
            "created_ms": self.created_ms,
            "expires_in_s": self.m.expires_at.saturating_duration_since(now).as_secs(),
            "url": url,
            "lan_url": lan_url,
            // "anywhere": the internet link (it works on the same Wi-Fi too); "wifi": the home
            // network's link only (invites work only on the Wi-Fi, or the hub can't be reached).
            "works": works,
            "room": self.room_id(),
            "hub_state": self.room.as_ref().map(|r| r.json("", None, None)["state"].clone()),
            "items": self.items.iter().map(|i| i.listing()).collect::<Vec<_>>(),
            "requests": requests,
        })
    }

    fn offer(&mut self, now: Instant) -> Value {
        json!({
            "from": self.from,
            "title": self.title,
            "title_id": self.title_id,
            "app": "ps4upload",
            "items": self.items.iter().map(|i| i.listing()).collect::<Vec<_>>(),
            "expires_in_s": self.m.expires_at.saturating_duration_since(now).as_secs(),
            "one_use": self.m.one_use,
        })
    }
}

static SHARES: Mutex<Vec<Entry>> = Mutex::new(Vec::new());

fn with_shares<R>(f: impl FnOnce(&mut Vec<Entry>) -> R) -> R {
    f(&mut SHARES.lock().unwrap_or_else(|e| e.into_inner()))
}

fn with_share<R>(id: &str, f: impl FnOnce(&mut Entry) -> R) -> Option<R> {
    with_shares(|v| v.iter_mut().find(|e| e.id == id).map(f))
}

/// Records the endings of `id`'s requests (history, activity, a log line) once each, and lets
/// the share's files and hub room go when nothing more can happen.
fn settle(id: &str) {
    /// An ending to record: the friend, the items' names, the state.
    type Ending = (String, Vec<String>, ReqState);
    let now = Instant::now();
    let mut ended: Vec<Ending> = Vec::new();
    let mut gone_staging = None;
    with_share(id, |e| {
        let items = e.items.clone();
        for r in &e.m.requests {
            if !r.state.ended() || e.recorded.contains(&r.rid) {
                continue;
            }
            e.recorded.push(r.rid);
            let names = r
                .wants
                .iter()
                .filter_map(|w| items.iter().find(|i| &i.id == w).map(|i| i.name.clone()))
                .collect();
            let started = e.started.iter().any(|(rid, _)| *rid == r.rid);
            if started || r.state == ReqState::Declined {
                ended.push((r.name.clone(), names, r.state));
            }
        }
        if e.m.finished(now) {
            e.room = None;
            gone_staging = e.staging.take();
        }
    });
    for (name, names, state) in ended {
        history_add(json!({
            "at_ms": now_ms(),
            "dir": "sent",
            "name": name,
            "items": names,
            "state": state.word(),
        }));
    }
    if let Some(dir) = gone_staging {
        remove_staging(&dir);
    }
}

/// Removes a share's own folder of made files (only below the engine's `shares` folder).
fn remove_staging(dir: &Path) {
    let Some(base) = shares_dir() else { return };
    if dir.starts_with(&base) && dir != base {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// How old a folder in `shares` is before the start sweep takes it: no share lives past
/// [`MAX_TTL`], so one a day older belongs to no engine.
const LEFT_SHARE_AGE: Duration = Duration::from_secs(MAX_TTL.as_secs() + 24 * 3600);

/// Removes what an earlier run left in the engine's `shares` folder: a share is kept in memory
/// only, so after a restart nothing knows the files made for it (a save's zip), and nothing
/// would remove them. By age, not "from before this start": another engine may be running on
/// the same data folder (the app's and one started by hand), and its shares are live.
pub(crate) fn sweep_left_shares() {
    if let Some(base) = shares_dir() {
        crate::sources::fetch::sweep_staging(&base, LEFT_SHARE_AGE, &|_| false);
    }
}

fn shares_dir() -> Option<PathBuf> {
    #[cfg(test)]
    let dir = Some(crate::test_tmp::temp_path(format!(
        "ps4u-shares-{}",
        std::process::id()
    )));
    #[cfg(not(test))]
    let dir = ps4upload_core::state_dir::state_dir().map(|d| d.join("shares"));
    dir
}

/// Internet invites were turned off ("Invites work: Only on my Wi-Fi"): the links made before
/// stop working over the internet too. A friend already receiving carries on.
pub(crate) fn internet_off() {
    // The tests' shares are other tests' own.
    if !cfg!(test) {
        with_shares(|v| v.iter_mut().for_each(Entry::leave_internet));
    }
}

/// `room` is a share's here that still takes friends (`/api/join/signal`, on the home network).
pub(crate) fn signals(room: &str) -> bool {
    let now = Instant::now();
    with_shares(|v| {
        v.iter_mut().any(|e| {
            e.room_id() == room && matches!(e.m.tick(now), ShareState::Open | ShareState::Used)
        })
    })
}

/// The registry the sending sessions use.
pub(crate) struct Registry;

impl wire::Shares for Registry {
    fn find(&self, room: &str) -> Option<String> {
        with_shares(|v| v.iter().find(|e| e.room_id() == room).map(|e| e.id.clone()))
    }
    fn hello(&self, id: &str) -> Result<Value, &'static str> {
        let now = Instant::now();
        with_share(id, |e| {
            e.m.hello(now)?;
            Ok(e.offer(now))
        })
        .unwrap_or(Err("no_share"))
    }
    fn ask(&self, id: &str, name: &str, wants: &[String]) -> Result<(u64, u64), &'static str> {
        let r = with_share(id, |e| {
            let rid = e.m.ask(Instant::now(), name, wants)?;
            let session = e.m.request(rid).map_or(0, |r| r.session);
            e.bump();
            let names: Vec<String> = wants
                .iter()
                .filter_map(|w| e.items.iter().find(|i| &i.id == w).map(|i| i.name.clone()))
                .collect();
            Ok((rid, session, names))
        })
        .unwrap_or(Err("no_share"));
        if let Ok((rid, _, names)) = &r {
            crate::log_at!(
                Info,
                "together",
                "share {id}: a friend asks for {} item(s)",
                names.len()
            );
            event(
                json!({"share": id, "event": "asked", "request": rid, "name": name, "wants": names}),
            );
        }
        r.map(|x| (x.0, x.1))
    }
    fn resume(&self, id: &str, token: &str) -> Result<(u64, u64), &'static str> {
        let r = with_share(id, |e| e.m.resume(Instant::now(), token)).unwrap_or(Err("no_share"));
        if r.is_ok() {
            crate::log_at!(Info, "together", "share {id}: a friend carries on");
        }
        r
    }
    fn state(&self, id: &str, rid: u64) -> Option<(ReqState, Option<String>)> {
        with_share(id, |e| {
            e.m.tick(Instant::now());
            e.m.request(rid).map(|r| (r.state, r.token.clone()))
        })
        .flatten()
    }
    fn current(&self, id: &str, rid: u64, session: u64) -> bool {
        with_share(id, |e| e.m.current(rid, session)).unwrap_or(false)
    }
    async fn changed(&self, id: &str) {
        let rx = with_share(id, |e| e.changed.subscribe());
        match rx {
            Some(mut rx) => {
                let _ = tokio::time::timeout(Duration::from_secs(1), rx.changed()).await;
            }
            None => tokio::time::sleep(Duration::from_secs(1)).await,
        }
    }
    fn items(&self, id: &str, rid: u64) -> Option<(Arc<Vec<Item>>, Vec<String>)> {
        with_share(id, |e| {
            e.m.request(rid).map(|r| (e.items.clone(), r.wants.clone()))
        })
        .flatten()
    }
    fn sending(&self, id: &str, rid: u64, session: u64, total: u64) -> Result<(), &'static str> {
        let r = with_share(id, |e| {
            e.m.sending(rid, session, total)?;
            if !e.started.iter().any(|(r, _)| *r == rid) {
                e.started.push((rid, now_ms()));
            }
            e.bump();
            Ok(())
        })
        .unwrap_or(Err("no_share"));
        if r.is_ok() {
            crate::log_at!(Info, "together", "share {id}: sending to a friend");
            event(json!({"share": id, "event": "sending", "request": rid}));
        }
        r
    }
    fn progress(&self, id: &str, rid: u64, session: u64, done: u64) {
        with_share(id, |e| e.m.progress(rid, session, done));
    }
    fn done(&self, id: &str, rid: u64, session: u64) {
        let ok = with_share(id, |e| {
            let r = e.m.done(rid, session);
            e.bump();
            r.is_ok()
        });
        if ok == Some(true) {
            crate::log_at!(Info, "together", "share {id}: the friend has everything");
            event(json!({"share": id, "event": "done", "request": rid}));
        }
        settle(id);
    }
    fn refused(&self, id: &str, rid: u64, why: &str) -> bool {
        let Some((line, over)) = with_share(id, |e| e.m.refused(rid, Instant::now())).flatten()
        else {
            return true;
        };
        if let Some(n) = line {
            crate::log_at!(
                Info,
                "together",
                "share {id}: request {rid} asked for what it can't have ({why}): {n} time(s) since \
                 the last line"
            );
        }
        over
    }
    fn gone(&self, id: &str, rid: u64, session: u64, cancelled: bool, why: &str) {
        // A connection a resume replaced: the newer one carries the request, so this says nothing.
        let current = with_share(id, |e| {
            let current = e.m.current(rid, session);
            if current {
                e.m.gone(rid, session, cancelled, Some(why));
                e.bump();
            }
            current
        });
        if current == Some(false) {
            return;
        }
        crate::log_at!(
            Info,
            "together",
            "share {id}: the friend's connection ended ({why})"
        );
        event(json!({"share": id, "event": "gone", "request": rid, "why": why}));
        settle(id);
    }
    fn path(&self, id: &str, _rid: u64, path: Option<&'static str>) {
        if let Some(p) = path {
            crate::log_at!(Info, "together", "share {id}: connected over {p}");
        }
    }
}

/// A receiver's data channel (rtc.rs, a room of [`Kind::Share`]). One introduced on the home
/// network has a room of its own there: its hello names the share's.
pub(crate) async fn rtc_session(socket: crate::join_net::RtcSocket, _ip: IpAddr, room: String) {
    let room = (!crate::join_net::local_signal::is_home_room(&room)).then_some(room);
    wire::sender_session(socket, Arc::new(Registry), room).await;
}

// ── Making a share ──────────────────────────────────────────────────────────────────────────────

/// One thing to share, as the app's page names it.
#[derive(Debug, Clone, Deserialize)]
pub struct ShareItemSpec {
    /// `save`, `media` (screenshots and clips), `cheats`, `controls` or `note`.
    pub kind: ItemKind,
    /// The PS4 it is on (a save, captures, cheat files).
    #[serde(default, alias = "addr", alias = "host")]
    pub console: Option<String>,
    /// Captures or cheat files: on the PS4 when `console` is given (a cheat file may be named
    /// alone, as `/api/ps4/cheats` lists it), else on this computer, all in one folder.
    #[serde(default)]
    pub paths: Vec<String>,
    /// A save's game, when it is not the share's own.
    #[serde(default)]
    pub title_id: Option<String>,
    /// A save's user on that PS4 (the 8 hex digits of `/api/ps4/saves`).
    #[serde(default)]
    pub user: Option<String>,
    /// What the friend sees (the engine names it when left out).
    #[serde(default)]
    pub name: Option<String>,
    /// A note's text.
    #[serde(default)]
    pub text: Option<String>,
    /// A game's controls, as the app keeps them.
    #[serde(default)]
    pub data: Option<Value>,
}

#[derive(Debug, Deserialize)]
pub struct ShareCreateBody {
    /// The sender's name as the friend sees it.
    #[serde(default)]
    pub from: Option<String>,
    /// The game or app the share is about.
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub title_id: Option<String>,
    /// Seconds the link works (default 24 h; 60 s to 7 days).
    #[serde(default)]
    pub expires_in_s: Option<u64>,
    /// One friend only (default true).
    #[serde(default)]
    pub one_use: Option<bool>,
    pub items: Vec<ShareItemSpec>,
}

/// This engine listens on this computer only: no link may point a friend's device at it.
static LOOPBACK_ONLY: AtomicBool = AtomicBool::new(false);

/// Where the engine listens, for the links' home-network hint.
pub(crate) fn set_listen(at: std::net::SocketAddr) {
    if !cfg!(test) {
        LOOPBACK_ONLY.store(at.ip().is_loopback(), Ordering::Relaxed);
    }
}

/// The home network's page of this engine, for the link's hint.
fn lan_page(headers: &HeaderMap) -> Option<String> {
    if LOOPBACK_ONLY.load(Ordering::Relaxed) {
        return None;
    }
    let port = crate::pad_link::lan_port(headers);
    let ip = crate::pad_link::reach_ips(None).0.into_iter().next()?;
    Some(format!(
        "{}{}/share",
        crate::pad_link::ip_base(ip, port),
        crate::room_env::base_path()
    ))
}

/// Puts a made share in the registry and opens its room. The share's view.
pub(crate) fn register(
    b: &ShareCreateBody,
    items: Vec<Item>,
    staging: Option<PathBuf>,
    lan: Option<String>,
    hub: Option<String>,
) -> Result<Value, &'static str> {
    let id = crate::join_net::random_b64(9).ok_or("no_random")?;
    let lan_room = crate::join_net::random_b64(16).ok_or("no_random")?;
    let ttl = b
        .expires_in_s
        .map(Duration::from_secs)
        .unwrap_or(DEFAULT_TTL)
        .clamp(MIN_TTL, MAX_TTL);
    let now = Instant::now();
    let item_ids = items.iter().map(|i| i.id.clone()).collect();
    let net_off = Arc::new(AtomicBool::new(false));
    let room = if let Some(hub) = hub {
        let (sid, off) = (id.clone(), net_off.clone());
        crate::join_net::hub::Room::start(
            Kind::Share,
            Box::new(move || {
                !off.load(Ordering::Relaxed)
                    && with_share(&sid, |e| {
                        matches!(
                            e.m.tick(Instant::now()),
                            ShareState::Open | ShareState::Used
                        )
                    })
                    // Not in the registry yet (the room starts first): wanted. Once the share is
                    // gone, its room went with it.
                    .unwrap_or(true)
            }),
            hub,
        )
    } else {
        None
    };
    let from = wire::shown(b.from.as_deref().unwrap_or(""), 40);
    let mut e = Entry {
        id: id.clone(),
        from: if from.is_empty() {
            "A friend".into()
        } else {
            from
        },
        title: wire::shown(b.title.as_deref().unwrap_or(""), 120),
        title_id: b.title_id.clone().filter(|t| crate::games::title_id_ok(t)),
        created_ms: now_ms(),
        items: Arc::new(items),
        m: Machine::new(now, ttl, b.one_use.unwrap_or(true), item_ids),
        room,
        net_off,
        lan_room,
        lan,
        staging,
        changed: watch::channel(0).0,
        started: Vec::new(),
        recorded: Vec::new(),
    };
    let view = e.json(now);
    let dropped = with_shares(|v| {
        let mut dropped = Vec::new();
        while v.len() >= MAX_SHARES {
            let i = v.iter_mut().position(|x| x.m.finished(now)).unwrap_or(0);
            let mut x = v.remove(i);
            x.m.cancel();
            dropped.extend(x.staging.take());
        }
        v.push(e);
        dropped
    });
    for d in dropped {
        remove_staging(&d);
    }
    // At its time, the link stops (one task, not a timer that ticks).
    let sid = id.clone();
    tokio::spawn(async move {
        tokio::time::sleep(ttl).await;
        with_share(&sid, |e| {
            e.m.tick(Instant::now());
            e.bump();
        });
        settle(&sid);
    });
    crate::log_at!(
        Info,
        "together",
        "share {id}: made ({} item(s), {} h, one use: {})",
        view["items"].as_array().map_or(0, |a| a.len()),
        ttl.as_secs() / 3600,
        b.one_use.unwrap_or(true)
    );
    event(json!({"share": id, "event": "made"}));
    Ok(view)
}

/// `POST /api/share {from?, title?, title_id?, expires_in_s?, one_use?, items}`: makes a share
/// and its link.
pub async fn create(
    State(st): State<AppState>,
    headers: HeaderMap,
    Json(b): Json<ShareCreateBody>,
) -> Response {
    if b.items.is_empty() {
        return bad(StatusCode::BAD_REQUEST, "choose something to share");
    }
    let lan = lan_page(&headers);
    let settings = crate::join::settings();
    let hub = settings.internet_invites.then_some(settings.hub_url);
    if lan.is_none() && hub.is_none() {
        return crate::api_err(
            StatusCode::CONFLICT,
            "no_way",
            "internet invites are off and this engine is not reachable on your Wi-Fi: turn \
             internet invites on in Play Together's settings",
        );
    }
    let Some(base) = shares_dir() else {
        return bad(StatusCode::INTERNAL_SERVER_ERROR, "no data folder");
    };
    let Some(sub) = crate::join_net::random_b64(9) else {
        return bad(StatusCode::INTERNAL_SERVER_ERROR, "no_random");
    };
    let staging = base.join(sub);
    let items = match build_all(st.client.as_ref(), &b, &staging).await {
        Ok(items) => items,
        Err((i, why)) => {
            remove_staging(&staging);
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({"error": why, "reason": "bad_item", "item": i})),
            )
                .into_response();
        }
    };
    let staging = staging.exists().then_some(staging);
    match register(&b, items, staging.clone(), lan, hub) {
        Ok(v) => Json(v).into_response(),
        Err(e) => {
            if let Some(s) = staging {
                remove_staging(&s);
            }
            bad(StatusCode::INTERNAL_SERVER_ERROR, e)
        }
    }
}

#[derive(Deserialize)]
pub struct ShareDecideBody {
    pub request: u64,
    pub allow: bool,
}

/// `POST /api/share/{id}/decide {request, allow}`: the sender's Allow or Decline.
pub async fn decide(AxPath(id): AxPath<String>, Json(b): Json<ShareDecideBody>) -> Response {
    let token = crate::join_net::random_b64(24).unwrap_or_default();
    if token.is_empty() {
        return bad(StatusCode::INTERNAL_SERVER_ERROR, "no_random");
    }
    let r = with_share(&id, |e| {
        let r = e.m.decide(Instant::now(), b.request, b.allow, token);
        e.bump();
        r.map(|s| (s, e.json(Instant::now())))
    });
    match r {
        None => bad(StatusCode::NOT_FOUND, "no such share"),
        Some(Err(why)) => bad(StatusCode::CONFLICT, why),
        Some(Ok((s, view))) => {
            crate::log_at!(
                Info,
                "together",
                "share {id}: {}",
                if b.allow { "allowed" } else { "declined" }
            );
            event(json!({"share": id, "event": s.word(), "request": b.request}));
            settle(&id);
            Json(view).into_response()
        }
    }
}

/// `DELETE /api/share/{id}`: cancels the share; its link stops and every transfer ends.
pub async fn cancel(AxPath(id): AxPath<String>) -> Response {
    let r = with_share(&id, |e| {
        e.m.cancel();
        e.bump();
        e.json(Instant::now())
    });
    match r {
        None => bad(StatusCode::NOT_FOUND, "no such share"),
        Some(view) => {
            crate::log_at!(Info, "together", "share {id}: cancelled");
            event(json!({"share": id, "event": "cancelled"}));
            settle(&id);
            Json(view).into_response()
        }
    }
}

/// `GET /api/share/{id}`: one share, as `GET /api/share` lists it.
pub async fn get_one(AxPath(id): AxPath<String>) -> Response {
    match with_share(&id, |e| e.json(Instant::now())) {
        Some(v) => Json(v).into_response(),
        None => bad(StatusCode::NOT_FOUND, "no such share"),
    }
}

/// `GET /api/share`: the shares, the receives, and the history.
pub async fn list() -> Response {
    let now = Instant::now();
    let shares: Vec<Value> = with_shares(|v| v.iter_mut().map(|e| e.json(now)).collect());
    let receives: Vec<Value> = with_rx(|v| v.iter().map(Rx::json).collect());
    Json(json!({
        "shares": shares,
        "receives": receives,
        "history": history_read(),
    }))
    .into_response()
}

/// `GET /api/share/ws`: a receiver on the home network (reached from the LAN; the session checks
/// the room itself, and the sender still allows).
pub async fn ws(
    upgrade: WebSocketUpgrade,
    ConnectInfo(peer): ConnectInfo<std::net::SocketAddr>,
) -> Response {
    if let Some(r) = crate::public_limit::GUEST_WS.gate(peer.ip()) {
        return r;
    }
    if !crate::join::connect_allowed(peer.ip(), Instant::now()) {
        return crate::public_limit::slow_down(20);
    }
    upgrade
        .max_message_size(wire::TEXT_MAX)
        .max_frame_size(wire::TEXT_MAX)
        .on_upgrade(move |s| wire::sender_session(s, Arc::new(Registry), None))
}

/// `GET /share`: the page a browser on the home network opens a link with (downloads only).
pub async fn page() -> impl IntoResponse {
    Html(include_str!("share_page.html"))
}

// ── History ─────────────────────────────────────────────────────────────────────────────────────

fn history_path() -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    ps4upload_core::state_dir::state_dir().map(|d| d.join("share-history.json"))
}

static HISTORY_MEM: Mutex<Vec<Value>> = Mutex::new(Vec::new());

fn history_read() -> Vec<Value> {
    match history_path() {
        Some(p) => std::fs::read(&p)
            .ok()
            .and_then(|b| serde_json::from_slice::<Vec<Value>>(&b).ok())
            .unwrap_or_default(),
        None => HISTORY_MEM
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone(),
    }
}

fn history_add(v: Value) {
    static LOCK: Mutex<()> = Mutex::new(());
    let _one = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = history_read();
    h.insert(0, v);
    h.truncate(HISTORY_MAX);
    match history_path() {
        Some(p) => {
            if let Some(d) = p.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            let tmp = p.with_extension("json.tmp");
            if std::fs::write(&tmp, serde_json::to_vec(&h).unwrap_or_default()).is_ok() {
                let _ = std::fs::rename(&tmp, &p);
            }
        }
        None => *HISTORY_MEM.lock().unwrap_or_else(|e| e.into_inner()) = h,
    }
}

// ── The receiving side ──────────────────────────────────────────────────────────────────────────

struct Rx {
    id: String,
    sh: Arc<Mutex<RxShared>>,
    cmd: mpsc::UnboundedSender<RxCmd>,
    started_ms: u64,
    recorded: bool,
}

impl Rx {
    fn json(&self) -> Value {
        let s = self.sh.lock().unwrap_or_else(|e| e.into_inner());
        json!({
            "id": self.id,
            "state": s.state,
            "from": s.from,
            "title": s.title,
            "title_id": s.title_id,
            "items": s.items,
            "accepted": s.accepted,
            "expires_in_s": s.expires_in_s,
            "bytes_done": s.bytes_done,
            "bytes_total": s.bytes_total,
            "error": s.error,
            "reason": s.reason,
            "path": s.path,
            "dest": s.dest,
            "received": s.received.iter().map(|(id, p)| {
                let item = s.items.iter().find(|i| &i.id == id);
                json!({
                    "item": id,
                    "kind": item.map(|i| i.kind.clone()),
                    "title_id": item.and_then(|i| i.title_id.clone()),
                    "path": p,
                })
            }).collect::<Vec<_>>(),
            "started_ms": self.started_ms,
        })
    }
}

static RECEIVES: Mutex<Vec<Rx>> = Mutex::new(Vec::new());

fn with_rx<R>(f: impl FnOnce(&mut Vec<Rx>) -> R) -> R {
    f(&mut RECEIVES.lock().unwrap_or_else(|e| e.into_inner()))
}

/// Where received things go unless the person chose: a folder in Downloads, else (no Downloads
/// folder: a container, a phone) the engine's own `received` folder.
fn default_dest() -> Option<PathBuf> {
    dirs::download_dir()
        .filter(|d| d.is_dir())
        .map(|d| d.join("PS4Upload").join("Received"))
        .or_else(|| ps4upload_core::state_dir::state_dir().map(|d| d.join("received")))
}

/// Opens a link: connects (the hub, or the sender's engine on the home network, introduces the two;
/// then a direct channel) and follows the transfer to its end, connecting again with the token when it drops mid-way.
async fn run_receive(
    link: client::ShareLink,
    name: String,
    sh: Arc<Mutex<RxShared>>,
    mut cmds: mpsc::UnboundedReceiver<RxCmd>,
    rx_id: String,
) {
    let mut tries = 0u32;
    loop {
        let conn = tokio::select! {
            r = tokio::time::timeout(CONNECT_MAX, connect_any(&link)) => {
                r.unwrap_or_else(|_| Err("The sender's computer did not answer in time.".into()))
            }
            // Cancel is heard here too.
            _ = cancelled(&mut cmds) => {
                let mut s = sh.lock().unwrap_or_else(|e| e.into_inner());
                s.state = "cancelled";
                break;
            }
        };
        let end = match conn {
            Ok(l) => wire::receive(l, &link.room, &name, sh.clone(), &mut cmds).await,
            Err(e) => {
                let resumable = sh.lock().unwrap_or_else(|e| e.into_inner()).token.is_some();
                if resumable && tries < RECONNECTS {
                    RxEnd::Lost
                } else {
                    let mut s = sh.lock().unwrap_or_else(|e| e.into_inner());
                    s.state = "failed";
                    s.reason = (e == client::UNVERIFIED).then_some(client::UNVERIFIED_REASON);
                    s.error = Some(e);
                    RxEnd::Over
                }
            }
        };
        match end {
            RxEnd::Lost if tries < RECONNECTS => {
                tries += 1;
                {
                    let mut s = sh.lock().unwrap_or_else(|e| e.into_inner());
                    if s.token.is_none() {
                        s.state = "failed";
                        s.error = Some("The connection to the sender was lost.".into());
                        break;
                    }
                    s.state = "reconnecting";
                }
                crate::log_at!(Info, "together", "share: receive {rx_id}: connecting again");
                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_secs(2 * tries as u64)) => {}
                    c = cmds.recv() => if matches!(c, Some(RxCmd::Cancel) | None) {
                        let mut s = sh.lock().unwrap_or_else(|e| e.into_inner());
                        s.state = "cancelled";
                        break;
                    }
                }
            }
            RxEnd::Lost => {
                let mut s = sh.lock().unwrap_or_else(|e| e.into_inner());
                s.state = "failed";
                s.error = Some("The connection to the sender was lost.".into());
                break;
            }
            RxEnd::Done | RxEnd::Over => break,
        }
    }
    rx_finished(&rx_id);
}

/// Waits until the person cancels.
async fn cancelled(cmds: &mut mpsc::UnboundedReceiver<RxCmd>) {
    while !matches!(cmds.recv().await, Some(RxCmd::Cancel) | None) {}
}

/// The hub's way, then the sender's address on the home network. Both check the certificate.
async fn connect_any(link: &client::ShareLink) -> Result<client::RtcLink, String> {
    let mut first_err = None;
    if link.hub.is_some() {
        match client::connect_rtc(link).await {
            Ok(l) => return Ok(l),
            // Somebody else answered: no second way round that check.
            Err(e) if e == client::WRONG_CERTIFICATE => return Err(e),
            Err(e) => first_err = Some(e),
        }
    }
    if link.lan.is_some() {
        match client::connect_lan(link).await {
            Ok(l) => return Ok(l),
            // Said also when the hub's way failed first: it is why this one was not taken.
            Err(e) if e == client::WRONG_CERTIFICATE || e == client::UNVERIFIED => return Err(e),
            Err(e) => {
                first_err.get_or_insert(e);
            }
        }
    }
    Err(first_err.unwrap_or_else(|| "The link can't be opened.".into()))
}

/// A receive ended: its history entry, its activity ending and a note beside what came in.
fn rx_finished(rx_id: &str) {
    let info = with_rx(|v| {
        v.iter_mut().find(|r| r.id == rx_id).and_then(|r| {
            if r.recorded {
                return None;
            }
            r.recorded = true;
            Some(r.json())
        })
    });
    let Some(v) = info else { return };
    let state = v["state"].as_str().unwrap_or("failed").to_string();
    if state != "done" {
        // The folder made for it when nothing came in (declined, cancelled before the first
        // file): only ever an empty one.
        if let Some(dest) = v["dest"].as_str() {
            let _ = std::fs::remove_dir(dest);
        }
    }
    let from = v["from"].as_str().unwrap_or("").to_string();
    let names: Vec<String> = v["items"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter(|i| {
                    v["accepted"]
                        .as_array()
                        .is_some_and(|acc| acc.contains(&i["id"]))
                })
                .filter_map(|i| i["name"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    if state == "done" {
        if let Some(dest) = v["dest"].as_str() {
            let _ = std::fs::write(
                Path::new(dest).join("share.json"),
                serde_json::to_vec_pretty(&json!({
                    "from": from,
                    "title": v["title"],
                    "title_id": v["title_id"],
                    "items": v["items"],
                    "received": v["received"],
                    "at_ms": now_ms(),
                }))
                .unwrap_or_default(),
            );
        }
    }
    if !from.is_empty() {
        history_add(json!({
            "at_ms": now_ms(),
            "dir": "received",
            "name": from,
            "items": names,
            "state": state,
        }));
    }
    crate::log_at!(Info, "together", "share: receive {rx_id} ended ({state})");
    event(json!({"receive": rx_id, "event": state}));
}

#[derive(Deserialize)]
pub struct ShareOpenBody {
    pub link: String,
    /// This side's name as the sender sees it.
    #[serde(default)]
    pub name: Option<String>,
}

/// `POST /api/share/receive {link, name}`: opens a Share link. Nothing is received until
/// `accept`; the answer has the receive's id (GET it for the offer). 400 `unverified_sender` for a
/// link that doesn't say how to tell the sender's computer (an older version's, for the home
/// network); a receive that fails for that has the same `reason`.
pub async fn receive_open(Json(b): Json<ShareOpenBody>) -> Response {
    let link = match client::parse_link(&b.link) {
        Ok(l) => l,
        Err(e) => return bad(StatusCode::BAD_REQUEST, e),
    };
    if link.fp.is_none() {
        return crate::api_err(
            StatusCode::BAD_REQUEST,
            client::UNVERIFIED_REASON,
            client::UNVERIFIED,
        );
    }
    let Some(id) = crate::join_net::random_b64(9) else {
        return bad(StatusCode::INTERNAL_SERVER_ERROR, "no_random");
    };
    let sh = Arc::new(Mutex::new(RxShared {
        state: "connecting",
        ..RxShared::default()
    }));
    let (tx, rx) = mpsc::unbounded_channel();
    let busy = with_rx(|v| {
        if v.len() >= MAX_RECEIVES {
            if let Some(i) = v.iter().position(|r| r.recorded) {
                v.remove(i);
            } else {
                return true;
            }
        }
        v.push(Rx {
            id: id.clone(),
            sh: sh.clone(),
            cmd: tx,
            started_ms: now_ms(),
            recorded: false,
        });
        false
    });
    if busy {
        return bad(StatusCode::TOO_MANY_REQUESTS, "too many receives at once");
    }
    let name = wire::shown(b.name.as_deref().unwrap_or(""), 40);
    crate::log_at!(Info, "together", "share: opening a link (receive {id})");
    tokio::spawn(run_receive(link, name, sh, rx, id.clone()));
    Json(json!({"id": id, "state": "connecting"})).into_response()
}

/// `GET /api/share/receive/{id}`: how far a receive is, what is offered and where it went.
pub async fn receive_get(AxPath(id): AxPath<String>) -> Response {
    match with_rx(|v| v.iter().find(|r| r.id == id).map(Rx::json)) {
        Some(v) => Json(v).into_response(),
        None => bad(StatusCode::NOT_FOUND, "no such receive"),
    }
}

#[derive(Deserialize)]
pub struct ShareAcceptBody {
    pub items: Vec<String>,
    /// The folder to put things in (default: `PS4Upload/Received` in Downloads).
    #[serde(default)]
    pub dest: Option<String>,
}

/// `POST /api/share/receive/{id}/accept {items, dest?}`: what to take; the sender is then asked.
/// 409 once it was accepted.
pub async fn receive_accept(
    AxPath(id): AxPath<String>,
    Json(b): Json<ShareAcceptBody>,
) -> Response {
    let base = match b.dest.as_deref().map(str::trim).filter(|d| !d.is_empty()) {
        Some(d) => {
            let p = PathBuf::from(d);
            if !p.is_absolute() {
                return bad(StatusCode::BAD_REQUEST, "the folder must be a full path");
            }
            p
        }
        None => match default_dest() {
            Some(p) => p,
            None => {
                return bad(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "no folder to receive into",
                )
            }
        },
    };
    let r = with_rx(|v| {
        v.iter().find(|r| r.id == id).map(|r| {
            let s = r.sh.lock().unwrap_or_else(|e| e.into_inner());
            (s.state, s.from.clone(), s.title.clone(), r.cmd.clone())
        })
    });
    let Some((state, from, title, cmd)) = r else {
        return bad(StatusCode::NOT_FOUND, "no such receive");
    };
    if state != "offered" {
        return bad(StatusCode::CONFLICT, format!("this receive is {state}"));
    }
    // Its own folder: "<title> from <name> <date>".
    let stamp = crate::saves::chrono_like_stamp();
    let label = if title.is_empty() {
        format!("From {from} {stamp}")
    } else {
        format!("{title} from {from} {stamp}")
    };
    let dest = match claim_dest(&base, &wire::safe_name(&label)) {
        Ok(d) => d,
        Err(e) => {
            return bad(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Can't write there: {e}"),
            )
        }
    };
    // Asked once: a second press finds it no longer offered.
    let first = with_rx(|v| {
        v.iter().find(|r| r.id == id).is_some_and(|r| {
            let mut s = r.sh.lock().unwrap_or_else(|e| e.into_inner());
            let offered = s.state == "offered";
            if offered {
                s.state = "asking";
                s.dest = Some(dest.clone());
            }
            offered
        })
    });
    if !first {
        let _ = std::fs::remove_dir(&dest);
        return bad(StatusCode::CONFLICT, "this receive is no longer offered");
    }
    if cmd
        .send(RxCmd::Accept {
            items: b.items,
            dest: dest.clone(),
        })
        .is_err()
    {
        let _ = std::fs::remove_dir(&dest);
        return bad(StatusCode::CONFLICT, "the connection ended");
    }
    Json(json!({"ok": true})).into_response()
}

/// A new folder `<base>/<name>` (then `<name> (2)`, ...) for one receive, made here so that it is
/// this receive's alone: two accepted in the same second each get their own, where a name only
/// looked up was given to both and their files (and half-received `.part`s) mixed.
fn claim_dest(base: &Path, name: &str) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(base)?;
    let mut dest = base.join(name);
    for k in 2..10_000 {
        match std::fs::create_dir(&dest) {
            Ok(()) => return Ok(dest),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                dest = base.join(format!("{name} ({k})"));
            }
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::other("too many folders of that name"))
}

/// `DELETE /api/share/receive/{id}`: stops a receive (a file half-received stays as `.part`).
pub async fn receive_cancel(AxPath(id): AxPath<String>) -> Response {
    let r = with_rx(|v| v.iter().find(|r| r.id == id).map(|r| r.cmd.clone()));
    match r {
        Some(cmd) => {
            let _ = cmd.send(RxCmd::Cancel);
            Json(json!({"ok": true})).into_response()
        }
        None => bad(StatusCode::NOT_FOUND, "no such receive"),
    }
}

/// The local folder a received item is in, once the receive is done.
#[allow(clippy::result_large_err)]
fn received_dir(rx_id: &str, item: &str) -> Result<(PathBuf, String), Response> {
    let r = with_rx(|v| {
        v.iter().find(|r| r.id == rx_id).map(|r| {
            let s = r.sh.lock().unwrap_or_else(|e| e.into_inner());
            let kind = s
                .items
                .iter()
                .find(|i| i.id == item)
                .map(|i| i.kind.clone());
            (
                s.state,
                s.received
                    .iter()
                    .find(|(id, _)| id == item)
                    .map(|(_, p)| p.clone()),
                kind,
            )
        })
    });
    match r {
        None => Err(bad(StatusCode::NOT_FOUND, "no such receive")),
        Some((state, _, _)) if state != "done" => {
            Err(bad(StatusCode::CONFLICT, "not received yet"))
        }
        Some((_, Some(p), Some(kind))) => Ok((p, kind)),
        _ => Err(bad(StatusCode::NOT_FOUND, "no such item")),
    }
}

/// The game a received item belongs to: the item's, else the share's.
fn received_title(rx_id: &str, item: &str) -> Option<String> {
    with_rx(|v| {
        let r = v.iter().find(|r| r.id == rx_id)?;
        let s = r.sh.lock().unwrap_or_else(|e| e.into_inner());
        s.items
            .iter()
            .find(|i| i.id == item)
            .and_then(|i| i.title_id.clone())
            .or_else(|| s.title_id.clone())
    })
}

/// `GET /api/share/receive/{id}/data/{item}`: a received note or a game's controls, as
/// `{kind, files: {"note.txt": "…"}}` or `{kind, files: {"controls.json": {…}}}`.
pub async fn receive_data(AxPath((id, item)): AxPath<(String, String)>) -> Response {
    let (dir, kind) = match received_dir(&id, &item) {
        Ok(x) => x,
        Err(r) => return r,
    };
    let mut files = serde_json::Map::new();
    for name in ["note.txt", "controls.json"] {
        let p = dir.join(name);
        if !std::fs::symlink_metadata(&p)
            .is_ok_and(|m| m.is_file() && m.len() <= manifest::MAX_INLINE as u64)
        {
            continue;
        }
        let Ok(t) = std::fs::read_to_string(&p) else {
            continue;
        };
        if name == "note.txt" {
            files.insert(name.into(), Value::String(t));
        } else if let Ok(v) = serde_json::from_str::<Value>(&t) {
            files.insert(name.into(), v);
        }
    }
    Json(json!({"kind": kind, "path": dir, "files": files})).into_response()
}

/// Transfers going now, both ways, as rows of `GET /api/jobs`.
pub(crate) fn job_rows() -> Vec<Value> {
    let row = |id: String, kind: &str, done: u64, total: u64| {
        json!({
            "id": id, "source": "share", "kind": kind, "addr": Value::Null, "state": "running",
            "done": done, "total": total, "error": Value::Null, "seq": 0,
        })
    };
    let mut out: Vec<Value> = with_shares(|v| {
        v.iter()
            .flat_map(|e| {
                e.m.requests
                    .iter()
                    .filter(|r| r.state == ReqState::Sending)
                    .map(|r| {
                        row(
                            format!("share:{}-{}", e.id, r.rid),
                            "share",
                            r.bytes_done,
                            r.bytes_total,
                        )
                    })
            })
            .collect()
    });
    with_rx(|v| {
        for r in v.iter() {
            let s = r.sh.lock().unwrap_or_else(|e| e.into_inner());
            if matches!(s.state, "receiving" | "reconnecting") {
                out.push(row(
                    format!("receive:{}", r.id),
                    "receive",
                    s.bytes_done,
                    s.bytes_total,
                ));
            }
        }
    });
    out
}
