//! The PS4s in Home Assistant: on, resting or off, the game that runs, the temperatures, and (when
//! the person allows it) a Wake and a Rest mode button. Through the person's own MQTT broker, with
//! Home Assistant's discovery messages, so the devices appear there by themselves.
//!
//! A small MQTT 3.1.1 client of its own ([`mqtt`]): this needs to connect, publish, subscribe to
//! one kind of topic and answer a ping, all at QoS 0. Plain TCP, as brokers at home are; the
//! password is kept sealed, as the alerts' secrets are, and never leaves the engine again.
//!
//! What Home Assistant asks for is done only while the person allows it, and rest mode only when
//! nothing uses that PS4 (console_look.rs `in_use`): never with a game, Remote Play or a Play Room
//! open, or an upload, an install or a save copy running.
//!
//! How a PS4 is comes from its network discovery, which wakes nothing, and its helper is asked
//! for the temperatures only while it is on. "Off" is said of a PS4 that has answered discovery
//! before and now answers nothing at all, several looks in a row; one that never did (a
//! container's network drops the answer) is "unknown", not a guess.
//!
//! - `GET /api/home-assistant` -> the settings (never the password) and how the connection is
//! - `PUT /api/home-assistant` -> changes what is sent and leaves the rest

use std::collections::{BTreeMap, HashMap, HashSet};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::console_look::{Look, Power};
use crate::sources::store as sealed;
use crate::AppState;

/// The route, as it is mounted.
pub(crate) const ROUTE: &str = "/api/home-assistant";
const FILE: &str = "home-assistant.json";
const KEY_FILE: &str = "home-assistant.key";
/// How often the consoles are looked at.
const LOOK_EVERY: Duration = Duration::from_secs(30);
/// Said again this often though nothing changed, for a broker that kept nothing.
const SAY_AGAIN: Duration = Duration::from_secs(300);
const KEEP_ALIVE_SECS: u16 = 120;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// Between tries when the broker does not answer.
const WAITS: [Duration; 4] = [
    Duration::from_secs(5),
    Duration::from_secs(15),
    Duration::from_secs(60),
    Duration::from_secs(300),
];
/// One packet to a PS4 is lost now and then: only this many looks without a word say something.
const MISSES: u32 = 3;

// ── the wire ────────────────────────────────────────────────────────────

mod mqtt {
    use std::io::{ErrorKind, Read, Write};

    /// The largest packet taken from a broker.
    const MAX: usize = 64 * 1024;

    fn text(out: &mut Vec<u8>, s: &str) {
        let b = &s.as_bytes()[..s.len().min(u16::MAX as usize)];
        out.extend((b.len() as u16).to_be_bytes());
        out.extend(b);
    }

    fn packet(kind: u8, body: &[u8]) -> Vec<u8> {
        let mut out = vec![kind];
        let mut n = body.len();
        loop {
            let more = if n >= 128 { 0x80 } else { 0 };
            out.push((n % 128) as u8 | more);
            n /= 128;
            if n == 0 {
                break;
            }
        }
        out.extend(body);
        out
    }

