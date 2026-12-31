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

/// A copy fetched for an upload goes once the upload is done.
#[tokio::test(flavor = "multi_thread")]
async fn a_fetched_copy_is_removed_once_its_upload_is_done() {
    crate::sources::pool::testing::install_global(&[("/cleanup-test/one.bin", b"some bytes")]);
    let node = TestNode::start().await;
    let a = start(state(Some(node.client.clone()))).await;
    let (_, v) = req(
        a,
        "POST",
        "/api/sources",
        &body(json!({ "source": {"name": "NAS", "protocol": "smb", "host": "10.0.0.9", "share": "g"} })),
    )
    .await;
    let id = v["id"].as_str().unwrap().to_string();
    let (code, v) = req(
        a,
        "POST",
        "/api/sources/fetch",
        &body(json!({ "path": format!("remote://{id}/cleanup-test/one.bin") })),
    )
    .await;
    assert_eq!(code, 200, "{v}");
    let fetch = v["id"].as_str().unwrap().to_string();
    let local = std::path::PathBuf::from(v["local_path"].as_str().unwrap());
    for _ in 0..200 {
        let (_, f) = req(a, "GET", &format!("/api/sources/fetch/{fetch}"), b"").await;
        if f["state"] == "done" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(local.is_file());
    let (code, v) = req(
        a,
        "POST",
        "/api/transfers",
        &body(json!({ "addr": "127.0.0.1", "src": local, "dest": "/data/up" })),
    )
    .await;
    assert_eq!(code, 200, "{v}");
    let t = v["id"].as_str().unwrap().to_string();
    wait_for(a, &t, |t| t["state"] == "done").await;
    assert_eq!(node.file("/data/up/one.bin").unwrap(), b"some bytes");
    for _ in 0..100 {
        if !local.parent().unwrap().exists() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("the copy {} was not removed", local.display());
}

/// The copy fetched for an item of the queue goes when the item is removed, whether it still waits
/// or its upload failed, but not while another item reads it. One of an archive goes once that is
/// extracted.
#[tokio::test(flavor = "multi_thread")]
async fn a_fetched_copy_goes_with_its_queue_item() {
    let zip = {
        use std::io::Write;
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        z.start_file("in.txt", zip::write::SimpleFileOptions::default())
            .unwrap();
        z.write_all(b"inside").unwrap();
        z.finish().unwrap().into_inner()
    };
    crate::sources::pool::testing::install_global(&[("/queue-copy/a.zip", zip.as_slice())]);
    let node = TestNode::start().await;
    let a = start(state(Some(node.client.clone()))).await;
    let form =
        json!({ "source": {"name": "NAS", "protocol": "smb", "host": "10.0.0.8", "share": "g"} });
    let (_, v) = req(a, "POST", "/api/sources", &body(form)).await;
    let source = v["id"].as_str().unwrap().to_string();
    let fetched = || async {
        let b = body(json!({ "path": format!("remote://{source}/queue-copy/a.zip") }));
        let (_, v) = req(a, "POST", "/api/sources/fetch", &b).await;
        let local = std::path::PathBuf::from(v["local_path"].as_str().unwrap());
        let id = v["id"].as_str().unwrap().to_string();
        for _ in 0..200 {
            let (_, f) = req(a, "GET", &format!("/api/sources/fetch/{id}"), b"").await;
            if f["state"] == "done" {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(local.is_file());
        local
    };
    let add = |kind: &'static str, request: serde_json::Value, paused: bool| async move {
        let b =
            body(json!({"addr": "127.0.0.1", "kind": kind, "request": request, "paused": paused}));
        let (code, v) = req(a, "POST", "/api/queue", &b).await;
        assert_eq!(code, 201, "{v}");
        v["id"].as_str().unwrap().to_string()
    };
    let remove = |id: String| async move {
        let (code, v) = req(a, "POST", &format!("/api/queue/{id}/remove"), b"").await;
        assert_eq!(code, 200, "{v}");
    };

    let local = fetched().await;
    let one = add("upload", json!({"src": &local, "dest": "/data"}), true).await;
    let two = add("archive", json!({"archive": &local, "dest": "/data"}), true).await;
    remove(one).await;
    assert!(local.is_file(), "the other item reads it");
    remove(two).await;
    assert!(!local.parent().unwrap().exists());

    // The first of two that read it is done: it stays for the second.
    let local = fetched().await;
    let first = add(
        "upload",
        json!({"src": &local, "dest": "/data/first"}),
        false,
    )
    .await;
    let second = add(
        "upload",
        json!({"src": &local, "dest": "/data/second"}),
        true,
    )
    .await;
    queue_wait(a, &first, |v| v["status"] == "done").await;
    tokio::time::sleep(Duration::from_millis(3000)).await;
    assert!(local.is_file(), "the other item still needs it");
    remove(second).await;
    assert!(!local.parent().unwrap().exists());

    let local = fetched().await;
    let failed = add(
        "upload",
        json!({"src": &local, "dest": "/data/ps4upload/ava/no"}),
        false,
    )
    .await;
    let v = queue_wait(a, &failed, |v| v["status"] == "failed").await;
    assert!(v["job"].is_string(), "its upload ran: {v}");
    assert!(local.is_file(), "kept for a retry");
    remove(failed).await;
    assert!(!local.parent().unwrap().exists());

    let local = fetched().await;
    let done = add(
        "archive",
        json!({"archive": &local, "dest": "/data/x"}),
        false,
    )
    .await;
    queue_wait(a, &done, |v| v["status"] == "done").await;
    assert_eq!(node.file("/data/x/in.txt").as_deref(), Some(&b"inside"[..]));
    for _ in 0..100 {
        if !local.parent().unwrap().exists() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("the archive's copy {} was not removed", local.display());
}

/// Library's Rename on a source: refused while the source does not allow it, then done with the
/// source's rename, never onto a name already there.
#[tokio::test(flavor = "multi_thread")]
async fn packages_on_a_source_are_renamed_only_when_allowed_and_never_over_a_file() {
    let pkg = fixture::bytes(&fixture::Pkg::default());
    crate::sources::pool::testing::install_global(&[
        ("/rename-test/a/x.pkg", pkg.as_slice()),
        ("/rename-test/b/y.pkg", pkg.as_slice()),
        (
            "/rename-test/b/resident evil 2 [cusa33878] [v01.00] [game].pkg",
            b"someone else's",
        ),
    ]);
    let a = start(state(None)).await;
    let form = |allow: bool| {
        json!({ "source": {"name": "NAS", "protocol": "smb", "host": "10.0.0.7", "share": "g",
                           "allow_rename": allow} })
    };
    let (_, v) = req(a, "POST", "/api/sources", &body(form(false))).await;
    assert_eq!(v["allow_rename"], false);
    let id = v["id"].as_str().unwrap().to_string();
    let x = format!("remote://{id}/rename-test/a/x.pkg");
    let y = format!("remote://{id}/rename-test/b/y.pkg");
    let ask = |apply: bool| body(json!({ "paths": [x, y], "apply": apply }));

    let (code, v) = req(a, "POST", "/api/library/rename", &ask(true)).await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["items"][0]["state"], "not_allowed", "{v}");
    assert_eq!(v["renamed"], 0);

    let (code, v) = req(a, "PUT", &format!("/api/sources/{id}"), &body(form(true))).await;
    assert_eq!(
        (code, v["allow_rename"].as_bool()),
        (200, Some(true)),
        "{v}"
    );
    let (_, v) = req(a, "POST", "/api/library/rename", &ask(false)).await;
    let name = "Resident Evil 2 [CUSA33878] [v01.00] [Game].pkg";
    assert_eq!(v["items"][0]["state"], "rename", "{v}");
    assert_eq!(v["items"][0]["to"], name);
    // The same name in another case is already in y's folder.
    assert_eq!(v["items"][1]["state"], "exists", "{v}");

    let (_, v) = req(a, "POST", "/api/library/rename", &ask(true)).await;
    assert_eq!(v["renamed"], 1, "{v}");
    assert_eq!(v["items"][0]["state"], "renamed");
    let new_path = v["items"][0]["new_path"].as_str().unwrap().to_string();
    assert_eq!(new_path, format!("remote://{id}/rename-test/a/{name}"));
    let (code, v) = req(
        a,
        "POST",
        "/api/sources/browse",
        &body(json!({ "path": format!("remote://{id}/rename-test/a") })),
    )
    .await;
    assert_eq!(code, 200);
    assert_eq!(v["entries"][0]["name"], name, "{v}");
    assert_eq!(v["entries"].as_array().unwrap().len(), 1);
    // y and the file it would have replaced are as they were.
    let (_, v) = req(
        a,
        "POST",
        "/api/sources/browse",
        &body(json!({ "path": format!("remote://{id}/rename-test/b") })),
    )
    .await;
    assert_eq!(v["entries"].as_array().unwrap().len(), 2, "{v}");
}

/// Rename… on a copy on a saved server: refused while the server does not allow renaming, then
/// done there, never onto a name already in the folder.
#[tokio::test(flavor = "multi_thread")]
async fn a_copy_on_a_server_is_renamed_there_only_when_allowed() {
    let pkg = fixture::bytes(&fixture::Pkg::default());
    crate::sources::pool::testing::install_global(&[
        ("/collection-rename/a 100%.pkg", pkg.as_slice()),
        ("/collection-rename/taken.pkg", b"someone else's"),
    ]);
    let work = TempDir::new("collection-rename-server");
    let mut st = state(None);
    st.data_dir = Some(work.0.join("data"));
    let a = start(st).await;
    let form = |allow: bool| {
        json!({ "source": {"name": "NAS", "protocol": "smb", "host": "10.0.0.8", "share": "g",
                           "allow_rename": allow} })
    };
    let (_, v) = req(a, "POST", "/api/sources", &body(form(false))).await;
    let id = v["id"].as_str().unwrap().to_string();
    let folder = format!("remote://{id}/collection-rename");
    req(
        a,
        "PUT",
        "/api/collection/settings",
        &body(json!({ "folders": [folder], "online_covers": false })),
    )
    .await;
    let path = format!("{folder}/a 100%25.pkg");
    let ask = |name: &str| body(json!({ "path": path, "name": name }));

    let (code, v) = req(a, "POST", "/api/collection/rename", &ask("Game 50%")).await;
    assert_eq!(
        (code, v["code"].as_str()),
        (409, Some("not_allowed")),
        "{v}"
    );

    req(a, "PUT", &format!("/api/sources/{id}"), &body(form(true))).await;
    let (code, v) = req(a, "POST", "/api/collection/rename", &ask("TAKEN")).await;
    assert_eq!((code, v["code"].as_str()), (409, Some("exists")), "{v}");

    let (code, v) = req(a, "POST", "/api/collection/rename", &ask("Game 50%")).await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["name"], "Game 50%.pkg");
    assert_eq!(v["path"], format!("{folder}/Game 50%25.pkg"));
    let (_, v) = req(
        a,
        "POST",
        "/api/sources/browse",
        &body(json!({ "path": folder })),
    )
    .await;
    let mut names: Vec<String> = v["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["name"].as_str().unwrap().to_string())
        .collect();
    names.sort();
    assert_eq!(names, vec!["Game 50%.pkg", "taken.pkg"], "{v}");
}

/// A cloud drive through the API, not signed in: nothing here asks a service anything.
#[tokio::test(flavor = "multi_thread")]
async fn a_cloud_drive_is_saved_shown_and_never_written_to() {
    crate::sources::pool::testing::install_global(&[]);
    let a = start(state(None)).await;
    let (code, v) = req(a, "GET", "/api/sources/cloud", b"").await;
    assert_eq!(code, 200);
    let offered: Vec<&str> = v["services"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|s| s["available"] == true)
        .map(|s| s["id"].as_str().unwrap())
        .collect();
    assert_eq!(offered, ["gdrive", "onedrive", "baidu"]);

    let form = json!({ "client_secret": "s3cret-value", "source": {
        "name": "My drive", "protocol": "gdrive", "user": "id-1", "allow_rename": true } });
    let (code, v) = req(a, "POST", "/api/sources", &body(form)).await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["cloud"], json!({ "sign_in": "none", "account": null }));
    assert_eq!(v["allow_rename"], false);
    assert!(!v.to_string().contains("s3cret-value"));
    let id = v["id"].as_str().unwrap().to_string();
    let at = format!("/api/sources/{id}/sign-in");
    let (code, v) = req(a, "GET", &at, b"").await;
    assert_eq!((code, v), (200, json!({ "status": "none" })));
    let (code, v) = req(
        a,
        "POST",
        &format!("{at}/finish"),
        &body(json!({ "pasted": "x" })),
    )
    .await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (400, Some("cloud_expired")),
        "{v}"
    );

    // Save backups cannot go there, and nothing there is renamed.
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/saves/auto",
        &body(json!({ "server": { "source": id, "folder": "/saves" } })),
    )
    .await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (400, Some("cloud_read_only")),
        "{v}"
    );
    let from = format!("remote://{id}/a.pkg");
    let to = format!("remote://{id}/b.pkg");
    let e = crate::sources::rename::rename_one(&from, &to).await;
    assert_eq!(e.unwrap_err().code(), "read_only");

    // Not a server's routes, and not for a server.
    let (code, _) = req(
        a,
        "POST",
        "/api/sources/nope-0000/sign-in",
        &body(json!({})),
    )
    .await;
    assert_eq!(code, 404);
    let (code, _) = req(a, "DELETE", &format!("/api/sources/{id}"), b"").await;
    assert_eq!(code, 200);
}
