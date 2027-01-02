//! Sessions with PS4 helpers, and the management calls on them.
//!
//! The same identity and trust model as ps5upload's engine (SPEC.md §5 of AVA1):
//!
//! - `<dir>/identity`: this engine's key pair, made on first use.
//! - `<dir>/peers`: the consoles this engine trusts (paired, or launched by it).
//! - `<dir>/launch_tokens`: one-use tokens stamped into each helper this engine sends, so the
//!   helper it launched proves itself and no pairing code is needed either way.
//! - `<dir>/consoles`: `host key` pins. A different key at a pinned address is refused
//!   (`WrongPeer`), never re-pinned silently.
//!
//! A console keeps one session per identity, so this keeps one per console and shares it.

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ava1::keys::Identity;
use ava1::launch::LaunchTokens;
use ava1::peers::PeerStore;
use ava1::session::{connect_expecting, RpcReply, Session, Timing};
use ava1::wire::Message;
use ava1::Ava1Error;

use crate::gen;

/// The name this engine gives itself in the handshake.
pub const CLIENT_NAME: &str = "ps4upload";
/// How long a connect and handshake may take: an unreachable console must not hold a request.
pub const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);
/// The same through Tailscale: a relay can take over a second each way.
const HANDSHAKE_TIMEOUT_AWAY: Duration = Duration::from_secs(12);
/// `node.status`'s bound through Tailscale.
const STATUS_TIMEOUT_AWAY: Duration = Duration::from_secs(8);
/// A management call's bound.
pub const CALL_TIMEOUT: Duration = Duration::from_secs(10);
/// A rename first puts the small files of a finished upload in their places, for up to 20 s
/// (payload settle.h).
const RENAME_TIMEOUT: Duration = Duration::from_secs(30);
/// `node.status`'s bound: a helper answers it in milliseconds.
pub const STATUS_TIMEOUT: Duration = Duration::from_secs(3);
/// `node.shutdown`'s bound (the payload send gives the whole ask 5 s).
pub const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(2);
/// Calls to one console at once. The helper runs 8 per session and answers "busy" beyond that:
/// the other two are for the calls that must not wait ([`is_urgent`]).
const CALLS_AT_ONCE: usize = 6;
/// The first and longest waits before a busy console is asked again.
const BUSY_WAIT: Duration = Duration::from_millis(25);
const BUSY_WAIT_MAX: Duration = Duration::from_millis(400);
/// How long the console may take to check a typed pairing code.
pub const PAIR_TIMEOUT: Duration = Duration::from_secs(15);

/// A failed call as the API reports it: a stable token the client keys on, and a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    pub reason: &'static str,
    pub message: String,
}

/// Nothing listens on the helper's port.
pub const HELPER_NOT_RUNNING: &str = "helper_not_running";
/// The console has not accepted this engine yet.
pub const NOT_PAIRED: &str = "not_paired";
/// Another console answers at a pinned address.
pub const WRONG_CONSOLE: &str = "wrong_console";
/// A helper answered with a newer protocol than this engine speaks.
pub const HELPER_TOO_NEW: &str = "helper_too_new";
/// A helper answered but what it said cannot be used (an older or other build).
pub const HELPER_UNREADABLE: &str = "helper_unreadable";
/// The helper does not have this method (unknown method, or it answers "unsupported"): the
/// feature is not available on this helper, which is not a failure of the console.
pub const UNSUPPORTED: &str = "unsupported";
/// The helper refused the call itself (a bad path, a missing file...).
pub const REFUSED: &str = "refused";
/// No answer in time, or the network failed.
pub const UNREACHABLE: &str = "unreachable";

/// Why a helper that answers has not let this engine in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotIn {
    /// The PS4 shows a code on the TV: type it ([`Client::pair`]).
    Code,
    /// It takes no new devices. [`classify`] cannot tell a helper that waits for someone's Allow
    /// from one too old to ask (the engine's status route looks further).
    Closed,
    /// Someone blocked this engine there.
    Blocked,
}

/// [`NotIn`] for a failure that means it; `None` for any other.
pub fn not_in(e: &Ava1Error) -> Option<NotIn> {
    match e {
        Ava1Error::NotPaired => Some(NotIn::Code),
        Ava1Error::Refused { code, message }
            if *code == gen::ERR_PAIRING_CLOSED || *code == gen::ERR_NOT_PAIRED =>
        {
            Some(if message.contains("blocked") {
                NotIn::Blocked
            } else {
                NotIn::Closed
            })
        }
        _ => None,
    }
}

/// Maps an AVA1 failure to what the person can act on.
pub fn classify(e: &Ava1Error) -> Failure {
    let (reason, message) = match e {
        Ava1Error::Io(io) if io.kind() == io::ErrorKind::ConnectionRefused => (
            HELPER_NOT_RUNNING,
            "The PS4Upload helper is not running on this PS4 (nothing answers on port 9130). \
             Send the helper first."
                .to_string(),
        ),
        Ava1Error::NotPaired => (
            NOT_PAIRED,
            "This PS4 has not accepted this computer yet. Send the helper from this app, which \
             pairs it, or pair with the code the PS4 shows."
                .to_string(),
        ),
        Ava1Error::Refused { code, .. } if *code == gen::ERR_PAIRING_CODE => (
            NOT_PAIRED,
            "That is not the code on the TV. A new code is shown there now: type that one."
                .to_string(),
        ),
        e if not_in(e) == Some(NotIn::Blocked) => (
            NOT_PAIRED,
            "This PS4 has blocked this device. Unblock it in PS4Upload on another device."
                .to_string(),
        ),
        Ava1Error::Refused { code, .. }
            if *code == gen::ERR_NOT_PAIRED || *code == gen::ERR_PAIRING_CLOSED =>
        {
            (
                NOT_PAIRED,
                "This PS4 has not accepted this computer yet.".to_string(),
            )
        }
        Ava1Error::WrongPeer => (
            WRONG_CONSOLE,
            "A different console answers at this address than the one met there before."
                .to_string(),
        ),
        Ava1Error::Version { min, ours, .. } if min > ours => (
            HELPER_TOO_NEW,
            "A newer PS4Upload helper is running on this PS4. Update this app.".to_string(),
        ),
        Ava1Error::Version { .. }
        | Ava1Error::Header(_)
        | Ava1Error::Decode(_)
        | Ava1Error::Noise(_)
        | Ava1Error::BadTag
        | Ava1Error::Unexpected(_)
        | Ava1Error::WeakKey
        | Ava1Error::PairingCommitMismatch => (
            HELPER_UNREADABLE,
            format!(
                "A helper is running on this PS4 but this app cannot read its answers (most \
                 often another version sent it): {e}"
            ),
        ),
        Ava1Error::Refused { code, message }
            if *code == gen::ERR_UNKNOWN_METHOD || message.contains("unsupported") =>
        {
            (
                UNSUPPORTED,
                "Not available on this PS4's helper yet.".to_string(),
            )
        }
        Ava1Error::Refused { .. } => (REFUSED, e.to_string()),
        _ => (UNREACHABLE, e.to_string()),
    };
    Failure { reason, message }
}