    pub struct Hello<'a> {
        pub client: &'a str,
        pub user: &'a str,
        pub password: &'a str,
        /// Said for us by the broker when we are gone without a word.
        pub will: (&'a str, &'a str),
        pub keep_alive: u16,
    }

    pub fn connect(h: &Hello) -> Vec<u8> {
        let mut b = Vec::new();
        text(&mut b, "MQTT");
        // Level 4 (3.1.1); a clean session, a will the broker keeps.
        let mut flags = 0x02 | 0x04 | 0x20;
        if !h.user.is_empty() {
            flags |= 0x80;
            // 3.1.1 allows no password without a user.
            if !h.password.is_empty() {
                flags |= 0x40;
            }
        }
        b.extend([4, flags]);
        b.extend(h.keep_alive.to_be_bytes());
        text(&mut b, h.client);
        text(&mut b, h.will.0);
        text(&mut b, h.will.1);
        if flags & 0x80 != 0 {
            text(&mut b, h.user);
        }
        if flags & 0x40 != 0 {
            text(&mut b, h.password);
        }
        packet(0x10, &b)
    }

    /// A message the broker keeps for whoever comes later. An empty one takes the kept one away.
    pub fn publish_kept(topic: &str, body: &str) -> Vec<u8> {
        let mut b = Vec::new();
        text(&mut b, topic);
        b.extend(body.as_bytes());
        packet(0x31, &b)
    }

    pub fn subscribe(topic: &str) -> Vec<u8> {
        let mut b = vec![0, 1];
        text(&mut b, topic);
        b.push(0);
        packet(0x82, &b)
    }

    pub const PING: [u8; 2] = [0xC0, 0];
    pub const BYE: [u8; 2] = [0xE0, 0];

    #[derive(Debug, PartialEq)]
    pub enum Got {
        /// The answer to `connect`: 0 is yes.
        Welcome(u8),
        Message {
            topic: String,
            body: String,
            /// Kept by the broker from earlier, not said now.
            kept: bool,
        },
        Other,
    }

    /// What arrives, a packet at a time however the network cuts it.
    #[derive(Default)]
    pub struct Inbox(Vec<u8>);

    impl Inbox {
        /// The next whole packet, or None when it is not all there yet.
        pub fn next(&mut self) -> Result<Option<Got>, String> {
            let (mut len, mut at) = (0usize, 1usize);
            loop {
                let Some(b) = self.0.get(at) else {
                    return Ok(None);
                };
                len |= usize::from(b & 0x7F) << (7 * (at - 1));
                at += 1;
                if b & 0x80 == 0 {
                    break;
                }
                if at > 4 {
                    return Err("that is not an MQTT broker".into());
                }
            }
            if len > MAX {
                return Err("the broker sent too large a message".into());
            }
            if self.0.len() < at + len {
                return Ok(None);
            }
            let head = self.0[0];
            let body: Vec<u8> = self.0.drain(..at + len).skip(at).collect();
            Ok(Some(match head >> 4 {
                2 if body.len() == 2 => Got::Welcome(body[1]),
                3 => message(head, &body).unwrap_or(Got::Other),
                _ => Got::Other,
            }))
        }

        /// Takes in what has arrived; false when the broker closed the connection.
        pub fn fill(&mut self, from: &mut impl Read) -> std::io::Result<bool> {
            let mut b = [0u8; 4096];
            match from.read(&mut b) {
                Ok(0) => Ok(false),
                Ok(n) => {
                    self.0.extend(&b[..n]);
                    Ok(true)
                }
                Err(e)
                    if matches!(
                        e.kind(),
                        ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted
                    ) =>
                {
                    Ok(true)
                }
                Err(e) => Err(e),
            }
        }
    }

    fn message(head: u8, body: &[u8]) -> Option<Got> {
        let n = usize::from(u16::from_be_bytes([*body.first()?, *body.get(1)?]));
        let topic = body.get(2..2 + n)?;
        // Above QoS 0 a number follows the topic; we ask for 0, so none should.
        let skip = if head & 0x06 != 0 { 2 } else { 0 };
        Some(Got::Message {
            topic: String::from_utf8_lossy(topic).into_owned(),
            body: String::from_utf8_lossy(body.get(2 + n + skip..)?).into_owned(),
            kept: head & 1 != 0,
        })
    }

    pub fn send(to: &mut impl Write, packet: &[u8]) -> Result<(), String> {
        to.write_all(packet)
            .map_err(|e| format!("the broker went away: {e}"))
    }
}

// ── settings ────────────────────────────────────────────────────────────

/// What the entities are called, in the app's language. Any left out are in English.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Words {
    state: String,
    game: String,
    cpu: String,
    soc: String,
    wake: String,
    rest: String,
}

/// The words of the app's language, else English.
fn or<'a>(s: &'a str, english: &'a str) -> &'a str {
    if s.trim().is_empty() {
        english
    } else {
        s
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Settings {
    enabled: bool,
    host: String,
    port: u16,
    user: String,
    /// Sealed; empty for none.
    password: String,
    /// Home Assistant may wake a PS4 and put it in rest mode.
    control: bool,
    words: Words,
    /// This engine's name at the broker.
    client: String,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            enabled: false,
            host: String::new(),
            port: 1883,
            user: String::new(),
            password: String::new(),
            control: false,
            words: Words::default(),
            client: String::new(),
        }
    }
}

/// What the settings screen sends; what is left out stays.
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Patch {
    enabled: Option<bool>,
    host: Option<String>,
    port: Option<u16>,
    user: Option<String>,
    /// Empty takes it away.
    password: Option<String>,
    control: Option<bool>,
    words: Option<Words>,
}

