//! How each PS4's connection has been holding up (`GET /api/ps4/link-history`).
//!
//! The status route sees every check the app makes, so it is where a drop is noticed: a check
//! that fails after one that answered. This keeps, per PS4 and in memory only, a short record of
//! those drops (when, and whether the PS4 stopped answering or its helper's port refused), the
//! times it came back, a helper that started over (another instance answering), and USB drives
//! appearing or going in the volume lists. No addresses, names or file paths beyond a drive's
//! mount point (`/mnt/usb0`) are kept.
//!
//! From that it says when the connection "keeps dropping" (a few drops close together, lately),
//! and whether the drops started around when a USB drive appeared on a PS4 that is on Wi-Fi: USB 3
//! drives and cables give off noise in the 2.4 GHz band, and a drive next to the console can make
//! its Wi-Fi drop in and out. The app shows a hint for either.
//!
//! Whether the PS4 is on a cable or Wi-Fi comes from its helper's list of network interfaces
//! (`net.interfaces`): the name of the one that holds the address this engine talks to (`eth*`
//! a cable, `wlan*` Wi-Fi; anything else is not judged). Not tested on a PS4 yet.
//!
//! The decisions are free functions over plain inputs, tested without a PS4.

use std::collections::{HashMap, VecDeque};
use std::net::Ipv4Addr;
use std::sync::Mutex;

use serde::Serialize;
use serde_json::Value;

use crate::net_doctor::LinkKind;
use crate::AppState;

/// Events kept per console (the oldest go first).
const MAX_EVENTS: usize = 64;
/// Events older than this are dropped.
const KEEP_MS: u64 = 24 * 60 * 60_000;
/// Drops further apart than this are separate episodes.
pub(crate) const STREAK_GAP_MS: u64 = 10 * 60_000;
/// Drops in one episode before the connection "keeps dropping".
pub(crate) const HINT_MIN_DROPS: usize = 3;
/// The episode's last drop is at most this old for the hint to show.
pub(crate) const HINT_RECENT_MS: u64 = 15 * 60_000;
/// A USB drive that appeared within this of the first drop is the likely trigger.
pub(crate) const DRIVE_NEAR_MS: u64 = 10 * 60_000;
/// After the PS4 comes back, the volume list is read again at most this often (it tells whether
/// a drive appeared). Only while it drops: a steady PS4 is never asked for it here.
const VOLUMES_EVERY_MS: u64 = 60_000;
/// How often the PS4's link (cable or Wi-Fi) may be asked for while it drops.
const LINK_EVERY_MS: u64 = 5 * 60_000;
/// Consoles remembered.
const MAX_CONSOLES: usize = 64;

/// Why a check failed, as far as it counts as a drop.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum DropWhy {
    /// The PS4 stopped answering (no reply in time).
    Timeout,
    /// The PS4 answered, but nothing listened on the helper's port.
    Refused,
    /// Any other failure of the connection.
    Other,
}

/// One thing that happened to a PS4's connection.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum LinkEvent {
    /// A check failed after one that answered.
    Drop { at_ms: u64, why: DropWhy },
    /// A check answered again, `after_ms` after the drop.
    Back { at_ms: u64, after_ms: u64 },
    /// Another helper instance answers: the helper started over (sent again, or restarted).
    /// `prior` is how the new one says the previous one ended.
    HelperRestarted {
        at_ms: u64,
        #[serde(skip_serializing_if = "Option::is_none")]
        prior: Option<String>,
    },
    /// A drive appeared in the PS4's volume list. `usb`: a USB drive. `absent_at_ms`: the last
    /// list it was not in.
    DriveAdded {
        at_ms: u64,
        path: String,
        usb: bool,
        absent_at_ms: u64,
    },
    /// A drive went from the volume list.
    DriveRemoved { at_ms: u64, path: String },
}

