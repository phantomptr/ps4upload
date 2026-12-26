//! Processes, ports, messages, file tools, registry, logs and the clock, against the stand-in
//! helper.

use super::*;

/// Minion on the PS4 itself: on by default and for the PS4's own browser only; the owner turns it
/// off or lets other devices in; an older helper says it does not have it; an agent may look but
/// never change it.
#[tokio::test(flavor = "multi_thread")]
async fn minion_on_the_ps4_is_switched_by_the_owner_only() {
    let node = TestNode::start().await;
    let a = start(state(Some(node.client.clone()))).await;

    // A helper from before Minion was on the PS4.
    let (code, v) = req(a, "GET", "/api/ps4/minion?addr=127.0.0.1", b"").await;
    assert_eq!((code, &v), (200, &json!({ "supported": false })));

    node.with_minion();
    let (code, v) = req(a, "GET", "/api/ps4/minion?addr=127.0.0.1", b"").await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(
        (&v["supported"], &v["enabled"], &v["lan"], &v["running"]),
        (&json!(true), &json!(true), &json!(false), &json!(true)),
        "{v}"
    );
    assert_eq!(v["port"], 9133);
    assert_eq!(v["urls"]["ps4"], "http://127.0.0.1:9133/");
    assert_eq!(v["urls"]["lan"], serde_json::Value::Null);

    // Other devices let in: the address they open is the PS4's.
    let (code, v) = req(
        a,
        "PUT",
        "/api/ps4/minion",
        br#"{"addr":"127.0.0.1","lan":true,"lang":"DE"}"#,
    )
    .await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["urls"]["lan"], "http://127.0.0.1:9133/", "{v}");
    assert_eq!(node.minion(), Some((true, true, "de".into())));

    // Off: the pages stop; the other switches stay.
    let (code, v) = req(
        a,
        "PUT",
        "/api/ps4/minion",
        br#"{"addr":"127.0.0.1","enabled":false}"#,
    )
    .await;
    assert_eq!(
        (code, &v["enabled"], &v["running"]),
        (200, &json!(false), &json!(false)),
        "{v}"
    );
    assert_eq!(node.minion(), Some((false, true, "de".into())));

    // Not one of the app's languages, and no PS4: refused before the helper.
    let (code, _) = req(
        a,
        "PUT",
        "/api/ps4/minion",
        br#"{"addr":"127.0.0.1","lang":"xx"}"#,
    )
    .await;
    assert_eq!(code, 400);
    let (code, _) = req(a, "GET", "/api/ps4/minion", b"").await;
    assert_eq!(code, 400);

    // An agent may look, never change it.
    let call = |id: u32, args: serde_json::Value| {
        json!({"jsonrpc": "2.0", "id": id, "method": "tools/call",
               "params": {"name": "api_request", "arguments": args}})
        .to_string()
    };
    let body = call(
        1,
        json!({"method": "PUT", "path": "/api/ps4/minion",
               "body": {"addr": "127.0.0.1", "enabled": true}}),
    );
    let (_, v) = req(a, "POST", "/mcp", body.as_bytes()).await;
    assert_eq!(v["result"]["isError"], true, "{v}");
    assert_eq!(node.minion(), Some((false, true, "de".into())));
    let body = call(
        2,
        json!({"method": "GET", "path": "/api/ps4/minion", "query": {"addr": "127.0.0.1"}}),
    );
    let (_, v) = req(a, "POST", "/mcp", body.as_bytes()).await;
    assert_ne!(v["result"]["isError"], true, "{v}");

    // The owner's changes are in the audit log.
    let (_, v) = req(a, "GET", "/api/audit?limit=50", b"").await;
    let puts = v["entries"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["path"] == "/api/ps4/minion" && e["method"] == "PUT")
        .count();
    assert!(puts >= 2, "{v}");
}