type Refused = (&'static str, String);

fn apply(s: &Settings, p: Patch, key: &[u8; 32]) -> Result<Settings, Refused> {
    let mut n = s.clone();
    if let Some(h) = p.host {
        let h = h.trim();
        let h = h.strip_prefix("mqtt://").unwrap_or(h).trim_end_matches('/');
        let ok = h.len() <= 253
            && h.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ':' | '%'));
        if !ok {
            return Err((
                "host",
                "The address is a name or an IP address, like 192.168.1.20".into(),
            ));
        }
        // The password is for the broker it was typed for, and is not sent to another one.
        if !n.host.eq_ignore_ascii_case(h) {
            n.password = String::new();
        }
        n.host = h.to_string();
    }
    if let Some(port) = p.port {
        if port == 0 {
            return Err(("port", "The port is a number from 1 to 65535".into()));
        }
        n.port = port;
    }
    if let Some(u) = p.user {
        n.user = u.trim().chars().take(256).collect();
    }
    if let Some(pw) = p.password {
        n.password = if pw.is_empty() {
            String::new()
        } else {
            sealed::seal(key, pw.as_bytes()).map_err(|e| ("disk", e.to_string()))?
        };
    }
    if let Some(c) = p.control {
        n.control = c;
    }
    if let Some(w) = p.words {
        let cut = |s: String| s.trim().chars().take(60).collect::<String>();
        n.words = Words {
            state: cut(w.state),
            game: cut(w.game),
            cpu: cut(w.cpu),
            soc: cut(w.soc),
            wake: cut(w.wake),
            rest: cut(w.rest),
        };
    }
    if let Some(e) = p.enabled {
        n.enabled = e;
    }
    if n.enabled && n.host.is_empty() {
        return Err(("host", "Enter your MQTT broker's address first".into()));
    }
    if n.client.is_empty() {
        let mut r = [0u8; 5];
        let _ = getrandom::fill(&mut r);
        n.client = r.iter().map(|b| format!("{b:02x}")).collect();
    }
    Ok(n)
}

/// A PS4 Home Assistant was told of, kept so that it is the same one, and is not left "on", after
/// the engine starts again.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Known {
    id: String,
    name: String,
    firmware: String,
    /// Its discovery answered this engine at least once: from then on, silence says something.
    heard: bool,
}

#[derive(Default, Serialize, Deserialize)]
struct FileShape {
    #[serde(default)]
    settings: Settings,
    /// By address.
    #[serde(default)]
    ps4s: BTreeMap<String, Known>,
}

#[derive(Default)]
struct Shared {
    settings: Settings,
    ps4s: BTreeMap<String, Known>,
    /// Connected now, and why not.
    connected: bool,
    error: String,
    /// The PS4s told of, by name.
    told: Vec<String>,
}

/// The settings, kept in the data folder, and the connection made with them.
#[derive(Default)]
pub struct HomeAssistant {
    dir: Option<PathBuf>,
    shared: Mutex<Shared>,
    /// Held over a change and its write.
    changing: Mutex<()>,
    /// Counts changes of the settings: a connection made with the old ones ends.
    changed: AtomicU64,
    /// The engine's own API, for what Home Assistant asks.
    api: OnceLock<axum::Router>,
}

fn no_folder() -> Refused {
    (
        "disk",
        "The engine has no data folder to keep this in.".to_string(),
    )
}

impl HomeAssistant {
    /// As kept in `dir`; nothing is written there before someone sets it up.
    pub fn load(dir: Option<&Path>) -> Self {
        let kept = dir
            .and_then(|d| crate::settings_store::read_kept_or_aside::<FileShape>(&d.join(FILE)))
            .unwrap_or_default();
        HomeAssistant {
            dir: dir.map(Path::to_path_buf),
            shared: Mutex::new(Shared {
                settings: kept.settings,
                ps4s: kept.ps4s,
                ..Shared::default()
            }),
            ..HomeAssistant::default()
        }
    }

    /// The API it calls (once, by the first router).
    pub fn attach(&self, api: axum::Router) {
        let _ = self.api.set(api);
    }

    fn lock(&self) -> MutexGuard<'_, Shared> {
        self.shared.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn changing(&self) -> MutexGuard<'_, ()> {
        self.changing.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn key(&self) -> Result<[u8; 32], Refused> {
        let dir = self.dir.as_deref().ok_or_else(no_folder)?;
        std::fs::create_dir_all(dir).map_err(|e| ("disk", e.to_string()))?;
        sealed::load_or_create_key(&dir.join(KEY_FILE)).map_err(|e| ("disk", format!("{e:#}")))
    }

    /// Writes both down, readable by this user only. The caller holds `changing`.
    fn save(&self, settings: &Settings, ps4s: &BTreeMap<String, Known>) -> Result<(), Refused> {
        let dir = self.dir.as_deref().ok_or_else(no_folder)?;
        let shape = FileShape {
            settings: settings.clone(),
            ps4s: ps4s.clone(),
        };
        serde_json::to_vec_pretty(&shape)
            .map_err(anyhow::Error::from)
            .and_then(|b| sealed::replace_private(&dir.join(FILE), &b))
            .map_err(|e| ("disk", format!("{e:#}")))
    }