impl LinkEvent {
    fn at(&self) -> u64 {
        match self {
            LinkEvent::Drop { at_ms, .. }
            | LinkEvent::Back { at_ms, .. }
            | LinkEvent::HelperRestarted { at_ms, .. }
            | LinkEvent::DriveAdded { at_ms, .. }
            | LinkEvent::DriveRemoved { at_ms, .. } => *at_ms,
        }
    }
}

/// The PS4's own link, as its helper reported it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct ConsoleLink {
    pub kind: LinkKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub iface: Option<String>,
    pub at_ms: u64,
}

/// What the app should say about a PS4's connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum HintKind {
    /// It keeps dropping since a USB drive appeared, and the PS4 is on Wi-Fi.
    UsbWifi,
    /// It keeps dropping.
    KeepsDropping,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Hint {
    pub kind: HintKind,
    /// Drops in this episode.
    pub drops: usize,
    /// The episode's first drop: what a dismissal is keyed on, so a new episode shows again.
    pub since_ms: u64,
    /// The episode's last drop.
    pub last_ms: u64,
    /// When the USB drive was first seen (for `usb_wifi`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub drive_at_ms: Option<u64>,
}

/// The record as the route answers it.
#[derive(Clone, Debug, Serialize)]
pub(crate) struct LinkReport {
    /// Oldest first.
    pub events: Vec<LinkEvent>,
    /// The PS4's link, when it was read (only while it drops, or when asked).
    pub link: Option<ConsoleLink>,
    pub hint: Option<Hint>,
    /// Whether the PS4's last check answered (`None`: no check yet).
    pub up: Option<bool>,
}

/// What the status route should read next, in the background, after a check.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct FollowUp {
    pub volumes: bool,
    pub link: bool,
}

#[derive(Debug, Default)]
struct Console {
    events: VecDeque<LinkEvent>,
    up: Option<bool>,
    down_since: Option<u64>,
    instance_id: Option<u64>,
    /// The drives in the last volume list read, and when.
    drives: Option<(u64, Vec<Drive>)>,
    link: Option<ConsoleLink>,
    volumes_asked_ms: u64,
    link_asked_ms: u64,
    touched_ms: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Drive {
    pub path: String,
    pub usb: bool,
}

impl Console {
    fn push(&mut self, e: LinkEvent) {
        let now = e.at();
        self.events.push_back(e);
        while self.events.len() > MAX_EVENTS {
            self.events.pop_front();
        }
        while self
            .events
            .front()
            .is_some_and(|f| now.saturating_sub(f.at()) > KEEP_MS)
        {
            self.events.pop_front();
        }
    }

    fn drops_lately(&self, now: u64) -> usize {
        self.events
            .iter()
            .filter(|e| matches!(e, LinkEvent::Drop { at_ms, .. } if now.saturating_sub(*at_ms) <= HINT_RECENT_MS))
            .count()
    }
}

/// Whether a failed check is a drop, and of what kind. `reason` is the failure's reason token
/// (`ps4upload_ava1::classify`), `text` its message, `resting` whether the PS4 said it is in rest
/// mode. Rest mode, a PS4 waiting to be paired and a helper that answers but cannot be used are
/// not drops.
pub(crate) fn classify(reason: &str, text: &str, resting: bool) -> Option<DropWhy> {
    use ps4upload_ava1::client::{HELPER_NOT_RUNNING, UNREACHABLE};
    if resting {
        return None;
    }
    if reason == HELPER_NOT_RUNNING {
        return Some(DropWhy::Refused);
    }
    if reason != UNREACHABLE {
        return None;
    }
    let t = text.to_ascii_lowercase();
    if t.contains("refused") {
        Some(DropWhy::Refused)
    } else if t.contains("timed out") || t.contains("timeout") {
        Some(DropWhy::Timeout)
    } else {
        Some(DropWhy::Other)
    }
}

/// The drives in a volume list (`[(path, device)]`): the external slots (`/mnt/usbN`,
/// `/mnt/extN`). USB is anything at `/mnt/usbN`, or an extended-storage drive on a USB device
/// (`da*`).
pub(crate) fn drives_of<'a>(vols: impl IntoIterator<Item = (&'a str, &'a str)>) -> Vec<Drive> {
    let mut out: Vec<Drive> = vols
        .into_iter()
        .filter(|(path, _)| path.starts_with("/mnt/usb") || path.starts_with("/mnt/ext"))
        .map(|(path, dev)| Drive {
            path: path.to_string(),
            usb: path.starts_with("/mnt/usb") || dev.trim_start_matches("/dev/").starts_with("da"),
        })
        .collect();
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out.dedup_by(|a, b| a.path == b.path);
    out
}

