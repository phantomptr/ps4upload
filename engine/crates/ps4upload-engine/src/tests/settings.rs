//! The settings files' versions, and the settings backup and restore.

use super::*;

/// The running engine takes restored settings, so its next save does not put the old ones back.
#[tokio::test(flavor = "multi_thread")]
async fn restored_settings_are_not_written_over_by_the_running_engine() {
    let dir = TempDir::new("settings-live");
    let file = dir.0.join(saves_auto::FILE);
    let mut st = state(None);
    st.data_dir = Some(dir.0.clone());
    st.saves_auto = Arc::new(saves_auto::AutoBackup::quick(Some(file.clone())));
    let a = start(st).await;
    let (code, v) = req(
        a,
        "POST",
        "/api/settings/restore",
        &body(json!({"format": "ps4upload-settings", "files": {
            saves_auto::FILE: {"settings": {"keep": 9}},
            transfers::SETTINGS_FILE: {"bandwidth_cap_mbps": 3},
        }})),
    )
    .await;
    assert_eq!(code, 200, "{v}");
    let (_, v) = req(a, "GET", "/api/transfers/settings", b"").await;
    assert_eq!(v["bandwidth_cap_mbps"], json!(3.0));
    let (code, _) = req(
        a,
        "POST",
        "/api/ps4/saves/auto",
        &body(json!({"when_seen": false})),
    )
    .await;
    assert_eq!(code, 200);
    let now: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(
        (&now["settings"]["keep"], &now["settings"]["when_seen"]),
        (&json!(9), &json!(false)),
        "{now}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn settings_are_backed_up_and_restored_without_the_owners_switches() {
    let dir = TempDir::new("settings-backup");
    // As an older engine wrote it: no version.
    std::fs::write(
        dir.0.join(transfers::SETTINGS_FILE),
        br#"{"bandwidth_cap_mbps": 12.5}"#,
    )
    .unwrap();
    std::fs::write(dir.0.join("agent-access.json"), br#"{"read_only": true}"#).unwrap();
    let mut st = state(None);
    st.data_dir = Some(dir.0.clone());
    let a = start(st).await;

    let (code, backup) = req(a, "GET", "/api/settings/backup", b"").await;
    assert_eq!(code, 200, "{backup}");
    assert_eq!(backup["format"], "ps4upload-settings");
    let files = backup["files"].as_object().unwrap();
    assert_eq!(
        files[transfers::SETTINGS_FILE],
        json!({"bandwidth_cap_mbps": 12.5, "schema_version": 1})
    );
    assert!(!files.contains_key("agent-access.json"), "{backup}");
    // Reading it moved the file to version 1, with a copy of how it was.
    assert!(dir.0.join("transfer-settings.json.v0.bak").exists());

    let mut changed = backup.clone();
    changed["files"][transfers::SETTINGS_FILE]["bandwidth_cap_mbps"] = json!(3);
    changed["files"]["agent-access.json"] = json!({"read_only": false});
    let (code, v) = req(a, "POST", "/api/settings/restore", &body(changed)).await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["restored"], json!([transfers::SETTINGS_FILE]));
    assert_eq!(v["skipped"][0]["name"], "agent-access.json");
    assert_eq!(v["skipped"][0]["why"], "not_restorable");
    assert_eq!(v["restart"], true);
    let now: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dir.0.join(transfers::SETTINGS_FILE)).unwrap())
            .unwrap();
    assert_eq!(now["bandwidth_cap_mbps"], 3);
    assert_eq!(now["schema_version"], 1);
    assert!(dir
        .0
        .join("transfer-settings.json.before-restore.bak")
        .exists());
    // The owner's switch is as it was.
    let access: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dir.0.join("agent-access.json")).unwrap()).unwrap();
    assert_eq!(access["read_only"], true, "{access}");

    let (code, v) = req(
        a,
        "POST",
        "/api/settings/restore",
        &body(json!({"files": {}})),
    )
    .await;
    assert_eq!((code, v["reason"].as_str()), (400, Some("bad_request")));
}

#[test]
fn a_settings_file_from_before_versions_is_still_read() {
    let dir = TempDir::new("settings-read");
    let f = dir.0.join(transfers::SETTINGS_FILE);
    std::fs::write(&f, br#"{"bandwidth_cap_mbps": 7}"#).unwrap();
    let t = transfers::Transfers::default().with_settings_file(f.clone());
    assert_eq!(t.settings().cap_bps(), Some(7 * 1024 * 1024));
    t.set_settings(transfers::Settings::default()).unwrap();
    let on_disk: serde_json::Value = serde_json::from_slice(&std::fs::read(&f).unwrap()).unwrap();
    assert_eq!(on_disk["schema_version"], 1);
}

/// The app's settings by name are the ones every browser shares, and a patch is all or nothing.
#[tokio::test(flavor = "multi_thread")]
async fn the_apps_settings_are_read_and_changed_by_name() {
    let dir = TempDir::new("settings-api");
    let mut st = state(None);
    st.data_dir = Some(dir.0.clone());
    let a = start(st).await;
    let put = json!({"base_rev": 0, "keys": {"files.start": {"v": "/data", "at": 5}}});
    let (code, v) = req(a, "PUT", "/api/shared/prefs", &body(put)).await;
    assert_eq!(code, 200, "{v}");
    let (_, v) = req(a, "GET", "/api/settings", b"").await;
    assert_eq!(v["settings"]["start_folder"], "/data", "{v}");
    assert_eq!(v["set"], json!(["start_folder"]));
    assert_eq!(
        v["schema"]["properties"]["rest_after_jobs"]["type"],
        "boolean"
    );
    let bad = json!({"settings": {"rest_after_jobs": true, "start_folder": 7}});
    let (code, v) = req(a, "PATCH", "/api/settings", &body(bad)).await;
    assert_eq!((code, v["code"].as_str()), (400, Some("bad_settings")));
    let good = json!({"settings": {"rest_after_jobs": true, "start_folder": null}});
    let (code, v) = req(a, "PATCH", "/api/settings", &body(good)).await;
    assert_eq!(code, 200, "{v}");
    let (_, v) = req(a, "GET", "/api/shared/prefs", b"").await;
    assert_eq!(v["rev"], 2);
    assert_eq!(v["keys"]["power.rest_after_jobs"]["v"], "true");
    assert!(v["keys"]["files.start"]["v"].is_null());
}

#[tokio::test(flavor = "multi_thread")]
async fn copies_of_the_apps_settings_are_kept_and_given_back() {
    let dir = TempDir::new("settings-copies");
    let mut st = state(None);
    st.data_dir = Some(dir.0.clone());
    let a = start(st).await;
    let save = json!({"reason": "daily", "bundle": {
        "meta": {"generated_at_ms": 9, "reason": "daily", "device": "Mac"},
        "local_storage": {"ps4upload.lang": "de", "ps4upload.join.token.x": "hush"},
    }});
    let (code, v) = req(a, "POST", "/api/settings-backup", &body(save)).await;
    assert_eq!(code, 200, "{v}");
    let (_, v) = req(a, "GET", "/api/settings-backup", b"").await;
    assert_eq!(v["backups"][0]["device"], "Mac");
    let id = v["backups"][0]["id"].as_str().unwrap();
    let path = format!("/api/settings-backup/get?id={id}");
    let (_, v) = req(a, "GET", &path, b"").await;
    assert_eq!(v["local_storage"], json!({"ps4upload.lang": "de"}));
    let (code, _) = req(a, "GET", "/api/settings-backup/get?id=../x.json", b"").await;
    assert_eq!(code, 404);
}
