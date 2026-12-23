//! Alerts away from the screen: an install that finished, an upload that failed, a PS4 that runs
//! hot, sent to the person's phone through a service they already use.
//!
//! - `GET    /api/alerts` → `{targets: [..], events: [..]}` (never an address or a token)
//! - `POST   /api/alerts` `{kind, name, url, token, chat, events, ..}` → the new target
//! - `POST   /api/alerts/{id}` the same fields, each optional → the changed target
//! - `POST   /api/alerts/{id}/test` → sends one now and says how it went
//! - `DELETE /api/alerts/{id}`
//!
//! Nothing is sent until the person adds a target, and then only the events ticked for it. A
//! message holds the game's or file's name, the console's name and what happened: no address of
//! theirs, no account, no path. Where it goes is a secret (whoever has a webhook's address can
//! post to it), so it is kept encrypted like the saved connections (sources/store.rs) and the API
//! only says that there is one. An assistant on the MCP server may read the list, never change it
//! (mcp/mod.rs).
//!
//! What happened is noticed by alert_watch.rs, which looks at the engine's own lists: no job ever
//! waits for a message about it.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use axum::{
    extract::{Path as UrlPath, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::sources::store as sealed;
use crate::AppState;

/// The route, as it is mounted.
pub(crate) const ROUTE: &str = "/api/alerts";
pub(crate) const FILE: &str = "alerts.json";
const KEY_FILE: &str = "alerts.key";
/// Targets one engine keeps.
const TARGETS_MAX: usize = 10;
/// The longest address or token kept: a service's own are a few hundred characters at most.
const SECRET_MAX: usize = 2000;
const TIMEOUT: Duration = Duration::from_secs(15);
/// The waits between tries of one message: a phone service that is briefly down still gets it.
const RETRIES: [Duration; 3] = [
    Duration::from_secs(5),
    Duration::from_secs(30),
    Duration::from_secs(120),
];
/// At most this many messages to a target in [`FLOOD_WINDOW`]: a queue of 300 small files that
/// all fail says so a few times, not 300.
const FLOOD_MAX: usize = 15;
const FLOOD_WINDOW: Duration = Duration::from_secs(600);
/// Messages waiting to go out; more than this and the oldest news is not worth sending.
const WAITING_MAX: usize = 200;

/// What a target can be told. The order is the one the settings show.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum What {
    InstallDone,
    InstallFailed,
    TransferDone,
    TransferFailed,
    BackupDone,
    BackupFailed,
    TooHot,
    AutomationDone,
    AutomationFailed,
    Reminder,
    FriendAsks,
}

impl What {
    pub(crate) const ALL: [What; 11] = [
        What::InstallDone,
        What::InstallFailed,
        What::TransferDone,
        What::TransferFailed,
        What::BackupDone,
        What::BackupFailed,
        What::TooHot,
        What::AutomationDone,
        What::AutomationFailed,
        What::Reminder,
        What::FriendAsks,
    ];

    fn code(self) -> &'static str {
        match self {
            What::InstallDone => "install_done",
            What::InstallFailed => "install_failed",
            What::TransferDone => "transfer_done",
            What::TransferFailed => "transfer_failed",
            What::BackupDone => "backup_done",
            What::BackupFailed => "backup_failed",
            What::TooHot => "too_hot",
            What::AutomationDone => "automation_done",
            What::AutomationFailed => "automation_failed",
            What::Reminder => "reminder",
            What::FriendAsks => "friend_asks",
        }
    }

    /// The words when the target brought none in the person's language. `{name}` is the game or
    /// file, `{ps4}` the console, `{why}` what went wrong.
    fn text(self) -> &'static str {
        match self {
            What::InstallDone => "{name} is installed on {ps4}.",
            What::InstallFailed => "{name} was not installed on {ps4}. {why}",
            What::TransferDone => "{name} is on {ps4}.",
            What::TransferFailed => "{name} did not reach {ps4}. {why}",
            What::BackupDone => "Saves are backed up. {why}",
            What::BackupFailed => "A save backup needs a look. {why}",
            What::TooHot => "{ps4} is running hot. {why}",
            What::AutomationDone => "{name} is done on {ps4}. {why}",
            What::AutomationFailed => "{name} stopped on {ps4}. {why}",
            What::Reminder => "{name}",
            What::FriendAsks => "{name} asks to join your game on {ps4}.",
        }
    }

    /// Said even in quiet hours.
    fn urgent(self) -> bool {
        matches!(self, What::TooHot)
    }

    fn failed(self) -> bool {
        matches!(
            self,
            What::InstallFailed
                | What::TransferFailed
                | What::BackupFailed
                | What::TooHot
                | What::AutomationFailed
        )
    }
}