/// The host part of `console` (`10.0.0.5`, `10.0.0.5:9130`, `[fe80::1]:9130`, `ps4.local`).
pub fn host_of(console: &str) -> String {
    let c = console.trim();
    if let Some(rest) = c.strip_prefix('[') {
        return rest.split(']').next().unwrap_or_default().to_string();
    }
    match c.rsplit_once(':') {
        Some((h, p)) if !h.contains(':') && p.chars().all(|c| c.is_ascii_digit()) => h.to_string(),
        _ => c.to_string(),
    }
}

/// One console's turn-taking.
struct Console {
    /// Held while a session is opened: one handshake at a time, and no other console waits for it.
    opening: tokio::sync::Mutex<()>,
    calls: tokio::sync::Semaphore,
}

/// Writes `text` to `p`, on the disk before it takes its name: a power cut in between left an empty
/// file, and with it no PS4's key was known any more.
fn put(p: &Path, text: &str) -> io::Result<()> {
    let tmp = ava1::fslock::TmpGuard::new(ava1::fslock::unique_tmp(p));
    let mut f = std::fs::File::create(tmp.path())?;
    io::Write::write_all(&mut f, text.as_bytes())?;
    // (A network share may have no such flush: written there all the same.)
    let _ = f.sync_all();
    drop(f);
    std::fs::rename(tmp.path(), p)?;
    tmp.disarm();
    Ok(())
}

/// This engine's AVA1 side: identity, trust and one session per console.
pub struct Client {
    dir: PathBuf,
    me: Arc<Identity>,
    peers: Arc<Mutex<PeerStore>>,
    tokens: LaunchTokens,
    port: u16,
    /// Ports of single hosts (tests with two stand-in PS4s on one computer).
    ports: HashMap<String, u16>,
    timing: Timing,
    sessions: tokio::sync::Mutex<HashMap<String, Arc<Session>>>,
    consoles: Mutex<HashMap<String, Arc<Console>>>,
    /// Handshakes waiting for the code the console shows (one per console): kept so the code on
    /// the TV stays the one the next `pair` is checked against.
    pending: tokio::sync::Mutex<HashMap<String, Session>>,
    on_session: Mutex<Option<SessionHook>>,
    /// The hosts last dialled through Tailscale (core's route.rs): their calls get longer.
    away: Mutex<std::collections::HashSet<String>>,
    /// When each host last let this engine in or answered it.
    answered: Mutex<HashMap<String, std::time::Instant>>,
}

/// Hears the host of a session that just opened.
type SessionHook = Arc<dyn Fn(&str) + Send + Sync>;

impl Client {
    /// Opens (or creates) the identity and trust store in `dir`.
    pub fn open(dir: &Path) -> io::Result<Client> {
        std::fs::create_dir_all(dir)?;
        let me = Identity::load_or_create(&dir.join("identity"))?;
        let peers = PeerStore::load_or_unreadable(&dir.join("peers"))
            .with_launch_tokens(LaunchTokens::at(&dir.join("launch_tokens")));
        Ok(Client {
            dir: dir.to_path_buf(),
            me: Arc::new(me),
            peers: Arc::new(Mutex::new(peers)),
            tokens: LaunchTokens::at(&dir.join("launch_tokens")),
            // PS4Upload's own port, not AVA1's default (9130, PS5Upload's helper).
            port: ps4upload_core::HELPER_PORT,
            ports: HashMap::new(),
            timing: Timing {
                handshake: HANDSHAKE_TIMEOUT,
                ..Timing::default()
            },
            sessions: tokio::sync::Mutex::default(),
            consoles: Mutex::default(),
            pending: tokio::sync::Mutex::default(),
            on_session: Mutex::default(),
            away: Mutex::default(),
            answered: Mutex::default(),
        })
    }

    /// Sessions go to this port instead of 9130 (tests).
    pub fn with_port(mut self, port: u16) -> Client {
        self.port = port;
        self
    }

    #[cfg(any(test, feature = "test-node"))]
    /// A port for one host only (tests).
    pub fn with_port_for(mut self, host: &str, port: u16) -> Client {
        self.ports.insert(host.to_string(), port);
        self
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// This engine's public key.
    pub fn public_key(&self) -> [u8; 32] {
        self.me.public()
    }

    /// Trusts the console with `key` without pairing (a console this engine knows by other
    /// means; tests).
    pub fn trust(&self, key: [u8; 32], name: &str) -> io::Result<()> {
        self.peers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .add(key, name)
    }

    /// Stamps this engine's key and a fresh launch token into a helper ELF's trust slot, so the
    /// helper trusts this engine and proves to it that it is the one launched. `Err` is a reason
    /// to log, never a reason not to send: an unstamped helper still runs and pairs by code.
    pub fn stamp_helper(&self, elf: &mut [u8]) -> Result<(), String> {
        let key = self.me.public();
        ava1::trust::stamp_program(elf, Some(&key), || match self.tokens.issue() {
            Ok(t) => Some(t),
            Err(e) => {
                ps4upload_core::clog!(Warn, "ava1", "launch token not recorded: {e}");
                None
            }
        })
    }

    /// Stamps this engine's key alone into a helper ELF, for a file that is started again and again:
    /// the helper trusts this engine; this engine keeps the helper's key when it first meets it.
    pub fn stamp_key(&self, elf: &mut [u8]) -> Result<(), String> {
        ava1::trust::stamp_program(elf, Some(&self.me.public()), || None)
    }

    fn dial(&self, host: &str) -> String {
        let port = self.ports.get(host).copied().unwrap_or(self.port);
        ps4upload_core::payload::join_host_port(host, port)
    }

    /// The key this engine pinned for `console` when it first met it there, if it did (the
    /// console app's pairing follows a console that moved by it: play_app.rs).
    pub fn pinned_key(&self, console: &str) -> Option<[u8; 32]> {
        self.pinned(&host_of(console))
    }

    fn pinned(&self, host: &str) -> Option<[u8; 32]> {
        let text = std::fs::read_to_string(self.dir.join("consoles")).ok()?;
        pinned_in(&text, host)
    }

    /// Records `host -> key` (first pin only: a changed key was already refused).
    fn pin(&self, host: &str, key: [u8; 32]) {
        let p = self.dir.join("consoles");
        let Ok(_lock) = ava1::fslock::lock(&p) else {
            return;
        };
        let mut lines: Vec<String> = std::fs::read_to_string(&p)
            .unwrap_or_default()
            .lines()
            .filter(|l| l.split_once(' ').map(|(h, _)| h) != Some(host))
            .map(String::from)
            .collect();
        lines.push(format!("{host} {}", ava1::hex::encode(&key)));
        let _ = put(&p, &(lines.join("\n") + "\n"));
    }

    /// Takes the key of `host` out again; whether there was one.
    fn unpin(&self, host: &str) -> std::io::Result<bool> {
        let p = self.dir.join("consoles");
        let _lock = ava1::fslock::lock(&p)?;
        let text = match std::fs::read_to_string(&p) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(e),
        };
        let others: Vec<&str> = text
            .lines()
            .filter(|l| l.split_once(' ').map(|(h, _)| h) != Some(host))
            .collect();
        if others.len() == text.lines().count() {
            return Ok(false);
        }
        let mut left = others.join("\n");
        if !left.is_empty() {
            left.push('\n');
        }
        put(&p, &left)?;
        Ok(true)
    }