    fn change(&self, p: Patch) -> Result<(), Refused> {
        let _one = self.changing();
        let key = self.key()?;
        let (now, ps4s) = {
            let s = self.lock();
            (s.settings.clone(), s.ps4s.clone())
        };
        let next = apply(&now, p, &key)?;
        if next == now {
            return Ok(());
        }
        self.save(&next, &ps4s)?;
        let mut s = self.lock();
        s.settings = next;
        s.error.clear();
        self.changed.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }

    /// Keeps what is known of the PS4s when it changed.
    fn note(&self, ps4s: BTreeMap<String, Known>) {
        let _one = self.changing();
        let settings = {
            let mut s = self.lock();
            if s.ps4s == ps4s {
                return;
            }
            s.ps4s = ps4s.clone();
            s.settings.clone()
        };
        if let Err((_, e)) = self.save(&settings, &ps4s) {
            crate::log_warn!("Home Assistant: the PS4s could not be kept: {e}");
        }
    }

    fn password(&self, set: &Settings) -> Result<String, String> {
        if set.password.is_empty() {
            return Ok(String::new());
        }
        self.key()
            .ok()
            .and_then(|k| sealed::open_sealed(&k, &set.password))
            .and_then(|b| String::from_utf8(b).ok())
            .ok_or_else(|| "The password can't be read any more; enter it again".into())
    }

    fn view(&self) -> Value {
        let s = self.lock();
        let x = &s.settings;
        json!({
            "enabled": x.enabled,
            "host": x.host,
            "port": x.port,
            "user": x.user,
            "has_password": !x.password.is_empty(),
            "control": x.control,
            "connected": s.connected,
            "error": s.error,
            "consoles": s.told,
        })
    }
}

// ── what Home Assistant is told ─────────────────────────────────────────

/// A PS4 as it is now.
#[derive(Clone, Debug, Default, PartialEq)]
struct Seen {
    /// Its own id, which stays when its address changes.
    id: String,
    name: String,
    /// `on`, `rest`, `off` or `unknown`.
    state: &'static str,
    game: String,
    cpu: Option<i64>,
    soc: Option<i64>,
    firmware: String,
}

fn status_topic(client: &str) -> String {
    format!("ps4upload/{client}/status")
}

fn state_topic(id: &str) -> String {
    format!("ps4upload/ps4_{id}/state")
}

fn command_topic(id: &str) -> String {
    format!("ps4upload/ps4_{id}/command")
}

fn state_body(s: &Seen) -> String {
    json!({ "state": s.state, "game": s.game, "cpu": s.cpu, "soc": s.soc }).to_string()
}

/// The discovery messages of one PS4: topic and body, an empty body to take an entity away.
fn discovery(s: &Seen, set: &Settings) -> Vec<(String, String)> {
    let w = &set.words;
    let id = &s.id;
    let mut device = json!({
        "identifiers": [format!("ps4_{id}")],
        "name": s.name,
        "manufacturer": "Sony",
        "model": "PlayStation 4",
    });
    if !s.firmware.is_empty() {
        device["sw_version"] = json!(s.firmware);
    }
    let entity = |kind: &str, what: &str, name: &str, more: Value| {
        let mut body = json!({
            "name": name,
            "unique_id": format!("ps4_{id}_{what}"),
            "availability_topic": status_topic(&set.client),
            "device": device,
        });
        if let (Some(b), Value::Object(m)) = (body.as_object_mut(), more) {
            b.extend(m);
        }
        (
            format!("homeassistant/{kind}/ps4_{id}/{what}/config"),
            body.to_string(),
        )
    };
    let sensor = |what: &str, name: &str, more: Value| {
        let mut m = json!({
            "state_topic": state_topic(id),
            "value_template": format!("{{{{ value_json.{what} }}}}"),
        });
        if let (Some(b), Value::Object(x)) = (m.as_object_mut(), more) {
            b.extend(x);
        }
        entity("sensor", what, name, m)
    };
    let heat = json!({
        "device_class": "temperature",
        "unit_of_measurement": "°C",
        "state_class": "measurement",
    });
    let mut out = vec![
        sensor(
            "state",
            or(&w.state, "State"),
            json!({"device_class": "enum", "options": ["on", "rest", "off", "unknown"], "icon": "mdi:sony-playstation"}),
        ),
        sensor(
            "game",
            or(&w.game, "Game"),
            json!({"icon": "mdi:gamepad-variant"}),
        ),
        sensor("cpu", or(&w.cpu, "CPU temperature"), heat.clone()),
        sensor("soc", or(&w.soc, "SoC temperature"), heat),
    ];
    for (what, name, icon) in [
        ("wake", or(&w.wake, "Wake"), "mdi:power"),
        ("rest", or(&w.rest, "Rest mode"), "mdi:power-sleep"),
    ] {
        let mut e = entity(
            "button",
            what,
            name,
            json!({"command_topic": command_topic(id), "payload_press": what, "icon": icon}),
        );
        if !set.control {
            e.1.clear();
        }
        out.push(e);
    }
    out
}