/// How a target is reached.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Kind {
    /// ntfy: a topic's address (`https://ntfy.sh/<topic>`, or the person's own server).
    Ntfy,
    Discord,
    Telegram,
    /// Any address that takes a JSON `POST`.
    Webhook,
}

/// The hours nothing but an urgent alert is sent, in minutes since midnight where the person is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Quiet {
    pub from_min: u16,
    pub to_min: u16,
    /// Minutes east of UTC, as the app that saved this saw it.
    #[serde(default)]
    pub utc_offset_min: i32,
    /// Its IANA name, which is right after the clocks change too; the minutes stand in for one
    /// that is not known here.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub zone: String,
}

impl Quiet {
    fn now(&self, unix: i64) -> bool {
        let east = jiff::tz::TimeZone::get(&self.zone)
            .ok()
            .filter(|_| !self.zone.is_empty())
            .zip(jiff::Timestamp::from_second(unix).ok())
            .map_or(self.utc_offset_min, |(z, t)| z.to_offset(t).seconds() / 60);
        let min = (unix / 60 + i64::from(east)).rem_euclid(24 * 60) as u16;
        if self.from_min <= self.to_min {
            (self.from_min..self.to_min).contains(&min)
        } else {
            min >= self.from_min || min < self.to_min
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Target {
    pub id: String,
    pub kind: Kind,
    pub name: String,
    pub enabled: bool,
    pub events: Vec<What>,
    /// The messages in the person's language, by event: the engine has no languages of its own.
    #[serde(default)]
    pub texts: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quiet: Option<Quiet>,
}

/// Where a target's messages go. Never in an answer or a log.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
struct Secret {
    url: String,
    #[serde(default)]
    token: String,
    /// Telegram's chat.
    #[serde(default)]
    chat: String,
}

#[derive(Serialize, Deserialize)]
struct Stored {
    #[serde(flatten)]
    target: Target,
    secret: String,
}

#[derive(Default, Serialize, Deserialize)]
struct FileShape {
    version: u32,
    #[serde(default)]
    targets: Vec<Stored>,
    /// The PS4s that were said to run hot and have not cooled since: a restart of the engine is
    /// no reason to say it again.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    hot: BTreeSet<String>,
}

/// What the settings send. Everything optional, so one switch can be changed on its own.
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Input {
    pub(crate) kind: Option<Kind>,
    pub(crate) name: Option<String>,
    pub(crate) enabled: Option<bool>,
    pub(crate) events: Option<Vec<What>>,
    pub(crate) texts: Option<BTreeMap<String, String>>,
    /// `null` turns quiet hours off; left out keeps them.
    #[serde(deserialize_with = "given")]
    pub(crate) quiet: Option<Option<Quiet>>,
    pub(crate) url: Option<String>,
    pub(crate) token: Option<String>,
    pub(crate) chat: Option<String>,
}

fn given<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> Result<Option<Option<T>>, D::Error> {
    Option::<T>::deserialize(d).map(Some)
}

/// Why an input was refused: a code for the client's words, and the English.
type Refused = (&'static str, String);

/// Whether a token kept for `old` may go to `new`. It belongs to that server and must not go to
/// another one (as a saved connection's password, sources/store.rs).
fn same_server(old: &str, new: &str) -> bool {
    let of = |u: &str| {
        let u = u.trim().parse::<axum::http::Uri>().ok()?;
        Some((
            u.scheme_str()?.to_ascii_lowercase(),
            u.host()?.to_ascii_lowercase(),
        ))
    };
    of(old).is_some() && of(old) == of(new)
}

/// The address checked and in the form it is posted to.
fn checked(kind: Kind, s: &Secret) -> Result<Secret, Refused> {
    let (url, token, chat) = (s.url.trim(), s.token.trim(), s.chat.trim());
    if token.len() > SECRET_MAX || !token.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(("access_token", "That is not an access token.".into()));
    }
    if kind == Kind::Telegram {
        let good = |t: &str| {
            t.split_once(':').is_some_and(|(id, key)| {
                !id.is_empty()
                    && id.bytes().all(|b| b.is_ascii_digit())
                    && key.len() >= 20
                    && key
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
            })
        };
        if !good(token) {
            return Err(("token", "That is not a Telegram bot token.".into()));
        }
        let chat_ok = !chat.is_empty()
            && chat.len() <= 64
            && chat
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_@".contains(&b));
        if !chat_ok {
            return Err(("chat", "Enter the chat's id.".into()));
        }
        return Ok(Secret {
            url: String::new(),
            token: token.into(),
            chat: chat.into(),
        });
    }
    let parsed = url
        .parse::<axum::http::Uri>()
        .ok()
        .filter(|_| url.len() <= SECRET_MAX)
        .filter(|u| matches!(u.scheme_str(), Some("http" | "https")))
        .filter(|u| u.host().is_some_and(|h| !h.is_empty()))
        // `user:password@host`: a mistyped address, or a password that would sit in it.
        .filter(|u| !u.authority().is_some_and(|a| a.as_str().contains('@')))
        .ok_or_else(|| {
            (
                "url",
                "Enter the full address, starting with https://.".to_string(),
            )
        })?;
    let host = parsed.host().unwrap_or_default().to_ascii_lowercase();
    match kind {
        Kind::Discord => {
            let site =
                host == "discord.com" || host == "discordapp.com" || host.ends_with(".discord.com");
            if parsed.scheme_str() != Some("https")
                || !site
                || !parsed.path().contains("/api/webhooks/")
            {
                return Err((
                    "discord",
                    "That is not a Discord webhook address (Edit channel, Integrations).".into(),
                ));
            }
        }
        Kind::Ntfy => {
            let topic = parsed.path().trim_matches('/');
            if topic.is_empty() || topic.contains('/') {
                return Err((
                    "ntfy",
                    "The address needs the topic at its end, like https://ntfy.sh/my-topic.".into(),
                ));
            }
        }
        _ => {}
    }
    Ok(Secret {
        url: parsed.to_string(),
        token: token.into(),
        chat: String::new(),
    })
}

#[derive(Clone, Default)]
struct Kept {
    targets: Vec<(Target, Secret)>,
    hot: BTreeSet<String>,
}

/// The targets, kept in the data folder, and the thread that sends to them.
#[derive(Default)]
pub struct Alerts {
    /// None: no data folder, and nothing to keep.
    dir: Option<PathBuf>,
    kept: Mutex<Kept>,
    /// Held over a change and its write. `kept` is locked only for a moment, so what tells of
    /// something never waits for the disk.
    changing: Mutex<()>,
    tx: OnceLock<Option<mpsc::SyncSender<News>>>,
}

impl Alerts {
    /// As kept in `dir`. Nothing is written there before the first target is added.
    pub fn load(dir: Option<&Path>) -> Self {
        Alerts {
            dir: dir.map(Path::to_path_buf),
            kept: Mutex::new(dir.map(read).unwrap_or_default()),
            ..Alerts::default()
        }
    }

    fn lock(&self) -> MutexGuard<'_, Kept> {
        self.kept.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn changing(&self) -> MutexGuard<'_, ()> {
        self.changing.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Keeps `next`: on the disk first, so a failed save changes nothing. The caller holds
    /// `changing`.
    fn keep(&self, next: Kept) -> Result<(), Refused> {
        let dir = self.dir.as_deref().ok_or_else(no_folder)?;
        save(dir, &next).map_err(|e| ("disk", format!("Could not save it: {e:#}")))?;
        *self.lock() = next;
        Ok(())
    }

    /// Adds a target (`id` None) or changes one.
    pub(crate) fn put(&self, id: Option<&str>, inp: &Input) -> Result<Value, Refused> {
        let _one = self.changing();
        let mut next = self.lock().clone();
        let list = &mut next.targets;
        let at = match id {
            None => None,
            Some(id) => Some(list.iter().position(|(t, _)| t.id == id).ok_or_else(gone)?),
        };
        if at.is_none() && list.len() >= TARGETS_MAX {
            return Err(("too_many", format!("At most {TARGETS_MAX} are kept.")));
        }
        let old = at.map(|i| list[i].clone());
        let kind = match (&old, inp.kind) {
            (Some((t, _)), _) => t.kind,
            (None, Some(k)) => k,
            (None, None) => return Err(("kind", "Pick where the alerts go.".into())),
        };
        let was = old.as_ref().map(|(_, s)| s.clone()).unwrap_or_default();
        let url = inp.url.clone().unwrap_or_else(|| was.url.clone());
        // A new server is not handed the old one's token.
        let token = match &inp.token {
            Some(t) => t.clone(),
            None if kind == Kind::Telegram || same_server(&was.url, &url) => was.token,
            None => String::new(),
        };
        let secret = checked(
            kind,
            &Secret {
                url,
                token,
                chat: inp.chat.clone().unwrap_or(was.chat),
            },
        )?;
        let mut t = old.map(|(t, _)| t).unwrap_or_else(|| Target {
            id: new_id(),
            kind,
            name: String::new(),
            enabled: true,
            events: vec![
                What::InstallDone,
                What::InstallFailed,
                What::TransferFailed,
                What::BackupFailed,
                What::TooHot,
                What::AutomationFailed,
            ],
            texts: BTreeMap::new(),
            quiet: None,
        });
        if let Some(n) = &inp.name {
            t.name = n.trim().chars().take(60).collect();
        }
        if let Some(on) = inp.enabled {
            t.enabled = on;
        }
        if let Some(ev) = &inp.events {
            let mut ev = ev.clone();
            ev.sort_unstable();
            ev.dedup();
            t.events = ev;
        }
        if let Some(texts) = &inp.texts {
            t.texts = texts
                .iter()
                .filter(|(k, v)| {
                    (*k == "test" || What::ALL.iter().any(|w| w.code() == *k)) && v.len() <= 600
                })
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
        }
        if let Some(q) = &inp.quiet {
            t.quiet = q
                .clone()
                .filter(|q| q.from_min < 1440 && q.to_min < 1440 && q.from_min != q.to_min);
        }
        match at {
            Some(i) => list[i] = (t.clone(), secret),
            None => list.push((t.clone(), secret)),
        }
        self.keep(next)?;
        Ok(json!(t))
    }

    pub(crate) fn remove(&self, id: &str) -> Result<(), Refused> {
        let _one = self.changing();
        let mut next = self.lock().clone();
        let had = next.targets.len();
        next.targets.retain(|(t, _)| t.id != id);
        if next.targets.len() == had {
            return Err(gone());
        }
        self.keep(next)
    }

    pub(crate) fn list(&self) -> Vec<Target> {
        self.lock().targets.iter().map(|(t, _)| t.clone()).collect()
    }

    /// Whether any target wants `what`: a watcher looks at the PS4 only then.
    pub(crate) fn wanted(&self, what: What) -> bool {
        self.lock()
            .targets
            .iter()
            .any(|(t, _)| t.enabled && t.events.contains(&what))
    }

    /// Whether any target wants anything.
    pub(crate) fn any_wanted(&self) -> bool {
        self.lock()
            .targets
            .iter()
            .any(|(t, _)| t.enabled && !t.events.is_empty())
    }

    /// Whether `host` was said to run hot and has not cooled since.
    pub(crate) fn said_hot(&self, host: &str) -> bool {
        self.lock().hot.contains(host)
    }

    /// Keeps whether `host` was said to run hot.
    pub(crate) fn note_hot(&self, host: &str, hot: bool) {
        if self.said_hot(host) == hot {
            return;
        }
        let _one = self.changing();
        let mut next = self.lock().clone();
        if hot {
            next.hot.insert(host.to_string());
        } else {
            next.hot.remove(host);
        }
        if let Err((_, e)) = self.keep(next.clone()) {
            crate::log_warn!("alerts: {e}");
            *self.lock() = next;
        }
    }

    /// Tells whoever asked to hear of it. Never blocks and never fails: what happened matters
    /// more than the message about it.
    pub(crate) fn tell(self: &Arc<Self>, what: What, console: &str, name: &str, why: &str) {
        if !self.wanted(what) {
            return;
        }
        let Some(tx) = self.tx.get_or_init(|| worker(self.clone())) else {
            return;
        };
        let _ = tx.try_send(News {
            what,
            name: name.chars().take(120).collect(),
            console: console.to_string(),
            why: plain_reason(why),
        });
    }
}

/// How a scheduled task ended (`action`: `save_backup`, `cleanup_scan`, `rest`, `reminder`...), for
/// the scheduler to call once a run is over. A backup that went well is told of by the backup itself
/// (saves_auto.rs), so the task says nothing more.
pub fn task_ended(
    st: &AppState,
    action: &str,
    label: &str,
    addr: Option<&str>,
    ok: bool,
    message: &str,
) {
    let (what, why) = match (action, ok) {
        ("reminder", _) => (What::Reminder, ""),
        ("save_backup", true) => return,
        ("save_backup", false) => (What::BackupFailed, message),
        (_, true) => (What::AutomationDone, ""),
        (_, false) => (What::AutomationFailed, message),
    };
    st.alerts.tell(what, addr.unwrap_or_default(), label, why);
}

/// What `dir` keeps. A target whose address can't be read any more is left out, and said so.
fn read(dir: &Path) -> Kept {
    let path = dir.join(FILE);
    let Some(shape) = crate::settings_store::read_kept_or_aside::<FileShape>(&path) else {
        return Kept::default();
    };
    let key = match sealed::load_or_create_key(&dir.join(KEY_FILE)) {
        Ok(k) => k,
        Err(e) => {
            crate::log_warn!("alerts: not available: {e:#}");
            return Kept::default();
        }
    };
    let mut kept = Kept {
        hot: shape.hot,
        ..Kept::default()
    };
    for st in shape.targets {
        let secret = sealed::open_sealed(&key, &st.secret)
            .and_then(|p| serde_json::from_slice::<Secret>(&p).ok());
        match secret {
            Some(s) => kept.targets.push((st.target, s)),
            None => crate::log_warn!(
                "alerts: where {} goes can't be read any more; add it again",
                st.target.id
            ),
        }
    }
    kept
}

/// Readable by this user only, each address and token encrypted with the key beside it.
fn save(dir: &Path, kept: &Kept) -> anyhow::Result<()> {
    std::fs::create_dir_all(dir)?;
    let key = sealed::load_or_create_key(&dir.join(KEY_FILE))?;
    let targets = kept
        .targets
        .iter()
        .map(|(t, s)| {
            Ok(Stored {
                target: t.clone(),
                secret: sealed::seal(&key, &serde_json::to_vec(s)?)?,
            })
        })
        .collect::<anyhow::Result<_>>()?;
    let shape = FileShape {
        version: 1,
        targets,
        hot: kept.hot.clone(),
    };
    sealed::replace_private(&dir.join(FILE), &serde_json::to_vec_pretty(&shape)?)
}

fn no_folder() -> Refused {
    (
        "disk",
        "The engine has no data folder to keep alerts in.".into(),
    )
}

fn gone() -> Refused {
    ("not_found", "That alert is gone.".into())
}

fn new_id() -> String {
    let mut r = [0u8; 6];
    let _ = getrandom::fill(&mut r);
    r.iter().map(|b| format!("{b:02x}")).collect()
}

// ---- what is said ----

/// Something that happened.
#[derive(Clone, Debug)]
pub(crate) struct News {
    pub what: What,
    /// The game or file.
    pub name: String,
    /// The console's address; the message shows its name, never this.
    pub console: String,
    /// What went wrong, or a short count.
    pub why: String,
}

/// `t`'s message for `n`, in the words it was saved with. `ps4` is the console's name.
fn message(t: &Target, n: &News, ps4: &str) -> String {
    let words = t
        .texts
        .get(n.what.code())
        .map(String::as_str)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(n.what.text());
    let ps4 = if ps4.is_empty() { "the PS4" } else { ps4 };
    let name = if n.name.is_empty() {
        "PS4Upload"
    } else {
        &n.name
    };
    // One pass, so a game called "{why}" stays what it is.
    let mut out = String::new();
    let mut rest = words;
    while let Some(i) = rest.find('{') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let (put, len) = if rest.starts_with("{name}") {
            (name, 6)
        } else if rest.starts_with("{ps4}") {
            (ps4, 5)
        } else if rest.starts_with("{why}") {
            (n.why.as_str(), 5)
        } else {
            ("{", 1)
        };
        out.push_str(put);
        rest = &rest[len..];
    }
    out.push_str(rest);
    let out = out.trim();
    match out.char_indices().nth(700) {
        Some((cut, _)) => format!("{}…", &out[..cut]),
        None => out.to_string(),
    }
}

/// The part of an error a person can use: its first line, without an address, a path or a link of
/// theirs (the message leaves the house).
fn plain_reason(why: &str) -> String {
    let line = why.lines().next().unwrap_or_default();
    let words: Vec<&str> = line
        .split_whitespace()
        .filter(|w| {
            let w = w.trim_matches(|c: char| "()[],.:;'\"<>".contains(c));
            // "2/3" is a count.
            let count = w.bytes().all(|b| b.is_ascii_digit() || b == b'/');
            let path = w.contains(['/', '\\', '@']) && !count;
            let ip = |h: &str| h.parse::<std::net::IpAddr>().is_ok();
            !path && !ip(w) && !ip(w.split(':').next().unwrap_or_default())
        })
        .collect();
    words.join(" ").chars().take(240).collect()
}

/// The request for one message: address, headers, JSON body.
type Post = (String, Vec<(&'static str, String)>, Value);

fn request(t: &Target, s: &Secret, text: &str, what: What) -> Post {
    match t.kind {
        // The JSON form posts to the server itself, with the topic in the body: it takes any
        // letters, which a header does not.
        Kind::Ntfy => {
            let (server, topic) = s
                .url
                .trim_end_matches('/')
                .rsplit_once('/')
                .unwrap_or((&s.url, ""));
            let mut body = json!({
                "topic": topic,
                "title": "PS4Upload",
                "message": text,
            });
            if what.failed() {
                body["priority"] = json!(4);
                body["tags"] = json!(["warning"]);
            }
            let auth = (!s.token.is_empty())
                .then(|| ("authorization", format!("Bearer {}", s.token)))
                .into_iter()
                .collect();
            (format!("{server}/"), auth, body)
        }
        // `allowed_mentions` empty: a file named "@everyone" pings nobody.
        Kind::Discord => (
            s.url.clone(),
            Vec::new(),
            json!({
                "username": "PS4Upload",
                "content": text,
                "allowed_mentions": { "parse": [] },
            }),
        ),
        Kind::Telegram => (
            format!("https://api.telegram.org/bot{}/sendMessage", s.token),
            Vec::new(),
            json!({ "chat_id": s.chat, "text": text }),
        ),
        Kind::Webhook => {
            let auth = (!s.token.is_empty())
                .then(|| ("authorization", format!("Bearer {}", s.token)))
                .into_iter()
                .collect();
            let body = json!({
                "source": "ps4upload",
                "event": what.code(),
                "failed": what.failed(),
                "text": text,
            });
            (s.url.clone(), auth, body)
        }
    }
}

/// Why a message did not go out: whether another try can help, and the words (never the address:
/// it is the secret).
#[derive(Debug, PartialEq)]
struct NotSent {
    again: bool,
    why: String,
}

fn send(post: &Post) -> Result<(), NotSent> {
    let (url, headers, body) = post;
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(TIMEOUT))
        .http_status_as_error(false)
        .max_redirects(0)
        .build()
        .into();
    let mut r = agent.post(url).header("content-type", "application/json");
    for (k, v) in headers {
        r = r.header(*k, v);
    }
    match r.send(body.to_string()) {
        Ok(a) => match a.status().as_u16() {
            200..=299 => Ok(()),
            s @ (408 | 429 | 500..=599) => Err(NotSent {
                again: true,
                why: format!("the service answered {s}"),
            }),
            s @ (401 | 403 | 404) => Err(NotSent {
                again: false,
                why: format!("the service answered {s}: check the address or the token"),
            }),
            s => Err(NotSent {
                again: false,
                why: format!("the service answered {s}"),
            }),
        },
        Err(e) => Err(NotSent {
            again: true,
            why: match e {
                ureq::Error::Timeout(_) => "the service did not answer in time".into(),
                ureq::Error::HostNotFound => "that server was not found".into(),
                _ => "the service could not be reached".into(),
            },
        }),
    }
}

/// How many messages went to each target lately.
#[derive(Default)]
struct Flood(HashMap<String, VecDeque<Instant>>);

#[derive(Debug, PartialEq)]
enum Room {
    Yes,
    /// The last one for now: it says that more are left out.
    Last,
    No,
}

impl Flood {
    fn take(&mut self, id: &str, now: Instant) -> Room {
        let q = self.0.entry(id.to_string()).or_default();
        while q
            .front()
            .is_some_and(|t| now.duration_since(*t) >= FLOOD_WINDOW)
        {
            q.pop_front();
        }
        if q.len() >= FLOOD_MAX {
            return Room::No;
        }
        q.push_back(now);
        if q.len() == FLOOD_MAX {
            Room::Last
        } else {
            Room::Yes
        }
    }
}

/// Who hears of `n` now, with what they are told.
fn due(targets: &[(Target, Secret)], n: &News, ps4: &str, unix: i64) -> Vec<(String, Post)> {
    targets
        .iter()
        .filter(|(t, _)| t.enabled && t.events.contains(&n.what))
        .filter(|(t, _)| n.what.urgent() || !t.quiet.as_ref().is_some_and(|q| q.now(unix)))
        .map(|(t, s)| (t.id.clone(), request(t, s, &message(t, n, ps4), n.what)))
        .collect()
}

/// The thread that sends, started by the first thing worth telling.
fn worker(alerts: Arc<Alerts>) -> Option<mpsc::SyncSender<News>> {
    let (tx, rx) = mpsc::sync_channel::<News>(WAITING_MAX);
    std::thread::Builder::new()
        .name("alerts".into())
        .spawn(move || {
            let mut flood = Flood::default();
            for n in rx {
                let ps4 = alerts
                    .dir
                    .as_deref()
                    .and_then(|d| crate::shared_consoles::name_of(d, &n.console))
                    .unwrap_or_default();
                let unix = (crate::logs::now_ms() / 1000) as i64;
                let list = alerts.lock().targets.clone();
                for (id, mut post) in due(&list, &n, &ps4, unix) {
                    match flood.take(&id, Instant::now()) {
                        Room::No => continue,
                        Room::Yes => {}
                        Room::Last => more_left_out(&mut post),
                    }
                    deliver(alerts.clone(), id, post);
                }
            }
        })
        .ok()?;
    Some(tx)
}

/// Adds "more are left out for ten minutes" to a message.
fn more_left_out(post: &mut Post) {
    for k in ["message", "content", "text"] {
        if let Some(s) = post.2.get(k).and_then(Value::as_str) {
            post.2[k] = json!(format!("{s}\n…more in the app"));
            return;
        }
    }
}

/// Off the worker: a service that is down holds up nobody else's message.
fn deliver(alerts: Arc<Alerts>, id: String, post: Post) {
    let _ = std::thread::Builder::new()
        .name("alert".into())
        .spawn(move || {
            for wait in std::iter::once(Duration::ZERO).chain(RETRIES) {
                std::thread::sleep(wait);
                // Switched off or removed meanwhile: nothing more goes there.
                if !alerts
                    .lock()
                    .targets
                    .iter()
                    .any(|(t, _)| t.id == id && t.enabled)
                {
                    return;
                }
                match send(&post) {
                    Ok(()) => return,
                    Err(e) if e.again => {
                        crate::log_at!(Debug, "general", "alerts: {id}: {}; trying again", e.why);
                    }
                    Err(e) => {
                        crate::log_warn!("alerts: {id}: not sent: {}", e.why);
                        return;
                    }
                }
            }
            crate::log_warn!("alerts: {id}: not sent after {} tries", RETRIES.len() + 1);
        });
}

// ---- the API ----

fn refused((code, message): Refused) -> Response {
    let status = match code {
        "not_found" => StatusCode::NOT_FOUND,
        "disk" => StatusCode::INTERNAL_SERVER_ERROR,
        _ => StatusCode::BAD_REQUEST,
    };
    crate::api_err(status, code, message)
}

/// `GET /api/alerts` — the targets, without their addresses and tokens, and the events there are.
pub async fn get_list(State(st): State<AppState>) -> Response {
    Json(json!({
        "targets": st.alerts.list(),
        "events": What::ALL,
    }))
    .into_response()
}

/// `work` off the async threads (it writes a file), as an answer.
async fn answer(work: impl FnOnce() -> Result<Value, Refused> + Send + 'static) -> Response {
    match tokio::task::spawn_blocking(work).await {
        Ok(Ok(v)) => Json(v).into_response(),
        Ok(Err(e)) => refused(e),
        Err(e) => refused(("disk", e.to_string())),
    }
}

/// `POST /api/alerts` — a new target.
pub async fn post_add(State(st): State<AppState>, Json(inp): Json<Input>) -> Response {
    answer(move || st.alerts.put(None, &inp)).await
}

/// `POST /api/alerts/{id}` — changes what is sent of it and leaves the rest.
pub async fn post_change(
    State(st): State<AppState>,
    UrlPath(id): UrlPath<String>,
    Json(inp): Json<Input>,
) -> Response {
    answer(move || st.alerts.put(Some(&id), &inp)).await
}

/// `DELETE /api/alerts/{id}`
pub async fn delete_one(State(st): State<AppState>, UrlPath(id): UrlPath<String>) -> Response {
    answer(move || st.alerts.remove(&id).map(|()| json!({ "ok": true }))).await
}

/// `POST /api/alerts/{id}/test` — sends one message now, whatever is ticked and whatever the
/// hour, and says how it went.
pub async fn post_test(State(st): State<AppState>, UrlPath(id): UrlPath<String>) -> Response {
    let found = st
        .alerts
        .lock()
        .targets
        .iter()
        .find(|(t, _)| t.id == id)
        .cloned();
    let Some((t, secret)) = found else {
        return refused(gone());
    };
    let words = t
        .texts
        .get("test")
        .filter(|s| !s.trim().is_empty())
        .map_or("Alerts from PS4Upload arrive here.", String::as_str);
    let post = request(&t, &secret, words, What::InstallDone);
    match tokio::task::spawn_blocking(move || send(&post)).await {
        Ok(Ok(())) => Json(json!({ "ok": true })).into_response(),
        Ok(Err(e)) => crate::api_err(StatusCode::BAD_GATEWAY, "not_sent", e.why),
        Err(e) => refused(("disk", e.to_string())),
    }
}

#[cfg(test)]
#[path = "alerts_tests.rs"]
mod tests;