    async fn handshake(&self, host: &str) -> Result<Session, Ava1Error> {
        // The home network first; the engine's Tailscale way when that does not answer (core's
        // route.rs). The router may probe the home address, so it is asked off the async threads.
        if let Some(to) = routed(host, false).await {
            return self.handshake_at(host, &to, true).await;
        }
        let home = self.handshake_at(host, &self.dial(host), false).await;
        match &home {
            // No way to the console: the router looks again now.
            Err(Ava1Error::Io(_) | Ava1Error::Timeout) => match routed(host, true).await {
                Some(to) => self.handshake_at(host, &to, true).await,
                None => home,
            },
            _ => home,
        }
    }

    async fn handshake_at(&self, host: &str, dial: &str, away: bool) -> Result<Session, Ava1Error> {
        {
            let mut a = self.away.lock().unwrap_or_else(|e| e.into_inner());
            if away {
                a.insert(host.to_string());
            } else {
                a.remove(host);
            }
        }
        let timing = if away {
            Timing {
                handshake: self.timing.handshake.max(HANDSHAKE_TIMEOUT_AWAY),
                ..self.timing
            }
        } else {
            self.timing
        };
        connect_expecting(
            dial,
            self.pinned(host),
            self.me.clone(),
            self.peers.clone(),
            CLIENT_NAME,
            timing,
        )
        .await
    }

    /// `home`, or `away` when `console` was last dialled through Tailscale.
    fn wait_for(&self, console: &str, home: Duration, away: Duration) -> Duration {
        let a = self.away.lock().unwrap_or_else(|e| e.into_inner());
        if a.contains(&host_of(console)) {
            home.max(away)
        } else {
            home
        }
    }

    /// The key and name of whatever answers at `dial`: the first two handshake messages, then
    /// the connection ends. The console admits, pairs and lists nothing for it.
    pub async fn peek_console(&self, dial: &str, limit: Duration) -> Result<Peeked, Ava1Error> {
        tokio::time::timeout(limit, peek(dial, &self.me))
            .await
            .unwrap_or(Err(Ava1Error::Timeout))
    }

    /// The addresses this engine met the console with `key` at.
    pub fn hosts_pinned_to(&self, key: &[u8; 32]) -> Vec<String> {
        let text = std::fs::read_to_string(self.dir.join("consoles")).unwrap_or_default();
        pinned_hosts(&text, key)
    }

    /// Keeps a handshake that waits for the code on the TV (closing an older one).
    async fn hold_pending(&self, host: &str, s: Session) {
        let old = self.pending.lock().await.insert(host.to_string(), s);
        if let Some(old) = old {
            old.close().await;
        }
    }

    fn console(&self, host: &str) -> Arc<Console> {
        self.consoles
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entry(host.to_string())
            .or_insert_with(|| {
                Arc::new(Console {
                    opening: tokio::sync::Mutex::default(),
                    calls: tokio::sync::Semaphore::new(CALLS_AT_ONCE),
                })
            })
            .clone()
    }

    /// The open session with `host`, if there is one.
    async fn open_session(&self, host: &str) -> Option<Arc<Session>> {
        let mut sessions = self.sessions.lock().await;
        let s = sessions.get(host)?.clone();
        if s.is_closed() {
            sessions.remove(host);
            return None;
        }
        Some(s)
    }

    /// The session with `console`, opening one when there is none or it ended. A console that
    /// does not trust this engine yet is `NotPaired`: the handshake is kept (the PS4 shows its
    /// code for it) until [`Client::pair`] or the next attempt.
    pub async fn session(&self, console: &str) -> Result<Arc<Session>, Ava1Error> {
        let host = host_of(console);
        if let Some(s) = self.open_session(&host).await {
            return Ok(s);
        }
        let console = self.console(&host);
        let _opening = console.opening.lock().await;
        // Someone else may have opened it meanwhile.
        if let Some(s) = self.open_session(&host).await {
            return Ok(s);
        }
        // A code is already on the TV: no new handshake (it would replace that code).
        if let Some(p) = self.pending.lock().await.get(&host) {
            if !p.is_closed() && p.needs_user_pairing() {
                return Err(Ava1Error::NotPaired);
            }
        }
        let mut s = self.handshake(&host).await?;
        if s.needs_user_pairing() {
            self.hold_pending(&host, s).await;
            return Err(Ava1Error::NotPaired);
        }
        // The console already trusts this engine (it let it in by itself): keep its key.
        s.confirm_trusted()?;
        if self.pinned(&host).is_none() {
            self.pin(&host, s.peer_key());
        }
        let s = Arc::new(s);
        self.sessions.lock().await.insert(host.clone(), s.clone());
        self.note_answer(&host);
        let hook = self
            .on_session
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        if let Some(hook) = hook {
            hook(&host);
        }
        Ok(s)
    }

    fn note_answer(&self, host: &str) {
        let mut a = self.answered.lock().unwrap_or_else(|e| e.into_inner());
        a.insert(host.to_string(), std::time::Instant::now());
    }