#[tokio::test(flavor = "multi_thread")]
async fn processes_are_listed_and_only_unprotected_ones_stopped() {
    let node = TestNode::start().await;
    let a = start(state(Some(node.client.clone()))).await;

    let (code, v) = req(a, "GET", "/api/ps4/process/list?addr=127.0.0.1", b"").await;
    assert_eq!(code, 200, "{v}");
    let procs = v["procs"].as_array().unwrap();
    assert_eq!(procs.len(), 4, "{v}");
    assert_eq!(procs[1]["protected"], "system");

    // The home screen: the helper refuses, the engine says so.
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/process/kill",
        br#"{"addr":"127.0.0.1","pid":50,"name":"SceShellUI"}"#,
    )
    .await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (403, Some("protected")),
        "{v}"
    );
    // A pid that now names another process: nothing is stopped.
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/process/kill",
        br#"{"addr":"127.0.0.1","pid":80,"name":"other.elf"}"#,
    )
    .await;
    assert_eq!((code, v["reason"].as_str()), (409, Some("changed")), "{v}");
    // pid 0 and 1 never reach the helper.
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/process/kill",
        br#"{"addr":"127.0.0.1","pid":1}"#,
    )
    .await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (400, Some("bad_request")),
        "{v}"
    );
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/process/kill",
        br#"{"addr":"127.0.0.1","pid":80,"name":"eboot.bin"}"#,
    )
    .await;
    assert_eq!((code, v["ok"].as_bool()), (200, Some(true)), "{v}");
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/process/kill",
        br#"{"addr":"127.0.0.1","pid":80}"#,
    )
    .await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (404, Some("not_found")),
        "{v}"
    );
    let (_, v) = req(a, "GET", "/api/ps4/process/list?addr=127.0.0.1", b"").await;
    assert_eq!(v["procs"].as_array().unwrap().len(), 3, "{v}");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_console_screens_smaller_parts() {
    let node = TestNode::start().await;
    let a = start(state(Some(node.client.clone()))).await;
    let (code, v) = req(a, "GET", "/api/ps4/net/interfaces?addr=127.0.0.1", b"").await;
    assert_eq!(
        (code, v["interfaces"][0]["name"].as_str()),
        (200, Some("eth0")),
        "{v}"
    );
    let (code, v) = req(a, "GET", "/api/ps4/power/telemetry?addr=127.0.0.1", b"").await;
    assert_eq!((code, v["boot_cycles"].as_u64()), (200, Some(12)), "{v}");
    let (code, v) = req(a, "POST", "/api/ps4/time/sync", br#"{"addr":"127.0.0.1"}"#).await;
    assert_eq!(code, 200, "{v}");
    assert!(v["unix"].as_u64().unwrap() > 1_700_000_000, "{v}");
    for (action, want) in [("beep", 200), ("eject_disc", 501), ("format", 400)] {
        let body = serde_json::json!({"addr": "127.0.0.1", "action": action}).to_string();
        let (code, v) = req(a, "POST", "/api/ps4/peripheral", body.as_bytes()).await;
        assert_eq!(code, want, "{action}: {v}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_shell_command_runs_in_its_folder() {
    let node = TestNode::start().await;
    let a = start(state(Some(node.client.clone()))).await;
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/shell/run",
        br#"{"addr":"127.0.0.1","cmd":" cd /data ","cwd":"/user"}"#,
    )
    .await;
    assert_eq!((code, v["cwd"].as_str()), (200, Some("/data")), "{v}");
    assert_eq!(v["stdout"], "ran cd /data\n");
    let (_, v) = req(
        a,
        "POST",
        "/api/ps4/shell/run",
        br#"{"addr":"127.0.0.1","cmd":"pwd","cwd":"data"}"#,
    )
    .await;
    assert_eq!(v["cwd"], "/", "a folder that is not absolute is not used");
    let long = serde_json::json!({"addr": "127.0.0.1", "cmd": "x".repeat(3000)}).to_string();
    for bad in [r#"{"addr":"127.0.0.1","cmd":"  "}"#, long.as_str()] {
        let (code, v) = req(a, "POST", "/api/ps4/shell/run", bad.as_bytes()).await;
        assert_eq!(
            (code, v["reason"].as_str()),
            (400, Some("bad_request")),
            "{v}"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_ports_in_use_come_from_the_helpers_fixed_list() {
    let node = TestNode::start().await;
    let a = start(state(Some(node.client.clone()))).await;
    let (code, v) = req(a, "GET", "/api/ps4/net/ports?addr=127.0.0.1", b"").await;
    assert_eq!(code, 200, "{v}");
    let ports: Vec<u64> = v["ports"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["port"].as_u64().unwrap())
        .collect();
    assert_eq!(ports, [21, 2121, 9130, 9131]);
    assert_eq!(v["checked"].as_array().unwrap().len(), 6, "{v}");
    assert_eq!(v["complete"], true);
}

#[tokio::test(flavor = "multi_thread")]
async fn messages_go_to_the_screen_and_the_helpers_list() {
    let node = TestNode::start().await;
    let a = start(state(Some(node.client.clone()))).await;
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/toast",
        br#"{"addr":"127.0.0.1","text":"  hello\nPS4  "}"#,
    )
    .await;
    assert_eq!((code, v["ok"].as_bool()), (200, Some(true)), "{v}");
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/toast",
        br#"{"addr":"127.0.0.1","text":"   "}"#,
    )
    .await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (400, Some("bad_request")),
        "{v}"
    );
    let (code, v) = req(a, "GET", "/api/ps4/notif/list?addr=127.0.0.1", b"").await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["notifications"][0]["text"], "hello PS4", "{v}");
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/notif/clear",
        br#"{"addr":"127.0.0.1"}"#,
    )
    .await;
    assert_eq!((code, v["removed"].as_u64()), (200, Some(1)), "{v}");
    let (_, v) = req(a, "GET", "/api/ps4/notif/list?addr=127.0.0.1", b"").await;
    assert_eq!(v["notifications"].as_array().unwrap().len(), 0, "{v}");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_install_that_ends_is_told_on_the_ps4_once() {
    let node = TestNode::start().await;
    let a = start(state(Some(node.client.clone()))).await;
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/install",
        br#"{"addr":"127.0.0.1","path":"/data/pkg/a.pkg"}"#,
    )
    .await;
    assert_eq!((code, v["task"].as_i64()), (200, Some(7)), "{v}");
    for _ in 0..3 {
        let (code, v) = req(
            a,
            "GET",
            "/api/ps4/install/status?addr=127.0.0.1&task=7",
            b"",
        )
        .await;
        assert_eq!(code, 200, "{v}");
    }
    let mut shown = Vec::new();
    for _ in 0..50 {
        let (_, v) = req(a, "GET", "/api/ps4/notif/list?addr=127.0.0.1", b"").await;
        shown = v["notifications"].as_array().cloned().unwrap_or_default();
        if !shown.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    tokio::time::sleep(Duration::from_millis(100)).await;
    let (_, v) = req(a, "GET", "/api/ps4/notif/list?addr=127.0.0.1", b"").await;
    let all = v["notifications"].as_array().unwrap();
    assert_eq!(all.len(), 1, "{v}");
    assert_eq!(shown[0]["text"], "PS4Upload: install CUSA00001 finished");
}

#[tokio::test(flavor = "multi_thread")]
async fn files_are_copied_moved_written_and_their_permissions_set() {
    let node = TestNode::start().await;
    node.put("/data/a/one.txt", b"one".to_vec());
    node.put("/mnt/usb0/b.txt", b"bee".to_vec());
    let a = start(state(Some(node.client.clone()))).await;

    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/fs/copy",
        br#"{"addr":"127.0.0.1","from":"/data/a","to":"/data/a2"}"#,
    )
    .await;
    assert_eq!(code, 200, "{v}");
    assert!(v["job"].as_str().is_some(), "{v}");
    assert_eq!(node.file("/data/a2/one.txt").as_deref(), Some(&b"one"[..]));
    let (_, v) = req(a, "GET", "/api/ps4/jobs?addr=127.0.0.1", b"").await;
    assert_eq!(v["jobs"][0]["kind"], "copy", "{v}");
    // Into itself, the trust store, save data: refused before the helper.
    for body in [
        &br#"{"addr":"127.0.0.1","from":"/data/a","to":"/data/a/inner"}"#[..],
        br#"{"addr":"127.0.0.1","from":"/data/a","to":"/data/ps4upload/ava/x"}"#,
        br#"{"addr":"127.0.0.1","from":"/data/a","to":"/user/home/1/savedata/x"}"#,
    ] {
        let (code, v) = req(a, "POST", "/api/ps4/fs/copy", body).await;
        assert!(code == 400 || code == 403, "{code} {v}");
    }

    // One drive: a rename, no job.
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/fs/move",
        br#"{"addr":"127.0.0.1","from":"/data/a2","to":"/data/a3"}"#,
    )
    .await;
    assert_eq!((code, v["moved"].as_bool()), (200, Some(true)), "{v}");
    assert!(node.file("/data/a3/one.txt").is_some());
    // Another drive: a job that deletes the source.
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/fs/move",
        br#"{"addr":"127.0.0.1","from":"/mnt/usb0/b.txt","to":"/data/b.txt"}"#,
    )
    .await;
    assert_eq!(code, 200, "{v}");
    assert!(v["job"].as_str().is_some(), "{v}");
    assert_eq!(node.file("/data/b.txt").as_deref(), Some(&b"bee"[..]));
    assert!(node.file("/mnt/usb0/b.txt").is_none());

    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/fs/chmod",
        br#"{"addr":"127.0.0.1","path":"/data/b.txt","mode":"0755"}"#,
    )
    .await;
    assert_eq!((code, v["mode"].as_str()), (200, Some("755")), "{v}");
    let (code, _) = req(
        a,
        "POST",
        "/api/ps4/fs/chmod",
        br#"{"addr":"127.0.0.1","path":"/data/b.txt","mode":"9"}"#,
    )
    .await;
    assert_eq!(code, 400);

    // A text file bigger than one chunk, then refused over an existing one without overwrite.
    let big = "x".repeat(100_000);
    let body = json!({"addr":"127.0.0.1","path":"/data/notes/n.txt","text": big}).to_string();
    let (code, v) = req(a, "POST", "/api/ps4/fs/write", body.as_bytes()).await;
    assert_eq!((code, v["bytes"].as_u64()), (200, Some(100_000)), "{v}");
    assert_eq!(
        node.file("/data/notes/n.txt").map(|f| f.len()),
        Some(100_000)
    );
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/fs/write",
        br#"{"addr":"127.0.0.1","path":"/data/notes/n.txt","text":"new"}"#,
    )
    .await;
    assert_eq!((code, v["reason"].as_str()), (409, Some("exists")), "{v}");
    let (code, _) = req(
        a,
        "POST",
        "/api/ps4/fs/write",
        br#"{"addr":"127.0.0.1","path":"/data/notes/n.txt","text":"new","overwrite":true}"#,
    )
    .await;
    assert_eq!(code, 200);
    assert_eq!(node.file("/data/notes/n.txt").as_deref(), Some(&b"new"[..]));
}