/// What a PS4 interface's name says about it: `eth*` is the cable port, `wlan*` Wi-Fi; anything
/// else is not judged.
pub(crate) fn iface_kind(name: &str) -> LinkKind {
    let n = name.trim().to_ascii_lowercase();
    if n.starts_with("wlan") {
        LinkKind::Wifi
    } else if n.starts_with("eth") {
        LinkKind::Wired
    } else {
        LinkKind::Unknown
    }
}

/// The PS4's link from its interface list (`net.interfaces`): the interface that holds the
/// address this engine talks to; when that address is not among them (a hostname, Tailscale),
/// the only interface with an address. `None` when it cannot be told.
pub(crate) fn console_link(list: &Value, ip: Option<Ipv4Addr>) -> Option<(LinkKind, String)> {
    let ifaces = list.get("interfaces")?.as_array()?;
    let addr_of = |i: &Value| {
        i.get("ipv4")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string()
    };
    let addressed: Vec<&Value> = ifaces
        .iter()
        .filter(|i| {
            let a = addr_of(i);
            !a.is_empty() && a != "0.0.0.0" && !a.starts_with("127.")
        })
        .collect();
    let by_ip = ip.and_then(|ip| {
        ifaces
            .iter()
            .find(|i| addr_of(i).parse::<Ipv4Addr>().ok() == Some(ip))
    });
    let chosen = by_ip.or(if addressed.len() == 1 {
        Some(addressed[0])
    } else {
        None
    })?;
    let name = chosen.get("name").and_then(Value::as_str)?.to_string();
    Some((iface_kind(&name), name))
}

/// The hint for a PS4's record, or `None` when the connection is fine.
///
/// It keeps dropping: [`HINT_MIN_DROPS`] drops with no gap over [`STREAK_GAP_MS`], the last one
/// at most [`HINT_RECENT_MS`] ago. It is the USB drive's Wi-Fi noise as well when the PS4 is on
/// Wi-Fi and a USB drive (still there) appeared within [`DRIVE_NEAR_MS`] of the first drop, after
/// a time it was known to be absent that comes before the first drop.
pub(crate) fn hint(events: &[LinkEvent], link: Option<&ConsoleLink>, now: u64) -> Option<Hint> {
    let drops: Vec<u64> = events
        .iter()
        .filter_map(|e| match e {
            LinkEvent::Drop { at_ms, .. } => Some(*at_ms),
            _ => None,
        })
        .collect();
    let last = *drops.last()?;
    if now.saturating_sub(last) > HINT_RECENT_MS {
        return None;
    }
    // Walk back from the last drop while the gaps stay small.
    let mut first = last;
    let mut count = 1;
    for w in drops.windows(2).rev() {
        if w[1].saturating_sub(w[0]) > STREAK_GAP_MS {
            break;
        }
        first = w[0];
        count += 1;
    }
    if count < HINT_MIN_DROPS {
        return None;
    }
    let wifi = link.is_some_and(|l| l.kind == LinkKind::Wifi);
    let drive_at = wifi
        .then(|| {
            events.iter().find_map(|e| match e {
                LinkEvent::DriveAdded {
                    at_ms,
                    path,
                    usb: true,
                    absent_at_ms,
                } if *absent_at_ms < first
                    && at_ms.abs_diff(first) <= DRIVE_NEAR_MS
                    && !events.iter().any(|r| {
                        matches!(r, LinkEvent::DriveRemoved { at_ms: gone, path: p }
                            if p == path && gone > at_ms)
                    }) =>
                {
                    Some(*at_ms)
                }
                _ => None,
            })
        })
        .flatten();
    Some(Hint {
        kind: if drive_at.is_some() {
            HintKind::UsbWifi
        } else {
            HintKind::KeepsDropping
        },
        drops: count,
        since_ms: first,
        last_ms: last,
        drive_at_ms: drive_at,
    })
}