    /// Whether `console` answered this engine within `within`. Asks nothing of the console; false
    /// once its helper was asked to exit.
    pub fn answered_within(&self, console: &str, within: Duration) -> bool {
        self.answered
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&host_of(console))
            .is_some_and(|t| t.elapsed() < within)
    }

    /// Whether a session with `console` is open now. Asks nothing of the console.
    pub async fn is_connected(&self, console: &str) -> bool {
        self.open_session(&host_of(console)).await.is_some()
    }

    /// `f` hears the host of every session opened from now on. It runs on the task that opened
    /// the session, so it must not block.
    pub fn on_session(&self, f: impl Fn(&str) + Send + Sync + 'static) {
        *self.on_session.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(f));
    }

    /// Pairs with `console` using the six-digit `code` its TV shows. With no handshake waiting,
    /// one is started (the TV then shows a code) and the answer is `NotPaired`; a wrong code
    /// starts a new handshake too (a new code on the TV) and answers the console's refusal.
    pub async fn pair(&self, console: &str, code: u32) -> Result<(), Ava1Error> {
        let host = host_of(console);
        let taken = self.pending.lock().await.remove(&host);
        let Some(mut s) = taken.filter(|s| !s.is_closed() && s.needs_user_pairing()) else {
            self.forget(console).await;
            return self.session(console).await.map(|_| ());
        };
        let confirmed = tokio::time::timeout(PAIR_TIMEOUT, s.confirm_pairing(code))
            .await
            .unwrap_or(Err(Ava1Error::Timeout));
        if let Err(e) = confirmed {
            s.close().await;
            // A new handshake, so the TV shows a fresh code for the next try.
            if let Ok(next) = self.handshake(&host).await {
                if next.needs_user_pairing() {
                    self.hold_pending(&host, next).await;
                } else {
                    next.close().await;
                }
            }
            return Err(e);
        }
        if self.pinned(&host).is_none() {
            self.pin(&host, s.peer_key());
        }
        s.close().await;
        self.forget(console).await;
        self.session(console).await.map(|_| ())
    }

    /// Forgets the key kept for the helper at `console`, because a person said that the PS4 there is
    /// theirs: it has a new one after the PS4 was reset or its PS4Upload folder deleted, and so has
    /// another PS4 at the same address. The next session keeps the key that answers then; whether
    /// the PS4 lets this engine in is still the PS4's to say. True when a key was kept.
    pub async fn forget_key(&self, console: &str) -> std::io::Result<bool> {
        let host = host_of(console);
        let console = self.console(&host);
        let _opening = console.opening.lock().await;
        let had = self.unpin(&host)?;
        self.pending.lock().await.remove(&host);
        self.sessions.lock().await.remove(&host);
        Ok(had)
    }

    /// Drops the session with `console` (the next call opens a new one).
    pub async fn forget(&self, console: &str) {
        self.sessions.lock().await.remove(&host_of(console));
    }

    /// Calls `method` with `body`; a non-OK status is `Refused` with the helper's text. A call
    /// that changes nothing is tried once more on a fresh session when the old one had died.
    pub async fn call(
        &self,
        console: &str,
        method: u16,
        body: &[u8],
        timeout: Duration,
    ) -> Result<Vec<u8>, Ava1Error> {
        let mut tries = if is_read_only(method) { 2 } else { 1 };
        loop {
            tries -= 1;
            let s = self.session(console).await?;
            let said = self.call_on(&s, console, method, body, timeout).await;
            if said.is_ok() {
                self.note_answer(&host_of(console));
            }
            match said {
                Ok(r) if r.status == gen::STATUS_OK => return Ok(r.body),
                Ok(r) => {
                    return Err(Ava1Error::Refused {
                        code: r.status,
                        message: refusal_text(&r.body),
                    })
                }
                Err(e) => {
                    let dead = s.is_closed() || matches!(e, Ava1Error::Lost(_) | Ava1Error::Closed);
                    if dead {
                        self.forget(console).await;
                    }
                    if !(dead && tries > 0) {
                        return Err(e);
                    }
                }
            }
        }
    }

    /// One call on `s`, in its turn among this console's. A console that is busy with other calls
    /// has not started this one (it answers so with no text: a method's own "busy" says why), so
    /// any method is asked again until `timeout` is over.
    async fn call_on(
        &self,
        s: &Session,
        console: &str,
        method: u16,
        body: &[u8],
        timeout: Duration,
    ) -> Result<RpcReply, Ava1Error> {
        use tokio::time::{timeout_at, Instant};
        let until = Instant::now() + timeout;
        let turns = self.console(&host_of(console));
        let mut wait = BUSY_WAIT;
        loop {
            let turn = if is_urgent(method) {
                None
            } else {
                Some(
                    timeout_at(until, turns.calls.acquire())
                        .await
                        .map_err(|_| Ava1Error::Timeout)?
                        .map_err(|_| Ava1Error::Closed)?,
                )
            };
            let left = until.saturating_duration_since(Instant::now());
            let r = s.rpc_within(method, body, left).await?;
            let busy = r.status == gen::ERR_BUSY && r.body.is_empty();
            if !busy || is_pad(method) || Instant::now() + wait >= until {
                return Ok(r);
            }
            drop(turn);
            // Up to 16 ms more, so calls refused together do not come back together.
            let [more] = ava1::keys::random_bytes::<1>().unwrap_or_default();
            tokio::time::sleep(wait + Duration::from_millis(u64::from(more % 16))).await;
            wait = (wait * 2).min(BUSY_WAIT_MAX);
        }
    }

    /// `node.status`. Each check is kept, phase by phase, as its console's last
    /// (`crate::timings`).
    pub async fn node_status(&self, console: &str) -> Result<gen::NodeStatus, Ava1Error> {
        use std::time::Instant;
        let host = host_of(console);
        let mut t = crate::timings::ConnectTiming {
            console: host.clone(),
            at_ms: crate::timings::now_ms(),
            ..Default::default()
        };
        let started = Instant::now();
        t.reused_session = self.open_session(&host).await.is_some();
        let r = async {
            if !t.reused_session {
                let opening = Instant::now();
                let s = self.session(console).await;
                t.handshake_ms = Some(opening.elapsed().as_millis() as u64);
                s?;
            }
            let asked = Instant::now();
            let b = self
                .call(
                    console,
                    gen::METHOD_NODE_STATUS,
                    &[],
                    self.wait_for(console, STATUS_TIMEOUT, STATUS_TIMEOUT_AWAY),
                )
                .await;
            t.status_ms = Some(asked.elapsed().as_millis() as u64);
            Ok(gen::NodeStatus::decode(&b?)?)
        }
        .await;
        t.total_ms = started.elapsed().as_millis() as u64;
        t.path = Some(
            if self.is_away(&host) {
                "tailnet"
            } else {
                "lan"
            }
            .to_string(),
        );
        match &r {
            Ok(s) => {
                t.ok = true;
                t.version = Some(s.version.clone()).filter(|v| !v.is_empty());
            }
            Err(e) => t.reason = Some(classify(e).reason.to_string()),
        }
        crate::timings::record(t);
        r
    }

    /// Whether `host` was last dialled through Tailscale.
    fn is_away(&self, host: &str) -> bool {
        self.away
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains(host)
    }

    /// `node.shutdown`: asks the helper to exit. True when it agreed. Its session ends with it.
    pub async fn node_shutdown(&self, console: &str) -> Result<(), Ava1Error> {
        let r = self
            .call(console, gen::METHOD_NODE_SHUTDOWN, &[], SHUTDOWN_TIMEOUT)
            .await;
        self.forget(console).await;
        self.answered
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&host_of(console));
        r.map(|_| ())
    }

    /// `fs.list`, one page (`limit` 0 = the helper's default of 256).
    pub async fn fs_list(
        &self,
        console: &str,
        path: &str,
        offset: u32,
        limit: u16,
    ) -> Result<gen::FsListResult, Ava1Error> {
        let req = gen::FsList {
            path: path.to_string(),
            offset,
            limit,
        };
        let b = self
            .call(console, gen::METHOD_FS_LIST, &req.to_bytes()?, CALL_TIMEOUT)
            .await?;
        Ok(gen::FsListResult::decode(&b)?)
    }

    /// `fs.stat`.
    pub async fn fs_stat(&self, console: &str, path: &str) -> Result<gen::FsStat, Ava1Error> {
        let req = gen::FsPath {
            path: path.to_string(),
        };
        let b = self
            .call(console, gen::METHOD_FS_STAT, &req.to_bytes()?, CALL_TIMEOUT)
            .await?;
        Ok(gen::FsStat::decode(&b)?)
    }

    /// `fs.mkdir`, with every missing parent.
    pub async fn fs_mkdir(&self, console: &str, path: &str) -> Result<(), Ava1Error> {
        let req = gen::FsMkdir {
            path: path.to_string(),
            mode: 0o777,
            parents: 1,
        };
        self.call(
            console,
            gen::METHOD_FS_MKDIR,
            &req.to_bytes()?,
            CALL_TIMEOUT,
        )
        .await
        .map(|_| ())
    }

    /// `fs.rename` on one drive (the helper refuses a move across drives); never over an
    /// existing name.
    pub async fn fs_rename(&self, console: &str, from: &str, to: &str) -> Result<(), Ava1Error> {
        let req = gen::FsRename {
            from: from.to_string(),
            to: to.to_string(),
            overwrite: 0,
        };
        self.call(
            console,
            gen::METHOD_FS_RENAME,
            &req.to_bytes()?,
            RENAME_TIMEOUT,
        )
        .await
        .map(|_| ())
    }

    /// `fs.read`: at most `len` bytes (and `FS_READ_MAX`) from `offset`; `eof` when the reply
    /// reaches the end of the file.
    pub async fn fs_read(
        &self,
        console: &str,
        path: &str,
        offset: u64,
        len: u32,
    ) -> Result<gen::FsReadResult, Ava1Error> {
        self.fs_read_flags(console, path, offset, len, 0).await
    }

    /// `fs.read` with flags: `gen::FSR_UNSAFE` reads a file outside the folders the helper writes
    /// to (the PS4's own databases and game icons). Read-only either way.
    pub async fn fs_read_flags(
        &self,
        console: &str,
        path: &str,
        offset: u64,
        len: u32,
        flags: u32,
    ) -> Result<gen::FsReadResult, Ava1Error> {
        let req = gen::FsRead {
            path: path.to_string(),
            offset,
            len: len.min(gen::FS_READ_MAX),
            flags,
        };
        let b = self
            .call(console, gen::METHOD_FS_READ, &req.to_bytes()?, CALL_TIMEOUT)
            .await?;
        Ok(gen::FsReadResult::decode(&b)?)
    }

    /// `log.level` (MgmtText JSON): `body` empty reads the helper's log levels, else sets them
    /// (`{"level":1-5,"cats":{"transfer":5},"until_s":600}`). The reply is the setting now,
    /// `{"ok":true,"level","cats","until_s"}`, or `{"ok":false,"err":"bad_request"}`.
    pub async fn log_level(&self, console: &str, body: &[u8]) -> Result<Vec<u8>, Ava1Error> {
        self.call(console, gen::METHOD_LOG_LEVEL, body, CALL_TIMEOUT)
            .await
    }

    /// `fs.freespace` of the drive holding `path`.
    pub async fn fs_freespace(
        &self,
        console: &str,
        path: &str,
    ) -> Result<gen::FsFreeSpace, Ava1Error> {
        let req = gen::FsPath {
            path: path.to_string(),
        };
        let b = self
            .call(
                console,
                gen::METHOD_FS_FREESPACE,
                &req.to_bytes()?,
                CALL_TIMEOUT,
            )
            .await?;
        Ok(gen::FsFreeSpace::decode(&b)?)
    }

    /// `job.run`: starts operation `op` (`JOB_OP_*`) with its JSON `args` as a job on the
    /// console; its id.
    pub async fn job_run(&self, console: &str, op: u8, args: &[u8]) -> Result<[u8; 16], Ava1Error> {
        let job_id: [u8; 16] = ava1::keys::random_bytes()?;
        let req = gen::JobRun {
            job_id,
            op,
            args: args.to_vec(),
        };
        self.call(console, gen::METHOD_JOB_RUN, &req.to_bytes()?, CALL_TIMEOUT)
            .await?;
        Ok(job_id)
    }

    /// `job.copy`: a copy (or with `mv`, a move: each source file deleted once its copy is safe)
    /// of `src` to the new path `dest` on the console itself, as a job; its id. `overwrite`
    /// replaces files that exist there (else an existing `dest` is `ERR_EXISTS`).
    pub async fn job_copy(
        &self,
        console: &str,
        src: &str,
        dest: &str,
        mv: bool,
        overwrite: bool,
    ) -> Result<[u8; 16], Ava1Error> {
        let job_id: [u8; 16] = ava1::keys::random_bytes()?;
        let mut flags = 0;
        if mv {
            flags |= gen::JF_MOVE;
        }
        if overwrite {
            flags |= gen::JF_OVERWRITE;
        }
        let req = gen::JobCopy {
            job_id,
            src: src.to_string(),
            dest: dest.to_string(),
            flags,
        };
        self.call(
            console,
            gen::METHOD_JOB_COPY,
            &req.to_bytes()?,
            CALL_TIMEOUT,
        )
        .await?;
        Ok(job_id)
    }

    /// `fs.chmod`: one path's permission bits (not recursive).
    pub async fn fs_chmod(&self, console: &str, path: &str, mode: u32) -> Result<(), Ava1Error> {
        let req = gen::FsChmod {
            path: path.to_string(),
            mode,
        };
        self.call(
            console,
            gen::METHOD_FS_CHMOD,
            &req.to_bytes()?,
            CALL_TIMEOUT,
        )
        .await
        .map(|_| ())
    }

    /// `fs.write`: a small file, in `FSW_CHUNK_MAX` chunks to the helper's temporary file and
    /// renamed over `path` with the last one. `create`: an existing `path` is `ERR_EXISTS`.
    pub async fn fs_write(
        &self,
        console: &str,
        path: &str,
        data: &[u8],
        create: bool,
    ) -> Result<(), Ava1Error> {
        let chunk = gen::FSW_CHUNK_MAX as usize;
        let mut offset = 0usize;
        loop {
            let end = (offset + chunk).min(data.len());
            let last = end == data.len();
            let mut flags = gen::FSW_AT_OFFSET;
            if last {
                flags |= gen::FSW_COMMIT;
                flags |= if create {
                    gen::FSW_CREATE
                } else {
                    gen::FSW_OVERWRITE
                };
            }
            let req = gen::FsWrite {
                path: path.to_string(),
                offset: offset as u64,
                flags,
                data: data[offset..end].to_vec(),
                mode: None,
            };
            self.call(
                console,
                gen::METHOD_FS_WRITE,
                &req.to_bytes()?,
                CALL_TIMEOUT,
            )
            .await?;
            if last {
                return Ok(());
            }
            offset = end;
        }
    }

    /// `job.list`: this engine's jobs on the console.
    pub async fn job_list(&self, console: &str) -> Result<Vec<gen::JobEntry>, Ava1Error> {
        let b = self
            .call(console, gen::METHOD_JOB_LIST, &[], CALL_TIMEOUT)
            .await?;
        Ok(gen::JobListResult::decode(&b)?.jobs)
    }

    /// `job.status`.
    pub async fn job_status(
        &self,
        console: &str,
        job_id: [u8; 16],
    ) -> Result<gen::Status, Ava1Error> {
        let req = gen::JobRef { job_id };
        let b = self
            .call(
                console,
                gen::METHOD_JOB_STATUS,
                &req.to_bytes()?,
                CALL_TIMEOUT,
            )
            .await?;
        Ok(gen::Status::decode(&b)?)
    }

    /// `job.cancel`.
    pub async fn job_cancel(&self, console: &str, job_id: [u8; 16]) -> Result<(), Ava1Error> {
        let req = gen::JobRef { job_id };
        self.call(
            console,
            gen::METHOD_JOB_CANCEL,
            &req.to_bytes()?,
            CALL_TIMEOUT,
        )
        .await
        .map(|_| ())
    }
}

