//! A phone's "Add to Home Screen" for the pages this engine serves (Play Together's `/join`, the
//! controller's `/pad`): the PS4Upload icon and the name.
//!
//! GET /app-icon/{name}: a few small fixed files, public like the pages that link them (net.rs
//! lets `/app-icon/` through from the home network). iOS ignores a `data:` touch icon in some
//! versions, so the single-file pages link these real files instead, relatively
//! (`../app-icon/…`), which reaches the same files on the website (site/app-icon/, the same bytes:
//! `site_copy_is_the_same` below). `page.webmanifest` has no `start_url`, so a saved invite opens
//! the address it was saved from.

use axum::{
    extract::Path,
    http::{header, StatusCode},
    response::{IntoResponse, Response},
};

const PNG: &str = "image/png";
const MANIFEST: &str = "application/manifest+json";

/// (name, type, bytes).
const FILES: &[(&str, &str, &[u8])] = &[
    (
        "apple-touch-icon.png",
        PNG,
        include_bytes!("app_icon/apple-touch-icon.png"),
    ),
    ("icon-192.png", PNG, include_bytes!("app_icon/icon-192.png")),
    ("icon-512.png", PNG, include_bytes!("app_icon/icon-512.png")),
    (
        "icon-maskable-512.png",
        PNG,
        include_bytes!("app_icon/icon-maskable-512.png"),
    ),
    (
        "page.webmanifest",
        MANIFEST,
        include_bytes!("app_icon/page.webmanifest"),
    ),
    (
        "play.webmanifest",
        MANIFEST,
        include_bytes!("app_icon/play.webmanifest"),
    ),
    (
        "car.webmanifest",
        MANIFEST,
        include_bytes!("app_icon/car.webmanifest"),
    ),
];

/// `GET /app-icon/{name}`: one of the files above, else 404.
pub(crate) async fn file(Path(name): Path<String>) -> Response {
    match FILES.iter().find(|(n, _, _)| *n == name) {
        Some((_, ctype, bytes)) => (
            [
                (header::CONTENT_TYPE, *ctype),
                // Small and rarely changed; a day, then the browser checks again.
                (header::CACHE_CONTROL, "public, max-age=86400"),
            ],
            *bytes,
        )
            .into_response(),
        None => (StatusCode::NOT_FOUND, "no such file").into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{body::Body, http::Request, routing::get, Router};
    use tower::ServiceExt;

    async fn fetch(path: &str) -> (StatusCode, Option<String>, Vec<u8>) {
        let app = Router::new().route("/app-icon/{name}", get(file));
        let res = app
            .oneshot(Request::get(path).body(Body::empty()).unwrap())
            .await
            .unwrap();
        let status = res.status();
        let ctype = res
            .headers()
            .get(header::CONTENT_TYPE)
            .map(|v| v.to_str().unwrap().to_string());
        let body = axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap();
        (status, ctype, body.to_vec())
    }

    #[tokio::test]
    async fn icons_and_the_manifest_answer_with_their_types() {
        for name in [
            "apple-touch-icon.png",
            "icon-192.png",
            "icon-512.png",
            "icon-maskable-512.png",
        ] {
            let (s, t, b) = fetch(&format!("/app-icon/{name}")).await;
            assert_eq!(s, StatusCode::OK, "{name}");
            assert_eq!(t.as_deref(), Some(PNG), "{name}");
            assert!(b.starts_with(b"\x89PNG"), "{name}");
        }
        for name in ["page.webmanifest", "play.webmanifest", "car.webmanifest"] {
            let (s, t, b) = fetch(&format!("/app-icon/{name}")).await;
            assert_eq!(s, StatusCode::OK);
            assert_eq!(t.as_deref(), Some(MANIFEST));
            let v: serde_json::Value = serde_json::from_slice(&b).unwrap();
            assert!(v["name"].as_str().unwrap().contains("PS4Upload"), "{v}");
            // Every icon it names is one served here.
            for icon in v["icons"].as_array().unwrap() {
                let src = icon["src"].as_str().unwrap();
                assert!(FILES.iter().any(|(n, _, _)| *n == src), "{src}");
            }
        }
        let (s, _, _) = fetch("/app-icon/nope.png").await;
        assert_eq!(s, StatusCode::NOT_FOUND);
        let (s, _, _) = fetch("/app-icon/..%2Flib.rs").await;
        assert_eq!(s, StatusCode::NOT_FOUND);
    }

    /// The website's copy (site/app-icon/, linked by site/join and site/pad) is these files, and
    /// every file there is served here.
    #[test]
    fn site_copy_is_the_same() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../site/app-icon");
        for (name, _, bytes) in FILES {
            let site = std::fs::read(dir.join(name)).unwrap_or_default();
            assert!(site == *bytes, "site/app-icon/{name} differs: copy it here");
        }
        let n = std::fs::read_dir(&dir).map(|d| d.count()).unwrap_or(0);
        assert_eq!(
            n,
            FILES.len(),
            "a file in site/app-icon/ is not served here"
        );
    }
}
