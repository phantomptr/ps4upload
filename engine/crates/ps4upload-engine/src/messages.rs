//! Messages on the PS4's screen: a notification the app sends (`toast.send`), the helper's own
//! list of the notifications it showed (`notif.list`, `notif.clear`), and one notification when an
//! install the PS4 accepted finishes or fails (once per install, from its status).

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::Json;
use ps4upload_ava1::gen;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::{api_err, AppState};

/// The longest notification text, in characters (the helper takes 240 bytes).
pub const TEXT_MAX_CHARS: usize = 120;

/// A notification's text as the helper takes it: trimmed, control characters as spaces, at most
/// [`TEXT_MAX_CHARS`] characters and 240 bytes. None when nothing is left.
pub fn toast_text(text: &str) -> Option<String> {
    let mut out = String::new();
    for c in text.trim().chars() {
        if out.chars().count() >= TEXT_MAX_CHARS || out.len() + c.len_utf8() > 240 {
            break;
        }
        out.push(if c.is_control() { ' ' } else { c });
    }
    let out = out.trim().to_string();
    (!out.is_empty()).then_some(out)
}

#[derive(Deserialize)]
pub struct ToastBody {
    #[serde(alias = "host", alias = "console")]
    pub addr: Option<String>,
    pub text: Option<String>,
}

/// `POST /api/ps4/toast {addr, text}` → `{ok:true}`: a notification on the PS4's screen (at most
/// 120 characters).
pub async fn toast(State(st): State<AppState>, Json(b): Json<ToastBody>) -> Response {
    let Some(text) = b.text.as_deref().and_then(toast_text) else {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "text is what the PS4 shows (1 to 120 characters)",
        );
    };
    crate::api::text_call_pub(&st, b.addr, gen::METHOD_TOAST_SEND, json!({ "text": text })).await
}

#[derive(Deserialize)]
pub struct ListQuery {
    #[serde(alias = "host", alias = "console")]
    pub addr: Option<String>,
    pub since_seq: Option<u64>,
}

/// `GET /api/ps4/notif/list?addr=&since_seq=` → `{ok:true, notifications:[{seq, time, text}],
/// next_seq}`: what the helper showed on the PS4 since it started (the last 32), oldest first.
/// The PS4's own notifications are not read.
pub async fn list(State(st): State<AppState>, Query(q): Query<ListQuery>) -> Response {
    let body = match q.since_seq {
        Some(n) => json!({ "since_seq": n }),
        None => json!({}),
    };
    crate::api::text_call_pub(&st, q.addr, gen::METHOD_NOTIF_LIST, body).await
}

#[derive(Deserialize)]
pub struct AddrBody {
    #[serde(alias = "host", alias = "console")]
    pub addr: Option<String>,
}

/// `POST /api/ps4/notif/clear {addr}` → `{ok:true, removed}`: empties the helper's list (what is
/// on the PS4's screen stays).
pub async fn clear(State(st): State<AppState>, Json(b): Json<AddrBody>) -> Response {
    crate::api::text_call_pub(&st, b.addr, gen::METHOD_NOTIF_CLEAR, json!({})).await
}

/// Installs the engine started, by (PS4, task): the title id, for the message at the end.
fn started() -> &'static Mutex<HashMap<(String, i64), String>> {
    static M: OnceLock<Mutex<HashMap<(String, i64), String>>> = OnceLock::new();
    M.get_or_init(Mutex::default)
}

/// Installs whose end was already told, by (PS4, task).
fn told() -> &'static Mutex<HashSet<(String, i64)>> {
    static M: OnceLock<Mutex<HashSet<(String, i64)>>> = OnceLock::new();
    M.get_or_init(Mutex::default)
}

/// Remembers an install the PS4 accepted (its start answer), for the message at its end.
pub fn install_started(addr: &str, answer: &Value) {
    let Some(task) = answer.get("task").and_then(Value::as_i64) else {
        return;
    };
    let title = answer
        .get("title_id")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let key = (addr.to_string(), task);
    told()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&key);
    started()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(key, title);
}

/// How an install's status reads: `Some(None)` finished, `Some(Some(code))` failed, `None` still
/// going.
pub fn install_end(status: &Value) -> Option<Option<String>> {
    let error = status
        .get("error")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let ok_code = error.is_empty() || error.trim_start_matches("0x").chars().all(|c| c == '0');
    if !ok_code {
        return Some(Some(error));
    }
    let length = status.get("length").and_then(Value::as_u64).unwrap_or(0);
    let done = status
        .get("transferred")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    (length > 0 && done >= length).then_some(None)
}

/// The message for an install's end, or None while it runs.
pub fn install_message(title: &str, end: &Option<String>) -> String {
    let what = if title.is_empty() {
        String::new()
    } else {
        format!(" {title}")
    };
    match end {
        None => format!("PS4Upload: install{what} finished"),
        Some(code) => format!("PS4Upload: install{what} failed ({code})"),
    }
}

/// Called with each install status the engine reads: the first time an install reads as ended,
/// the PS4 shows a notification (in the background; a failure to show it changes nothing).
pub fn install_status_seen(st: &AppState, addr: &str, task: i64, status: &Value) {
    let Some(end) = install_end(status) else {
        return;
    };
    let key = (addr.to_string(), task);
    if !told()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(key.clone())
    {
        return;
    }
    let title = started()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&key)
        .unwrap_or_default();
    let text = install_message(&title, &end);
    let Some(client) = st.client.clone() else {
        return;
    };
    let addr = addr.to_string();
    tokio::spawn(async move { show(&client, &addr, &text).await });
}

/// A notification on the PS4's screen from the engine itself. One that cannot be shown is only
/// logged: the work it tells of is done either way.
pub async fn show(client: &ps4upload_ava1::Client, addr: &str, text: &str) {
    let Some(text) = toast_text(text) else { return };
    let body = json!({ "text": text }).to_string();
    if let Err(e) = client
        .call(
            addr,
            gen::METHOD_TOAST_SEND,
            body.as_bytes(),
            ps4upload_ava1::CALL_TIMEOUT,
        )
        .await
    {
        ps4upload_core::clog!(Debug, "messages", "not shown on {addr}: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_are_cut_and_cleaned() {
        assert_eq!(toast_text("  hi\nthere "), Some("hi there".into()));
        assert_eq!(toast_text(" \t "), None);
        assert_eq!(toast_text(&"é".repeat(200)).unwrap().chars().count(), 120);
        assert!(toast_text(&"€".repeat(200)).unwrap().len() <= 240);
    }

    #[test]
    fn an_install_ends_once_its_bytes_are_in_or_its_code_says_so() {
        let s = |t: u64, l: u64, e: &str| json!({ "transferred": t, "length": l, "error": e });
        assert_eq!(install_end(&s(5, 10, "0x00000000")), None);
        assert_eq!(install_end(&s(0, 0, "")), None);
        assert_eq!(install_end(&s(10, 10, "0x00000000")), Some(None));
        assert_eq!(
            install_end(&s(3, 10, "0x80990015")),
            Some(Some("0x80990015".into()))
        );
        assert_eq!(
            install_message("CUSA07211", &None),
            "PS4Upload: install CUSA07211 finished"
        );
        assert_eq!(
            install_message("", &Some("0x1".into())),
            "PS4Upload: install failed (0x1)"
        );
    }
}
