//! Network sources through the API: saved, browsed, scanned like a local folder, and packages
//! on them read for details. The server is an in-memory stand-in (no NAS is contacted).

use super::*;
use crate::library::fixture;

#[tokio::test(flavor = "multi_thread")]
async fn a_source_is_saved_browsed_and_scanned_like_a_folder() {
    let pkg = fixture::bytes(&fixture::Pkg::default());
    crate::sources::pool::testing::install_global(&[
        ("/api-test/games/re2.pkg", pkg.as_slice()),
        ("/api-test/games/readme.txt", b"hi"),
        ("/api-test/games/broken.pkg", b"not a package"),
    ]);
    let a = start(state(None)).await;

    // Saved: the password is never given back.
    let (code, v) = req(
        a,
        "POST",
        "/api/sources",
        &body(json!({
            "source": {"name": "Home NAS", "protocol": "smb", "host": "10.0.0.5",
                       "share": "games", "user": "me"},
            "password": "hunter2"
        })),
    )
    .await;
    assert_eq!(code, 200, "{v}");
    let id = v["id"].as_str().unwrap().to_string();
    assert_eq!(v["has_secret"], true);
    let (code, list) = req(a, "GET", "/api/sources", b"").await;
    assert_eq!(code, 200);
    assert!(list["sources"]
        .as_array()
        .unwrap()
        .iter()
        .any(|s| s["id"] == id.as_str()));
    assert!(!list.to_string().contains("hunter2"));

    // Tested and browsed.
    let (code, v) = req(a, "POST", &format!("/api/sources/{id}/test"), b"").await;
    assert_eq!((code, v["ok"].as_bool()), (200, Some(true)), "{v}");
    let (code, v) = req(
        a,
        "POST",
        "/api/sources/browse",
        &body(json!({ "path": format!("remote://{id}/api-test/games") })),
    )
    .await;
    assert_eq!(code, 200, "{v}");
    let names: Vec<_> = v["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["name"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(names, ["broken.pkg", "re2.pkg", "readme.txt"]);

    // The library scans it like a folder on this computer.
    let dir = format!("remote://{id}/api-test");
    let (code, v) = req(a, "GET", &format!("/api/library/scan?dir={dir}"), b"").await;
    assert_eq!(code, 200, "{v}");
    let pkgs = v["packages"].as_array().unwrap();
    assert_eq!(pkgs.len(), 1, "{v}");
    assert_eq!(pkgs[0]["title"], "Resident Evil 2");
    let path = pkgs[0]["path"].as_str().unwrap().to_string();
    assert_eq!(path, format!("remote://{id}/api-test/games/re2.pkg"));
    assert_eq!(v["unreadable"].as_array().unwrap().len(), 1, "{v}");

    // A package on it has details and an icon.
    let (code, v) = req(a, "GET", &format!("/api/library/package?path={path}"), b"").await;
    assert_eq!(
        (code, v["title_id"].as_str()),
        (200, Some("CUSA33878")),
        "{v}"
    );
    let (code, _, icon) = raw(
        a,
        "GET",
        &format!("/api/library/package/icon?path={path}"),
        b"",
    )
    .await;
    assert_eq!(code, 200);
    assert!(icon.ends_with(fixture::ICON));

    // A source that is not there.
    let (code, v) = req(
        a,
        "POST",
        "/api/sources/browse",
        &body(json!({ "path": "remote://gone-0000/x" })),
    )
    .await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (404, Some("not_found")),
        "{v}"
    );

    // Removed.
    let (code, _) = req(a, "DELETE", &format!("/api/sources/{id}"), b"").await;
    assert_eq!(code, 200);
    let (code, _) = req(a, "POST", &format!("/api/sources/{id}/test"), b"").await;
    assert_eq!(code, 404);
}

#[tokio::test]
async fn a_source_form_needs_a_name_and_a_server() {
    let a = start(state(None)).await;
    let (code, v) = req(
        a,
        "POST",
        "/api/sources",
        &body(json!({ "source": {"name": "", "protocol": "ftp", "host": ""} })),
    )
    .await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (400, Some("bad_request")),
        "{v}"
    );
}