/// Methods that change nothing, so a call lost with its session may be sent again.
fn is_read_only(method: u16) -> bool {
    matches!(
        method,
        gen::METHOD_NODE_STATUS
            | gen::METHOD_FS_LIST
            | gen::METHOD_FS_STAT
            | gen::METHOD_FS_READ
            | gen::METHOD_FS_FREESPACE
            | gen::METHOD_FS_VOLUMES
            | gen::METHOD_HW_TEMPS
            | gen::METHOD_CHEATS_STATUS
            | gen::METHOD_PROC_LIST
            | gen::METHOD_NET_PORTS
            | gen::METHOD_JOB_LIST
            | gen::METHOD_JOB_STATUS
            // Said again, these change nothing more.
            | gen::METHOD_MESH_HELLO
            | gen::METHOD_MESH_STATE
            | gen::METHOD_MESH_ACTIVITY
    )
}

/// A guest controller's calls: a button press that comes late is worse than one that is lost, so
/// they never wait.
fn is_pad(method: u16) -> bool {
    (gen::METHOD_VPAD_OPEN..=gen::METHOD_VPAD_STATUS).contains(&method)
}

/// Calls that do not wait behind this console's others.
fn is_urgent(method: u16) -> bool {
    is_pad(method)
        || matches!(
            method,
            gen::METHOD_NODE_STATUS
                | gen::METHOD_NODE_SHUTDOWN
                | gen::METHOD_JOB_STATUS
                | gen::METHOD_JOB_CANCEL
        )
}