/// Something Home Assistant asks of a PS4.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ask {
    Wake,
    Rest,
}

/// The PS4 and the ask in a message, if it is one: never one the broker kept from earlier, which
/// would put a PS4 in rest mode each time this connects.
fn ask_of(topic: &str, body: &str, kept: bool) -> Option<(String, Ask)> {
    let id = topic
        .strip_prefix("ps4upload/ps4_")?
        .strip_suffix("/command")?;
    let ask = match body.trim() {
        "wake" => Ask::Wake,
        "rest" => Ask::Rest,
        _ => return None,
    };
    (!kept && !id.is_empty() && !id.contains('/')).then(|| (id.to_string(), ask))
}

// ── the connection ──────────────────────────────────────────────────────

/// What a connection needs from outside; tests bring their own.
trait Around {
    fn look(&mut self) -> Vec<Seen>;
    fn asked(&mut self, id: &str, ask: Ask);
    fn connected(&mut self, _told: &[Seen]) {}
    /// The settings changed: say goodbye. Some(true) when it is switched off, and what Home
    /// Assistant was told is to be taken away.
    fn over(&mut self) -> Option<bool>;
    /// How often the PS4s are looked at, and how long the broker may hear nothing from us.
    fn pace(&self) -> (Duration, u16) {
        (LOOK_EVERY, KEEP_ALIVE_SECS)
    }
}

fn refusal(code: u8) -> String {
    match code {
        4 | 5 => "The broker refused the user name or password".into(),
        2 => "The broker refused this computer's name".into(),
        3 => "The broker is not taking connections now".into(),
        n => format!("The broker refused the connection ({n})"),
    }
}

fn dial(host: &str, port: u16) -> Result<TcpStream, String> {
    let bare = host.trim_start_matches('[').trim_end_matches(']');
    let addrs: Vec<_> = (bare, port)
        .to_socket_addrs()
        .map_err(|_| format!("{host} was not found on the network"))?
        .collect();
    let mut why = format!("{host} was not found on the network");
    for a in addrs {
        match TcpStream::connect_timeout(&a, CONNECT_TIMEOUT) {
            Ok(s) => return Ok(s),
            Err(e) => why = format!("{host} port {port} did not answer: {e}"),
        }
    }
    Err(why)
}

