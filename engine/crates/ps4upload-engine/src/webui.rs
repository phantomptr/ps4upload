//! The app itself, served by the engine: the Docker web UI image (engine/Dockerfile).
//!
//! `PS4UPLOAD_WEBUI_DIR` names a folder with the client build (`client/dist`). The engine is the
//! same program with and without it, so one build serves both images. By hand:
//!
//! ```sh
//! npm --prefix client run build:vite
//! PS4UPLOAD_WEBUI_DIR=client/dist cargo run -p ps4upload-engine
//! ```
//!
//! The folder is listed once, at the start: a request can only name a file of that list, never
//! another place on the disk. The app routes with the URL's `#` part, so every page is
//! `index.html`; any other path that is not a file of the build gets `index.html` too, except an
//! `/api/` path or a missing file (a 404).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use axum::extract::Request;
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};

/// The folder with the client build.
pub const DIR_ENV: &str = "PS4UPLOAD_WEBUI_DIR";

/// The page tells the app where the engine is: this tag, with the URL prefix as its content.
pub const BASE_META: &str = "ps4upload-base";

/// The files of a client build: the name in a URL (`assets/index-abc123.js`) and where it is.
#[derive(Debug, Default)]
pub struct WebUi {
    files: HashMap<String, PathBuf>,
}