/// A refusal's body as text: the helper sends a short reason (`MgmtText` JSON or plain text).
fn refusal_text(body: &[u8]) -> String {
    if let Ok(t) = gen::MgmtText::decode(body) {
        return String::from_utf8_lossy(&t.body).trim().to_string();
    }
    String::from_utf8_lossy(body).trim().to_string()
}

/// The router's way to `host`'s helper when it is not the home network. `again`: home was just
/// tried and did not answer, so the router looks again first.
async fn routed(host: &str, again: bool) -> Option<String> {
    let host = host.to_string();
    tokio::task::spawn_blocking(move || {
        use ps4upload_core::route;
        if again && !route::home_failed(&host, "helper") {
            return None;
        }
        route::dial(&host, ps4upload_core::HELPER_PORT, false).map(|a| a.to_string())
    })
    .await
    .ok()
    .flatten()
}

/// What a console says of itself before a handshake goes further (`Client::peek_console`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Peeked {
    /// Its static AVA1 key: the same on every address it answers at.
    pub key: [u8; 32],
    /// The name it sends (the helper sends "PS4").
    pub name: String,
    /// Its `CAP_*` bits.
    pub caps: u64,
}

/// Hs1, then read Hs2 and stop (see `Client::peek_console`).
async fn peek(dial: &str, me: &Identity) -> Result<Peeked, Ava1Error> {
    use ava1::conn::{FrameReader, FrameWriter};
    use ava1::gen::{HelloInfo, Hs1, Hs2, ServerInfo};
    use ava1::wire::{FrameMessage, Message};
    let stream = tokio::net::TcpStream::connect(dial).await?;
    stream.set_nodelay(true)?;
    let (rh, wh) = stream.into_split();
    let (mut r, mut w) = (FrameReader::new(rh), FrameWriter::new(wh));
    let mut hs = ava1::keys::Handshake::initiator(me)?;
    let v = ava1::gen::PROTOCOL_VERSION;
    let hello = HelloInfo {
        version_min: v,
        version_max: v,
        caps: ava1::gen::CAP_DATA_PLANE,
    }
    .to_bytes()?;
    let noise = hs.write(&hello)?;
    w.send_msg(0, &Hs1 { noise }).await?;
    let f = r.recv().await?;
    if f.ty == ava1::gen::Error::TYPE {
        let e: ava1::gen::Error = f.decode()?;
        return Err(Ava1Error::Refused {
            code: e.code,
            message: e.message,
        });
    }
    let m2: Hs2 = f.decode()?;
    let info = ServerInfo::decode(&hs.read(&m2.noise)?)?;
    let key = hs.remote_static().ok_or(Ava1Error::WeakKey)?;
    // Dropping the stream here ends it: the console waits for message 3, which never comes.
    Ok(Peeked {
        key,
        name: info.name.unwrap_or_default(),
        caps: info.caps,
    })
}

/// The hosts in a pins file (`host hexkey` lines) pinned to `key`.
fn pinned_hosts(text: &str, key: &[u8; 32]) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines() {
        let Some((h, k)) = line.split_once(' ') else {
            continue;
        };
        let Some(k) = ava1::hex::decode(k.trim()) else {
            continue;
        };
        if k.as_slice() == key.as_slice() && !out.iter().any(|x: &String| x == h) {
            out.push(h.to_string());
        }
    }
    out
}