/// One connection, from hello to goodbye. Ok when the settings changed, Err with why it was lost.
fn session(set: &Settings, password: &str, around: &mut dyn Around) -> Result<(), String> {
    use mqtt::{send, Got};
    let mut s = dial(&set.host, set.port)?;
    let io = |e: std::io::Error| format!("the broker went away: {e}");
    s.set_nodelay(true).map_err(io)?;
    s.set_write_timeout(Some(CONNECT_TIMEOUT)).map_err(io)?;
    s.set_read_timeout(Some(Duration::from_secs(1)))
        .map_err(io)?;
    let status = status_topic(&set.client);
    let (look_every, keep_alive) = around.pace();
    send(
        &mut s,
        &mqtt::connect(&mqtt::Hello {
            client: &format!("ps4upload-{}", set.client),
            user: &set.user,
            password,
            will: (&status, "offline"),
            keep_alive,
        }),
    )?;
    let mut inbox = mqtt::Inbox::default();
    let hello = Instant::now();
    loop {
        match inbox.next()? {
            Some(Got::Welcome(0)) => break,
            Some(Got::Welcome(n)) => return Err(refusal(n)),
            Some(_) => return Err("that is not an MQTT broker".into()),
            None => {}
        }
        if hello.elapsed() > CONNECT_TIMEOUT {
            return Err("The broker did not answer".into());
        }
        if !inbox.fill(&mut s).map_err(io)? {
            return Err("The broker closed the connection".into());
        }
    }
    send(&mut s, &mqtt::publish_kept(&status, "online"))?;
    if set.control {
        send(&mut s, &mqtt::subscribe("ps4upload/+/command"))?;
    }
    // What was said of each PS4, by its id: the discovery, and its state with when.
    let mut told: BTreeMap<String, Seen> = BTreeMap::new();
    let mut said: HashMap<String, (String, Instant)> = HashMap::new();
    let mut looked: Option<Instant> = None;
    // Looks in a row a PS4 was not among those saved in the app.
    let mut missing: HashMap<String, u32> = HashMap::new();
    let (mut pinged, mut heard) = (Instant::now(), Instant::now());
    let alive = Duration::from_secs(u64::from(keep_alive));
    around.connected(&[]);
    loop {
        if let Some(gone) = around.over() {
            if gone {
                for seen in told.values() {
                    for (topic, _) in discovery(seen, set) {
                        send(&mut s, &mqtt::publish_kept(&topic, ""))?;
                    }
                }
            }
            send(&mut s, &mqtt::publish_kept(&status, "offline"))?;
            send(&mut s, &mqtt::BYE)?;
            return Ok(());
        }
        if looked.is_none_or(|t| t.elapsed() >= look_every) {
            let looks = around.look();
            missing.retain(|id, _| !looks.iter().any(|s| s.id == *id));
            for seen in looks.iter().cloned() {
                let known = told
                    .get(&seen.id)
                    .is_some_and(|k| k.name == seen.name && k.firmware == seen.firmware);
                if !known {
                    for (topic, body) in discovery(&seen, set) {
                        send(&mut s, &mqtt::publish_kept(&topic, &body))?;
                    }
                }
                let body = state_body(&seen);
                let stale = said
                    .get(&seen.id)
                    .is_none_or(|(b, at)| *b != body || at.elapsed() >= SAY_AGAIN);
                if stale {
                    send(&mut s, &mqtt::publish_kept(&state_topic(&seen.id), &body))?;
                    said.insert(seen.id.clone(), (body, Instant::now()));
                }
                told.insert(seen.id.clone(), seen);
            }
            // Taken off the list in the app (twice in a row: one empty read is not that): gone
            // from Home Assistant too, instead of "on" for ever.
            let left: Vec<String> = told
                .keys()
                .filter(|id| !looks.iter().any(|s| s.id == **id))
                .cloned()
                .collect();
            for id in left {
                let n = missing.entry(id.clone()).or_default();
                *n += 1;
                if *n < 2 {
                    continue;
                }
                missing.remove(&id);
                said.remove(&id);
                if let Some(seen) = told.remove(&id) {
                    for (topic, _) in discovery(&seen, set) {
                        send(&mut s, &mqtt::publish_kept(&topic, ""))?;
                    }
                }
            }
            looked = Some(Instant::now());
            around.connected(&told.values().cloned().collect::<Vec<_>>());
        }
        // On its own clock, not only when there is nothing else to say: a broker never answers
        // what it is told, only this, and its answer is how we know that it is there.
        if pinged.elapsed() >= alive / 2 {
            send(&mut s, &mqtt::PING)?;
            pinged = Instant::now();
        }
        if heard.elapsed() > alive * 2 {
            return Err("The broker stopped answering".into());
        }
        if !inbox.fill(&mut s).map_err(io)? {
            return Err("The broker closed the connection".into());
        }
        while let Some(got) = inbox.next()? {
            heard = Instant::now();
            if let Got::Message { topic, body, kept } = got {
                if let Some((id, ask)) = ask_of(&topic, &body, kept).filter(|_| set.control) {
                    around.asked(&id, ask);
                    // How it went shows on the next look, which need not wait its turn.
                    looked = looked.and_then(|t| t.checked_sub(look_every / 2));
                }
            }
        }
    }
}

// ── the real PS4s ───────────────────────────────────────────────────────

struct Real {
    st: AppState,
    rt: tokio::runtime::Handle,
    changed: u64,
    ps4s: BTreeMap<String, Known>,
    /// By address: looks in a row that were not sure, and the last that was.
    last: HashMap<String, (u32, Seen)>,
    /// PS4s something is being done to now: a button pressed twice is one ask.
    doing: Arc<Mutex<HashSet<String>>>,
}

fn key(addr: &str) -> String {
    ps4upload_ava1::client::host_of(addr).to_ascii_lowercase()
}