#[tokio::test(flavor = "multi_thread")]
async fn an_install_is_stopped_and_a_usb_drive_ejected() {
    let node = TestNode::start().await;
    let a = start(state(Some(node.client.clone()))).await;
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/install/cancel",
        br#"{"addr":"127.0.0.1","task":7}"#,
    )
    .await;
    assert_eq!(
        (code, v["unregistered"].as_bool()),
        (200, Some(true)),
        "{v}"
    );
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/install/cancel",
        br#"{"addr":"127.0.0.1","task":8}"#,
    )
    .await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (404, Some("not_found")),
        "{v}"
    );
    let (code, _) = req(
        a,
        "POST",
        "/api/ps4/install/cancel",
        br#"{"addr":"127.0.0.1","task":-1}"#,
    )
    .await;
    assert_eq!(code, 400);

    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/usb/eject",
        br#"{"addr":"127.0.0.1","mount_point":"/mnt/usb0"}"#,
    )
    .await;
    assert_eq!((code, v["ok"].as_bool()), (200, Some(true)), "{v}");
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/usb/eject",
        br#"{"addr":"127.0.0.1","mount_point":"/mnt/usb1"}"#,
    )
    .await;
    assert_eq!((code, v["reason"].as_str()), (409, Some("busy")), "{v}");
    let (code, _) = req(
        a,
        "POST",
        "/api/ps4/usb/eject",
        br#"{"addr":"127.0.0.1","mount_point":"/user"}"#,
    )
    .await;
    assert_eq!(code, 400);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_registry_is_read_snapshotted_and_diffed() {
    let node = TestNode::start().await;
    let a = start(state(Some(node.client.clone()))).await;
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/registry/read",
        br#"{"addr":"127.0.0.1","keys":["0x07800200"]}"#,
    )
    .await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["entries"][0]["key_hex"], "0x07800200", "{v}");
    let (code, _) = req(
        a,
        "POST",
        "/api/ps4/registry/read",
        br#"{"addr":"127.0.0.1"}"#,
    )
    .await;
    assert_eq!(code, 400);

    // The user in front's block: both pages of the first call are gathered.
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/registry/snapshot",
        br#"{"addr":"127.0.0.1","name":"before","global":false}"#,
    )
    .await;
    assert_eq!((code, v["keys"].as_u64()), (200, Some(3)), "{v}");
    assert_eq!(v["slots"], json!([1]));
    let (_, v) = req(a, "GET", "/api/ps4/registry/snapshots?addr=127.0.0.1", b"").await;
    assert_eq!(v["snapshots"][0]["name"], "before", "{v}");
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/registry/diff",
        br#"{"addr":"127.0.0.1","name":"before"}"#,
    )
    .await;
    assert_eq!((code, v["count"].as_u64()), (200, Some(1)), "{v}");
    assert_eq!(v["changes"][0]["key_hex"], "0x07800200", "{v}");
    assert_eq!(v["changes"][0]["change"], "changed", "{v}");
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/registry/diff",
        br#"{"addr":"127.0.0.1","name":"nothing"}"#,
    )
    .await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (404, Some("not_found")),
        "{v}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_kernel_log_and_the_clock_are_read() {
    let node = TestNode::start().await;
    let a = start(state(Some(node.client.clone()))).await;
    let (code, v) = req(a, "GET", "/api/ps4/syslog?addr=127.0.0.1", b"").await;
    assert_eq!(code, 200, "{v}");
    assert!(v["text"].as_str().unwrap().contains("kernel: two"), "{v}");
    let (code, v) = req(a, "GET", "/api/ps4/klog?addr=127.0.0.1", b"").await;
    assert_eq!((code, v["reason"].as_str()), (409, Some("busy")), "{v}");
    let (code, v) = req(a, "GET", "/api/ps4/time?addr=127.0.0.1", b"").await;
    assert_eq!(code, 200, "{v}");
    let off = v["offset_s"].as_i64().unwrap();
    assert!((299..=301).contains(&off), "{v}");
    assert_eq!(v["off"], true);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_fan_threshold_is_set_saved_and_set_again_for_a_new_helper() {
    let node = TestNode::start().await;
    let a = start(state(Some(node.client.clone()))).await;
    let (code, v) = req(a, "GET", "/api/ps4/fan?addr=127.0.0.1", b"").await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(
        (v["saved"].clone(), v["ps4"].as_i64()),
        (json!(null), Some(79))
    );
    for bad in [
        &br#"{"addr":"127.0.0.1","celsius":59}"#[..],
        br#"{"addr":"127.0.0.1","celsius":80}"#,
    ] {
        let (code, _) = req(a, "POST", "/api/ps4/fan", bad).await;
        assert_eq!(code, 400);
    }
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/fan",
        br#"{"addr":"127.0.0.1","celsius":65}"#,
    )
    .await;
    assert_eq!((code, v["saved"].as_i64()), (200, Some(65)), "{v}");
    assert_eq!(node.fan_sets(), 1);
    // The status of a helper not seen before: the saved setting goes out again, once.
    for _ in 0..3 {
        let (code, _) = req(a, "GET", "/api/ps4/status?addr=127.0.0.1", b"").await;
        assert_eq!(code, 200);
    }
    for _ in 0..50 {
        if node.fan_sets() >= 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(node.fan_sets(), 2);
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/fan/default",
        br#"{"addr":"127.0.0.1"}"#,
    )
    .await;
    assert_eq!((code, v["celsius"].as_i64()), (200, Some(79)), "{v}");
    let (_, v) = req(a, "GET", "/api/ps4/fan?addr=127.0.0.1", b"").await;
    assert_eq!(v["saved"], json!(null), "{v}");
}

