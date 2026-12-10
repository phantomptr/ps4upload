//! Install from a link, against a made-up web server on loopback (no internet, no PS4).

use super::*;
use crate::library::fixture;
use axum::http::{header, HeaderMap, Method, StatusCode as Code};

/// Serves `/re2.pkg` (a made-up package), `/notes.txt`, with byte ranges; `HEAD` refused when
/// `head` is false (as some servers do).
async fn web(head: bool) -> SocketAddr {
    let pkg = Arc::new(fixture::bytes(&fixture::Pkg::default()));
    let app =
        axum::Router::new().fallback(move |method: Method, uri: axum::http::Uri, h: HeaderMap| {
            let pkg = Arc::clone(&pkg);
            async move {
                let body: Vec<u8> = match uri.path() {
                    "/re2.pkg" => pkg.to_vec(),
                    "/notes.txt" => {
                        b"not a package at all, but long enough to be read in ranges".repeat(40)
                    }
                    _ => return Code::NOT_FOUND.into_response(),
                };
                if method == Method::HEAD && !head {
                    return Code::METHOD_NOT_ALLOWED.into_response();
                }
                let size = body.len() as u64;
                let range = crate::pkg_host::parse_range(
                    h.get(header::RANGE).and_then(|v| v.to_str().ok()),
                    size,
                )
                .unwrap_or(None);
                let (code, part, extra) = match range {
                    Some((a, b)) => (
                        Code::PARTIAL_CONTENT,
                        body[a as usize..=b as usize].to_vec(),
                        Some(format!("bytes {a}-{b}/{size}")),
                    ),
                    None => (Code::OK, body, None),
                };
                let mut r = axum::response::Response::builder()
                    .status(code)
                    .header(header::ACCEPT_RANGES, "bytes")
                    .header(header::CONTENT_LENGTH, part.len().to_string());
                if let Some(cr) = extra {
                    r = r.header(header::CONTENT_RANGE, cr);
                }
                let b = if method == Method::HEAD {
                    axum::body::Body::empty()
                } else {
                    axum::body::Body::from(part)
                };
                r.body(b).unwrap()
            }
        });
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let a = l.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
    a
}

#[tokio::test(flavor = "multi_thread")]
async fn a_link_is_probed_and_read_without_downloading_it() {
    let size = fixture::bytes(&fixture::Pkg::default()).len() as u64;
    for head in [true, false] {
        let w = web(head).await;
        let url = format!("http://{w}/re2.pkg");
        let p = tokio::task::spawn_blocking({
            let url = url.clone();
            move || crate::link::probe(&url)
        })
        .await
        .unwrap()
        .unwrap();
        assert_eq!((p.size, p.ranges), (size, true), "HEAD answered: {head}");
        let pkg = crate::library::link_package(&url).await.unwrap();
        assert_eq!(
            (pkg.title_id.as_str(), pkg.file.as_str()),
            ("CUSA33878", "re2.pkg")
        );
    }
    let w = web(true).await;
    let missing =
        tokio::task::spawn_blocking(move || crate::link::probe(&format!("http://{w}/gone.pkg")))
            .await
            .unwrap();
    assert!(matches!(
        missing,
        Err(crate::sources::RemoteError::NotFound(_))
    ));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_link_goes_through_the_api_checks() {
    let w = web(true).await;
    let a = start(state(None)).await;
    let url = format!("http://{w}/re2.pkg");
    // A picture on another site's page: only of a package the app looked at.
    let picture = |path: String| async move {
        let mut s = tokio::net::TcpStream::connect(a).await.unwrap();
        s.write_all(
            format!(
                "GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nSec-Fetch-Site: cross-site\r\n\
                 Sec-Fetch-Dest: image\r\nConnection: close\r\n\r\n"
            )
            .as_bytes(),
        )
        .await
        .unwrap();
        let mut out = Vec::new();
        s.read_to_end(&mut out).await.unwrap();
        String::from_utf8_lossy(&out[..out.len().min(15)]).into_owned()
    };
    let icon = format!("/api/library/package/icon?path={url}");
    assert!(picture(icon.clone()).await.contains(" 403"));
    assert!(picture(format!("/api/library/package?path={url}"))
        .await
        .contains(" 403"));
    let (code, v) = req(a, "GET", &format!("/api/library/package?path={url}"), b"").await;
    assert_eq!(
        (code, v["title"].as_str()),
        (200, Some("Resident Evil 2")),
        "{v}"
    );
    let line = picture(icon).await;
    assert!(!line.contains(" 403"), "{line}");
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/install/preflight",
        &body(json!({ "addr": "127.0.0.1", "paths": [url] })),
    )
    .await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["items"][0]["package"]["title_id"], "CUSA33878", "{v}");
    // Not a package, not there: refused before the PS4 is asked anything.
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/install/stream",
        &body(json!({ "addr": "127.0.0.1", "src": format!("http://{w}/notes.txt") })),
    )
    .await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (400, Some("not_a_package")),
        "{v}"
    );
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/install/stream",
        &body(json!({ "addr": "127.0.0.1", "src": format!("http://{w}/gone.pkg") })),
    )
    .await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (404, Some("not_found")),
        "{v}"
    );
    // A link to this computer itself, for a PS4 elsewhere: the PS4 would look for it on the
    // PS4, so it is refused in words before the link is asked anything.
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/install/stream",
        &body(json!({ "addr": "192.0.2.77", "src": format!("http://{w}/notes.txt") })),
    )
    .await;
    assert_eq!(code, 400, "{v}");
    assert!(v["error"].as_str().unwrap().contains("localhost"), "{v}");
    // A whole package: on to the helper (none here, so the engine says so).
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/install/stream",
        &body(json!({ "addr": "127.0.0.1", "src": url })),
    )
    .await;
    assert_ne!(v["reason"].as_str(), Some("not_a_package"), "{code} {v}");
}