impl WebUi {
    /// The build in `dir`. An error without an index.html: the folder is then not a build.
    pub fn load(dir: &Path) -> std::io::Result<WebUi> {
        let mut ui = WebUi::default();
        ui.list(dir, "")?;
        if ui.files.contains_key("index.html") {
            Ok(ui)
        } else {
            Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "no index.html in it",
            ))
        }
    }

    /// From `PS4UPLOAD_WEBUI_DIR`; `None` when it is not set. The error is a line for the log.
    pub fn from_env() -> Result<Option<WebUi>, String> {
        let Some(dir) = std::env::var_os(DIR_ENV).filter(|d| !d.is_empty()) else {
            return Ok(None);
        };
        let dir = PathBuf::from(dir);
        match WebUi::load(&dir) {
            Ok(ui) => Ok(Some(ui)),
            Err(e) => Err(format!(
                "no web UI: {DIR_ENV}={} is not the app's build ({e})",
                dir.display()
            )),
        }
    }

    /// Real files and folders only: a link could lead out of the build.
    fn list(&mut self, dir: &Path, below: &str) -> std::io::Result<()> {
        for entry in std::fs::read_dir(dir)? {
            let entry = entry?;
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            let name = format!("{below}{name}");
            let kind = entry.file_type()?;
            if kind.is_dir() {
                self.list(&entry.path(), &format!("{name}/"))?;
            } else if kind.is_file() {
                self.files.insert(name, entry.path());
            }
        }
        Ok(())
    }

    async fn read(&self, name: &str) -> Option<Vec<u8>> {
        tokio::fs::read(self.files.get(name)?).await.ok()
    }

    async fn asset(&self, path: &str) -> Option<Response> {
        let data = self.read(path).await?;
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
                data,
            )
                .into_response(),
        )
    }

    /// index.html, told its prefix.
    pub async fn index(&self, prefix: &str) -> Response {
        match self.read("index.html").await {
            Some(index) => (
                [
                    (header::CONTENT_TYPE, "text/html; charset=utf-8"),
                    (header::CACHE_CONTROL, "no-cache"),
                    (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
                    (header::X_FRAME_OPTIONS, "SAMEORIGIN"),
                ],
                page_shell(&index, prefix),
            )
                .into_response(),
            // The folder went away while the engine runs: the API still works.
            None => (
                StatusCode::NOT_FOUND,
                [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
                "the web UI's files are gone: start the engine again",
            )
                .into_response(),
        }
    }

    /// The router's fallback: a file of the build, else index.html. `prefix` is the engine's URL
    /// prefix; the request's path is already without it.
    pub async fn fallback(&self, prefix: &str, req: Request) -> Response {
        let decoded = decode_path(req.uri().path());
        let path = decoded.trim_start_matches('/');
        if path.is_empty() || path == "index.html" {
            return self.index(prefix).await;
        }
        // A route this engine lacks is a 404, not the page with a 200.
        if path == "api" || path.starts_with("api/") {
            return crate::api_err(
                StatusCode::NOT_FOUND,
                // Not `not_found`: that is what a route says of a game, a file or a drive that
                // is gone, and the app would tell the person so.
                "no_route",
                format!("no such route: /{path}"),
            );
        }
        if let Some(r) = self.asset(path).await {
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
        self.index(prefix).await
    }
}

/// `assets/` names carry a hash of their content, so a copy never goes stale; anything else
/// (index.html first of all) keeps its name across updates and is asked for each time.
fn cache_control_for(path: &str) -> &'static str {
    if path.starts_with("assets/") {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::TempDir;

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

    /// A small build, and a file next to it that is not part of it.
    fn build() -> (TempDir, WebUi) {
        let t = TempDir::new("webui");
        let dist = t.0.join("dist");
        std::fs::create_dir_all(dist.join("assets")).unwrap();
        std::fs::write(dist.join("index.html"), "<html><head></head></html>").unwrap();
        std::fs::write(dist.join("assets/app-abc123.js"), "let a = 1;").unwrap();
        std::fs::write(t.0.join("secret.txt"), "not yours").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(t.0.join("secret.txt"), dist.join("link.txt")).unwrap();
        let ui = WebUi::load(&dist).unwrap();
        (t, ui)
    }

    async fn get(ui: &WebUi, path: &str) -> (StatusCode, String, String) {
        let req = Request::builder()
            .uri(path)
            .body(axum::body::Body::empty())
            .unwrap();
        let r = ui.fallback("", req).await;
        let kind = r.headers()[header::CONTENT_TYPE].to_str().unwrap().into();
        let status = r.status();
        let body = axum::body::to_bytes(r.into_body(), 1 << 20).await.unwrap();
        (status, kind, String::from_utf8(body.to_vec()).unwrap())
    }

    #[tokio::test]
    async fn the_build_is_served_and_every_page_is_the_index() {
        let (_t, ui) = build();
        let (code, kind, body) = get(&ui, "/assets/app-abc123.js").await;
        assert_eq!(code, StatusCode::OK);
        assert!(kind.contains("javascript"), "{kind}");
        assert_eq!(body, "let a = 1;");
        for page in ["/", "/index.html", "/games"] {
            let (code, kind, body) = get(&ui, page).await;
            assert_eq!(code, StatusCode::OK, "{page}");
            assert!(kind.starts_with("text/html"), "{page}: {kind}");
            assert!(body.contains(BASE_META), "{page}: {body}");
        }
    }

    #[tokio::test]
    async fn a_missing_file_or_route_is_a_404() {
        let (_t, ui) = build();
        for path in ["/assets/gone-abc123.js", "/api/nope"] {
            assert_eq!(get(&ui, path).await.0, StatusCode::NOT_FOUND, "{path}");
        }
        // A route that is missing is told apart from a thing that is.
        let (_, _, body) = get(&ui, "/api/nope").await;
        let v: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(v["reason"], "no_route");
    }

    #[tokio::test]
    async fn nothing_outside_the_build_is_served() {
        let (_t, ui) = build();
        for path in [
            "/../secret.txt",
            "/%2e%2e/secret.txt",
            "/assets/../../secret.txt",
            "/..%2fsecret.txt",
            "/link.txt",
        ] {
            let (code, _, body) = get(&ui, path).await;
            assert_eq!(code, StatusCode::NOT_FOUND, "{path}");
            assert!(!body.contains("not yours"), "{path}");
        }
    }

    #[test]
    fn a_folder_without_the_page_is_no_build() {
        let t = TempDir::new("webui");
        assert!(WebUi::load(&t.0).is_err());
        assert!(WebUi::load(&t.0.join("gone")).is_err());
    }
}
