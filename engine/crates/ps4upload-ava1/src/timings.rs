//! The last status check of each console, phase by phase (`GET /api/ps4/connect-timings`).
//!
//! Read on demand, never logged: one small record per console, replaced by the next check. It
//! answers "why did this PS4 take so long to show as connected?" with numbers: was an open
//! session reused or a new one opened (and how long that took), and how long `node.status` took.

use std::collections::HashMap;
use std::sync::Mutex;

use serde::Serialize;

/// One console's last status check.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct ConnectTiming {
    /// The console, without a port.
    pub console: String,
    /// When the check started, Unix ms.
    pub at_ms: u64,
    /// The whole check, in ms.
    pub total_ms: u64,
    /// The helper answered.
    pub ok: bool,
    /// The failure's reason token (`unreachable`, `helper_not_running`, ...), or its text when
    /// it has none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// How the console was reached: `lan`, or `tailnet` (through Tailscale).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// A live session was already open, so nothing was opened.
    pub reused_session: bool,
    /// Opening a new session: the connection, the AVA1 handshake and the pairing check.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub handshake_ms: Option<u64>,
    /// The `node.status` call itself.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status_ms: Option<u64>,
    /// The helper's version from the reply.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

/// At most this many consoles are remembered (the oldest check goes first).
const MAX_CONSOLES: usize = 64;

static LAST: Mutex<Option<HashMap<String, ConnectTiming>>> = Mutex::new(None);

/// Keeps `t` as its console's last check.
pub fn record(t: ConnectTiming) {
    let mut g = LAST.lock().unwrap_or_else(|e| e.into_inner());
    let m = g.get_or_insert_with(HashMap::new);
    if !m.contains_key(&t.console) && m.len() >= MAX_CONSOLES {
        if let Some(oldest) = m
            .values()
            .min_by_key(|v| v.at_ms)
            .map(|v| v.console.clone())
        {
            m.remove(&oldest);
        }
    }
    m.insert(t.console.clone(), t);
}

/// Changes `console`'s last check (the engine adds what only it knows: the reason's token).
pub fn update(console: &str, f: impl FnOnce(&mut ConnectTiming)) {
    let key = crate::client::host_of(console);
    if let Some(t) = LAST
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_mut()
        .and_then(|m| m.get_mut(&key))
    {
        f(t);
    }
}

/// `console`'s last check, if there was one.
pub fn last(console: &str) -> Option<ConnectTiming> {
    let key = crate::client::host_of(console);
    LAST.lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .and_then(|m| m.get(&key).cloned())
}

/// Every console's last check, newest first.
pub fn all() -> Vec<ConnectTiming> {
    let mut v: Vec<ConnectTiming> = LAST
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .map(|m| m.values().cloned().collect())
        .unwrap_or_default();
    v.sort_by(|a, b| b.at_ms.cmp(&a.at_ms).then(a.console.cmp(&b.console)));
    v
}

pub(crate) fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_check_replaces_the_last_one_of_its_console_and_keys_by_host() {
        record(ConnectTiming {
            console: "timings-a".into(),
            at_ms: 1,
            ok: false,
            ..Default::default()
        });
        record(ConnectTiming {
            console: "timings-a".into(),
            at_ms: 2,
            ok: true,
            ..Default::default()
        });
        update("timings-a:9130", |t| t.reason = Some("unreachable".into()));
        let t = last("timings-a").unwrap();
        assert!(t.ok);
        assert_eq!(t.at_ms, 2);
        assert_eq!(t.reason.as_deref(), Some("unreachable"));
        assert!(all().iter().any(|t| t.console == "timings-a"));
        let json = serde_json::to_value(&t).unwrap();
        assert!(json.get("path").is_none(), "{json}");
        assert_eq!(json["reused_session"], false);
    }
}
