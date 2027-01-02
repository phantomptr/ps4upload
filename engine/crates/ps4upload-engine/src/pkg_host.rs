//! Stream & install: the PS4's own installer downloads a package straight from this computer.
//!
//! The engine's API stays on loopback (it has no password). Packages are served by a second,
//! separate listener on the network ([`LAN_PORT`], started on the first stream install), which
//! answers only `GET`/`HEAD /pkg-host/<token>/<name>.pkg` for files registered here, each under
//! its own random 128-bit token; anything else is a 404. Range requests are answered (the
//! installer resumes and reads in pieces). A registration ends after [`IDLE_LIMIT`] without a
//! request. The ones for files on this computer are kept in `<data dir>/pkg-host.json`: the
//! PS4 goes on downloading over a restart of the engine (an update of the app, say) as long as
//! the file is still the same.
//!
//! A package can also live on a saved network source (`remote://<id>/<path>`, see `sources`):
//! the engine then reads it from the source piece by piece as the PS4 asks for it, so nothing
//! is copied to this computer first. So does an installed package of another PS4
//! (`ps4://<address>/user/app/...`, see `console_source`), whose registration is kept too: that
//! PS4 is asked for it again after a restart.

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::awake::Moment;

use axum::body::Body;
use axum::extract::{Path as UrlPath, State};
use axum::http::{header, HeaderMap, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::serve::ListenerExt;
use axum::{Json, Router};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncSeekExt};

use crate::serve_pace::{Flow, Lately};
use crate::{api_err, AppState};

/// The package server's port: PS4Upload's own (PS5Upload's engine serves on 19113).
pub const LAN_PORT: u16 = 19311;
/// A registration nobody asked for in this long is dropped.
pub const IDLE_LIMIT: Duration = Duration::from_secs(6 * 3600);
const CHUNK: usize = 1 << 20;
/// A read from a network source asks for this much at a time (fewer round trips).
const REMOTE_CHUNK: usize = 4 << 20;

/// Pieces of a file on this computer read while the PS4 still takes the ones before them.
const AHEAD: usize = 4;

/// `len` bytes from `start` on, `read(at, left)` a piece at a time: up to `ahead` pieces wait to be
/// sent while the next is read, so a disk (or a server) and the network work at the same time. Ends
/// early where a read gives nothing, and stops reading once nobody takes the pieces.
fn read_ahead<F, R>(
    start: u64,
    len: u64,
    ahead: usize,
    read: F,
) -> impl futures_util::Stream<Item = std::io::Result<axum::body::Bytes>> + Send + 'static
where
    F: Fn(u64, u64) -> R + Send + 'static,
    R: std::future::Future<Output = std::io::Result<axum::body::Bytes>> + Send + 'static,
{
    let (tx, rx) = tokio::sync::mpsc::channel(ahead);
    tokio::spawn(async move {
        let (mut at, mut left) = (start, len);
        while left > 0 {
            let piece = tokio::select! {
                p = read(at, left) => p,
                _ = tx.closed() => return,
            };
            let n = match &piece {
                Ok(b) if b.is_empty() => return,
                Ok(b) => b.len() as u64,
                Err(_) => left,
            };
            if tx.send(piece).await.is_err() {
                return;
            }
            at += n;
            left = left.saturating_sub(n);
        }
    });
    futures_util::stream::unfold(rx, |mut rx| async move { rx.recv().await.map(|p| (p, rx)) })
}

/// One answer to the PS4 that is going out: how it flows is kept with its registration.
struct Going {
    host: Arc<PkgHost>,
    token: String,
    /// The piece the PS4 takes now: its bytes, how long it was waited for here, and since when.
    out: Option<(u64, Duration, Instant)>,
}

impl Going {
    /// The PS4 took the piece it was given.
    fn taken(&mut self) {
        if let Some((n, read, since)) = self.out.take() {
            self.host
                .flow(&self.token, |f| f.piece(n, read, since.elapsed()));
        }
    }
}

impl Drop for Going {
    fn drop(&mut self) {
        self.taken();
        self.host.flow(&self.token, |f| f.end(Instant::now()));
    }
}

/// `pieces` as they are, with the time each was waited for here and the time the PS4 took it in
/// (the next one is asked for once it did) kept for [`PkgHost::lately`].
fn watched<S>(
    host: &Arc<PkgHost>,
    token: &str,
    pieces: S,
) -> impl futures_util::Stream<Item = std::io::Result<axum::body::Bytes>>
where
    S: futures_util::Stream<Item = std::io::Result<axum::body::Bytes>> + Send + 'static,
{
    host.flow(token, |f| f.begin(Instant::now()));
    let going = Going {
        host: host.clone(),
        token: token.to_string(),
        out: None,
    };
    futures_util::stream::unfold(
        (Box::pin(pieces), going),
        |(mut pieces, mut going)| async move {
            going.taken();
            let asked = Instant::now();
            let piece = pieces.next().await?;
            if let Ok(b) = &piece {
                going.host.touch(&going.token, b.len() as u64);
                going.out = Some((b.len() as u64, asked.elapsed(), Instant::now()));
            } else {
                going.host.touch(&going.token, 0);
            }
            Some((piece, (pieces, going)))
        },
    )
}

/// What the installer needs from a package's header (offsets checked on a real PS4 package).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PkgInfo {
    pub content_id: String,
    pub title_id: String,
    pub content_type: u32,
    pub content_flags: u32,
    pub size: u64,
    /// "PS4GD", "PS4AC", "PS4AL", "PS4DP"; None for a type the installer does not take.
    pub bgft_type: Option<&'static str>,
    pub patch: bool,
}

pub const HEADER_NEED: usize = 0x438;

/// Parses a PS4 package header (the first [`HEADER_NEED`] bytes).
pub fn parse_header(b: &[u8]) -> Option<PkgInfo> {
    if b.len() < HEADER_NEED || &b[..4] != b"\x7fCNT" {
        return None;
    }
    let cid = &b[0x40..0x64];
    if !cid.iter().all(|c| (0x20..=0x7e).contains(c)) {
        return None;
    }
    let content_id = String::from_utf8(cid.to_vec()).ok()?;
    if content_id.as_bytes()[6] != b'-' || content_id.as_bytes()[16] != b'_' {
        return None;
    }
    let be32 = |o: usize| u32::from_be_bytes(b[o..o + 4].try_into().unwrap());
    let content_type = be32(0x74);
    let content_flags = be32(0x78);
    let size = u64::from_be_bytes(b[0x430..0x438].try_into().unwrap());
    const PATCH: u32 = 0x0010_0000 | 0x0040_0000 | 0x4100_0000 | 0x6000_0000;
    Some(PkgInfo {
        title_id: content_id[7..16].to_string(),
        content_id,
        content_type,
        content_flags,
        size,
        bgft_type: match content_type {
            0x1A => Some("PS4GD"),
            0x1B => Some("PS4AC"),
            0x1C => Some("PS4AL"),
            0x1E => Some("PS4DP"),
            _ => None,
        },
        patch: content_flags & PATCH != 0,
    })
}

/// Where a registered package's bytes come from.
#[derive(Clone)]
pub enum Src {
    /// A file on this computer.
    Local(PathBuf),
    /// A file on a saved network source, opened for reading (`remote://` name kept for logs).
    Remote(Arc<dyn crate::sources::RemoteFile>, String),
    /// A package installed on another PS4.
    Console(Arc<crate::console_source::ConsoleSource>),
}

impl Src {
    fn same_as(&self, path: &Path) -> bool {
        match self {
            Src::Local(p) => p == path,
            Src::Remote(_, name) => Path::new(name) == path,
            Src::Console(f) => Path::new(&f.link()) == path,
        }
    }