/// Every PS4's record.
#[derive(Debug, Default)]
pub(crate) struct Links {
    consoles: HashMap<String, Console>,
}

impl Links {
    fn console(&mut self, key: &str, now: u64) -> &mut Console {
        if !self.consoles.contains_key(key) && self.consoles.len() >= MAX_CONSOLES {
            if let Some(oldest) = self
                .consoles
                .iter()
                .min_by_key(|(_, c)| c.touched_ms)
                .map(|(k, _)| k.clone())
            {
                self.consoles.remove(&oldest);
            }
        }
        let c = self.consoles.entry(key.to_string()).or_default();
        c.touched_ms = now;
        c
    }

    /// A check that answered. `instance_id` is the helper's (0 or absent says nothing), `prior`
    /// how the helper says its predecessor ended.
    pub(crate) fn status_ok(
        &mut self,
        key: &str,
        now: u64,
        instance_id: Option<u64>,
        prior: Option<&str>,
    ) -> FollowUp {
        let c = self.console(key, now);
        let mut follow = FollowUp::default();
        let was_down = c.up == Some(false);
        if let Some(since) = c.down_since.take() {
            c.push(LinkEvent::Back {
                at_ms: now,
                after_ms: now.saturating_sub(since),
            });
        }
        c.up = Some(true);
        if let Some(id) = instance_id.filter(|id| *id != 0) {
            if c.instance_id.is_some_and(|old| old != id) {
                c.push(LinkEvent::HelperRestarted {
                    at_ms: now,
                    prior: prior.filter(|p| !p.is_empty()).map(str::to_string),
                });
                // Another helper: its link may differ (it is read again when needed).
                c.link = None;
            }
            c.instance_id = Some(id);
        }
        // The first answer gives the volume list to compare later ones with; coming back from
        // a drop reads it again (a drive that just appeared shows there).
        let want_volumes = c.drives.is_none() || was_down;
        if want_volumes && now.saturating_sub(c.volumes_asked_ms) >= VOLUMES_EVERY_MS {
            c.volumes_asked_ms = now;
            follow.volumes = true;
        }
        // Wired or Wi-Fi decides the hint: asked only while it drops.
        if c.link.is_none()
            && c.drops_lately(now) >= 2
            && now.saturating_sub(c.link_asked_ms) >= LINK_EVERY_MS
        {
            c.link_asked_ms = now;
            follow.link = true;
        }
        follow
    }

    /// A check that failed (see [`classify`]).
    pub(crate) fn status_failed(&mut self, key: &str, now: u64, why: Option<DropWhy>) {
        let c = self.console(key, now);
        let Some(why) = why else { return };
        if c.up == Some(true) {
            c.push(LinkEvent::Drop { at_ms: now, why });
            c.down_since = Some(now);
        }
        c.up = Some(false);
    }

    /// The drives of a volume list just read.
    pub(crate) fn volumes(&mut self, key: &str, now: u64, drives: Vec<Drive>) {
        let c = self.console(key, now);
        if let Some((then, before)) = c.drives.take() {
            for d in drives
                .iter()
                .filter(|d| !before.iter().any(|b| b.path == d.path))
            {
                c.push(LinkEvent::DriveAdded {
                    at_ms: now,
                    path: d.path.clone(),
                    usb: d.usb,
                    absent_at_ms: then,
                });
            }
            for b in before
                .iter()
                .filter(|b| !drives.iter().any(|d| d.path == b.path))
            {
                c.push(LinkEvent::DriveRemoved {
                    at_ms: now,
                    path: b.path.clone(),
                });
            }
        }
        c.drives = Some((now, drives));
    }

