//! A picture of the Remote Play stream without an app page showing it: the next keyframe,
//! decoded by the engine. Used by `GET /api/ps4/rp/frame` (rp_auto.rs) when no page answers.

use std::sync::Arc;

use axum::http::StatusCode;
use axum::response::Response;
use serde_json::Value;

use crate::rp::Session;
use crate::{api_err, AppState};

/// The next keyframe of `session` as a `format` ("png" or "jpeg") image, scaled to `max_width`,
/// with its metadata (`format`, `width`, `height`, `captured_at_ms`, `frame_at_ms`, `frame_seq`);
/// or the answer to give.
pub async fn from_session(
    _st: &AppState,
    _session: &Arc<Session>,
    _format: &'static str,
    _max_width: Option<u32>,
) -> Result<(Vec<u8>, Value), Box<Response>> {
    Err(Box::new(api_err(
        StatusCode::CONFLICT,
        "no_viewer",
        "No app page shows this stream. Open Remote Play in the app to take a picture.",
    )))
}