    /// What the file of registrations keeps of it: its name, and its own time. None: it cannot be
    /// opened again.
    fn kept_as(&self) -> Option<(PathBuf, u64)> {
        if let Src::Console(f) = self {
            return Some((PathBuf::from(f.link()), f.stamp().1));
        }
        let path = local_file(self)?;
        let time = mtime_ms(&path)?;
        Some((path, time))
    }
}

/// The file on this computer a source is read from: a package's own, or a split package's first
/// (its `Remote` name is that path; every other one is an address).
fn local_file(src: &Src) -> Option<PathBuf> {
    match src {
        Src::Local(p) => Some(p.clone()),
        Src::Console(_) => None,
        Src::Remote(_, name) if name.contains("://") => None,
        Src::Remote(_, name) => Some(PathBuf::from(name)),
    }
}

/// What is served again for a package an earlier engine registered as `path`, `size` bytes.
fn source_again(path: &Path, size: u64) -> Option<Src> {
    if let Some(parts) = crate::split_pkg::parts_of(path) {
        let file = crate::split_pkg::SplitFile::new(parts);
        return (crate::sources::RemoteFile::size(&file) == size)
            .then(|| Src::Remote(Arc::new(file), path.display().to_string()));
    }
    std::fs::metadata(path)
        .is_ok_and(|m| m.is_file() && m.len() == size)
        .then(|| Src::Local(path.to_path_buf()))
}

struct Entry {
    src: Src,
    size: u64,
    /// When the PS4 last asked for it. The time this computer slept is not its silence.
    last: Moment,
    /// Requests the PS4 made for it.
    fetches: u64,
    /// Bytes sent for it (a part asked for twice counts twice).
    sent: u64,
    flow: Flow,
    /// The link the PS4 was given, and what it is (its content ID); "" until [`PkgHost::describe`].
    url: String,
    name: String,
}

/// One package being served, as `GET /api/ps4/install/links` lists it.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Served {
    /// Its token: what `stop` takes.
    pub id: String,
    pub name: String,
    pub url: String,
    pub size: u64,
    pub sent: u64,
    pub requests: u64,
    /// Seconds since the PS4 last asked for it (or since it was made).
    pub idle_s: u64,
    /// Where it is read from: a path on this computer, or a `remote://` or http(s) source.
    pub src: String,
}

/// A registration as the file keeps it.
#[derive(Serialize, Deserialize)]
struct Saved {
    token: String,
    path: PathBuf,
    size: u64,
    /// The file's own time when it was registered: another file put there since is not it. (Unix
    /// seconds for one on a PS4, as the PS4 gives it.)
    mtime_ms: u64,
    /// When the PS4 last asked for it.
    last_ms: u64,
    #[serde(default)]
    url: String,
    #[serde(default)]
    name: String,
}

pub const FILE: &str = "pkg-host.json";
/// How often a download that goes on is written down again.
const SAVE_EVERY: Duration = Duration::from_secs(300);

fn mtime_ms(path: &Path) -> Option<u64> {
    let t = std::fs::metadata(path).ok()?.modified().ok()?;
    let d = t.duration_since(std::time::UNIX_EPOCH).ok()?;
    u64::try_from(d.as_millis()).ok()
}

#[derive(Default)]
pub struct PkgHost {
    file: Option<PathBuf>,
    saved_at: Mutex<Option<Instant>>,
    /// Each file's own time when it was registered, by token.
    mtimes: Mutex<HashMap<String, u64>>,
    /// Packages on a PS4 an earlier engine was serving, until [`PkgHost::go_on`] has a client.
    on_consoles: Mutex<Vec<Saved>>,
    entries: Mutex<HashMap<String, Entry>>,
    /// The listener's port once started.
    port: tokio::sync::Mutex<Option<u16>>,
}

impl PkgHost {
    /// Keeps the registrations in `file`, and takes back those an earlier engine left there
    /// whose file is still the same.
    pub fn with_file(file: PathBuf) -> PkgHost {
        let left: Vec<Saved> = std::fs::read(&file)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        let mut host = PkgHost {
            file: Some(file),
            ..PkgHost::default()
        };
        let now = crate::logs::now_ms();
        for k in left {
            let age = Duration::from_millis(now.saturating_sub(k.last_ms));
            if k.path
                .to_str()
                .is_some_and(crate::console_source::is_console)
            {
                if age < IDLE_LIMIT {
                    host.on_consoles
                        .get_mut()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(k);
                }
                continue;
            }
            let same = mtime_ms(&k.path) == Some(k.mtime_ms);
            if age >= IDLE_LIMIT || !same {
                continue;
            }
            let Some(src) = source_again(&k.path, k.size) else {
                continue;
            };
            let entry = Entry {
                src,
                size: k.size,
                last: Moment::ago(age),
                fetches: 0,
                sent: 0,
                flow: Flow::default(),
                url: k.url,
                name: k.name,
            };
            let entries = host.entries.get_mut().unwrap_or_else(|e| e.into_inner());
            entries.insert(k.token.clone(), entry);
            let mtimes = host.mtimes.get_mut().unwrap_or_else(|e| e.into_inner());
            mtimes.insert(k.token, k.mtime_ms);
        }
        host
    }

    /// Serves again what an earlier engine was serving, if anything.
    pub async fn go_on(self: &Arc<Self>, client: Option<&Arc<ps4upload_ava1::Client>>) {
        let left = std::mem::take(&mut *self.on_consoles.lock().unwrap_or_else(|e| e.into_inner()));
        if let Some(c) = client {
            let now = crate::logs::now_ms();
            for k in left {
                let Some(p) = k.path.to_str().and_then(crate::console_source::parse) else {
                    continue;
                };
                let file = crate::console_source::ConsoleSource::again(
                    c.clone(),
                    &p.addr,
                    &p.path,
                    k.size,
                    k.mtime_ms,
                );
                let age = Duration::from_millis(now.saturating_sub(k.last_ms));
                let entry = Entry {
                    src: Src::Console(Arc::new(file)),
                    size: k.size,
                    last: Moment::ago(age),
                    fetches: 0,
                    sent: 0,
                    flow: Flow::default(),
                    url: k.url,
                    name: k.name,
                };
                self.entries.lock().unwrap().insert(k.token.clone(), entry);
                self.mtimes
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert(k.token, k.mtime_ms);
            }
        }
        let n = self.entries.lock().unwrap().len();
        if n == 0 {
            return;
        }
        ps4upload_core::clog!(
            Info,
            "install",
            "serving {n} package(s) from before the engine started again"
        );
        if let Err(e) = self.ensure_listening().await {
            ps4upload_core::clog!(Warn, "install", "the package server could not start: {e}");
        }
    }

    fn save(&self) {
        let Some(file) = &self.file else { return };
        let mut saved_at = self.saved_at.lock().unwrap_or_else(|e| e.into_inner());
        let now = crate::logs::now_ms();
        let rows: Vec<Saved> = {
            let mut mtimes = self.mtimes.lock().unwrap_or_else(|e| e.into_inner());
            let entries = self.entries.lock().unwrap();
            mtimes.retain(|token, _| entries.contains_key(token));
            entries
                .iter()
                .filter_map(|(token, e)| {
                    Some(Saved {
                        token: token.clone(),
                        path: match &e.src {
                            Src::Console(f) => PathBuf::from(f.link()),
                            other => local_file(other)?,
                        },
                        size: e.size,
                        mtime_ms: *mtimes.get(token)?,
                        last_ms: now.saturating_sub(e.last.elapsed().as_millis() as u64),
                        url: e.url.clone(),
                        name: e.name.clone(),
                    })
                })
                .collect()
        };
        let bytes = serde_json::to_vec(&rows).unwrap_or_default();
        if let Err(e) = crate::settings_store::write_atomic(file, &bytes) {
            ps4upload_core::clog!(Warn, "install", "cannot save {}: {e}", file.display());
        }
        *saved_at = Some(Instant::now());
    }