    /// The PS4's link, as its helper reported it.
    pub(crate) fn link(&mut self, key: &str, now: u64, kind: LinkKind, iface: Option<String>) {
        let c = self.console(key, now);
        c.link = Some(ConsoleLink {
            kind,
            iface,
            at_ms: now,
        });
    }

    pub(crate) fn has_link(&self, key: &str) -> bool {
        self.consoles.get(key).is_some_and(|c| c.link.is_some())
    }

    pub(crate) fn report(&self, key: &str, now: u64) -> LinkReport {
        let Some(c) = self.consoles.get(key) else {
            return LinkReport {
                events: Vec::new(),
                link: None,
                hint: None,
                up: None,
            };
        };
        let events: Vec<LinkEvent> = c.events.iter().cloned().collect();
        let hint = hint(&events, c.link.as_ref(), now);
        LinkReport {
            events,
            link: c.link.clone(),
            hint,
            up: c.up,
        }
    }
}

// ── The engine's one record ────────────────────────────────────────────────────────────────

static LINKS: Mutex<Option<Links>> = Mutex::new(None);

fn with<T>(f: impl FnOnce(&mut Links) -> T) -> T {
    let mut g = LINKS.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Links::default))
}

pub(crate) fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// The record's key for a PS4 address (`192.0.2.1:9130` and `192.0.2.1` are one console).
pub(crate) fn key(addr: &str) -> String {
    ps4upload_ava1::client::host_of(addr).to_ascii_lowercase()
}

/// After a status check answered: notes it, and reads in the background what the record needs
/// (the volume list after a drop, the PS4's link while it drops). Never blocks the caller.
pub(crate) fn after_status_ok(st: &AppState, addr: &str, status: &Value) {
    let instance = status.get("instance_id").and_then(Value::as_u64);
    let prior = status.get("prior_instance").and_then(Value::as_str);
    let follow = with(|l| l.status_ok(&key(addr), now_ms(), instance, prior));
    if follow.volumes {
        let (st, addr) = (st.clone(), addr.to_string());
        tokio::spawn(async move {
            if let Ok(v) = crate::api::text_call_value(
                &st,
                Some(addr.clone()),
                ps4upload_ava1::gen::METHOD_FS_VOLUMES,
                serde_json::json!({}),
            )
            .await
            {
                note_volumes(&addr, &v);
            }
        });
    }
    if follow.link {
        let (st, addr) = (st.clone(), addr.to_string());
        tokio::spawn(async move { read_link(&st, &addr).await });
    }
}

/// After a status check failed (see [`classify`]).
pub(crate) fn after_status_failed(addr: &str, why: Option<DropWhy>) {
    with(|l| l.status_failed(&key(addr), now_ms(), why));
}

/// A volume list read for this PS4 (`{volumes:[{path, device}]}`).
pub(crate) fn note_volumes(addr: &str, list: &Value) {
    if key(addr).is_empty() {
        return;
    }
    let Some(vols) = list.get("volumes").and_then(Value::as_array) else {
        return;
    };
    let drives = drives_of(vols.iter().map(|v| {
        (
            v.get("path").and_then(Value::as_str).unwrap_or(""),
            v.get("device").and_then(Value::as_str).unwrap_or(""),
        )
    }));
    with(|l| l.volumes(&key(addr), now_ms(), drives));
}

