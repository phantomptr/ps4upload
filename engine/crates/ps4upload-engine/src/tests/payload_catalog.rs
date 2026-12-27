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
                                {"name": "tool-ps4.elf", "size": 19, "browser_download_url": format!("http://{a}/dl/{t}/tool-ps4.elf")},
                                {"name": "notes.txt", "size": 1, "browser_download_url": format!("http://{a}/dl/{t}/notes.txt")}
                            ]
                        })
                    })
                    .collect();
                return Json(json!(list)).into_response();
            }
            // A release with a build for each range of firmwares, like some projects have.
            if path == "/api/v1/repos/me/builds/releases" {
                let tags = if newer.load(Ordering::SeqCst) {
                    vec!["v3", "v2"]
                } else {
                    vec!["v2"]
                };
                let list: Vec<_> = tags
                    .iter()
                    .map(|t| {
                        let file = |n: &str| json!({"name": n, "size": 0, "browser_download_url": format!("http://{a}/dl/{t}/{n}")});
                        json!({
                            "tag_name": t, "name": t, "prerelease": false, "draft": false,
                            "assets": [file("builds-ps4.elf"), file("builds-ps4-12xx.elf")]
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

    // A catalog entry is no source until it is downloaded.
    let (_, v) = req(a, "GET", "/api/payloads/sources", b"").await;
    assert_eq!(v["sources"].as_array().unwrap().len(), 1, "{v}");
    // One that is a link only, and a made-up one, have nothing to read.
    for none in ["goldhen", "nope"] {
        let path = format!("/api/payloads/sources/{none}/releases");
        assert_eq!(req(a, "GET", &path, b"").await.0, 404);
    }

    let (code, v) = req(
        a,
        "GET",
        &format!("/api/payloads/sources/{id}/releases"),
        b"",
    )
    .await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["releases"][0]["asset"], "tool-ps4.elf");
    // The PS5 build next to it is not offered, and cannot be asked for by name.
    assert_eq!(
        v["releases"][0]["files"],
        json!([{ "name": "tool-ps4.elf", "size": 19 }])
    );
    for file in ["tool-ps5.elf", "../tool-ps4.elf", "..\\tool-ps4.elf"] {
        let (code, v) = req(
            a,
            "POST",
            &format!("/api/payloads/sources/{id}/download"),
            &body(json!({ "tag": "v1", "file": file })),
        )
        .await;
        assert_eq!((code, v["reason"].as_str()), (404, Some("not_found")));
    }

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
    let (_, v) = req(a, "POST", "/api/payloads/updates/check?kept=true", b"").await;
    assert_eq!(v["updates"][0]["latest"], "v2", "read within the hour: {v}");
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

#[tokio::test(flavor = "multi_thread")]
async fn a_file_its_site_gives_only_to_a_browser_is_said_so() {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let g = l.local_addr().unwrap();
    let app = axum::Router::new().fallback(move |uri: axum::http::Uri| async move {
        match uri.path() {
            "/api/v1/repos/me/walled/releases" => Json(json!([{
                "tag_name": "v1", "name": "v1", "prerelease": false, "draft": false,
                "assets": [{"name": "walled-ps4.elf", "size": 4, "browser_download_url": format!("http://{g}/dl/walled-ps4.elf")}]
            }]))
            .into_response(),
            _ => (axum::http::StatusCode::FORBIDDEN, "<html>checking your browser").into_response(),
        }
    });
    tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
    let dir = TempDir::new("payload-walled");
    let mut st = state(None);
    st.data_dir = Some(dir.0.clone());
    let a = start(st).await;

    let link = json!({ "url": format!("http://{g}/me/walled") });
    let (code, v) = req(a, "POST", "/api/payloads/sources", &body(link)).await;
    assert_eq!(code, 200, "{v}");
    let path = format!("/api/payloads/sources/{}", v["id"].as_str().unwrap());
    let (code, v) = req(a, "POST", &format!("{path}/download"), &body(json!({}))).await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (502, Some("browser_only")),
        "{v}"
    );
    // Nothing is kept.
    let (_, v) = req(a, "GET", "/api/payloads/sources", b"").await;
    assert!(v["sources"][0]["current"].is_null(), "{v}");
    assert_eq!(v["sources"][0]["versions"], json!([]));
}

#[tokio::test(flavor = "multi_thread")]
async fn an_update_takes_the_build_that_was_picked_before() {
    let newer = Arc::new(AtomicBool::new(false));
    let g = gitea(Arc::clone(&newer)).await;
    let dir = TempDir::new("payload-builds");
    let mut st = state(None);
    st.data_dir = Some(dir.0.clone());
    let a = start(st).await;
    let (code, v) = req(
        a,
        "POST",
        "/api/payloads/sources",
        &body(json!({ "url": format!("http://{g}/me/builds"), "asset_hint": "ps4" })),
    )
    .await;
    assert_eq!(code, 200, "{v}");
    let download = format!(
        "/api/payloads/sources/{}/download",
        v["id"].as_str().unwrap()
    );
    // Nothing named and nothing here: the usual one.
    let (code, v) = req(a, "POST", &download, b"{}").await;
    assert_eq!(
        (code, v["current"]["file"].as_str()),
        (200, Some("builds-ps4.elf")),
        "{v}"
    );
    let pick = body(json!({ "tag": "v2", "file": "builds-ps4-12xx.elf" }));
    let (code, v) = req(a, "POST", &download, &pick).await;
    assert_eq!(
        (code, v["current"]["file"].as_str()),
        (200, Some("builds-ps4-12xx.elf")),
        "{v}"
    );

    newer.store(true, Ordering::SeqCst);
    let (code, v) = req(a, "POST", &download, b"{}").await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["current"]["tag"], "v3");
    assert_eq!(v["current"]["file"], "builds-ps4-12xx.elf");
}