    /// `bytes` of it went out just now.
    fn touch(&self, token: &str, bytes: u64) {
        if let Some(e) = self.entries.lock().unwrap().get_mut(token) {
            e.last = Moment::now();
            e.sent = e.sent.saturating_add(bytes);
        }
        let due = self
            .saved_at
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_none_or(|t| t.elapsed() >= SAVE_EVERY);
        if due {
            self.save();
        }
    }

    fn flow(&self, token: &str, f: impl FnOnce(&mut Flow)) {
        if let Some(e) = self.entries.lock().unwrap().get_mut(token) {
            f(&mut e.flow);
        }
    }

    #[cfg(test)]
    pub(crate) fn say_lately(&self, token: &str, l: Lately) {
        self.flow(token, |f| f.say(l));
    }

    /// How the package went out lately, where a cause can be named for its speed. Reading it is
    /// named only for one on this computer: a server or another PS4 is read over the network too.
    pub(crate) fn lately(&self, token: &str) -> Option<Lately> {
        let mut entries = self.entries.lock().unwrap();
        let e = entries.get_mut(token)?;
        let here = local_file(&e.src).is_some();
        e.flow.lately(Instant::now()).filter(|l| here || !l.reading)
    }

    /// Whether the PS4 was given bytes of any package within `within`.
    pub fn any_served_within(&self, within: Duration) -> bool {
        self.entries
            .lock()
            .unwrap()
            .values()
            .any(|v| v.fetches > 0 && v.last.elapsed() < within)
    }

    /// A request for `token`, as the PS4 makes one.
    #[cfg(test)]
    pub fn ask_for(&self, token: &str) {
        let _ = self.lookup(token);
    }

    /// Registers `path` and returns its token.
    pub fn register(&self, path: &Path, size: u64) -> String {
        self.register_src(Src::Local(path.to_path_buf()), size)
    }

    /// Registers a package from anywhere and returns its token.
    pub fn register_src(&self, src: Src, size: u64) -> String {
        let mut t = [0u8; 16];
        getrandom::fill(&mut t).expect("system random");
        let token: String = t.iter().map(|b| format!("{b:02x}")).collect();
        if let Some((_, time)) = src.kept_as() {
            let mut m = self.mtimes.lock().unwrap_or_else(|e| e.into_inner());
            m.insert(token.clone(), time);
        }
        let mut e = self.entries.lock().unwrap();
        e.retain(|_, v| v.last.elapsed() < IDLE_LIMIT);
        e.insert(
            token.clone(),
            Entry {
                src,
                size,
                last: Moment::now(),
                fetches: 0,
                sent: 0,
                flow: Flow::default(),
                url: String::new(),
                name: String::new(),
            },
        );
        drop(e);
        self.save();
        token
    }

    /// The link `token` was handed out as, and what it is: for the list of what is served.
    pub fn describe(&self, token: &str, url: &str, name: &str) {
        if let Some(e) = self.entries.lock().unwrap().get_mut(token) {
            e.url = url.to_string();
            e.name = name.to_string();
        }
        self.save();
    }

    /// What is served now, the most recently asked for first.
    pub fn list(&self) -> Vec<Served> {
        let e = self.entries.lock().unwrap();
        let mut out: Vec<(Duration, Served)> = e
            .iter()
            .filter(|(_, v)| v.last.elapsed() < IDLE_LIMIT)
            .map(|(token, v)| {
                let idle = v.last.elapsed();
                let src = match &v.src {
                    Src::Local(p) => p.display().to_string(),
                    Src::Remote(_, name) => name.clone(),
                    Src::Console(f) => f.link(),
                };
                let name = if v.name.is_empty() {
                    src.rsplit(['/', '\\'])
                        .next()
                        .unwrap_or_default()
                        .to_string()
                } else {
                    v.name.clone()
                };
                (
                    idle,
                    Served {
                        id: token.clone(),
                        name,
                        url: v.url.clone(),
                        size: v.size,
                        sent: v.sent,
                        requests: v.fetches,
                        idle_s: idle.as_secs(),
                        src,
                    },
                )
            })
            .collect();
        out.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.id.cmp(&b.1.id)));
        out.into_iter().map(|(_, s)| s).collect()
    }

    /// Stops serving `ids`: a request for one is a 404 from now on. How many there were.
    pub fn stop(&self, ids: &[String]) -> usize {
        let n = {
            let mut e = self.entries.lock().unwrap();
            ids.iter()
                .filter(|id| e.remove(id.as_str()).is_some())
                .count()
        };
        if n > 0 {
            self.save();
        }
        n
    }

    /// `path` was registered or read by the PS4 within `within`: an install may be using it.
    pub fn served_within(&self, path: &Path, within: Duration) -> bool {
        self.entries
            .lock()
            .unwrap()
            .values()
            .any(|v| v.src.same_as(path) && v.last.elapsed() < within)
    }

    /// Where the packages that may still be asked for are read from: each registration whose
    /// install is not over (one paused, or a PS4 in rest mode, asks again hours later), or that
    /// was read within `within`.
    pub fn sources_in_use(&self, within: Duration) -> Vec<String> {
        self.list()
            .into_iter()
            .filter(|s| s.idle_s < within.as_secs() || !crate::install_runs::over(&s.url))
            .map(|s| s.src)
            .collect()
    }

    fn lookup(&self, token: &str) -> Option<(Src, u64)> {
        let mut e = self.entries.lock().unwrap();
        let v = e.get_mut(token)?;
        if v.last.elapsed() >= IDLE_LIMIT {
            e.remove(token);
            return None;
        }
        v.last = Moment::now();
        v.fetches += 1;
        Some((v.src.clone(), v.size))
    }

    /// How many requests were made for `token` (`None`: no such registration).
    pub fn fetches(&self, token: &str) -> Option<u64> {
        self.entries.lock().unwrap().get(token).map(|v| v.fetches)
    }

    /// Starts the network listener once (on [`LAN_PORT`], or any free port when that is taken)
    /// and returns its port.
    pub async fn ensure_listening(self: &Arc<Self>) -> std::io::Result<u16> {
        let mut port = self.port.lock().await;
        if let Some(p) = *port {
            return Ok(p);
        }
        let l = match tokio::net::TcpListener::bind(("0.0.0.0", LAN_PORT)).await {
            Ok(l) => l,
            Err(_) => tokio::net::TcpListener::bind(("0.0.0.0", 0)).await?,
        };
        let p = l.local_addr()?.port();
        let app = Router::new()
            .route("/pkg-host/{token}/{name}", get(serve).head(serve))
            .with_state(self.clone());
        let l = l.tap_io(|tcp| ps4upload_core::net_tune::for_sending(&*tcp));
        tokio::spawn(async move {
            let _ = axum::serve(l, app).await;
        });
        ps4upload_core::clog!(Info, "install", "package server listening on port {p}");
        *port = Some(p);
        Ok(p)
    }
}

