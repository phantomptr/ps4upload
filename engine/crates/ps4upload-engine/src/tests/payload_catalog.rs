//! Payload sources, updates and rollback against a made-up Gitea on loopback (no internet).

use super::*;
use std::sync::atomic::{AtomicBool, Ordering};

/// A Gitea-like releases list for me/tool: v1 and v2 (v3 once `newer` is set), each with a PS4
/// and a PS5 build and notes.
async fn gitea(newer: Arc<AtomicBool>) -> SocketAddr {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let a = l.local_addr().unwrap();
    let app = axum::Router::new().fallback(move |uri: axum::http::Uri| {
        let newer = Arc::clone(&newer);
        async move {
            let path = uri.path().to_string();
            if path == "/api/v1/repos/me/tool/releases" {
                let mut tags = vec!["v2", "v1"];
                if newer.load(Ordering::SeqCst) {
                    tags.insert(0, "v3");
                }
                let list: Vec<_> = tags
                    .iter()
                    .map(|t| {
                        json!({
                            "tag_name": t, "name": t, "prerelease": false, "draft": false,
                            "assets": [
                                {"name": "tool-ps5.elf", "size": 4, "browser_download_url": format!("http://{a}/dl/{t}/tool-ps5.elf")},
                                {"name": "tool-ps4.elf", "size": 9, "browser_download_url": format!("http://{a}/dl/{t}/tool-ps4.elf")},
                                {"name": "notes.txt", "size": 1, "browser_download_url": format!("http://{a}/dl/{t}/notes.txt")}
                            ]
                        })
                    })
                    .collect();
                return Json(json!(list)).into_response();
            }
            if let Some(rest) = path.strip_prefix("/dl/") {
                return format!("\x7fELF{rest}").into_response();
            }
            axum::http::StatusCode::NOT_FOUND.into_response()
        }
    });
    tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
    a
}

#[tokio::test(flavor = "multi_thread")]
async fn a_source_downloads_updates_and_rolls_back() {
    let newer = Arc::new(AtomicBool::new(false));
    let g = gitea(Arc::clone(&newer)).await;
    let dir = TempDir::new("payload-sources");
    let mut st = state(None);
    st.data_dir = Some(dir.0.clone());
    let a = start(st).await;

    // The catalog: links only, every one a PS4 build or a page.
    let (code, v) = req(a, "GET", "/api/payloads/catalog", b"").await;
    assert_eq!(code, 200);
    assert!(v["payloads"].as_array().unwrap().len() >= 4, "{v}");
    let (code, v) = req(
        a,
        "POST",
        "/api/payloads/sources",
        &body(json!({ "catalog_id": "goldhen" })),
    )
    .await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (400, Some("bad_request")),
        "{v}"
    );

    // A Gitea source on the local network, its PS4 file picked by the hint.
    let (code, v) = req(
        a,
        "POST",
        "/api/payloads/sources",
        &body(json!({ "url": format!("http://{g}/me/tool"), "asset_hint": "ps4" })),
    )
    .await;
    assert_eq!(code, 200, "{v}");
    let id = v["id"].as_str().unwrap().to_string();
    let (code, _) = req(
        a,
        "POST",
        "/api/payloads/sources",
        &body(json!({ "url": format!("http://{g}/me/tool") })),
    )
    .await;
    assert_eq!(code, 409);

    let (code, v) = req(
        a,
        "GET",
        &format!("/api/payloads/sources/{id}/releases"),
        b"",
    )
    .await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["releases"][0]["asset"], "tool-ps4.elf");

    // v1 first, then the newest: v2 is in use, v1 kept.
    let (code, v) = req(
        a,
        "POST",
        &format!("/api/payloads/sources/{id}/download"),
        &body(json!({ "tag": "v1" })),
    )
    .await;
    assert_eq!(
        (code, v["current"]["tag"].as_str()),
        (200, Some("v1")),
        "{v}"
    );
    let (_, v) = req(
        a,
        "POST",
        &format!("/api/payloads/sources/{id}/download"),
        &body(json!({})),
    )
    .await;
    assert_eq!(v["current"]["tag"], "v2", "{v}");
    let path = v["current"]["path"].as_str().unwrap().to_string();
    assert_eq!(std::fs::read(&path).unwrap(), b"\x7fELFv2/tool-ps4.elf");

    // Nothing newer yet; then a v3 is published.
    let (_, v) = req(a, "POST", "/api/payloads/updates/check", b"").await;
    assert_eq!(v["updates"][0]["newer"], false, "{v}");
    newer.store(true, Ordering::SeqCst);
    let (_, v) = req(a, "POST", "/api/payloads/updates/check", b"").await;
    assert_eq!(
        (
            v["updates"][0]["latest"].as_str(),
            v["updates"][0]["newer"].as_bool()
        ),
        (Some("v3"), Some(true)),
        "{v}"
    );
    let (_, v) = req(a, "GET", "/api/payloads/updates", b"").await;
    assert_eq!(v["updates"][0]["latest"], "v3");

    // Back to v1, and nothing older than that.
    let (code, v) = req(
        a,
        "POST",
        &format!("/api/payloads/sources/{id}/rollback"),
        &body(json!({})),
    )
    .await;
    assert_eq!(
        (code, v["current"]["tag"].as_str()),
        (200, Some("v1")),
        "{v}"
    );
    let (code, v) = req(
        a,
        "POST",
        &format!("/api/payloads/sources/{id}/rollback"),
        &body(json!({})),
    )
    .await;
    assert_eq!((code, v["reason"].as_str()), (409, Some("none")), "{v}");

    // Only the last few downloads are kept.
    for _ in 0..2 {
        req(
            a,
            "POST",
            &format!("/api/payloads/sources/{id}/download"),
            &body(json!({"tag": "v3"})),
        )
        .await;
    }
    let (_, v) = req(a, "GET", "/api/payloads/sources", b"").await;
    assert!(v["sources"][0]["versions"].as_array().unwrap().len() <= 3);

    let (code, _) = req(a, "DELETE", &format!("/api/payloads/sources/{id}"), b"").await;
    assert_eq!(code, 200);
    assert!(!std::path::Path::new(&path).exists());
}