/// Asks the helper for the PS4's interfaces and notes which one carries this connection. Leaves
/// the link unknown when the helper cannot say.
pub(crate) async fn read_link(st: &AppState, addr: &str) {
    let Ok(list) = crate::api::text_call_value(
        st,
        Some(addr.to_string()),
        ps4upload_ava1::gen::METHOD_NET_INTERFACES,
        serde_json::json!({}),
    )
    .await
    else {
        return;
    };
    let ip = key(addr).parse::<Ipv4Addr>().ok();
    let (kind, iface) = match console_link(&list, ip) {
        Some((k, n)) => (k, Some(n)),
        None => (LinkKind::Unknown, None),
    };
    with(|r| r.link(&key(addr), now_ms(), kind, iface));
}

/// The PS4's record. With `read_link`, its link is asked for first when it is not known (a bug
/// report wants it even when nothing dropped).
pub(crate) async fn report(st: &AppState, addr: &str, read_link_now: bool) -> LinkReport {
    if read_link_now && !with(|l| l.has_link(&key(addr))) {
        read_link(st, addr).await;
    }
    with(|l| l.report(&key(addr), now_ms()))
}

// ── The routes ─────────────────────────────────────────────────────────────────────────────

#[derive(serde::Deserialize)]
pub(crate) struct HistoryQuery {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    /// `1`: ask the helper for the PS4's link first when it is not known.
    read_link: Option<String>,
}

/// `GET /api/ps4/link-history?addr=[&read_link=1]` → `{events:[{kind: drop|back|
/// helper_restarted|drive_added|drive_removed, at_ms, ...}], link:{kind: wired|wifi|unknown,
/// iface?, at_ms}|null, hint:{kind: usb_wifi|keeps_dropping, drops, since_ms, last_ms,
/// drive_at_ms?}|null, up}`: how the PS4's connection has been holding up, from the status
/// checks the app makes. Read from memory; only `read_link=1` asks the PS4 (its network
/// interfaces) when its link is not known yet.
pub(crate) async fn link_history(
    axum::extract::State(st): axum::extract::State<AppState>,
    axum::extract::Query(q): axum::extract::Query<HistoryQuery>,
) -> axum::response::Response {
    use axum::response::IntoResponse;
    let Some(addr) = crate::need_addr(q.addr) else {
        return crate::missing_addr();
    };
    let read = matches!(q.read_link.as_deref(), Some("1" | "true" | "yes"));
    axum::Json(report(&st, &addr, read).await).into_response()
}

#[derive(serde::Deserialize)]
pub(crate) struct TimingsQuery {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
}