/// One `bytes=a-b` / `bytes=a-` / `bytes=-n` range within `size`; None = the whole file.
/// Err(()) = a range that cannot be satisfied.
pub(crate) fn parse_range(h: Option<&str>, size: u64) -> Result<Option<(u64, u64)>, ()> {
    let Some(h) = h else { return Ok(None) };
    let Some(spec) = h.trim().strip_prefix("bytes=") else {
        return Ok(None);
    };
    if spec.contains(',') {
        return Ok(None); // several ranges: the whole file is a valid answer
    }
    let (a, b) = spec.split_once('-').ok_or(())?;
    let (start, end) = if a.is_empty() {
        let n: u64 = b.parse().map_err(|_| ())?;
        if n == 0 {
            return Err(());
        }
        (size.saturating_sub(n), size.saturating_sub(1))
    } else {
        let s: u64 = a.parse().map_err(|_| ())?;
        let e = if b.is_empty() {
            size.saturating_sub(1)
        } else {
            b.parse::<u64>()
                .map_err(|_| ())?
                .min(size.saturating_sub(1))
        };
        (s, e)
    };
    if size == 0 || start >= size || start > end {
        return Err(());
    }
    Ok(Some((start, end)))
}

async fn serve(
    State(host): State<Arc<PkgHost>>,
    method: Method,
    UrlPath((token, _name)): UrlPath<(String, String)>,
    headers: HeaderMap,
) -> Response {
    let Some((src, size)) = host.lookup(&token) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let range = match parse_range(
        headers.get(header::RANGE).and_then(|v| v.to_str().ok()),
        size,
    ) {
        Ok(r) => r,
        Err(()) => {
            return (
                StatusCode::RANGE_NOT_SATISFIABLE,
                [(header::CONTENT_RANGE, format!("bytes */{size}"))],
            )
                .into_response()
        }
    };
    let (start, end) = range.unwrap_or((0, size.saturating_sub(1)));
    let len = if size == 0 { 0 } else { end - start + 1 };
    let mut resp = Response::builder()
        .status(if range.is_some() {
            StatusCode::PARTIAL_CONTENT
        } else {
            StatusCode::OK
        })
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CONTENT_LENGTH, len.to_string());
    if range.is_some() {
        resp = resp.header(header::CONTENT_RANGE, format!("bytes {start}-{end}/{size}"));
    }
    if method == Method::HEAD {
        return resp.body(Body::empty()).unwrap().into_response();
    }
    let from_afar: Result<Arc<dyn crate::sources::RemoteFile>, PathBuf> = match src {
        Src::Local(path) => Err(path),
        Src::Remote(file, _) => Ok(file),
        Src::Console(file) => Ok(file),
    };
    let path = match from_afar {
        Err(path) => path,
        Ok(file) => {
            // One piece is on its way from the source while the PS4 takes the one before.
            let stream = read_ahead(start, len, 1, move |at, left| {
                let file = Arc::clone(&file);
                async move {
                    let got = file.read_at(at, (REMOTE_CHUNK as u64).min(left)).await;
                    got.map(axum::body::Bytes::from).map_err(|e| {
                        ps4upload_core::clog!(
                            Warn,
                            "install",
                            "reading the package from its source failed: {e}"
                        );
                        std::io::Error::other(e.to_string())
                    })
                }
            });
            return resp
                .body(Body::from_stream(watched(&host, &token, stream)))
                .unwrap()
                .into_response();
        }
    };
    let mut f = match tokio::fs::File::open(&path).await {
        Ok(f) => f,
        Err(_) => return StatusCode::NOT_FOUND.into_response(),
    };
    if f.seek(std::io::SeekFrom::Start(start)).await.is_err() {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }
    f.set_max_buf_size(CHUNK);
    let f = Arc::new(tokio::sync::Mutex::new(f));
    let stream = read_ahead(start, len, AHEAD, move |_, left| {
        let f = Arc::clone(&f);
        async move {
            // More left than a usize holds (over 4 GiB on a 32-bit phone) is a whole piece, never
            // its low 32 bits: those being zero ended the answer early.
            let mut buf = vec![0u8; CHUNK.min(usize::try_from(left).unwrap_or(usize::MAX))];
            let n = f.lock().await.read(&mut buf).await?;
            buf.truncate(n);
            Ok(axum::body::Bytes::from(buf))
        }
    });
    resp.body(Body::from_stream(watched(&host, &token, stream)))
        .unwrap()
        .into_response()
}

/// `GET /api/ps4/install/links` → `{links:[{id, name, url, size, sent, requests, idle_s, src}]}`:
/// the packages this computer is serving to a PS4's installer (Stream & install), the most
/// recently asked for first. `sent` counts every byte sent (a part asked for again counts again).
pub async fn links(State(st): State<AppState>) -> Response {
    Json(json!({ "links": st.pkg_host.list() })).into_response()
}

#[derive(Deserialize)]
pub struct StopBody {
    #[serde(default)]
    ids: Vec<String>,
}

/// `POST /api/ps4/install/links/stop {ids}` → `{stopped}`: those links answer 404 from now on (an
/// install still downloading one stops getting it).
pub async fn links_stop(State(st): State<AppState>, Json(b): Json<StopBody>) -> Response {
    if b.ids.is_empty() {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "ids: the links to stop",
        );
    }
    let stopped = st.pkg_host.stop(&b.ids);
    ps4upload_core::clog!(Info, "install", "stopped serving {stopped} package link(s)");
    Json(json!({ "stopped": stopped })).into_response()
}

/// ` (<network adapter>)` of this computer's address `ip`: a download slower than the network says
/// here which adapter it went through.
fn adapter_of(ip: &str) -> String {
    if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .find(|i| i.ip().to_string() == ip)
        .map(|i| format!(" ({})", i.name))
        .unwrap_or_default()
}

/// This computer's address on the network that reaches `console` (no packet is sent), or the one
/// `PS4UPLOAD_PKG_HOST_IP` names (an engine in a container, whose own address means nothing to
/// the PS4).
pub fn lan_ip_for(console: &str) -> std::io::Result<IpAddr> {
    if let Some(ip) = crate::pad_link::pinned_ip() {
        return Ok(ip);
    }
    let host = console.split(':').next().unwrap_or(console);
    let target: SocketAddr = std::net::ToSocketAddrs::to_socket_addrs(&(host, 9))?
        .find(SocketAddr::is_ipv4)
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "no IPv4 address"))?;
    let s = std::net::UdpSocket::bind("0.0.0.0:0")?;
    s.connect(target)?;
    Ok(s.local_addr()?.ip())
}

#[derive(Deserialize)]
pub struct StreamBody {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    /// The .pkg on this computer, on a saved source (`remote://<id>/<path>`), or installed on
    /// another PS4 (`ps4://<address>/user/app/...`).
    src: Option<String>,
    /// Install though another device is installing on this PS4.
    #[serde(default)]
    force: bool,
    /// Install over a game the PS4 refuses as already installed (a backport).
    #[serde(default)]
    over: bool,
}

