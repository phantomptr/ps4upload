//! Copying from one PS4 to another (console_copy.rs), between two stand-in PS4s: `node` at
//! `127.0.0.1` and `other` at `localhost`.

use super::*;

const A: &str = "127.0.0.1";
const B: &str = "localhost";

fn ask(path: &str, dest: &str, overwrite: bool) -> Vec<u8> {
    body(json!({"addr": A, "path": path, "to": B, "dest": dest, "overwrite": overwrite}))
}

#[tokio::test(flavor = "multi_thread")]
async fn a_folder_is_looked_at_and_then_copied() {
    let node = TestNode::start().await;
    let (other, both) = node.start_second().await;
    let a = start(state(Some(both))).await;
    node.put("/data/Game/eboot.bin", data(400_000));
    node.put("/data/Game/sce_sys/param.sfo", b"sfo".to_vec());
    let url = "/api/ps4/fs/copy-to/check";
    let (code, v) = req(a, "POST", url, &ask("/data/Game/", "/data/there", false)).await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(
        (&v["files"], &v["bytes"], &v["target"]),
        (&json!(2), &json!(400_003), &json!("/data/there/Game"))
    );
    assert_eq!(
        (&v["folder"], &v["exists"], &v["fits"]),
        (&json!(true), &json!(false), &json!(true))
    );
    assert_eq!(other.file("/data/there/Game/eboot.bin"), None, "{v}");

    let url = "/api/ps4/fs/copy-to";
    let (code, v) = req(a, "POST", url, &ask("/data/Game", "/data/there", false)).await;
    assert_eq!(code, 200, "{v}");
    let id = v["id"].as_str().unwrap().to_string();
    let t = wait_for(a, &id, |t| t["state"] == "done").await;
    assert_eq!(
        (&t["from_addr"], &t["addr"], &t["src"], &t["placed"]),
        (
            &json!(A),
            &json!(B),
            &json!("/data/Game"),
            &json!("/data/there/Game")
        )
    );
    assert_eq!(
        (&t["bytes_done"], &t["files_done"]),
        (&json!(400_003), &json!(2))
    );
    assert_eq!(
        other.file("/data/there/Game/eboot.bin"),
        Some(data(400_000))
    );
    // The first PS4's files stay.
    assert!(node.file("/data/Game/eboot.bin").is_some());
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_is_replaced_without_asking() {
    let node = TestNode::start().await;
    let (other, both) = node.start_second().await;
    let a = start(state(Some(both))).await;
    node.put("/data/a.pkg", b"new".to_vec());
    other.put("/data/there/a.pkg", b"old!".to_vec());
    let (_, v) = req(
        a,
        "POST",
        "/api/ps4/fs/copy-to/check",
        &ask("/data/a.pkg", "/data/there", false),
    )
    .await;
    assert_eq!(
        (&v["exists"], &v["replaceable"]),
        (&json!(true), &json!(true)),
        "{v}"
    );
    let url = "/api/ps4/fs/copy-to";
    let (code, v) = req(a, "POST", url, &ask("/data/a.pkg", "/data/there", false)).await;
    assert_eq!((code, v["reason"].as_str()), (409, Some("exists")), "{v}");
    assert_eq!(
        other.file("/data/there/a.pkg").as_deref(),
        Some(&b"old!"[..])
    );
    // Asked for, it is.
    let (code, v) = req(a, "POST", url, &ask("/data/a.pkg", "/data/there", true)).await;
    assert_eq!(code, 200, "{v}");
    let id = v["id"].as_str().unwrap().to_string();
    wait_for(a, &id, |t| t["state"] == "done").await;
    assert_eq!(
        other.file("/data/there/a.pkg").as_deref(),
        Some(&b"new"[..])
    );
    // A file is never copied over a folder, asked for or not.
    other.put("/data/other/a.pkg/x", b"x".to_vec());
    let (code, v) = req(a, "POST", url, &ask("/data/a.pkg", "/data/other", true)).await;
    assert_eq!((code, v["reason"].as_str()), (409, Some("exists")), "{v}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_name_that_appears_while_a_copy_waits_is_not_replaced() {
    let node = TestNode::start().await;
    let (other, both) = node.start_second().await;
    let mut st = state(Some(both));
    st.transfers = Arc::new(transfers::Transfers::new(ps4upload_ava1::Tuning {
        bandwidth_cap: Some(4 << 20),
        backoff: Some(Duration::from_millis(20)),
        ..Default::default()
    }));
    let a = start(st.clone()).await;
    node.put("/data/big.bin", data(8 << 20));
    node.put("/data/small.bin", b"small".to_vec());
    let url = "/api/ps4/fs/copy-to";
    let (_, v) = req(a, "POST", url, &ask("/data/big.bin", "/data/there", false)).await;
    let first = v["id"].as_str().unwrap().to_string();
    let (_, v) = req(
        a,
        "POST",
        url,
        &ask("/data/small.bin", "/data/there", false),
    )
    .await;
    let second = v["id"].as_str().unwrap().to_string();
    // Both PS4s are busy with it.
    assert!(st.transfers.busy_on(A) && st.transfers.busy_on(B));
    other.put("/data/there/small.bin", b"mine".to_vec());
    let t = wait_for(a, &second, |t| t["state"] == "failed").await;
    assert_eq!(t["reason"], "exists", "{t}");
    assert_eq!(
        other.file("/data/there/small.bin").as_deref(),
        Some(&b"mine"[..])
    );
    wait_for(a, &first, |t| t["state"] == "done").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cancelled_copy_goes_on_with_retry() {
    let node = TestNode::start().await;
    let (other, both) = node.start_second().await;
    let mut st = state(Some(both));
    st.transfers = Arc::new(transfers::Transfers::new(ps4upload_ava1::Tuning {
        bandwidth_cap: Some(4 << 20),
        backoff: Some(Duration::from_millis(20)),
        ..Default::default()
    }));
    let a = start(st).await;
    let big = data(12 << 20);
    node.put("/data/Dir/big.bin", big.clone());
    let url = "/api/ps4/fs/copy-to";
    let (_, v) = req(a, "POST", url, &ask("/data/Dir", "/data/there", false)).await;
    let id = v["id"].as_str().unwrap().to_string();
    // Stopped part way. Not on the bytes it shows: those are the ones the receiving PS4 says are
    // on its disk, and it can say so late (once in CI, only when all were there). The cap keeps
    // 12 MiB going for 3 s at least, so a stop 0.3 s after it starts is in time.
    wait_for(a, &id, |t| t["state"] == "running").await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let (code, _) = req(a, "POST", &format!("/api/transfers/{id}/cancel"), b"").await;
    assert_eq!(code, 200);
    wait_for(a, &id, |t| t["state"] == "cancelled").await;
    assert_eq!(other.file("/data/there/Dir/big.bin"), None);
    let (code, _) = req(a, "POST", &format!("/api/transfers/{id}/retry"), b"").await;
    assert_eq!(code, 200);
    wait_for(a, &id, |t| t["state"] == "done").await;
    assert_eq!(other.file("/data/there/Dir/big.bin"), Some(big));
}

#[tokio::test(flavor = "multi_thread")]
async fn it_stays_in_the_writable_folders_and_between_two_ps4s() {
    let node = TestNode::start().await;
    let (_other, both) = node.start_second().await;
    let a = start(state(Some(both))).await;
    node.put("/data/a.bin", b"a".to_vec());
    for (path, dest) in [
        ("/system/common/lib", "/data"),
        ("/data/ps4upload", "/data/x"),
        ("/data/ps4upload/ava/identity", "/data/x"),
        ("/user/home/10c8cf6e/savedata/CUSA00001", "/data"),
        ("/data/a.bin", "/system"),
        ("/data/a.bin", "/data/ps4upload/ava"),
    ] {
        for url in ["/api/ps4/fs/copy-to", "/api/ps4/fs/copy-to/check"] {
            let (code, v) = req(a, "POST", url, &ask(path, dest, true)).await;
            assert_eq!(
                (code, v["reason"].as_str()),
                (403, Some("not_allowed")),
                "{path} {dest}: {v}"
            );
        }
    }
    let same =
        body(json!({"addr": A, "path": "/data/a.bin", "to": "127.0.0.1:9130", "dest": "/data/x"}));
    let (code, _) = req(a, "POST", "/api/ps4/fs/copy-to", &same).await;
    assert_eq!(code, 400);
    let (code, _) = req(
        a,
        "POST",
        "/api/ps4/fs/copy-to",
        &ask("/data/../x", "/data", false),
    )
    .await;
    assert_eq!(code, 400);
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/fs/copy-to",
        &ask("/data/none", "/data/x", false),
    )
    .await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (404, Some("not_found")),
        "{v}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn it_says_which_ps4_does_not_answer() {
    let node = TestNode::start().await;
    let (_other, both) = node.start_second().await;
    let a = start(state(Some(both))).await;
    node.put("/data/a.bin", b"a".to_vec());
    for (from, to, reason) in [
        (A, "no-such-ps4.invalid", "copy_to_gone"),
        ("no-such-ps4.invalid", B, "copy_from_gone"),
    ] {
        let b = body(json!({"addr": from, "path": "/data/a.bin", "to": to, "dest": "/data/x"}));
        let (code, v) = req(a, "POST", "/api/ps4/fs/copy-to", &b).await;
        assert_eq!((code, v["reason"].as_str()), (502, Some(reason)), "{v}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_copy_that_does_not_fit_is_not_started() {
    let node = TestNode::start().await;
    let (other, both) = node.start_second().await;
    let a = start(state(Some(both))).await;
    // The stand-in's drive has 900 MiB to use: a file of 1 GiB with nothing in it.
    let big = node.local_path("/data/huge.bin");
    std::fs::File::create(big)
        .unwrap()
        .set_len(1 << 30)
        .unwrap();
    let (_, v) = req(
        a,
        "POST",
        "/api/ps4/fs/copy-to/check",
        &ask("/data/huge.bin", "/data/there", false),
    )
    .await;
    assert_eq!(v["fits"], json!(false), "{v}");
    let (_, v) = req(
        a,
        "POST",
        "/api/ps4/fs/copy-to",
        &ask("/data/huge.bin", "/data/there", false),
    )
    .await;
    let id = v["id"].as_str().unwrap().to_string();
    let t = wait_for(a, &id, |t| t["state"] == "failed").await;
    assert_eq!(t["reason"], "no_room", "{t}");
    assert!(!other.local_path("/data/there/huge.bin").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn one_ps4_under_two_addresses_is_not_copied_onto_itself() {
    let node = TestNode::start().await;
    // Both addresses reach the one stand-in.
    let a = start(state(Some(node.client.clone()))).await;
    node.put("/data/a.bin", b"mine".to_vec());
    for url in ["/api/ps4/fs/copy-to", "/api/ps4/fs/copy-to/check"] {
        let (code, v) = req(a, "POST", url, &ask("/data/a.bin", "/data", true)).await;
        assert_eq!(
            (code, v["reason"].as_str()),
            (400, Some("bad_request")),
            "{v}"
        );
    }
    assert_eq!(node.file("/data/a.bin").as_deref(), Some(&b"mine"[..]));
}

/// Something put there while a copy was stopped is not replaced when it goes on.
#[tokio::test(flavor = "multi_thread")]
async fn a_name_that_appears_while_a_copy_is_stopped_is_not_replaced() {
    let node = TestNode::start().await;
    let (other, both) = node.start_second().await;
    let mut st = state(Some(both));
    st.transfers = Arc::new(transfers::Transfers::new(ps4upload_ava1::Tuning {
        bandwidth_cap: Some(4 << 20),
        backoff: Some(Duration::from_millis(20)),
        ..Default::default()
    }));
    let a = start(st).await;
    node.put("/data/big.bin", data(12 << 20));
    let url = "/api/ps4/fs/copy-to";
    let (_, v) = req(a, "POST", url, &ask("/data/big.bin", "/data/there", false)).await;
    let id = v["id"].as_str().unwrap().to_string();
    wait_for(a, &id, |t| t["bytes_done"].as_u64().unwrap() >= 1 << 20).await;
    let (code, _) = req(a, "POST", &format!("/api/transfers/{id}/pause"), b"").await;
    assert_eq!(code, 200);
    wait_for(a, &id, |t| t["state"] == "paused").await;
    other.put("/data/there/big.bin", b"mine".to_vec());
    let (code, _) = req(a, "POST", &format!("/api/transfers/{id}/resume"), b"").await;
    assert_eq!(code, 200);
    let t = wait_for(a, &id, |t| t["state"] == "failed" || t["state"] == "done").await;
    assert_eq!(t["reason"], "exists", "{t}");
    assert_eq!(
        other.file("/data/there/big.bin").as_deref(),
        Some(&b"mine"[..])
    );
}