/// What to tell of the PS4 at one address after a look, and what to keep of it. `own_id`: its
/// helper's id, for one whose discovery never answers. `title`: the game its helper names, for
/// the same. None: not known well enough to be told of.
fn after(
    look: &Look,
    known: &mut Known,
    last: &mut (u32, Seen),
    saved_name: Option<String>,
    own_id: Option<String>,
    title: String,
) -> Option<Seen> {
    if let Some(d) = &look.ddp {
        let id: String = d
            .host_id
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .collect::<String>()
            .to_ascii_lowercase();
        if !id.is_empty() {
            known.id = id;
            known.heard = true;
        }
        known.firmware = crate::firmware_text(&d.system_version).unwrap_or_default();
        if !d.host_name.is_empty() {
            known.name = d.host_name.clone();
        }
    }
    let on = look.power == Power::On;
    let (misses, before) = last;
    // Looks in a row without discovery's word (or, for one without an id yet, any looks).
    let sure = look.ddp.is_some() || (on && !known.heard);
    *misses = if sure && !known.id.is_empty() {
        0
    } else {
        misses.saturating_add(1)
    };
    if known.id.is_empty() {
        // Its discovery may only be slow: the helper's own id is for one that stays silent.
        if *misses < MISSES {
            return None;
        }
        known.id = own_id?;
        *misses = 0;
    } else if on && look.ddp.is_none() && *misses >= MISSES {
        // On, and its discovery does not get through any more (the engine moved into a
        // container, say): from now on its silence says nothing.
        known.heard = false;
        *misses = 0;
    }
    let state = match look.power {
        Power::On => "on",
        Power::Rest => "rest",
        // Not sure yet: what was last known.
        Power::Silent if *misses < MISSES && !before.state.is_empty() => before.state,
        Power::Silent if *misses >= MISSES && known.heard => "off",
        Power::Silent => "unknown",
    };
    let game = match &look.ddp {
        _ if state != "on" => String::new(),
        Some(d) => d.running_app_name.clone(),
        None if known.heard && title.is_empty() => before.game.clone(),
        None => title,
    };
    let seen = Seen {
        id: known.id.clone(),
        name: saved_name
            .or_else(|| Some(known.name.clone()).filter(|n| !n.is_empty()))
            .unwrap_or_else(|| "PS4".into()),
        state,
        game,
        cpu: look.cpu,
        soc: look.soc,
        firmware: known.firmware.clone(),
    };
    *before = seen.clone();
    Some(seen)
}

/// The helper's own id and the game it names, for a PS4 whose discovery is silent.
async fn from_helper(st: &AppState, addr: &str) -> (Option<String>, String) {
    let Some(c) = &st.client else {
        return (None, String::new());
    };
    let id = c
        .pinned_key(addr)
        .map(|k| crate::saves_auto::ps4_id(&k)[..12].to_string());
    let titles = crate::console_tools::running_titles(st, c, addr)
        .await
        .unwrap_or_default();
    (id, titles.into_iter().next().unwrap_or_default())
}

impl Real {
    async fn look_at_all(&mut self) -> Vec<Seen> {
        let saved = crate::console_look::saved(&self.st);
        let hosts: HashSet<String> = saved.iter().map(|a| key(a)).collect();
        self.ps4s.retain(|h, _| hosts.contains(h));
        self.last.retain(|h, _| hosts.contains(h));
        // All at once: one that is off takes seconds to say nothing.
        let looks = futures_util::future::join_all(saved.into_iter().map(|addr| {
            let st = self.st.clone();
            async move {
                let look = st.looks.look(&st, &addr).await;
                let asks = look.power == Power::On && look.ddp.is_none();
                let (id, title) = match asks {
                    true => from_helper(&st, &addr).await,
                    false => Default::default(),
                };
                (addr, look, id, title)
            }
        }))
        .await;
        let mut out: Vec<Seen> = Vec::new();
        for (addr, look, id, title) in looks {
            let host = key(&addr);
            let name = self
                .st
                .data_dir
                .as_deref()
                .and_then(|d| crate::shared_consoles::name_of(d, &addr));
            let known = self.ps4s.entry(host.clone()).or_default();
            let last = self.last.entry(host).or_default();
            // Saved twice (its old address, and its new one): the one that answers counts.
            match after(&look, known, last, name, id, title) {
                Some(s) if out.iter().any(|o| o.id == s.id) => {
                    if look.power != Power::Silent {
                        out.retain(|o| o.id != s.id);
                        out.push(s);
                    }
                }
                Some(s) => out.push(s),
                None => {}
            }
        }
        self.ps4s.retain(|_, k| !k.id.is_empty());
        out
    }

    /// The address of the PS4 `id`: of two, where it answered last.
    fn addr_of(&self, id: &str) -> Option<String> {
        let here = |h: &&String| {
            self.last
                .get(*h)
                .is_some_and(|(n, s)| *n == 0 && !matches!(s.state, "off" | "unknown"))
        };
        let of: Vec<&String> = self
            .ps4s
            .iter()
            .filter(|(_, k)| k.id == id)
            .map(|(h, _)| h)
            .collect();
        of.iter()
            .copied()
            .find(|h| here(h))
            .or(of.first().copied())
            .cloned()
    }
}