/// `POST /api/ps4/install/stream {addr, src, over?}` → `{ok:true, task, content_id, title_id, type,
/// size, patch, url}`: the PS4's installer downloads `src` from this computer and installs it.
/// `src` may be on a saved network source (`remote://<id>/<path>`): the engine passes it on from
/// there as the PS4 reads it. Or a link: the PS4 downloads an http one from there itself, and the
/// engine passes an https one on. Or a game, update or add-on installed on another PS4
/// (`ps4://<address>/user/app/<title>/app.pkg`, as `GET /api/ps4/match` lists them): read from there
/// and passed on, only when this PS4 does not have it, has the room and can use it (409 `exists`,
/// `no_room`, `match_locked`, `match_firmware`, `match_needs_game`). Progress:
/// `GET /api/ps4/install/status`.
pub async fn install_stream(State(st): State<AppState>, Json(b): Json<StreamBody>) -> Response {
    let Some(addr) = crate::need_addr(b.addr) else {
        return crate::missing_addr();
    };
    let Some(src) = b.src.filter(|s| !s.trim().is_empty()) else {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "src is the .pkg on this computer",
        );
    };
    if let Some(c) = &st.client {
        crate::just_there::wait(c, &addr).await;
    }
    // The PS4 fetches the package from this device, which Tailscale does not carry.
    if let Some(r) = crate::tailnet_api::home_only(&addr, "Installing from this device").await {
        return r;
    }
    // Its steps and end are kept (install_runs.rs).
    let source = if crate::link::is_link(&src) {
        "link"
    } else if crate::sources::path::is_remote(src.trim()) {
        "remote"
    } else if crate::console_source::is_console(src.trim()) {
        "ps4"
    } else {
        "stream"
    };
    // One device installs at a time (mesh_api.rs).
    let turn = match crate::mesh_api::install_turn(&st, &addr, src.trim(), b.force).await {
        Ok(t) => t,
        Err(r) => return *r,
    };
    let run = crate::install_runs::RunHandle::begin(&st, &addr, source, src.trim()).holding(turn);
    let r = if source == "link" {
        match open_link(src.trim(), &addr).await {
            // A link whose server sends pieces is read by this computer over several connections
            // and passed on, as a package on a saved source is: the PS4 alone would read it over
            // one. Only an http link whose server cannot is left to the PS4 (it takes no https).
            Ok((info, probe, ty, file)) if probe.ranges => {
                let from = Src::Remote(file, src.trim().to_string());
                stream_steps(&st, addr, &run, (from, info, probe.size, ty), b.over).await
            }
            Ok(_) if crate::link::is_https(&src) => api_err(
                StatusCode::BAD_REQUEST,
                "unsupported",
                "this link's server cannot send the package in pieces: download it to this \
                 computer and install it from there",
            ),
            Ok(pkg) => install_link(&st, addr, src.trim(), &run, pkg, b.over).await,
            Err(r) => *r,
        }
    } else if source == "ps4" {
        match crate::console_match::open_for(&st, &addr, src.trim(), b.over).await {
            Ok(pkg) => stream_steps(&st, addr, &run, pkg, false).await,
            Err(r) => *r,
        }
    } else {
        match open_source(&src).await {
            Ok(pkg) => stream_steps(&st, addr, &run, pkg, b.over).await,
            Err(r) => *r,
        }
    };
    if r.status() != StatusCode::OK {
        return run.fail_from(r).await;
    }
    let bytes = axum::body::to_bytes(r.into_body(), 64 << 10)
        .await
        .unwrap_or_default();
    let mut v: serde_json::Value = serde_json::from_slice(&bytes).unwrap_or_default();
    crate::install_runs::started(&st, &run, &v);
    if let Some(o) = v.as_object_mut() {
        o.insert("install_id".into(), json!(run.id()));
    }
    Json(v).into_response()
}

pub(crate) type SourcePkg = (Src, PkgInfo, u64, &'static str);
type LinkPkg = (
    PkgInfo,
    crate::link::Probe,
    &'static str,
    Arc<dyn crate::sources::RemoteFile>,
);

/// The refusal of a later part of a package sent on its own: nothing of it goes to the PS4.
pub(crate) fn later_part() -> Response {
    api_err(
        StatusCode::BAD_REQUEST,
        "later_part",
        crate::split_pkg::LATER_PART,
    )
}

/// The file at `path` on a PS4 is a later part of a package. Only one with such a name is read.
pub(crate) async fn is_later_on_console(
    c: &ps4upload_ava1::Client,
    addr: &str,
    path: &str,
) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    crate::split_pkg::named_as_later_part(name)
        && c.fs_read(addr, path, 0, 4)
            .await
            .is_ok_and(|r| crate::split_pkg::is_later_part(name, &r.data))
}

/// The package at `src` (on this computer or a saved source): opened, and its header found to be a
/// whole package's of a kind the PS4 installs (the last of the answer).
async fn open_source(src: &str) -> Result<SourcePkg, Box<Response>> {
    let (source, info, size) = if crate::sources::path::is_remote(src.trim()) {
        read_remote_info(src.trim()).await?
    } else {
        let path = PathBuf::from(src);
        if crate::split_pkg::is_later_file(&path) {
            return Err(Box::new(later_part()));
        }
        match crate::split_pkg::parts_of(&path) {
            // A split package: all its parts are served as the one package they make.
            Some(parts) => read_split_info(src, parts)
                .map_err(|e| Box::new(api_err(StatusCode::BAD_REQUEST, "not_a_package", e)))?,
            None => match read_info(&path) {
                Ok((info, size)) => (Src::Local(path), info, size),
                Err(e) => {
                    return Err(Box::new(api_err(
                        StatusCode::BAD_REQUEST,
                        "not_a_package",
                        e,
                    )))
                }
            },
        }
    };
    let Some(ty) = info.bgft_type else {
        return Err(Box::new(api_err(
            StatusCode::BAD_REQUEST,
            "unsupported",
            format!(
                "this kind of package (type 0x{:x}) cannot be installed",
                info.content_type
            ),
        )));
    };
    if info.size != size {
        return Err(Box::new(api_err(
            StatusCode::BAD_REQUEST,
            "not_a_package",
            format!(
                "the file is {size} bytes but its header says {}: an incomplete copy?",
                info.size
            ),
        )));
    }
    Ok((source, info, size, ty))
}

/// A stream install from this computer or a saved source: resolve, deliver (with the reach
/// check), then the PS4's installer.
async fn stream_steps(
    st: &AppState,
    addr: String,
    run: &crate::install_runs::RunHandle,
    (source, info, size, ty): SourcePkg,
    over: bool,
) -> Response {
    run.update(|r| {
        r.content_id = Some(info.content_id.clone());
        r.title_id = Some(info.title_id.clone());
        r.kind = Some(ty.to_string());
        r.size = Some(size);
        r.patch = info.patch;
    });
    run.phase("deliver");
    let ip = match lan_ip_for(&addr) {
        Ok(ip) => ip,
        Err(e) => {
            return api_err(
                StatusCode::BAD_GATEWAY,
                "unreachable",
                format!("no route to {addr}: {e}"),
            )
        }
    };
    let port = match st.pkg_host.ensure_listening().await {
        Ok(p) => p,
        Err(e) => {
            return api_err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal",
                format!("the package server could not start: {e}"),
            )
        }
    };
    let reach = crate::install_runs::find_reach(st, &addr, ip, port).await;
    let ip = &reach.host;
    run.update(|r| r.reach = serde_json::to_value(&reach).ok());
    if !reach.passable() {
        return api_err(
            StatusCode::BAD_GATEWAY,
            "console_cannot_reach",
            reach
                .error
                .clone()
                .unwrap_or_else(|| "the PS4 cannot reach this computer".into()),
        );
    }
    let token = st.pkg_host.register_src(source, size);
    let url = format!(
        "http://{ip}:{port}/pkg-host/{token}/{}.pkg",
        info.content_id
    );
    st.pkg_host.describe(&token, &url, &info.content_id);
    ps4upload_core::clog!(
        Info,
        "install",
        "stream {} ({ty}, {size} bytes) to {addr} from {ip}{}",
        info.content_id,
        adapter_of(ip)
    );
    run.update(|r| r.url = Some(url.clone()));
    run.phase("install");
    let body = json!({
        "op": "start_url",
        "url": url,
        "content_id": info.content_id,
        "type": ty,
        "size": size.to_string(),
        "patch": if info.patch { "1" } else { "0" },
        "over": if over { "1" } else { "0" },
    });
    let r = crate::api::text_call_pub(
        st,
        Some(addr.clone()),
        ps4upload_ava1::gen::METHOD_PKG_INSTALL,
        body,
    )
    .await;
    let r = crate::api::install_through_nexhen(&addr, run, &url, r).await;
    if r.status() != StatusCode::OK {
        return r;
    }
    let bytes = axum::body::to_bytes(r.into_body(), 64 << 10)
        .await
        .unwrap_or_default();
    let mut v: serde_json::Value = serde_json::from_slice(&bytes).unwrap_or_default();
    if let Some(o) = v.as_object_mut() {
        o.insert("content_id".into(), json!(info.content_id));
        o.insert("title_id".into(), json!(info.title_id));
        o.insert("type".into(), json!(ty));
        o.insert("size".into(), json!(size));
        o.insert("patch".into(), json!(info.patch));
        o.insert("url".into(), json!(url));
    }
    Json(v).into_response()
}

