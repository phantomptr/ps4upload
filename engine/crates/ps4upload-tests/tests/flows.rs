//! Flows across features, through the HTTP API as the app calls it: upload, then the Files
//! operations on what landed, a download back, archives, installs and save backups.

use std::io::Write;

mod common;
use common::{data, Rig};
use serde_json::json;

/// Uploads a file and a folder, then works on them in Files: list, rename, copy, move, write,
/// chmod, download, delete.
#[tokio::test(flavor = "multi_thread")]
async fn upload_then_files_then_download() {
    let rig = Rig::start("files").await;
    let (e, node) = (&rig.engine, &rig.node);
    let body = data(900_000);
    let file = node.local_file("pc/game.pkg", &body);
    let folder = node.scratch().join("pc/Homebrew");
    std::fs::create_dir_all(folder.join("sce_sys")).unwrap();
    std::fs::write(folder.join("eboot.bin"), data(5000)).unwrap();
    std::fs::write(folder.join("sce_sys/param.sfo"), b"sfo").unwrap();

    let (code, v) = e
        .post("/api/transfers", json!({"src": file, "dest": "/data/pkg"}))
        .await;
    assert_eq!(code, 200, "{v}");
    let one = v["id"].as_str().unwrap().to_string();
    let (_, v) = e
        .post(
            "/api/transfers",
            json!({"src": folder, "dest": "/data/apps"}),
        )
        .await;
    let two = v["id"].as_str().unwrap().to_string();
    e.wait_transfer(&one, |t| t["state"] == "done").await;
    let t = e.wait_transfer(&two, |t| t["state"] == "done").await;
    assert_eq!(t["files_total"], 2, "{t}");

    // What landed is listed.
    let (code, v) = e.get("/api/ps4/fs/list?path=/data/apps/Homebrew").await;
    assert_eq!(code, 200, "{v}");
    let mut names: Vec<_> = v["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x["name"].as_str().unwrap().to_string())
        .collect();
    names.sort();
    assert_eq!(names, vec!["eboot.bin", "sce_sys"]);

    // Rename on one drive.
    let (code, v) = e
        .post(
            "/api/ps4/fs/rename",
            json!({"from": "/data/pkg/game.pkg", "to": "/data/pkg/renamed.pkg"}),
        )
        .await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(node.file("/data/pkg/renamed.pkg"), Some(body.clone()));

    // Copy as a job on the PS4, followed in the jobs list.
    let (code, v) = e
        .post(
            "/api/ps4/fs/copy",
            json!({"from": "/data/apps/Homebrew", "to": "/data/apps/Copy"}),
        )
        .await;
    assert_eq!(code, 200, "{v}");
    let job = v["job"].as_str().unwrap().to_string();
    let v = e
        .wait_get("/api/ps4/jobs?addr=127.0.0.1", |v| {
            v["jobs"].as_array().is_some_and(|a| {
                a.iter()
                    .any(|j| j["id"] == job.as_str() && j["state"] != "running")
            })
        })
        .await;
    let j = v["jobs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|j| j["id"] == job.as_str())
        .unwrap();
    assert_eq!(j["state"], "done", "{j}");
    assert_eq!(node.file("/data/apps/Copy/eboot.bin"), Some(data(5000)));

    // Move: the source goes.
    let (code, v) = e
        .post(
            "/api/ps4/fs/move",
            json!({"from": "/data/apps/Copy", "to": "/data/apps/Moved"}),
        )
        .await;
    assert_eq!(code, 200, "{v}");
    e.wait_get("/api/ps4/jobs?addr=127.0.0.1", |v| {
        v["jobs"]
            .as_array()
            .is_some_and(|a| a.iter().all(|j| j["state"] != "running"))
    })
    .await;
    assert!(node.file("/data/apps/Moved/eboot.bin").is_some());
    assert!(node.file("/data/apps/Copy/eboot.bin").is_none());

    // A small text file, written and read back.
    let (code, v) = e
        .post(
            "/api/ps4/fs/write",
            json!({"path": "/data/apps/Moved/notes.txt", "text": "hello PS4"}),
        )
        .await;
    assert_eq!(code, 200, "{v}");
    let (code, v) = e
        .post(
            "/api/ps4/fs/write",
            json!({"path": "/data/apps/Moved/notes.txt", "text": "again"}),
        )
        .await;
    assert_eq!(code, 409, "no overwrite without asking: {v}");

    // Download what was uploaded: the same bytes come back.
    let (code, got) = e
        .raw(
            "GET",
            "/api/ps4/fs/download?addr=127.0.0.1&path=/data/pkg/renamed.pkg",
            None,
        )
        .await;
    assert_eq!(code, 200);
    assert_eq!(got, body);

    // Delete, then it is gone from the list.
    let (code, v) = e
        .post("/api/ps4/fs/delete", json!({"path": "/data/apps"}))
        .await;
    assert_eq!(code, 200, "{v}");
    e.wait_get("/api/ps4/fs/list?addr=127.0.0.1&path=/data", |v| {
        v["entries"]
            .as_array()
            .is_some_and(|a| a.iter().all(|x| x["name"] != "apps"))
    })
    .await;
}

/// The Files guards hold through the whole engine: the trust store, a relative path, a move
/// between drives.
#[tokio::test(flavor = "multi_thread")]
async fn files_guards_hold_end_to_end() {
    let rig = Rig::start("guards").await;
    let (e, node) = (&rig.engine, &rig.node);
    node.put("/data/x/a.bin", b"a".to_vec());
    node.put("/data/ps4upload/ava/identity", b"keep".to_vec());
    for path in ["/data/ps4upload/ava", "/data/ps4upload/ava/identity"] {
        // The engine starts the delete as a job; the helper refuses it (the job fails).
        let (code, v) = e.post("/api/ps4/fs/delete", json!({ "path": path })).await;
        if code == 200 {
            let job = v["job"].as_str().unwrap().to_string();
            let v = e
                .wait_get("/api/ps4/jobs?addr=127.0.0.1", |v| {
                    v["jobs"].as_array().is_some_and(|a| {
                        a.iter()
                            .any(|j| j["id"] == job.as_str() && j["state"] != "running")
                    })
                })
                .await;
            let j = v["jobs"]
                .as_array()
                .unwrap()
                .iter()
                .find(|j| j["id"] == job.as_str())
                .unwrap()
                .clone();
            assert_eq!(j["state"], "failed", "{path}: {j}");
        } else {
            assert!(code >= 400, "{path} delete answered {code}: {v}");
        }
        assert!(
            node.file("/data/ps4upload/ava/identity").is_some(),
            "{path}"
        );
        let (code, _) = e
            .raw(
                "GET",
                &format!("/api/ps4/fs/download?addr=127.0.0.1&path={path}"),
                None,
            )
            .await;
        assert!(code >= 400, "{path} download answered {code}");
    }
    let (code, _) = e
        .post("/api/ps4/fs/mkdir", json!({"path": "data/rel"}))
        .await;
    assert_eq!(code, 400);
    let (code, v) = e
        .post(
            "/api/ps4/fs/rename",
            json!({"from": "/data/x/a.bin", "to": "/mnt/usb0/a.bin"}),
        )
        .await;
    assert!(code >= 400, "a move between drives: {v}");
    assert!(node.file("/data/x/a.bin").is_some(), "nothing moved");
}

fn write_zip(path: &std::path::Path, files: &[(&str, &[u8])]) {
    let f = std::fs::File::create(path).unwrap();
    let mut z = zip::ZipWriter::new(f);
    for (name, body) in files {
        z.start_file(
            *name,
            zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated),
        )
        .unwrap();
        z.write_all(body).unwrap();
    }
    z.finish().unwrap();
}

/// An archive on this computer lands unpacked; a .zip already on the PS4 is unpacked there.
#[tokio::test(flavor = "multi_thread")]
async fn archives_on_the_way_and_on_the_ps4() {
    let rig = Rig::start("archives").await;
    let (e, node) = (&rig.engine, &rig.node);
    let zip = node.scratch().join("pc/Game.zip");
    std::fs::create_dir_all(zip.parent().unwrap()).unwrap();
    write_zip(
        &zip,
        &[
            ("Game/eboot.bin", &data(300_000)),
            ("Game/sce_sys/param.sfo", b"sfo"),
        ],
    );
    let (code, v) = e
        .post(
            "/api/transfers/archive/check",
            json!({"archive": zip, "dest": "/data/games"}),
        )
        .await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["files"], 2);
    let (code, v) = e
        .post(
            "/api/transfers/archive",
            json!({"archive": zip, "dest": "/data/games"}),
        )
        .await;
    assert_eq!(code, 200, "{v}");
    let id = v["id"].as_str().unwrap().to_string();
    e.wait_transfer(&id, |t| t["state"] == "done").await;
    assert_eq!(node.file("/data/games/Game/eboot.bin"), Some(data(300_000)));

    // The same zip uploaded as it is, then unpacked on the PS4.
    let (_, v) = e
        .post("/api/transfers", json!({"src": zip, "dest": "/data/zips"}))
        .await;
    let id = v["id"].as_str().unwrap().to_string();
    e.wait_transfer(&id, |t| t["state"] == "done").await;
    let (code, v) = e
        .post(
            "/api/ps4/fs/extract",
            json!({"path": "/data/zips/Game.zip", "dest": "/data/unzipped"}),
        )
        .await;
    assert_eq!(code, 200, "{v}");
    e.wait_get("/api/ps4/jobs?addr=127.0.0.1", |v| {
        v["jobs"]
            .as_array()
            .is_some_and(|a| a.iter().all(|j| j["state"] != "running"))
    })
    .await;
    assert_eq!(
        node.file("/data/unzipped/Game/sce_sys/param.sfo")
            .as_deref(),
        Some(&b"sfo"[..])
    );
}