fn pinned_in(text: &str, host: &str) -> Option<[u8; 32]> {
    text.lines()
        .filter_map(|l| l.split_once(' '))
        // (A name may be typed in capitals one time and not the next.)
        .find(|(h, _)| h.eq_ignore_ascii_case(host))
        .and_then(|(_, k)| ava1::hex::decode(k.trim()))
        .and_then(|k| k.try_into().ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosts() {
        assert_eq!(host_of("10.0.0.5"), "10.0.0.5");
        assert_eq!(host_of("10.0.0.5:9130"), "10.0.0.5");
        assert_eq!(host_of("[fe80::1]:9130"), "fe80::1");
        assert_eq!(host_of("ps4.local"), "ps4.local");
    }

    #[test]
    fn pins_parse() {
        let k = [7u8; 32];
        let text = format!("junk\n10.0.0.5 {}\nbad line\n", ava1::hex::encode(&k));
        assert_eq!(pinned_in(&text, "10.0.0.5"), Some(k));
        assert_eq!(pinned_in(&text, "10.0.0.6"), None);
        assert_eq!(pinned_in("10.0.0.5 zz", "10.0.0.5"), None);
    }

    #[tokio::test]
    async fn status_list_stat_and_shutdown_through_a_session() {
        let node = crate::test_node::TestNode::start().await;
        let c = &node.client;
        let st = c.node_status(&node.console()).await.unwrap();
        assert_eq!(st.version, crate::test_node::NODE_VERSION);
        assert_eq!(st.ps5_kernel, "9.00");
        // The console's key is pinned at its address on first contact.
        let pins = std::fs::read_to_string(c.dir().join("consoles")).unwrap();
        assert!(pins.starts_with("127.0.0.1 "), "{pins}");

        node.put("/data/x/a.txt", b"hello".to_vec());
        node.put("/data/x/sub/b.txt", b"no".to_vec());
        let l = c.fs_list(&node.console(), "/data/x", 0, 0).await.unwrap();
        assert_eq!(l.entries.len(), 2);
        assert_eq!(l.entries[0].name, "a.txt");
        assert_eq!(l.entries[1].kind, gen::ENTRY_DIR);
        assert_eq!(
            c.fs_stat("127.0.0.1:9130", "/data/x/a.txt")
                .await
                .unwrap()
                .size,
            5
        );
        let e = c.fs_stat(&node.console(), "/nope").await.unwrap_err();
        assert_eq!(classify(&e).reason, REFUSED);
        assert!(classify(&e).message.contains("errno_2"), "{e}");

        c.node_shutdown(&node.console()).await.unwrap();
        assert_eq!(node.shutdowns.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

    fn list_body() -> Vec<u8> {
        gen::FsList {
            path: "/data".into(),
            offset: 0,
            limit: 0,
        }
        .to_bytes()
        .unwrap()
    }

    /// Polls until `ok`, for at most 10 s.
    async fn until<F: std::future::Future<Output = bool>>(ok: impl Fn() -> F) {
        for _ in 0..1000 {
            if ok().await {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("it never got there");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_busy_console_is_asked_again_but_not_for_a_controller() {
        let node = crate::test_node::TestNode::start().await;
        let (c, con) = (node.client.clone(), node.console());
        // Every one of the console's 8 slots taken, past this side's own limit (as calls this
        // side gave up on leave them).
        let hold = node.hold_lists();
        let s = c.session(&con).await.unwrap();
        for _ in 0..8 {
            let s = s.clone();
            tokio::spawn(async move {
                // Until it holds a slot (the check below may have had it).
                while s
                    .rpc_within(gen::METHOD_FS_LIST, &list_body(), CALL_TIMEOUT)
                    .await
                    .is_ok_and(|r| r.status == gen::ERR_BUSY)
                {}
            });
        }
        until(|| async {
            s.rpc_within(gen::METHOD_NODE_STATUS, &[], CALL_TIMEOUT)
                .await
                .is_ok_and(|r| r.status == gen::ERR_BUSY)
        })
        .await;
        // A controller's call hears so at once, whatever time it was given.
        let long = Duration::from_secs(60);
        for method in gen::METHOD_VPAD_OPEN..=gen::METHOD_VPAD_STATUS {
            let e = tokio::time::timeout(CALL_TIMEOUT, c.call(&con, method, b"{}", long))
                .await
                .expect("a controller's call waited")
                .unwrap_err();
            assert!(
                matches!(e, Ava1Error::Refused { code, .. } if code == gen::ERR_BUSY),
                "{e}"
            );
        }
        // Still busy when the time is up: the call fails, in that time.
        let short = Duration::from_millis(60);
        let status = c.call(&con, gen::METHOD_NODE_STATUS, &[], short);
        assert!(tokio::time::timeout(CALL_TIMEOUT, status)
            .await
            .unwrap()
            .is_err());
        // Another call goes through once a slot frees, a change included.
        let (c2, con2) = (c.clone(), con.clone());
        let waiting = tokio::spawn(async move { c2.fs_mkdir(&con2, "/data/made").await });
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(!waiting.is_finished());
        drop(hold);
        waiting.await.unwrap().unwrap();
        assert!(node.local_path("/data/made").is_dir());
        // A method's own "busy" (it ran, and says why) is not asked again.
        let e = tokio::time::timeout(
            CALL_TIMEOUT,
            c.call(&con, gen::METHOD_LOG_KLOG, b"{}", long),
        )
        .await
        .unwrap()
        .unwrap_err();
        assert!(e.to_string().contains("klog_busy"), "{e}");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn many_calls_leave_room_for_the_ones_that_must_not_wait() {
        let node = crate::test_node::TestNode::start().await;
        let (c, con) = (node.client.clone(), node.console());
        c.node_status(&con).await.unwrap();
        let hold = node.hold_lists();
        let lists: Vec<_> = (0..20)
            .map(|_| {
                let (c, con) = (c.clone(), con.clone());
                tokio::spawn(async move { c.fs_list(&con, "/data", 0, 0).await })
            })
            .collect();
        let turns = c.console(&host_of(&con));
        until(|| async { turns.calls.available_permits() == 0 }).await;
        // Long enough for more than 8 to have reached the console, if they were let.
        tokio::time::sleep(Duration::from_millis(100)).await;
        for _ in 0..20 {
            c.node_status(&con).await.unwrap();
            // The stand-in has no controllers: "unknown method", not "busy".
            let e = c
                .call(&con, gen::METHOD_VPAD_STATE, b"{}", CALL_TIMEOUT)
                .await
                .unwrap_err();
            assert_eq!(classify(&e).reason, UNSUPPORTED, "{e}");
        }
        drop(hold);
        for l in lists {
            l.await.unwrap().unwrap();
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_console_that_does_not_answer_holds_up_no_other() {
        let node = crate::test_node::TestNode::start().await;
        // Another address on the node's port, where a connection opens and nothing answers.
        let Ok(dead) = tokio::net::TcpListener::bind(("::1", node.port)).await else {
            eprintln!("skipped: no IPv6 on this computer");
            return;
        };
        let c = node.client.clone();
        let call = tokio::spawn(async move { c.node_status("[::1]").await.map(|_| ()) });
        let _open = dead.accept().await.unwrap();
        tokio::time::timeout(
            HANDSHAKE_TIMEOUT / 2,
            node.client.node_status(&node.console()),
        )
        .await
        .expect("it waited for the other console")
        .unwrap();
        assert!(!call.is_finished());
        call.abort();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn rename_read_mkdir_and_freespace() {
        let node = crate::test_node::TestNode::start().await;
        let (c, con) = (&node.client, node.console());
        node.put("/data/a.txt", b"hello world".to_vec());
        c.fs_mkdir(&con, "/data/new/deep").await.unwrap();
        assert!(node.local_path("/data/new/deep").is_dir());
        c.fs_rename(&con, "/data/a.txt", "/data/new/b.txt")
            .await
            .unwrap();
        assert_eq!(
            node.file("/data/new/b.txt").as_deref(),
            Some(&b"hello world"[..])
        );
        let r = c.fs_read(&con, "/data/new/b.txt", 6, 100).await.unwrap();
        assert_eq!(r.data, b"world");
        assert_eq!(r.eof, 1);
        // Never across drives, never over an existing name, never the trust store.
        let e = c
            .fs_rename(&con, "/data/new/b.txt", "/mnt/usb0/b.txt")
            .await
            .unwrap_err();
        assert!(matches!(e, Ava1Error::Refused { code, .. } if code == gen::ERR_CROSS_DEVICE));
        node.put("/data/c.txt", b"c".to_vec());
        let e = c
            .fs_rename(&con, "/data/c.txt", "/data/new/b.txt")
            .await
            .unwrap_err();
        assert!(matches!(e, Ava1Error::Refused { code, .. } if code == gen::ERR_EXISTS));
        let e = c
            .fs_read(&con, "/data/ps4upload/ava/identity", 0, 10)
            .await
            .unwrap_err();
        assert!(matches!(e, Ava1Error::Refused { code, .. } if code == gen::ERR_PATH));
        let f = c.fs_freespace(&con, "/data").await.unwrap();
        assert!(f.free > 0 && f.total >= f.free);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn pairing_by_the_code_on_the_tv() {
        let node = crate::test_node::TestNode::start().await;
        node.ctx.open_pairing(Duration::from_secs(60));
        let stranger = node.stranger("stranger");
        let con = node.console();
        // Not trusted yet: the handshake waits for the code (the TV shows it).
        let e = stranger.node_status(&con).await.unwrap_err();
        assert_eq!(classify(&e).reason, NOT_PAIRED);
        // The code may show a moment after the refusal (a busy CI runner): wait for it.
        let shown_code = || async {
            for _ in 0..200 {
                if let Some(c) = node.ctx.code_for_test(&stranger.public_key()) {
                    return Some(c);
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            None
        };
        let code = shown_code().await.expect("a code on the TV");
        // A wrong code is refused, and a new code is shown for the next try.
        let e = stranger
            .pair(&con, (code + 1) % 1_000_000)
            .await
            .unwrap_err();
        assert_eq!(classify(&e).reason, NOT_PAIRED, "{e}");
        let code = shown_code().await.expect("a new code after a wrong one");
        stranger.pair(&con, code).await.unwrap();
        assert!(stranger.node_status(&con).await.is_ok());
    }

    /// A PS4 that was reset has a helper with a new key: refused until a person says it is theirs.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_ps4_with_a_new_key_is_let_back_in_when_asked() {
        let node = crate::test_node::TestNode::start().await;
        let (c, con) = (&node.client, node.console());
        c.node_status(&con).await.unwrap();
        let now = c.pinned_key(&con).unwrap();
        // The key met there before the reset, and another PS4's, which stays.
        c.pin(&host_of(&con), [7; 32]);
        c.pin("192.0.2.9", [9; 32]);
        c.forget(&con).await;
        for _ in 0..2 {
            let e = c.node_status(&con).await.unwrap_err();
            assert_eq!(classify(&e).reason, WRONG_CONSOLE);
        }
        assert!(c.forget_key(&con).await.unwrap());
        c.node_status(&con).await.unwrap();
        assert_eq!(c.pinned_key(&con), Some(now));
        assert_eq!(c.pinned_key("192.0.2.9"), Some([9; 32]));
        assert!(!c.forget_key("192.0.2.200").await.unwrap());
    }

    #[tokio::test]
    async fn a_closed_port_is_helper_not_running() {
        let dir =
            std::env::temp_dir().join(format!("ps4upload-test-closed-{}", std::process::id()));
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let c = Client::open(&dir).unwrap().with_port(port);
        let e = c.node_status("127.0.0.1").await.unwrap_err();
        assert_eq!(classify(&e).reason, HELPER_NOT_RUNNING);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_helper_is_stamped_with_this_engine() {
        let dir = std::env::temp_dir().join(format!("ps4upload-test-stamp-{}", std::process::id()));
        let c = Client::open(&dir).unwrap();
        // No trust slot: told why, nothing changed.
        let mut plain = b"\x7FELF plain".to_vec();
        assert!(c.stamp_helper(&mut plain).is_err());
        assert_eq!(plain, b"\x7FELF plain");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn failures_carry_stable_tokens() {
        let refused = Ava1Error::Io(io::Error::from(io::ErrorKind::ConnectionRefused));
        assert_eq!(classify(&refused).reason, HELPER_NOT_RUNNING);
        assert_eq!(classify(&Ava1Error::NotPaired).reason, NOT_PAIRED);
        assert_eq!(classify(&Ava1Error::WrongPeer).reason, WRONG_CONSOLE);
        assert_eq!(classify(&Ava1Error::Timeout).reason, UNREACHABLE);
        assert_eq!(
            classify(&Ava1Error::Version {
                min: 9,
                max: 9,
                ours: 1
            })
            .reason,
            HELPER_TOO_NEW
        );
        let path = Ava1Error::Refused {
            code: gen::ERR_PATH,
            message: "no".into(),
        };
        assert_eq!(classify(&path).reason, REFUSED);
        let np = Ava1Error::Refused {
            code: gen::ERR_NOT_PAIRED,
            message: String::new(),
        };
        assert_eq!(classify(&np).reason, NOT_PAIRED);
        let unknown = Ava1Error::Refused {
            code: gen::ERR_UNKNOWN_METHOD,
            message: String::new(),
        };
        assert_eq!(classify(&unknown).reason, UNSUPPORTED);
        let unsup = Ava1Error::Refused {
            code: gen::ERR_INTERNAL,
            message: "{\"ok\":false,\"err\":\"unsupported\"}".into(),
        };
        assert_eq!(classify(&unsup).reason, UNSUPPORTED);
    }
}