/// The package behind a link, as [`open_source`] reads one.
async fn open_link(url: &str, addr: &str) -> Result<LinkPkg, Box<Response>> {
    // Refused before anything is asked of it: the PS4 would look for it on itself. (A "PS4" at
    // this computer's own address, a stand-in on this computer, does reach it.)
    if crate::link::names_this_device(url) && !crate::link::is_this_device(addr) {
        return Err(Box::new(api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "this link points at the device that opens it (localhost). The PS4 downloads a link \
             itself and would look for it on the PS4: use this computer's network address in \
             the link, or pick the file from this computer instead",
        )));
    }
    let (file, probe) = match crate::link::open(url).await {
        Ok(v) => v,
        Err(e) => return Err(Box::new(crate::link::link_err(&e))),
    };
    let head = match file.read_at(0, HEADER_NEED as u64).await {
        Ok(h) => h,
        Err(e) => return Err(Box::new(crate::link::link_err(&e))),
    };
    let Some(info) = (head.len() >= HEADER_NEED)
        .then(|| parse_header(&head))
        .flatten()
    else {
        return Err(Box::new(api_err(
            StatusCode::BAD_REQUEST,
            "not_a_package",
            "the link is not a PS4 package",
        )));
    };
    let Some(ty) = info.bgft_type else {
        return Err(Box::new(api_err(
            StatusCode::BAD_REQUEST,
            "unsupported",
            format!(
                "this kind of package (type 0x{:x}) cannot be installed",
                info.content_type
            ),
        )));
    };
    if info.size != probe.size {
        return Err(Box::new(api_err(
            StatusCode::BAD_REQUEST,
            "not_a_package",
            format!(
                "the link serves {} bytes but the package's header says {}: an incomplete file?",
                probe.size, info.size
            ),
        )));
    }
    Ok((info, probe, ty, file))
}

/// Whether `src` (what an install route takes) is there and can be installed now: the answer the
/// install would give when not.
pub(crate) async fn check_source(src: &str, addr: &str) -> Result<(), Box<Response>> {
    if crate::console_source::is_console(src) {
        // Asked only before the game on the PS4 goes, which a copy from another PS4 never does.
        Err(Box::new(crate::console_match::never_replaces()))
    } else if crate::link::is_link(src) {
        open_link(src.trim(), addr).await.map(|_| ())
    } else {
        open_source(src).await.map(|_| ())
    }
}

/// Install from an http link: the PS4 downloads the package straight from `url`. The engine reads
/// its size (HEAD) and header (a ranged read) first, to refuse what is not a whole PS4 package.
async fn install_link(
    st: &AppState,
    addr: String,
    url: &str,
    run: &crate::install_runs::RunHandle,
    (info, probe, ty, _): LinkPkg,
    over: bool,
) -> Response {
    run.update(|r| {
        r.content_id = Some(info.content_id.clone());
        r.title_id = Some(info.title_id.clone());
        r.kind = Some(ty.to_string());
        r.size = Some(probe.size);
        r.patch = info.patch;
        r.url = Some(url.to_string());
    });
    run.skip("deliver", "the PS4 downloads it from the link itself");
    run.phase("install");
    ps4upload_core::clog!(
        Info,
        "install",
        "link {} ({ty}, {} bytes) to {addr}",
        info.content_id,
        probe.size
    );
    let body = json!({
        "op": "start_url",
        "url": url,
        "content_id": info.content_id,
        "type": ty,
        "size": probe.size.to_string(),
        "patch": if info.patch { "1" } else { "0" },
        "over": if over { "1" } else { "0" },
    });
    let r = crate::api::text_call_pub(
        st,
        Some(addr.clone()),
        ps4upload_ava1::gen::METHOD_PKG_INSTALL,
        body,
    )
    .await;
    let r = crate::api::install_through_nexhen(&addr, run, url, r).await;
    if r.status() != StatusCode::OK {
        return r;
    }
    let bytes = axum::body::to_bytes(r.into_body(), 64 << 10)
        .await
        .unwrap_or_default();
    let mut v: serde_json::Value = serde_json::from_slice(&bytes).unwrap_or_default();
    if let Some(o) = v.as_object_mut() {
        o.insert("content_id".into(), json!(info.content_id));
        o.insert("title_id".into(), json!(info.title_id));
        o.insert("type".into(), json!(ty));
        o.insert("size".into(), json!(probe.size));
        o.insert("patch".into(), json!(info.patch));
        o.insert("url".into(), json!(url));
        o.insert("ranges".into(), json!(probe.ranges));
    }
    Json(v).into_response()
}

/// A package on a saved source: opened, and its header read.
async fn read_remote_info(src: &str) -> Result<(Src, PkgInfo, u64), Box<Response>> {
    let (file, _) = crate::sources::api::open_file(src)
        .await
        .map_err(|e| Box::new(crate::sources::api::remote_err(&e)))?;
    let size = file.size();
    let head = file
        .read_at(0, HEADER_NEED as u64)
        .await
        .map_err(|e| Box::new(crate::sources::api::remote_err(&e)))?;
    let not = |m: &str| Box::new(api_err(StatusCode::BAD_REQUEST, "not_a_package", m));
    if head.len() < HEADER_NEED {
        return Err(not("this is not a PS4 package (too short)"));
    }
    let info = parse_header(&head).ok_or_else(|| not("this is not a PS4 package"))?;
    Ok((Src::Remote(file, src.to_string()), info, size))
}

/// The package at `path` on a PS4: its header, read over the helper.
pub(crate) async fn info_on_console(
    c: &ps4upload_ava1::Client,
    addr: &str,
    path: &str,
) -> Option<PkgInfo> {
    let head = c
        .fs_read(addr, path, 0, HEADER_NEED as u32)
        .await
        .ok()?
        .data;
    (head.len() >= HEADER_NEED)
        .then(|| parse_header(&head))
        .flatten()
}

/// A split package on this computer (its first file `src`): its header, read across its parts.
fn read_split_info(src: &str, parts: Vec<(PathBuf, u64)>) -> Result<(Src, PkgInfo, u64), String> {
    let n = parts.len();
    let file = crate::split_pkg::SplitFile::new(parts);
    let size = crate::sources::RemoteFile::size(&file);
    let head = file
        .read_at_blocking(0, HEADER_NEED as u64)
        .map_err(|e| format!("{src}: {e}"))?;
    let info = parse_header(&head).ok_or_else(|| "this is not a PS4 package".to_string())?;
    ps4upload_core::clog!(
        Info,
        "install",
        "{src} is a split package of {n} parts, {size} bytes"
    );
    Ok((Src::Remote(Arc::new(file), src.to_string()), info, size))
}