/// A paused upload keeps what landed and finishes from there after a resume.
#[tokio::test(flavor = "multi_thread")]
async fn pause_and_resume_an_upload() {
    let rig = Rig::start("pause").await;
    let (e, node) = (&rig.engine, &rig.node);
    // A cap so there is time to pause it mid-way.
    let (code, v) = e
        .req(
            "POST",
            "/api/transfers/settings",
            Some(json!({"bandwidth_cap_mbps": 4})),
        )
        .await;
    assert_eq!(code, 200, "{v}");
    let big = data(8 << 20);
    let file = node.local_file("pc/big.bin", &big);
    let (_, v) = e
        .post("/api/transfers", json!({"src": file, "dest": "/data"}))
        .await;
    let id = v["id"].as_str().unwrap().to_string();
    e.wait_transfer(&id, |t| t["bytes_done"].as_u64().unwrap_or(0) >= 1 << 20)
        .await;
    let (code, v) = e
        .req("POST", &format!("/api/transfers/{id}/pause"), None)
        .await;
    if code == 200 {
        let t = e
            .wait_transfer(&id, |t| t["state"] == "paused" || t["state"] == "done")
            .await;
        if t["state"] == "paused" {
            let (code, v) = e
                .req("POST", &format!("/api/transfers/{id}/resume"), None)
                .await;
            assert_eq!(code, 200, "{v}");
        }
    } else {
        // It finished before the pause arrived.
        assert!(code == 409 || code == 400, "{code}: {v}");
    }
    let t = e.wait_transfer(&id, |t| t["state"] == "done").await;
    assert_eq!(t["bytes_done"].as_u64(), Some(big.len() as u64));
    assert_eq!(node.file("/data/big.bin"), Some(big));
}

