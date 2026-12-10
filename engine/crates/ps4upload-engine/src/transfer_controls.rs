//! Upload controls beyond cancel and retry: pause, resume, "send now" and the speed limit
//! (`transfers` module for how each behaves).

use axum::extract::{Path as UrlPath, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::json;

use crate::transfers::{Change, Settings};
use crate::{api_err, AppState};

/// The highest speed limit taken, in MB/s.
pub const MAX_CAP_MBPS: f64 = 100_000.0;

fn answer(c: Change, what: &str) -> Response {
    match c {
        Change::Ok => Json(json!({ "ok": true })).into_response(),
        Change::NotFound => api_err(StatusCode::NOT_FOUND, "not_found", "no such transfer"),
        Change::NotNow(state) => api_err(
            StatusCode::CONFLICT,
            "busy",
            format!(
                "this transfer is {}: it cannot {what} now",
                serde_json::to_value(state)
                    .ok()
                    .and_then(|v| v.as_str().map(String::from))
                    .unwrap_or_default()
            ),
        ),
    }
}

/// `POST /api/transfers/{id}/pause` — a waiting upload is skipped until resumed; a running one
/// stops, keeps what reached the PS4 and says `paused` a moment later. A finished one: 409
/// `busy`.
pub async fn pause(State(st): State<AppState>, UrlPath(id): UrlPath<String>) -> Response {
    answer(st.transfers.pause(&id), "pause")
}

/// `POST /api/transfers/{id}/resume` — a paused upload waits for its turn again and picks up
/// from what the PS4 already holds.
pub async fn resume(State(st): State<AppState>, UrlPath(id): UrlPath<String>) -> Response {
    answer(st.transfers.resume(&id), "resume")
}

/// `POST /api/transfers/{id}/send-now` — a waiting or paused upload runs next. The one running on
/// that PS4 pauses for it and goes on by itself once the uploads sent now have ended.
pub async fn send_now(State(st): State<AppState>, UrlPath(id): UrlPath<String>) -> Response {
    answer(st.transfers.send_now(&id), "go first")
}

/// `GET /api/transfers/settings` → `{bandwidth_cap_mbps, wake_for_uploads}`: the speed limit for
/// each upload, in MB/s (null: none), and whether a PS4 in rest mode is woken when an upload waits
/// for it (one paired for Remote Play).
pub async fn settings_get(State(st): State<AppState>) -> Response {
    Json(st.transfers.settings()).into_response()
}

#[derive(Deserialize)]
pub struct SettingsBody {
    /// MB/s; null or 0 for no limit.
    #[serde(default, deserialize_with = "some_or_null")]
    bandwidth_cap_mbps: Option<Option<f64>>,
    wake_for_uploads: Option<bool>,
}

/// A field given as `null` is `Some(None)`, one left out `None` (leave it as it is).
fn some_or_null<'de, D, T>(d: D) -> Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(d).map(Some)
}

/// `POST /api/transfers/settings {bandwidth_cap_mbps?, wake_for_uploads?}` → the settings now. A
/// field left out stays as it is. Uploads that start or
/// resume from now on use the limit; one running now keeps its own until it is paused and
/// resumed.
pub async fn settings_set(State(st): State<AppState>, Json(b): Json<SettingsBody>) -> Response {
    let now = st.transfers.settings();
    let cap = match b.bandwidth_cap_mbps {
        None => now.bandwidth_cap_mbps,
        Some(None) | Some(Some(0.0)) => None,
        Some(Some(n)) if n.is_finite() && n > 0.0 && n <= MAX_CAP_MBPS => Some(n),
        Some(Some(_)) => {
            return api_err(
                StatusCode::BAD_REQUEST,
                "bad_request",
                "bandwidth_cap_mbps is a number of MB/s above 0, or 0 or null for no limit",
            )
        }
    };
    let s = Settings {
        bandwidth_cap_mbps: cap,
        wake_for_uploads: b.wake_for_uploads.unwrap_or(now.wake_for_uploads),
    };
    match st.transfers.set_settings(s.clone()) {
        Ok(()) => Json(s).into_response(),
        Err(e) => api_err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            format!("the setting could not be saved: {e}"),
        ),
    }
}