fn read_info(path: &Path) -> Result<(PkgInfo, u64), String> {
    use std::io::Read;
    let mut f = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let size = f.metadata().map_err(|e| e.to_string())?.len();
    let mut b = vec![0u8; HEADER_NEED];
    f.read_exact(&mut b)
        .map_err(|_| "this is not a PS4 package (too short)".to_string())?;
    let info = parse_header(&b).ok_or_else(|| "this is not a PS4 package".to_string())?;
    Ok((info, size))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(ty: u32, flags: u32, size: u64) -> Vec<u8> {
        let mut b = vec![0u8; HEADER_NEED];
        b[..4].copy_from_slice(b"\x7fCNT");
        b[0x40..0x64].copy_from_slice(b"UP0102-CUSA33878_00-SLUS007480000000");
        b[0x74..0x78].copy_from_slice(&ty.to_be_bytes());
        b[0x78..0x7c].copy_from_slice(&flags.to_be_bytes());
        b[0x430..0x438].copy_from_slice(&size.to_be_bytes());
        b
    }

    /// The next pieces are read while one is being sent, no more than `ahead` of them (and the one
    /// in hand), and reading stops with the one who takes them.
    #[tokio::test]
    async fn a_package_is_read_a_little_ahead() {
        use futures_util::StreamExt as _;
        let reads = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let of = |ahead: usize, len: u64| {
            let reads = Arc::clone(&reads);
            read_ahead(100, len, ahead, move |at, left| {
                reads.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let piece = vec![(at % 251) as u8; left.min(10) as usize];
                async move { Ok(axum::body::Bytes::from(piece)) }
            })
        };
        let settle = || tokio::time::sleep(Duration::from_millis(60));
        let mut s = Box::pin(of(2, 1000));
        let first = s.next().await.unwrap().unwrap();
        assert_eq!((first.len(), first[0]), (10, 100));
        settle().await;
        let n = reads.load(std::sync::atomic::Ordering::SeqCst);
        assert!((3..=4).contains(&n), "{n} reads");
        drop(s);
        settle().await;
        let after = reads.load(std::sync::atomic::Ordering::SeqCst);
        assert!(after <= n + 1, "{after} reads after nobody listens");
        // Whole, in order, to the last byte.
        let all: Vec<_> = of(3, 95).map(|b| b.unwrap()).collect().await;
        assert_eq!(all.iter().map(|b| b.len()).sum::<usize>(), 95);
        assert_eq!(all.last().unwrap()[0], 190);
        // A failed read is the last thing it says.
        let bad = read_ahead(0, 50, 2, |at, _| async move {
            match at {
                0 => Ok(axum::body::Bytes::from_static(b"0123456789")),
                _ => Err(std::io::Error::other("gone")),
            }
        });
        let said: Vec<_> = bad.map(|r| r.is_ok()).collect().await;
        assert_eq!(said, [true, false]);
    }

    /// A package an install may still ask for is in use however long ago it last did; one whose
    /// install is over, only for a moment.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_package_is_in_use_until_its_install_is_over() {
        let st = crate::tests::state(None);
        let host = PkgHost::default();
        let token = host.register(Path::new("/games/a.pkg"), 10);
        let url = format!("http://192.0.2.1:19311/pkg-host/{token}/a.pkg");
        host.describe(&token, &url, "a");
        let used = || host.sources_in_use(Duration::ZERO);
        assert_eq!(used(), ["/games/a.pkg"]);
        let begin = || {
            let run = crate::install_runs::RunHandle::begin(&st, "192.0.2.77", "stream", "a");
            run.update(|r| r.url = Some(url.clone()));
            run
        };
        let run = begin();
        run.fail("install_lost", "it stopped answering", None);
        assert_eq!(used(), ["/games/a.pkg"], "the PS4 may be in rest mode");
        begin().finish("in");
        assert!(used().is_empty());
        assert_eq!(host.sources_in_use(IDLE_LIMIT), ["/games/a.pkg"]);
    }

    /// A split package (`Game_0.pkg`, `Game_1.pkg`) streams as one: its header says the size of
    /// all its parts, and the whole is what is served.
    #[tokio::test]
    async fn a_split_package_is_served_whole() {
        let d = crate::test_tmp::temp_path(format!("ps4upload-split-src-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let total = HEADER_NEED as u64 + 3000;
        let mut first = header(0x1A, 0, total);
        first.extend(std::iter::repeat_n(1u8, 1000));
        std::fs::write(d.join("Game_0.pkg"), &first).unwrap();
        std::fs::write(d.join("Game_1.pkg"), vec![2u8; 2000]).unwrap();
        let src = d.join("Game_0.pkg").display().to_string();
        let Ok((Src::Remote(file, _), info, size, ty)) = open_source(&src).await else {
            panic!("a split package opens as one");
        };
        assert_eq!((size, info.size, ty), (total, total, "PS4GD"));
        let tail = file.read_at(total - 2001, 2).await.unwrap();
        assert_eq!(tail, [1, 2]);
        // Its first part alone, renamed: an incomplete copy.
        std::fs::rename(d.join("Game_1.pkg"), d.join("Other.bin")).unwrap();
        assert!(open_source(&src).await.is_err());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[tokio::test]
    async fn a_package_is_still_served_after_this_computer_slept() {
        let host = PkgHost::default();
        let token = host.register(Path::new("/games/a.pkg"), 10);
        crate::awake::sleep(IDLE_LIMIT * 2);
        assert!(host.lookup(&token).is_some(), "the PS4 goes on with it");
        assert_eq!(host.list().len(), 1);
        // Awake, a registration nobody asks for ends as ever.
        crate::awake::pass(IDLE_LIMIT);
        assert!(host.list().is_empty());
        assert!(host.lookup(&token).is_none());
    }

    /// What goes out is timed with a request open for as long as the PS4 takes it, also one it cuts
    /// short.
    #[tokio::test(flavor = "multi_thread")]
    async fn how_a_package_goes_out_is_kept() {
        let slow = |ms| async move {
            tokio::time::sleep(Duration::from_millis(ms)).await;
            Ok(axum::body::Bytes::from(vec![0u8; 1000]))
        };
        let host = Arc::new(PkgHost::default());
        let token = host.register(Path::new("/x/game.pkg"), 3000);
        let ask = || {
            let pieces = futures_util::stream::iter([30u64, 30, 30]).then(slow);
            Box::pin(watched(&host, &token, pieces))
        };
        let now = || host.entries.lock().unwrap()[&token].flow.totals();
        let mut whole = ask();
        while let Some(p) = whole.next().await {
            assert_eq!(p.unwrap().len(), 1000);
        }
        drop(whole);
        let (bytes, read, _, open) = now();
        assert_eq!((bytes, open), (3000, 0));
        assert!(read >= Duration::from_millis(90));
        let mut cut = ask();
        cut.next().await.unwrap().unwrap();
        assert_eq!(now().3, 1);
        tokio::time::sleep(Duration::from_millis(50)).await;
        drop(cut);
        let (bytes, _, wait, open) = now();
        assert_eq!((bytes, open), (4000, 0));
        assert!(wait >= Duration::from_millis(50));
        assert_eq!(host.list()[0].sent, 4000);
    }

    /// Reading is a cause only where this computer's drive is read.
    #[test]
    fn a_slow_server_is_not_told_as_this_computers_drive() {
        let host = PkgHost::default();
        let here = host.register(Path::new("/x/game.pkg"), 9);
        let far = Src::Remote(
            Arc::new(crate::split_pkg::SplitFile::new(Vec::new())),
            "remote://nas/game.pkg".into(),
        );
        let far = host.register_src(far, 9);
        let says = |reading| Lately {
            bytes_per_sec: 20_000_000,
            reading,
        };
        for (token, reading, told) in [
            (&here, true, true),
            (&far, true, false),
            (&far, false, true),
        ] {
            host.say_lately(token, says(reading));
            assert_eq!(host.lately(token), told.then(|| says(reading)));
        }
    }

    #[test]
    fn headers() {
        let i = parse_header(&header(0x1A, 0x0A00_0000, 4_971_429_888)).unwrap();
        assert_eq!(i.title_id, "CUSA33878");
        assert_eq!(i.bgft_type, Some("PS4GD"));
        assert!(!i.patch);
        assert_eq!(i.size, 4_971_429_888);
        assert!(parse_header(&header(0x1A, 0x0040_0000, 1)).unwrap().patch);
        assert_eq!(
            parse_header(&header(0x1B, 0, 1)).unwrap().bgft_type,
            Some("PS4AC")
        );
        assert_eq!(parse_header(&header(0x99, 0, 1)).unwrap().bgft_type, None);
        let mut bad = header(0x1A, 0, 1);
        bad[1] = b'X';
        assert!(parse_header(&bad).is_none());
        assert!(parse_header(&header(0x1A, 0, 1)[..HEADER_NEED - 1]).is_none());
    }

    #[test]
    fn ranges() {
        assert_eq!(parse_range(None, 100), Ok(None));
        assert_eq!(parse_range(Some("bytes=0-9"), 100), Ok(Some((0, 9))));
        assert_eq!(parse_range(Some("bytes=90-"), 100), Ok(Some((90, 99))));
        assert_eq!(parse_range(Some("bytes=-10"), 100), Ok(Some((90, 99))));
        assert_eq!(parse_range(Some("bytes=50-500"), 100), Ok(Some((50, 99))));
        assert_eq!(parse_range(Some("bytes=100-"), 100), Err(()));
        assert_eq!(parse_range(Some("bytes=9-3"), 100), Err(()));
        assert_eq!(parse_range(Some("bytes=0-1,5-6"), 100), Ok(None));
        // An empty file has no last bytes (this once took one from zero).
        assert_eq!(parse_range(Some("bytes=-5"), 0), Err(()));
    }

    #[test]
    fn a_package_is_still_served_after_the_engine_starts_again() {
        let dir = crate::test_tmp::temp_path(format!("ps4upload-pkgkeep-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (a, b) = (dir.join("a.pkg"), dir.join("b.pkg"));
        std::fs::write(&a, b"aaaa").unwrap();
        std::fs::write(&b, b"bbbb").unwrap();
        let file = dir.join(FILE);
        let host = PkgHost::with_file(file.clone());
        let (ta, tb) = (host.register(&a, 4), host.register(&b, 4));
        // Another file took its place meanwhile: that is not what the PS4 was promised.
        std::fs::write(&b, b"other").unwrap();
        let again = PkgHost::with_file(file);
        assert!(again.lookup(&ta).is_some());
        assert!(again.lookup(&tb).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A split package's link works after a restart too, while all its parts are there.
    #[test]
    fn a_split_package_is_still_served_after_the_engine_starts_again() {
        let dir = crate::test_tmp::temp_path(format!("ps4upload-splitkeep-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let first = dir.join("Game_0.pkg");
        std::fs::write(&first, b"\x7fCNT").unwrap();
        std::fs::write(dir.join("Game_1.pkg"), b"more").unwrap();
        let file = dir.join(FILE);
        let parts = crate::split_pkg::parts_of(&first).unwrap();
        let set = crate::split_pkg::SplitFile::new(parts);
        let src = Src::Remote(Arc::new(set), first.display().to_string());
        let token = PkgHost::with_file(file.clone()).register_src(src, 8);
        let again = PkgHost::with_file(file.clone());
        assert!(matches!(again.lookup(&token), Some((Src::Remote(..), 8))));
        std::fs::remove_file(dir.join("Game_1.pkg")).unwrap();
        assert!(PkgHost::with_file(file).lookup(&token).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn serves_only_registered_files_with_ranges() {
        let dir = crate::test_tmp::temp_path(format!("ps4upload-pkghost-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("x.pkg");
        let data: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
        std::fs::write(&f, &data).unwrap();
        let host = Arc::new(PkgHost::default());
        let token = host.register(&f, data.len() as u64);
        let app = Router::new()
            .route("/pkg-host/{token}/{name}", get(serve).head(serve))
            .with_state(host.clone());
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let a = l.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
        let get = |path: String, range: Option<&'static str>| async move {
            use tokio::io::AsyncWriteExt;
            let mut s = tokio::net::TcpStream::connect(a).await.unwrap();
            let r = range.map(|r| format!("Range: {r}\r\n")).unwrap_or_default();
            s.write_all(
                format!("GET {path} HTTP/1.1\r\nHost: x\r\n{r}Connection: close\r\n\r\n")
                    .as_bytes(),
            )
            .await
            .unwrap();
            let mut out = Vec::new();
            s.read_to_end(&mut out).await.unwrap();
            out
        };
        let whole = get(format!("/pkg-host/{token}/a.pkg"), None).await;
        assert!(whole.starts_with(b"HTTP/1.1 200"));
        assert!(whole.ends_with(&data[data.len() - 1000..]));
        let part = get(format!("/pkg-host/{token}/a.pkg"), Some("bytes=1000-1009")).await;
        let text = String::from_utf8_lossy(&part);
        assert!(text.starts_with("HTTP/1.1 206"), "{text}");
        assert!(
            text.contains("content-range: bytes 1000-1009/300000"),
            "{text}"
        );
        assert!(part.ends_with(&data[1000..1010]));
        let nope = get(
            "/pkg-host/00000000000000000000000000000000/a.pkg".into(),
            None,
        )
        .await;
        assert!(nope.starts_with(b"HTTP/1.1 404"));
        let other = get("/api/version".into(), None).await;
        assert!(other.starts_with(b"HTTP/1.1 404"));

        // A package on a network source is read from it as the PS4 asks, ranges too.
        let big: Vec<u8> = (0..(9u32 << 20)).map(|i| (i % 249) as u8).collect();
        let mem = crate::sources::MemFs::new(&[("/g/x.pkg", big.as_slice())]);
        let file = {
            use crate::sources::RemoteFs;
            mem.open("/g/x.pkg").await.unwrap()
        };
        let remote = host.register_src(
            Src::Remote(file, "remote://nas-1/g/x.pkg".into()),
            big.len() as u64,
        );
        assert!(host.served_within(Path::new("remote://nas-1/g/x.pkg"), IDLE_LIMIT));
        let whole = get(format!("/pkg-host/{remote}/x.pkg"), None).await;
        assert!(whole.starts_with(b"HTTP/1.1 200"));
        assert!(whole.ends_with(&big[big.len() - 5000..]));
        let at = 5u64 << 20;
        let part = get(
            format!("/pkg-host/{remote}/x.pkg"),
            Some("bytes=5242880-5242899"),
        )
        .await;
        assert!(String::from_utf8_lossy(&part).starts_with("HTTP/1.1 206"));
        assert!(part.ends_with(&big[at as usize..at as usize + 20]));

        // The list says what is served and how much went out; a stopped link is a 404.
        host.describe(
            &token,
            "http://192.0.2.5:19311/pkg-host/t/a.pkg",
            "UP0000-CUSA00001_00-X",
        );
        let listed = host.list();
        assert_eq!(listed.len(), 2);
        let x = listed.iter().find(|l| l.id == token).unwrap();
        assert_eq!(x.name, "UP0000-CUSA00001_00-X");
        assert_eq!(x.url, "http://192.0.2.5:19311/pkg-host/t/a.pkg");
        assert_eq!(x.size, data.len() as u64);
        assert_eq!(x.requests, 2);
        assert_eq!(x.sent, data.len() as u64 + 10);
        let r = listed.iter().find(|l| l.id == remote).unwrap();
        assert_eq!(r.name, "x.pkg");
        assert_eq!(r.src, "remote://nas-1/g/x.pkg");
        assert_eq!(host.stop(&[token.clone(), "nope".into()]), 1);
        assert_eq!(host.list().len(), 1);
        let gone = get(format!("/pkg-host/{token}/a.pkg"), None).await;
        assert!(gone.starts_with(b"HTTP/1.1 404"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