/// An install from a package already on the PS4: started, followed to the end.
#[tokio::test(flavor = "multi_thread")]
async fn install_a_package_on_the_ps4() {
    let rig = Rig::start("install").await;
    let (e, node) = (&rig.engine, &rig.node);
    node.put("/data/pkg/game.pkg", data(4096));
    let (code, v) = e
        .post("/api/ps4/install", json!({"path": "/data/pkg/game.pkg"}))
        .await;
    assert_eq!(code, 200, "{v}");
    let task = v["task"].clone();
    assert!(!task.is_null(), "{v}");
    let (code, v) = e
        .get(&format!(
            "/api/ps4/install/status?task={}",
            task.as_i64().unwrap_or(7)
        ))
        .await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["transferred"], v["length"], "{v}");
    let (code, _) = e
        .post("/api/ps4/install", json!({"path": "relative.pkg"}))
        .await;
    assert_eq!(code, 400);
}

/// Saves: listed, backed up to this computer, and restored to the same game.
#[tokio::test(flavor = "multi_thread")]
async fn saves_backup_and_restore_round_trip() {
    let rig = Rig::start("saves").await;
    let (e, node) = (&rig.engine, &rig.node);
    let save = "/user/home/10c8cf6e/savedata/CUSA00001";
    node.put(&format!("{save}/sdimg_SAVE0"), data(4000));
    node.put(&format!("{save}/SAVE0.bin"), data(96));
    let (code, v) = e.get("/api/ps4/saves").await;
    assert_eq!(code, 200, "{v}");
    let t = &v["titles"][0];
    assert_eq!(t["title_id"], "CUSA00001", "{v}");
    assert_eq!(t["saves"][0]["name"], "SAVE0");
    assert_eq!(t["saves"][0]["complete"], true);

    let dest = node.scratch().join("backups");
    let (code, v) = e
        .post(
            "/api/ps4/saves/backup",
            json!({"title_id": "CUSA00001", "dest": dest}),
        )
        .await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["files"], 2, "{v}");
    let folder = v["folder"].as_str().unwrap().to_string();
    assert_eq!(
        std::fs::read(std::path::Path::new(&folder).join("10c8cf6e/sdimg_SAVE0")).unwrap(),
        data(4000)
    );

    // The PS4's copy changes; the restore puts the backup back.
    node.put(&format!("{save}/sdimg_SAVE0"), b"changed".to_vec());
    let (code, v) = e
        .post(
            "/api/ps4/saves/restore",
            json!({"title_id": "CUSA00001", "folder": folder}),
        )
        .await;
    assert!(code == 200 || code == 202, "{code}: {v}");
    let mut back = None;
    for _ in 0..400 {
        back = node.file(&format!("{save}/sdimg_SAVE0"));
        if back.as_deref() == Some(&data(4000)[..]) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    assert_eq!(back, Some(data(4000)), "the backup did not go back");
}