/// A zip in memory: (name, bytes), deflated.
fn zip_of(files: &[(&str, &[u8])]) -> Vec<u8> {
    use std::io::Write;
    let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, body) in files {
        w.start_file(
            *name,
            zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated),
        )
        .unwrap();
        w.write_all(body).unwrap();
    }
    w.finish().unwrap().into_inner()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_zip_on_the_ps4_is_unpacked_as_a_job() {
    let node = TestNode::start().await;
    node.put(
        "/data/in.zip",
        zip_of(&[("a/one.txt", b"one"), ("two.txt", b"two")]),
    );
    node.put("/data/bad.zip", zip_of(&[("../evil.txt", b"x")]));
    let a = start(state(Some(node.client.clone()))).await;
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/fs/extract",
        br#"{"addr":"127.0.0.1","path":"/data/in.zip","dest":"/data/out"}"#,
    )
    .await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(
        node.file("/data/out/a/one.txt").as_deref(),
        Some(&b"one"[..])
    );
    let (_, v) = req(a, "GET", "/api/ps4/jobs?addr=127.0.0.1", b"").await;
    assert_eq!(v["jobs"][0]["kind"], "extract", "{v}");
    assert_eq!(v["jobs"][0]["state"], "done", "{v}");
    // Again: the files are there, so nothing is written without overwrite.
    let (_, _) = req(
        a,
        "POST",
        "/api/ps4/fs/extract",
        br#"{"addr":"127.0.0.1","path":"/data/in.zip","dest":"/data/out"}"#,
    )
    .await;
    // A name that leaves the folder refuses the whole archive.
    let (code, _) = req(
        a,
        "POST",
        "/api/ps4/fs/extract",
        br#"{"addr":"127.0.0.1","path":"/data/bad.zip","dest":"/data/out2"}"#,
    )
    .await;
    assert_eq!(code, 200);
    assert!(node.file("/data/evil.txt").is_none());
    let (_, v) = req(a, "GET", "/api/ps4/jobs?addr=127.0.0.1", b"").await;
    let failed: Vec<_> = v["jobs"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|j| j["state"] == "failed")
        .collect();
    assert_eq!(failed.len(), 2, "{v}");
    // Only a .zip, and never into the helper's own folder.
    for body in [
        &br#"{"addr":"127.0.0.1","path":"/data/in.rar","dest":"/data/x"}"#[..],
        br#"{"addr":"127.0.0.1","path":"/data/in.zip","dest":"/data/ps4upload/ava"}"#,
    ] {
        let (code, v) = req(a, "POST", "/api/ps4/fs/extract", body).await;
        assert!(code == 400 || code == 403, "{code} {v}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_user_is_activated_offline_with_a_backup_and_put_back() {
    let node = TestNode::start().await;
    let dir = TempDir::new("accounts");
    let mut st = state(Some(node.client.clone()));
    st.data_dir = Some(dir.0.clone());
    let a = start(st).await;
    let (code, v) = req(a, "GET", "/api/ps4/users?addr=127.0.0.1", b"").await;
    assert_eq!(
        (code, v["users"].as_array().map(Vec::len)),
        (200, Some(2)),
        "{v}"
    );

    // Slot 2 already has an account id: left alone without replace.
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/users/activate",
        br#"{"addr":"127.0.0.1","slot":2}"#,
    )
    .await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (409, Some("already_activated")),
        "{v}"
    );
    let (code, _) = req(
        a,
        "POST",
        "/api/ps4/users/activate",
        br#"{"addr":"127.0.0.1","slot":3}"#,
    )
    .await;
    assert_eq!(code, 404);
    let (code, _) = req(
        a,
        "POST",
        "/api/ps4/users/activate",
        br#"{"addr":"127.0.0.1","slot":1,"account_id":"xyz"}"#,
    )
    .await;
    assert_eq!(code, 400);

    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/users/activate",
        br#"{"addr":"127.0.0.1","slot":1}"#,
    )
    .await;
    assert_eq!(code, 200, "{v}");
    let id = v["after"]["account_id"].as_str().unwrap().to_string();
    assert_eq!(id.len(), 16);
    assert_eq!(v["after"]["np_env"], "np");
    let backup = v["backup"].as_str().unwrap().to_string();
    let (_, v) = req(a, "GET", "/api/ps4/users/backups?addr=127.0.0.1", b"").await;
    assert_eq!(v["backups"][0]["name"], backup.as_str(), "{v}");
    assert_eq!(v["backups"][0]["account_id_written"], id.as_str());

    // Undo: slot 1 had nothing before, so nothing can be put back for it.
    let body = json!({"addr":"127.0.0.1","backup": backup}).to_string();
    let (code, v) = req(a, "POST", "/api/ps4/users/restore", body.as_bytes()).await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (409, Some("nothing_to_restore")),
        "{v}"
    );
    // Slot 2 replaced, then put back.
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/users/activate",
        br#"{"addr":"127.0.0.1","slot":2,"account_id":"00000000000000aa","replace":true}"#,
    )
    .await;
    assert_eq!(code, 200, "{v}");
    let body = json!({"addr":"127.0.0.1","backup": v["backup"]}).to_string();
    let (code, v) = req(a, "POST", "/api/ps4/users/restore", body.as_bytes()).await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["after"]["account_id"], "1111111111111111");
    let (code, _) = req(
        a,
        "POST",
        "/api/ps4/users/restore",
        br#"{"addr":"127.0.0.1","backup":"../../etc"}"#,
    )
    .await;
    assert_eq!(code, 400);

    // The app listed another user in that slot: refused, nothing written.
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/users/activate",
        br#"{"addr":"127.0.0.1","slot":2,"replace":true,"user_id":5}"#,
    )
    .await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (409, Some("user_changed")),
        "{v}"
    );
    // A write the PS4 refused and could not all put back: said plainly, and the backup keeps
    // what was there before, so Undo puts it back.
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/users/activate",
        br#"{"addr":"127.0.0.1","slot":2,"account_id":"00000000000000ff","replace":true,"user_id":268435458}"#,
    )
    .await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (409, Some("rollback_failed")),
        "{v}"
    );
    let backup = v["backup"].as_str().unwrap().to_string();
    let (_, l) = req(a, "GET", "/api/ps4/users/backups?addr=127.0.0.1", b"").await;
    let kept = l["backups"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["name"] == backup.as_str())
        .cloned()
        .unwrap();
    assert_eq!(kept["before"]["account_id"], "1111111111111111", "{kept}");
    let body = json!({"addr":"127.0.0.1","backup": backup}).to_string();
    let (code, v) = req(a, "POST", "/api/ps4/users/restore", body.as_bytes()).await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["after"]["account_id"], "1111111111111111");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_console_backup_copies_saves_users_and_writes_a_checklist() {
    let node = TestNode::start().await;
    node.put(
        "/user/home/10000001/savedata/CUSA00001/sdimg_SAVE0",
        b"img".to_vec(),
    );
    node.put(
        "/user/home/10000001/savedata/CUSA00001/SAVE0.bin",
        b"key".to_vec(),
    );
    let second = "/user/home/10000002/savedata/CUSA00001/sdimg_SAVE0";
    node.put(second, b"img of the second".to_vec());
    node.put(
        "/user/home/10000002/savedata/CUSA00001/SAVE0.bin",
        b"key of the second".to_vec(),
    );
    node.put(
        "/system_data/priv/home/10000001/config.dat",
        b"cfg".to_vec(),
    );
    let dir = TempDir::new("console-backup");
    let mut st = state(Some(node.client.clone()));
    st.data_dir = Some(dir.0.clone());
    let a = start(st).await;
    let (code, v) = req(a, "POST", "/api/ps4/backup", br#"{"addr":"127.0.0.1"}"#).await;
    assert_eq!(code, 202, "{v}");
    let id = v["id"].as_str().unwrap().to_string();
    let mut last = v;
    for _ in 0..200 {
        let (_, v) = req(a, "GET", &format!("/api/ps4/backup/{id}"), b"").await;
        last = v;
        if last["state"] != "running" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(last["state"], "done", "{last}");
    let folder = std::path::PathBuf::from(last["folder"].as_str().unwrap());
    let restore = std::fs::read_to_string(folder.join("RESTORE.md")).unwrap();
    assert!(restore.contains("User1 (slot 1)"), "{restore}");
    assert!(folder.join("users.json").exists());
    assert!(folder.join("registry.json").exists());
    assert_eq!(
        std::fs::read(folder.join("system/system_data/priv/home/10000001/config.dat")).unwrap(),
        b"cfg"
    );
    let saves: Vec<_> = std::fs::read_dir(folder.join("saves/CUSA00001"))
        .unwrap()
        .collect();
    assert_eq!(saves.len(), 1);

    // And back, from the folder its RESTORE.md names.
    assert!(restore.contains("`saves/<title>`"), "{restore}");
    let image = "/user/home/10000001/savedata/CUSA00001/sdimg_SAVE0";
    node.put(image, b"played on".to_vec());
    let from = folder.join("saves/CUSA00001");
    let body = json!({"addr":"127.0.0.1","title_id":"CUSA00001","folder":from}).to_string();
    let (code, v) = req(a, "POST", "/api/ps4/saves/restore", body.as_bytes()).await;
    assert_eq!(code, 200, "{v}");
    let mut back = Vec::new();
    for _ in 0..500 {
        back = std::fs::read(node.local_path(image)).unwrap_or_default();
        if back == b"img" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(back, b"img", "{}", String::from_utf8_lossy(&back));

    for _ in 0..500 {
        let (_, v) = req(a, "GET", "/api/transfers", b"").await;
        let all = v["transfers"].as_array().unwrap();
        if !all.is_empty() && all.iter().all(|t| t["state"] == "done") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    // Before a reset the second user had another folder: found again by the account ID. The first
    // one, whose folder is another too, had no account ID and is left out.
    let users = folder.join("users.json");
    let mut list: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&users).unwrap()).unwrap();
    for (i, id) in [(0, 0x1000_0008_u32), (1, 0x1000_0009)] {
        list["users"][i]["user_id"] = json!(id);
    }
    std::fs::write(&users, list.to_string()).unwrap();
    let game = saves[0].as_ref().unwrap().path();
    std::fs::rename(game.join("10000001"), game.join("10000008")).unwrap();
    std::fs::rename(game.join("10000002"), game.join("10000009")).unwrap();
    node.put(second, b"played on".to_vec());
    // Its safety backup is named by the second.
    tokio::time::sleep(Duration::from_millis(1100)).await;
    let (code, v) = req(a, "POST", "/api/ps4/saves/restore", body.as_bytes()).await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["users"], json!(["10000002"]), "{v}");
    assert_eq!(v["skipped"][0]["user"], "10000008", "{v}");
    for _ in 0..500 {
        back = std::fs::read(node.local_path(second)).unwrap_or_default();
        if back == b"img of the second" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(back, b"img of the second");

    let (code, _) = req(a, "GET", "/api/ps4/backup/nope", b"").await;
    assert_eq!(code, 404);
    #[cfg(unix)]
    super::saves::a_console_backup_goes_on_past_saves_it_cannot_read().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_offline_signin_backs_up_first_sends_and_undoes() {
    let node = TestNode::start().await;
    let dir = TempDir::new("np-signin");
    let mut st = state(Some(node.client.clone()));
    st.data_dir = Some(dir.0.clone());
    let a = start(st).await;

    let (code, v) = req(a, "GET", "/api/ps4/np/state?addr=127.0.0.1&slot=2", b"").await;
    assert_eq!((code, v["activated"].as_bool()), (200, Some(true)), "{v}");
    assert_eq!(v["backup"], false);
    let (code, _) = req(a, "GET", "/api/ps4/np/state?addr=127.0.0.1&slot=0", b"").await;
    assert_eq!(code, 400);

    // A stand-in for the sign-in file (never the real one in tests).
    let image = b"\x7FELF a stand-in sign-in build".to_vec();
    let elf = dir.file("np-fake-signin-ps4.elf", &image);
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/np/check",
        &body(json!({ "path": elf })),
    )
    .await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["size"], image.len());
    assert_eq!(v["sha256"].as_str().map(str::len), Some(64));
    assert!(v["wrong"].is_null(), "{v}");

    // A PS5 build is refused before anything reaches the PS4.
    let ps5 = dir.file("np-fake-signin-ps5.elf", &image);
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/np/signin",
        &body(json!({ "addr": "127.0.0.1", "slot": 2, "path": ps5, "port": closed_port() })),
    )
    .await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (400, Some("wrong_build")),
        "{v}"
    );
    assert_eq!(v["wrong"]["why"], "ps5_build");
    // Not an ELF.
    let junk = dir.file("junk.elf", b"MZ");
    let (code, _) = req(
        a,
        "POST",
        "/api/ps4/np/signin",
        &body(json!({ "addr": "127.0.0.1", "slot": 2, "path": junk, "port": closed_port() })),
    )
    .await;
    assert_eq!(code, 400);
    // Not the user using the PS4: the helper refuses the backup, nothing is sent.
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/np/signin",
        &body(json!({ "addr": "127.0.0.1", "slot": 1, "path": elf, "port": closed_port() })),
    )
    .await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (409, Some("not_foreground")),
        "{v}"
    );
    // Nothing to undo yet.
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/np/restore",
        br#"{"addr":"127.0.0.1","slot":2}"#,
    )
    .await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (404, Some("not_found")),
        "{v}"
    );

    // The sign-in: the backup first (a copy kept here), then the file to the loader.
    let (port, loader) = fake_loader();
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/np/signin",
        &body(json!({ "addr": "127.0.0.1", "slot": 2, "path": elf, "port": port })),
    )
    .await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["backup"]["created"], true);
    assert_eq!(v["sent"]["bytes"], image.len());
    assert_eq!(loader.join().unwrap(), image);
    let copy = v["backup"]["copy"].as_str().unwrap().to_string();
    assert!(
        copy.starts_with("0x10000002-") && copy.ends_with(".txt"),
        "{copy}"
    );
    let kept =
        std::fs::read_to_string(dir.0.join("np-backups").join("127.0.0.1").join(&copy)).unwrap();
    assert!(kept.starts_with("ps4upload-np-backup 1\n"), "{kept}");
    let (_, v) = req(a, "GET", "/api/ps4/np/state?addr=127.0.0.1&slot=2", b"").await;
    assert_eq!(v["backup"], true, "{v}");

    // Undo puts the backup back.
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/np/restore",
        br#"{"addr":"127.0.0.1","slot":2}"#,
    )
    .await;
    assert_eq!((code, v["written"].as_u64()), (200, Some(9)), "{v}");
    let (_, v) = req(a, "GET", "/api/ps4/np/state?addr=127.0.0.1&slot=2", b"").await;
    assert_eq!(v["backup"], false, "{v}");
}