impl Around for Real {
    fn look(&mut self) -> Vec<Seen> {
        let rt = self.rt.clone();
        let out = rt.block_on(self.look_at_all());
        self.st.home_assistant.note(self.ps4s.clone());
        out
    }

    fn asked(&mut self, id: &str, ask: Ask) {
        let ha = self.st.home_assistant.clone();
        // Switched off a moment ago: this connection only does not know yet.
        let allowed = {
            let s = ha.lock();
            s.settings.enabled && s.settings.control
        };
        let (Some(addr), Some(api), true) = (self.addr_of(id), ha.api.get().cloned(), allowed)
        else {
            return;
        };
        let (st, doing) = (self.st.clone(), self.doing.clone());
        if !hold(&doing).insert(addr.clone()) {
            return;
        }
        self.rt.spawn(async move {
            let r = match ask {
                Ask::Wake => crate::console_look::wake(&st, &api, &addr).await,
                Ask::Rest => crate::console_look::rest(&st, &api, &addr).await,
            };
            match r {
                Ok(()) => crate::log_info!("Home Assistant: {ask:?} done on {addr}"),
                Err(e) => crate::log_warn!("Home Assistant: {ask:?} on {addr}: {e}"),
            }
            hold(&doing).remove(&addr);
        });
    }

    fn connected(&mut self, told: &[Seen]) {
        let mut s = self.st.home_assistant.lock();
        s.connected = true;
        s.error.clear();
        s.told = told.iter().map(|t| t.name.clone()).collect();
    }

    fn over(&mut self) -> Option<bool> {
        let ha = &self.st.home_assistant;
        (ha.changed.load(Ordering::SeqCst) != self.changed).then(|| !ha.lock().settings.enabled)
    }
}

fn hold(m: &Mutex<HashSet<String>>) -> MutexGuard<'_, HashSet<String>> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Keeps the connection for as long as it is switched on. Call from the engine's runtime.
pub(crate) fn start(st: AppState) {
    let rt = tokio::runtime::Handle::current();
    let _ = std::thread::Builder::new()
        .name("home-assistant".into())
        .spawn(move || {
            let ha = st.home_assistant.clone();
            let doing = Arc::default();
            let mut tries = 0usize;
            loop {
                let changed = ha.changed.load(Ordering::SeqCst);
                let (set, ps4s) = {
                    let s = ha.lock();
                    (s.settings.clone(), s.ps4s.clone())
                };
                let wait = if !set.enabled {
                    Duration::from_secs(3600)
                } else {
                    let mut around = Real {
                        st: st.clone(),
                        rt: rt.clone(),
                        changed,
                        ps4s,
                        last: HashMap::new(),
                        doing: Arc::clone(&doing),
                    };
                    let began = Instant::now();
                    let r = ha
                        .password(&set)
                        .and_then(|p| session(&set, &p, &mut around));
                    let mut s = ha.lock();
                    s.connected = false;
                    s.told.clear();
                    match r {
                        Ok(()) => {
                            tries = 0;
                            continue;
                        }
                        Err(e) => {
                            if s.error != e {
                                crate::log_warn!("Home Assistant: {e}");
                            }
                            s.error = e;
                        }
                    }
                    if began.elapsed() > Duration::from_secs(120) {
                        tries = 0;
                    }
                    tries += 1;
                    WAITS[(tries - 1).min(WAITS.len() - 1)]
                };
                let until = Instant::now() + wait;
                while Instant::now() < until && ha.changed.load(Ordering::SeqCst) == changed {
                    std::thread::sleep(Duration::from_millis(500));
                }
            }
        });
}

// ── the API ─────────────────────────────────────────────────────────────

/// `GET /api/home-assistant` — the settings (never the password) and how the connection is.
pub async fn get_view(State(st): State<AppState>) -> Response {
    Json(st.home_assistant.view()).into_response()
}

/// `PUT /api/home-assistant` — changes what is sent and leaves the rest.
pub async fn put_settings(State(st): State<AppState>, Json(p): Json<Patch>) -> Response {
    let ha = st.home_assistant.clone();
    match tokio::task::spawn_blocking(move || ha.change(p)).await {
        Ok(Ok(())) => Json(st.home_assistant.view()).into_response(),
        Ok(Err((code, message))) => {
            let status = if code == "disk" {
                StatusCode::INTERNAL_SERVER_ERROR
            } else {
                StatusCode::BAD_REQUEST
            };
            crate::api_err(status, code, message)
        }
        Err(e) => crate::api_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", e.to_string()),
    }
}

#[cfg(test)]
#[path = "home_assistant_tests.rs"]
mod tests;
