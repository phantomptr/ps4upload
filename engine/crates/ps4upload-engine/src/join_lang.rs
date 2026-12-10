//! GET /join/lang/{code}.json: the guest page's other languages, one small file each, fetched by a
//! friend's phone in another language from beside the page. The guest page in this engine is a
//! placeholder until the app's guest page is built for PS4Upload, so no language file is listed
//! yet: every name answers 404. The guard lets exactly the listed names through
//! ([`is_lang_path`]).

use axum::{
    extract::Path,
    http::{header, StatusCode},
    response::{IntoResponse, Response},
};

/// (file name, its texts by key): none yet (see the module's header).
const FILES: &[(&str, &str)] = &[];

/// One of the files above by its name (`de.json`).
fn find(name: &str) -> Option<&'static str> {
    FILES.iter().find(|(n, _)| *n == name).map(|(_, t)| *t)
}

/// What the loopback guard lets through from another device: exactly these files' paths.
pub(crate) fn is_lang_path(path: &str) -> bool {
    path.strip_prefix("/join/lang/")
        .is_some_and(|name| find(name).is_some())
}

pub(crate) async fn file(Path(name): Path<String>) -> Response {
    match find(&name) {
        Some(texts) => (
            [
                (header::CONTENT_TYPE, "application/json; charset=utf-8"),
                // Asked again each time (a 304 when unchanged, web_pages.rs): it must match the page.
                (header::CACHE_CONTROL, "no-cache"),
            ],
            texts,
        )
            .into_response(),
        None => (StatusCode::NOT_FOUND, "no such language").into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{body::Body, http::Request, routing::get, Router};
    use tower::ServiceExt;

    async fn fetch(path: &str) -> (StatusCode, Vec<u8>) {
        let app = Router::new().route("/join/lang/{name}", get(file));
        let res = app
            .oneshot(Request::get(path).body(Body::empty()).unwrap())
            .await
            .unwrap();
        let status = res.status();
        let body = axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap();
        (status, body.to_vec())
    }

    #[tokio::test]
    async fn unknown_names_are_not_found() {
        for path in [
            "/join/lang/en.json",
            "/join/lang/de.json",
            "/join/lang/xx.json",
            "/join/lang/..%2Flib.rs",
        ] {
            assert_eq!(fetch(path).await.0, StatusCode::NOT_FOUND, "{path}");
        }
    }

    #[test]
    fn only_the_files_pass_the_guard() {
        for p in [
            "/join/lang/de.json",
            "/join/lang/",
            "/join/lang/en.json",
            "/join/lang/de",
            "/join/lang/../../api/join/open",
            "/join/lang/de.json/x",
            "/join/x",
            "/api/join/lang/de.json",
        ] {
            assert!(!is_lang_path(p), "{p}");
        }
    }
}