/// `GET /api/ps4/connect-timings[?addr=]` → `{timing:{console, at_ms, total_ms, ok, reason?,
/// path?, reused_session, handshake_ms?, status_ms?, version?}|null}` for one PS4, or
/// `{consoles:[...]}` for every PS4 (newest first): the last status check, phase by phase. Read
/// from memory; the PS4 is not asked.
pub(crate) async fn connect_timings(
    axum::extract::Query(q): axum::extract::Query<TimingsQuery>,
) -> axum::Json<Value> {
    use ps4upload_ava1::timings;
    axum::Json(match crate::given_addr(q.addr) {
        Some(addr) => serde_json::json!({ "timing": timings::last(&addr) }),
        None => serde_json::json!({ "consoles": timings::all() }),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const MIN: u64 = 60_000;
    const T0: u64 = 1_800_000_000_000;

    /// A PS4 that answered, then drops `n` times a minute apart (each followed by a recovery).
    fn flapping(l: &mut Links, k: &str, start: u64, n: usize) {
        for i in 0..n as u64 {
            l.status_ok(k, start + i * MIN, Some(7), None);
            l.status_failed(k, start + i * MIN + 10_000, Some(DropWhy::Timeout));
        }
        l.status_ok(k, start + n as u64 * MIN, Some(7), None);
    }

    #[test]
    fn a_failure_is_a_drop_only_after_an_answer_and_only_once() {
        let mut l = Links::default();
        l.status_failed("a", T0, Some(DropWhy::Timeout));
        l.status_ok("a", T0 + 1_000, Some(1), None);
        l.status_failed("a", T0 + 2_000, Some(DropWhy::Timeout));
        l.status_failed("a", T0 + 3_000, Some(DropWhy::Refused));
        l.status_ok("a", T0 + 9_000, Some(1), None);
        let r = l.report("a", T0 + 9_000);
        assert_eq!(
            r.events,
            vec![
                LinkEvent::Drop {
                    at_ms: T0 + 2_000,
                    why: DropWhy::Timeout
                },
                LinkEvent::Back {
                    at_ms: T0 + 9_000,
                    after_ms: 7_000
                },
            ]
        );
        assert_eq!(r.up, Some(true));
        assert_eq!(r.hint, None);
    }

    #[test]
    fn rest_mode_and_pairing_are_not_drops() {
        use ps4upload_ava1::client::{HELPER_NOT_RUNNING, NOT_PAIRED, UNREACHABLE};
        assert_eq!(classify(UNREACHABLE, "timed out", true), None);
        assert_eq!(classify(NOT_PAIRED, "", false), None);
        assert_eq!(
            classify(HELPER_NOT_RUNNING, "", false),
            Some(DropWhy::Refused)
        );
        assert_eq!(
            classify(UNREACHABLE, "timed out", false),
            Some(DropWhy::Timeout)
        );
        assert_eq!(
            classify(UNREACHABLE, "broken pipe", false),
            Some(DropWhy::Other)
        );

        let mut l = Links::default();
        l.status_ok("a", T0, Some(1), None);
        l.status_failed("a", T0 + 1, None);
        assert!(l.report("a", T0 + 2).events.is_empty());
    }

    #[test]
    fn a_new_helper_instance_is_a_restart() {
        let mut l = Links::default();
        l.status_ok("a", T0, Some(1), None);
        l.status_ok("a", T0 + 1, Some(1), None);
        l.status_ok("a", T0 + 2, Some(2), Some("replaced"));
        l.status_ok("a", T0 + 3, None, None);
        assert_eq!(
            l.report("a", T0 + 3).events,
            vec![LinkEvent::HelperRestarted {
                at_ms: T0 + 2,
                prior: Some("replaced".into())
            }]
        );
    }

    #[test]
    fn three_drops_close_together_keep_dropping_and_old_ones_do_not() {
        let mut l = Links::default();
        flapping(&mut l, "a", T0, 2);
        assert_eq!(l.report("a", T0 + 3 * MIN).hint, None, "two is not yet");
        flapping(&mut l, "a", T0 + 3 * MIN, 1);
        let h = l.report("a", T0 + 4 * MIN).hint.unwrap();
        assert_eq!(h.kind, HintKind::KeepsDropping);
        assert_eq!(h.drops, 3);
        assert_eq!(h.since_ms, T0 + 10_000);
        assert_eq!(
            l.report("a", T0 + 3 * MIN + HINT_RECENT_MS + MIN).hint,
            None
        );

        let mut l = Links::default();
        for i in 0..5 {
            flapping(&mut l, "b", T0 + i * 30 * MIN, 1);
        }
        assert_eq!(l.report("b", T0 + 4 * 30 * MIN + MIN).hint, None);
    }

    #[test]
    fn a_usb_drive_before_the_drops_on_wifi_is_the_usb_hint() {
        let mut l = Links::default();
        l.status_ok("a", T0, Some(7), None);
        l.volumes("a", T0, drives_of([("/user", "/dev/sbram0")]));
        l.volumes(
            "a",
            T0 + 2 * MIN,
            drives_of([("/user", "/dev/sbram0"), ("/mnt/usb0", "/dev/da0s1")]),
        );
        flapping(&mut l, "a", T0 + 3 * MIN, 3);
        l.link("a", T0 + 5 * MIN, LinkKind::Wifi, Some("wlan0".into()));
        let h = l.report("a", T0 + 7 * MIN).hint.unwrap();
        assert_eq!(h.kind, HintKind::UsbWifi);
        assert_eq!(h.drive_at_ms, Some(T0 + 2 * MIN));

        // The same on a cable: only "keeps dropping".
        l.link("a", T0 + 6 * MIN, LinkKind::Wired, Some("eth0".into()));
        assert_eq!(
            l.report("a", T0 + 7 * MIN).hint.unwrap().kind,
            HintKind::KeepsDropping
        );
    }

    #[test]
    fn a_drive_seen_after_drops_already_started_is_not_the_cause() {
        let mut l = Links::default();
        flapping(&mut l, "a", T0, 2);
        l.volumes("a", T0 + 2 * MIN, Vec::new());
        l.volumes("a", T0 + 3 * MIN, drives_of([("/mnt/usb0", "da0")]));
        flapping(&mut l, "a", T0 + 3 * MIN, 2);
        l.link("a", T0, LinkKind::Wifi, None);
        assert_eq!(
            l.report("a", T0 + 6 * MIN).hint.unwrap().kind,
            HintKind::KeepsDropping
        );
    }

    #[test]
    fn the_link_is_the_interface_with_the_address_this_engine_uses() {
        let list = json!({"ok": true, "interfaces": [
            {"name": "lo0", "up": true, "mtu": 16384, "mac": "", "ipv4": "127.0.0.1"},
            {"name": "eth0", "up": true, "mtu": 1500, "mac": "aa:bb:cc:dd:ee:ff", "ipv4": ""},
            {"name": "wlan0", "up": true, "mtu": 1500, "mac": "aa:bb:cc:dd:ee:00", "ipv4": "192.0.2.20"},
        ]});
        assert_eq!(
            console_link(&list, "192.0.2.20".parse().ok()),
            Some((LinkKind::Wifi, "wlan0".into()))
        );
        // Reached another way (Tailscale): the only interface with an address.
        assert_eq!(
            console_link(&list, "100.64.0.9".parse().ok()),
            Some((LinkKind::Wifi, "wlan0".into()))
        );
        assert_eq!(iface_kind("eth0"), LinkKind::Wired);
        assert_eq!(iface_kind("gbe0"), LinkKind::Unknown);
        assert_eq!(console_link(&json!({"ok": true}), None), None);
    }

    #[test]
    fn volumes_are_read_first_and_after_a_drop_and_the_link_only_while_it_drops() {
        let mut l = Links::default();
        assert_eq!(
            l.status_ok("a", T0, Some(1), None),
            FollowUp {
                volumes: true,
                link: false
            }
        );
        l.volumes("a", T0, Vec::new());
        assert_eq!(
            l.status_ok("a", T0 + 10_000, Some(1), None),
            FollowUp::default()
        );
        l.status_failed("a", T0 + 6 * MIN, Some(DropWhy::Timeout));
        assert!(l.status_ok("a", T0 + 7 * MIN, Some(1), None).volumes);
        l.status_failed("a", T0 + 7 * MIN + 10_000, Some(DropWhy::Timeout));
        let f = l.status_ok("a", T0 + 7 * MIN + 20_000, Some(1), None);
        assert!(!f.volumes);
        assert!(f.link);
        l.status_failed("a", T0 + 7 * MIN + 30_000, Some(DropWhy::Timeout));
        assert!(!l.status_ok("a", T0 + 7 * MIN + 40_000, Some(1), None).link);
    }

    #[test]
    fn the_record_is_bounded_and_says_no_address() {
        let mut l = Links::default();
        flapping(&mut l, "192.0.2.10", T0, 100);
        let r = l.report("192.0.2.10", T0 + 101 * MIN);
        assert!(r.events.len() <= MAX_EVENTS);
        let json = serde_json::to_string(&r).unwrap();
        assert!(!json.contains("192.0.2.10"), "{json}");
        assert_eq!(key("192.0.2.10:9130"), "192.0.2.10");
    }
}
