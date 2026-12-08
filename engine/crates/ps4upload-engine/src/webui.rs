//! The app itself, served by the engine (Cargo feature `webui`, the Docker web UI image).
//!
//! `webui/` next to this crate's Cargo.toml must hold the client build (`client/dist`) before
//! the Rust build. engine/Dockerfile.webui does this; by hand:
//!
//! ```sh
//! npm --prefix client run build:vite
//! mkdir -p engine/crates/ps4upload-engine/webui
//! cp -r client/dist/* engine/crates/ps4upload-engine/webui/
//! cargo build -p ps4upload-engine --features webui
//! ```
//!
//! A release build carries every file inside the binary; a debug build reads them from `webui/`.
//! The app routes with the URL's `#` part, so every page is `index.html`; any other path that is
//! not a file of the build gets `index.html` too, except an `/api/` path or a missing file
//! (a 404).

use axum::extract::Request;
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use rust_embed::RustEmbed;

#[derive(RustEmbed)]
#[folder = "webui/"]
struct WebAssets;

/// The page tells the app where the engine is: this tag, with the URL prefix as its content.
pub const BASE_META: &str = "ps4upload-base";

/// `assets/` names carry a hash of their content, so a copy never goes stale; anything else
/// (index.html first of all) keeps its name across updates and is asked for each time.
fn cache_control_for(path: &str) -> &'static str {
    if path.starts_with("assets/") {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    }
}

fn asset_response(path: &str) -> Option<Response> {
    let file = WebAssets::get(path)?;
    let mime = mime_guess::from_path(path)
        .first_raw()
        .unwrap_or("application/octet-stream");
    Some(
        (
            [
                (header::CONTENT_TYPE, mime),
                (header::CACHE_CONTROL, cache_control_for(path)),
                (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            ],
            axum::body::Body::from(file.data),
        )
            .into_response(),
    )
}

/// The app's index.html as the engine serves it. The build names its files relatively (`./`),
/// which works at any prefix only when the address ends in `/`: they become absolute under
/// `prefix` here, and the page gets a `<meta name="ps4upload-base">` with the prefix, which
/// tells the app to call this engine (client `api/engine.ts`). `prefix` is `""` or a checked
/// path (`net::normalize_base`), so it needs no escaping.
pub fn page_shell(html: &[u8], prefix: &str) -> Vec<u8> {
    String::from_utf8_lossy(html)
        .replace("=\"./", &format!("=\"{prefix}/"))
        .replacen(
            "<head>",
            &format!("<head><meta name=\"{BASE_META}\" content=\"{prefix}\">"),
            1,
        )
        .into_bytes()
}

/// index.html, told its prefix.
pub fn index_response(prefix: &str) -> Response {
    match WebAssets::get("index.html") {
        Some(index) => (
            [
                (header::CONTENT_TYPE, "text/html; charset=utf-8"),
                (header::CACHE_CONTROL, "no-cache"),
                (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
                (header::X_FRAME_OPTIONS, "SAMEORIGIN"),
            ],
            page_shell(&index.data, prefix),
        )
            .into_response(),
        // Built with the feature but without the client's files: the API still works.
        None => (
            StatusCode::NOT_FOUND,
            [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
            "the web UI is not in this build: build the client into webui/ first",
        )
            .into_response(),
    }
}

/// `%20` and the like in a request path, as the build names its files. A path that does not
/// decode to text stays as it came (and is simply not found).
fn decode_path(path: &str) -> std::borrow::Cow<'_, str> {
    if !path.contains('%') {
        return path.into();
    }
    let bytes = path.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = (bytes[i] == b'%')
            .then(|| bytes.get(i + 1..i + 3))
            .flatten()
            .and_then(|h| std::str::from_utf8(h).ok())
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        match hex {
            Some(b) => {
                out.push(b);
                i += 3;
            }
            None => {
                out.push(bytes[i]);
                i += 1;
            }
        }
    }
    String::from_utf8(out).map_or(path.into(), Into::into)
}

/// The router's fallback: a file of the build, else index.html. `prefix` is the engine's URL
/// prefix; the request's path is already without it.
pub async fn spa_fallback(prefix: String, req: Request) -> Response {
    let decoded = decode_path(req.uri().path());
    let path = decoded.trim_start_matches('/');
    if path.is_empty() || path == "index.html" {
        return index_response(&prefix);
    }
    // A route this engine lacks is a 404, not the page with a 200.
    if path == "api" || path.starts_with("api/") {
        return crate::api_err(
            StatusCode::NOT_FOUND,
            "not_found",
            format!("no such route: /{path}"),
        );
    }
    if let Some(r) = asset_response(path) {
        return r;
    }
    // A missing script or font must not come back as the page with a 200.
    if mime_guess::from_path(path).first().is_some() {
        return (
            StatusCode::NOT_FOUND,
            [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
            format!("no such file: {path}"),
        )
            .into_response();
    }
    index_response(&prefix)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashed_assets_are_kept_and_the_page_is_asked_for_each_time() {
        assert_eq!(
            cache_control_for("assets/index-abc123.js"),
            "public, max-age=31536000, immutable"
        );
        assert_eq!(cache_control_for("index.html"), "no-cache");
    }

    #[test]
    fn the_page_gets_absolute_paths_and_its_prefix() {
        let html = b"<html><head><link href=\"./logo.png\"><script src=\"./assets/a.js\"></script>";
        let at_root = String::from_utf8(page_shell(html, "")).unwrap();
        assert!(at_root.contains("<meta name=\"ps4upload-base\" content=\"\">"));
        assert!(at_root.contains("src=\"/assets/a.js\""));
        let below = String::from_utf8(page_shell(html, "/ps4")).unwrap();
        assert!(below.contains("content=\"/ps4\""));
        assert!(below.contains("href=\"/ps4/logo.png\""));
        assert!(below.contains("src=\"/ps4/assets/a.js\""));
    }

    #[test]
    fn a_path_is_decoded_as_the_build_names_files() {
        assert_eq!(
            decode_path("/assets/my%20font.woff2"),
            "/assets/my font.woff2"
        );
        assert_eq!(decode_path("/100%.js"), "/100%.js");
        assert_eq!(decode_path("/a%ff.js"), "/a%ff.js");
    }

    async fn status_of(path: &str) -> StatusCode {
        let req = Request::builder()
            .uri(path)
            .body(axum::body::Body::empty())
            .unwrap();
        spa_fallback(String::new(), req).await.status()
    }

    #[tokio::test]
    async fn a_missing_file_or_route_is_a_404() {
        assert_eq!(
            status_of("/assets/gone-abc123.js").await,
            StatusCode::NOT_FOUND
        );
        assert_eq!(status_of("/api/nope").await, StatusCode::NOT_FOUND);
    }
}