#[tokio::test(flavor = "multi_thread")]
async fn users_are_renamed_given_a_picture_with_an_undo_and_deleted_only_when_allowed() {
    let node = TestNode::start().await;
    let dir = TempDir::new("users-manage");
    let mut st = state(Some(node.client.clone()));
    st.data_dir = Some(dir.0.clone());
    let exp = st.experimental.clone();
    let a = start(st).await;

    // Rename: the name read back.
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/users/rename",
        br#"{"addr":"127.0.0.1","slot":2,"user_id":268435458,"name":"Robert"}"#,
    )
    .await;
    assert_eq!((code, v["after"].as_str()), (200, Some("Robert")), "{v}");
    for body in [
        &br#"{"addr":"127.0.0.1","slot":2,"user_id":268435458,"name":""}"#[..],
        br#"{"addr":"127.0.0.1","slot":2,"user_id":268435458,"name":"a\"b"}"#,
        br#"{"addr":"127.0.0.1","slot":2,"name":"Robert"}"#,
    ] {
        let (code, v) = req(a, "POST", "/api/ps4/users/rename", body).await;
        assert_eq!(code, 400, "{v}");
    }
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/users/rename",
        br#"{"addr":"127.0.0.1","slot":2,"user_id":268435457,"name":"X"}"#,
    )
    .await;
    assert_eq!((code, v["reason"].as_str()), (409, Some("changed")), "{v}");

    // Create: done on the PS4.
    let (code, v) = req(a, "POST", "/api/ps4/users/create", b"{}").await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (501, Some("create_on_ps4")),
        "{v}"
    );

    // Delete: off until Settings › Experimental; never the user in front.
    let del = br#"{"addr":"127.0.0.1","slot":2,"user_id":268435458}"#;
    let (code, v) = req(a, "POST", "/api/ps4/users/delete", del).await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (403, Some("experimental_off")),
        "{v}"
    );
    exp.set(crate::experimental::ExperimentalState {
        launch_games: false,
        delete_users: true,
    })
    .unwrap();
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/users/delete",
        br#"{"addr":"127.0.0.1","slot":1,"user_id":268435457}"#,
    )
    .await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (409, Some("user_signed_in")),
        "{v}"
    );
    let (code, v) = req(a, "POST", "/api/ps4/users/delete", del).await;
    assert_eq!((code, v["ok"].as_bool()), (200, Some(true)), "{v}");

    // A picture: the PS4 has a 64 .dds and a PNG; both made again, the old ones kept here first.
    let prof = node.local_path("/system_data/priv/cache/profile/0x10000001");
    std::fs::create_dir_all(&prof).unwrap();
    let old_dds = vec![7u8; crate::users_manage::dds_len(64) as usize];
    std::fs::write(prof.join("avatar64.dds"), &old_dds).unwrap();
    std::fs::write(prof.join("picture.png"), b"old png").unwrap();
    std::fs::write(prof.join("online.json"), b"{}").unwrap();
    let (code, v) = req(
        a,
        "GET",
        "/api/ps4/users/avatar?addr=127.0.0.1&user_id=268435457",
        b"",
    )
    .await;
    assert_eq!(
        (code, v["files"].as_array().map(Vec::len)),
        (200, Some(3)),
        "{v}"
    );

    let mut img = image::RgbaImage::new(8, 8);
    img.put_pixel(1, 1, image::Rgba([0, 255, 0, 255]));
    let mut png = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    use base64::Engine as _;
    let b64 = base64::engine::general_purpose::STANDARD.encode(&png);
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/users/avatar",
        &body(json!({ "addr": "127.0.0.1", "user_id": 268435457u32, "image_base64": b64, "name": "Alice" })),
    )
    .await;
    assert_eq!(code, 200, "{v}");
    let backup = v["backup"].as_str().unwrap().to_string();
    let made: Vec<_> = v["files"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|n| n.as_str())
        .collect();
    assert_eq!(made, ["avatar64.dds", "picture.png", "version.json"]);
    let new_dds = std::fs::read(prof.join("avatar64.dds")).unwrap();
    assert_eq!(new_dds.len(), old_dds.len());
    assert_eq!(&new_dds[84..88], b"DXT5");
    assert!(prof.join("version.json").exists());
    let kept = dir.0.join("avatar-backups").join("127.0.0.1").join(&backup);
    assert_eq!(std::fs::read(kept.join("avatar64.dds")).unwrap(), old_dds);

    let (_, v) = req(
        a,
        "GET",
        "/api/ps4/users/avatar/backups?addr=127.0.0.1",
        b"",
    )
    .await;
    assert_eq!(v["backups"][0]["name"], backup.as_str(), "{v}");

    // Undo: the old files back, the new one (version.json) removed.
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/users/avatar/restore",
        &body(json!({ "addr": "127.0.0.1", "backup": backup })),
    )
    .await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(std::fs::read(prof.join("avatar64.dds")).unwrap(), old_dds);
    assert_eq!(std::fs::read(prof.join("picture.png")).unwrap(), b"old png");
    assert!(!prof.join("version.json").exists());
    let (code, _) = req(
        a,
        "POST",
        "/api/ps4/users/avatar/restore",
        br#"{"addr":"127.0.0.1","backup":"../x"}"#,
    )
    .await;
    assert_eq!(code, 400);

    // A photo of a few MB, as a phone takes one: more than a request usually holds.
    let mut big = png.clone();
    big.resize(3 << 20, 0);
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/users/avatar",
        &body(json!({ "addr": "127.0.0.1", "user_id": 268435457u32, "image_base64": base64::engine::general_purpose::STANDARD.encode(&big) })),
    )
    .await;
    assert_eq!(code, 200, "{v}");

    // A .dds this does not know: nothing changed.
    std::fs::write(prof.join("avatar128.dds"), b"odd").unwrap();
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/users/avatar",
        &body(json!({ "addr": "127.0.0.1", "user_id": 268435457u32, "image_base64": base64::engine::general_purpose::STANDARD.encode(&png) })),
    )
    .await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (409, Some("unknown_format")),
        "{v}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn snapshots_are_made_listed_put_back_and_deleted() {
    let node = TestNode::start().await;
    node.put("/data/GoldHEN/cheats/a.json", b"{}".to_vec());
    let a = start(state(Some(node.client.clone()))).await;
    let post = |path: &'static str, v: serde_json::Value| async move {
        let body = v.to_string();
        req(a, "POST", path, body.as_bytes()).await
    };
    let (code, v) = post(
        "/api/ps4/backup/snapshot",
        json!({"addr": "127.0.0.1", "tag": "cheats", "path": "/data/GoldHEN/cheats/"}),
    )
    .await;
    assert_eq!((code, v["files"].as_u64()), (200, Some(3)), "{v}");
    let ts = v["timestamp"].as_i64().unwrap();
    let (code, v) = req(a, "GET", "/api/ps4/backup/list?addr=127.0.0.1", b"").await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["snapshots"][0]["tag"], "cheats", "{v}");

    // A path no restore may write, a bad name, and one that is not there.
    for (tag, path, want) in [
        ("t", "/data/ps4upload/ava", 403),
        ("t", "/system/x", 403),
        ("t", "/data", 403),
        ("../t", "/data/GoldHEN", 400),
        ("t", "/data/gone", 404),
    ] {
        let (code, v) = post(
            "/api/ps4/backup/snapshot",
            json!({"addr": "127.0.0.1", "tag": tag, "path": path}),
        )
        .await;
        assert_eq!(code, want, "{tag} {path}: {v}");
    }

    // What could not be put back is said.
    let one = json!({"addr": "127.0.0.1", "tag": "cheats", "timestamp": ts});
    let (code, v) = post("/api/ps4/backup/restore", one.clone()).await;
    assert_eq!(
        (code, v["files"].as_u64(), v["failed"].as_u64()),
        (200, Some(2), Some(1)),
        "{v}"
    );
    let (code, _) = post("/api/ps4/backup/delete", one.clone()).await;
    assert_eq!(code, 200);
    let (code, _) = post("/api/ps4/backup/delete", one.clone()).await;
    assert_eq!(code, 404);
    let (code, v) = post("/api/ps4/backup/restore", one).await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (404, Some("not_found")),
        "{v}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn packages_on_the_ps4_are_listed_with_what_is_in_them() {
    use crate::library::fixture;
    let node = TestNode::start().await;
    let pkg = || fixture::bytes(&fixture::Pkg::default());
    node.put("/mnt/usb0/games/re2.pkg", pkg());
    node.put("/mnt/usb0/broken.pkg", b"not a package".to_vec());
    // An installed game on an extended-storage drive is not a copy to install or delete.
    node.put("/mnt/ext0/user/app/CUSA00001/app.pkg", pkg());
    node.put("/data/pkg/copy.pkg", pkg());
    node.put("/data/ps4upload/x.pkg", pkg());
    let a = start(state(Some(node.client.clone()))).await;
    let (code, v) = req(a, "GET", "/api/ps4/packages?addr=127.0.0.1", b"").await;
    assert_eq!(code, 200, "{v}");
    let got: Vec<_> = v["packages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| {
            (
                p["drive"].as_str().unwrap(),
                p["path"].as_str().unwrap(),
                p["title_id"].as_str().unwrap(),
                p["unread"].is_string(),
            )
        })
        .collect();
    assert_eq!(
        got,
        [
            ("/mnt/usb0", "/mnt/usb0/broken.pkg", "", true),
            ("/mnt/usb0", "/mnt/usb0/games/re2.pkg", "CUSA33878", false),
            ("/data", "/data/pkg/copy.pkg", "CUSA33878", false),
        ],
        "{v}"
    );
    assert_eq!(v["truncated"], false);
}

/// A package in parts is one package: listed as its first file, with the others named.
#[tokio::test(flavor = "multi_thread")]
async fn a_package_in_parts_on_the_ps4_is_listed_once() {
    use crate::library::fixture;
    let node = TestNode::start().await;
    let whole = fixture::bytes(&fixture::Pkg::default());
    let cut = whole.len() - 40;
    node.put("/mnt/usb0/a/Game_0.pkg", whole[..cut].to_vec());
    node.put("/mnt/usb0/a/Game_1.pkg", whole[cut..].to_vec());
    // A whole package that only looks like the next part.
    node.put("/mnt/usb0/a/Game_2.pkg", whole.clone());
    node.put("/mnt/usb0/b/Game.pkg", whole[..cut].to_vec());
    node.put("/mnt/usb0/b/Game.pkg.0", whole[cut..].to_vec());
    node.put("/mnt/usb0/d/Game.pkg.001", whole[..cut].to_vec());
    node.put("/mnt/usb0/d/Game.pkg.002", whole[cut..].to_vec());
    // One of its parts is not there: cut off, as before.
    node.put("/mnt/usb0/c/Game_0.pkg", whole[..cut].to_vec());
    let a = start(state(Some(node.client.clone()))).await;
    let (code, v) = req(a, "GET", "/api/ps4/packages?addr=127.0.0.1", b"").await;
    assert_eq!(code, 200, "{v}");
    let got: Vec<_> = v["packages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| {
            (
                p["path"].as_str().unwrap(),
                p["size"].as_u64().unwrap() as usize,
                p["incomplete"].as_bool().unwrap(),
                p["parts"].clone(),
            )
        })
        .collect();
    let none = serde_json::Value::Null;
    assert_eq!(
        got,
        [
            (
                "/mnt/usb0/a/Game_0.pkg",
                whole.len(),
                false,
                json!(["/mnt/usb0/a/Game_0.pkg", "/mnt/usb0/a/Game_1.pkg"])
            ),
            ("/mnt/usb0/a/Game_2.pkg", whole.len(), false, none.clone()),
            (
                "/mnt/usb0/b/Game.pkg",
                whole.len(),
                false,
                json!(["/mnt/usb0/b/Game.pkg", "/mnt/usb0/b/Game.pkg.0"])
            ),
            ("/mnt/usb0/c/Game_0.pkg", cut, true, none),
            (
                "/mnt/usb0/d/Game.pkg.001",
                whole.len(),
                false,
                json!(["/mnt/usb0/d/Game.pkg.001", "/mnt/usb0/d/Game.pkg.002"])
            ),
        ],
        "{v}"
    );
}
