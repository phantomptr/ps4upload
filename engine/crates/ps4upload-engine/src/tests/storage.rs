//! Screenshots and clips, disk usage and cleanup, against the stand-in helper.

use super::*;

#[tokio::test(flavor = "multi_thread")]
async fn captures_are_listed_read_and_kept_for_thumbnails() {
    let node = TestNode::start().await;
    node.put("/user/av_contents/photo/Game One/a.jpg", data(70_000));
    node.put("/user/av_contents/photo/Game One/notes.txt", b"x".to_vec());
    node.put("/user/av_contents/video/Game One/clip.mp4", data(1000));
    node.put("/mnt/usb0/PS4/SHARE/Screenshots/Game Two/b.png", data(10));
    let dir = TempDir::new("captures");
    let mut st = state(Some(node.client.clone()));
    st.data_dir = Some(dir.0.clone());
    let a = start(st).await;

    let (code, v) = req(a, "GET", "/api/ps4/captures?addr=127.0.0.1", b"").await;
    assert_eq!(code, 200, "{v}");
    let items = v["items"].as_array().unwrap();
    assert_eq!(items.len(), 3, "{v}");
    let find = |name: &str| items.iter().find(|i| i["name"] == name).unwrap().clone();
    let a_jpg = find("a.jpg");
    assert_eq!(
        (
            a_jpg["kind"].as_str(),
            a_jpg["game"].as_str(),
            a_jpg["location"].as_str(),
            a_jpg["deletable"].as_bool(),
            a_jpg["size"].as_u64()
        ),
        (
            Some("photo"),
            Some("Game One"),
            Some("internal"),
            Some(false),
            Some(70_000)
        )
    );
    assert_eq!(find("clip.mp4")["kind"], "video");
    let b = find("b.png");
    assert_eq!(
        (b["location"].as_str(), b["deletable"].as_bool()),
        (Some("usb"), Some(true))
    );
    assert_eq!(v["truncated"], false);

    // The bytes, as a download.
    let (code, head, bytes) = raw(
        a,
        "GET",
        "/api/ps4/captures/file?addr=127.0.0.1&path=/user/av_contents/photo/Game%20One/a.jpg&download=1",
        b"",
    )
    .await;
    assert_eq!(code, 200, "{head}");
    assert!(head.contains("content-type: image/jpeg"), "{head}");
    assert!(head.contains("attachment; filename=\"a.jpg\""), "{head}");
    assert_eq!(bytes, data(70_000));

    // A thumbnail: the picture, kept on this computer.
    let thumb =
        "/api/ps4/captures/thumb?addr=127.0.0.1&path=/user/av_contents/photo/Game%20One/a.jpg";
    let (code, head, bytes) = raw(a, "GET", thumb, b"").await;
    assert_eq!(code, 200, "{head}");
    assert_eq!(bytes, data(70_000));
    let kept: Vec<_> = std::fs::read_dir(dir.0.join("capture-thumbs"))
        .unwrap()
        .flatten()
        .collect();
    assert_eq!(kept.len(), 1);
    std::fs::write(kept[0].path(), b"cached").unwrap();
    let (_, _, bytes) = raw(a, "GET", thumb, b"").await;
    assert_eq!(bytes, b"cached");

    // Only captures, only from the capture folders.
    for bad in [
        "/api/ps4/captures/file?addr=127.0.0.1&path=/user/av_contents/photo/Game%20One/notes.txt",
        "/api/ps4/captures/file?addr=127.0.0.1&path=/data/ps4upload/ava/identity",
        "/api/ps4/captures/file?addr=127.0.0.1&path=/user/av_contents/photo/../../../data/a.jpg",
        "/api/ps4/captures/thumb?addr=127.0.0.1&path=/user/av_contents/video/Game%20One/clip.mp4",
    ] {
        let (code, v) = req(a, "GET", bad, b"").await;
        assert_eq!(
            (code, v["reason"].as_str()),
            (400, Some("bad_request")),
            "{bad}"
        );
    }
    let (code, _) = req(a, "GET", "/api/ps4/captures", b"").await;
    assert_eq!(code, 400);
}

#[tokio::test(flavor = "multi_thread")]
async fn no_captures_is_an_empty_list() {
    let node = TestNode::start().await;
    let a = start(state(Some(node.client.clone()))).await;
    let (code, v) = req(a, "GET", "/api/ps4/captures?addr=127.0.0.1", b"").await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["items"], json!([]));
}

/// Polls a scan's status route until it is no longer running.
async fn scan_done(a: SocketAddr, route: &str, id: &str) -> serde_json::Value {
    for _ in 0..400 {
        let (code, v) = req(a, "GET", &format!("{route}/{id}"), b"").await;
        assert_eq!(code, 200, "{v}");
        if v["state"] != "running" {
            return v;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("scan {id} never ended");
}

#[tokio::test(flavor = "multi_thread")]
async fn disk_usage_sizes_a_folder_largest_first() {
    let node = TestNode::start().await;
    node.put("/data/games/big.pkg", data(50_000));
    node.put("/data/games/small.bin", data(10));
    node.put("/data/homebrew/a/b/c.elf", data(3_000));
    node.put("/data/top.txt", data(5));
    node.put("/data/ps4upload/ava/identity", data(64));
    // A link to another folder is not followed (it would count it twice, or loop).
    std::os::unix::fs::symlink(
        node.local_path("/data/games"),
        node.local_path("/data/link-to-games"),
    )
    .unwrap();
    let a = start(state(Some(node.client.clone()))).await;

    let start_body = body(json!({"addr": "127.0.0.1", "path": "/data/"}));
    let (code, v) = req(a, "POST", "/api/ps4/disk-usage", &start_body).await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["path"], "/data");
    let id = v["id"].as_str().unwrap().to_string();
    let v = scan_done(a, "/api/ps4/disk-usage", &id).await;
    assert_eq!(v["state"], "done", "{v}");
    let tree = &v["tree"];
    // The store's file is not counted.
    assert_eq!(tree["bytes"], 53_015, "{tree}");
    assert_eq!(tree["files"], 4);
    let names: Vec<&str> = tree["children"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["games", "homebrew", "ps4upload"], "{tree}");
    assert_eq!(tree["children"][0]["top_files"][0]["name"], "big.pkg");
    // The helper's trust store is not entered (noted `system`).
    let store = &tree["children"][2]["children"][0];
    assert_eq!(
        (store["name"].as_str(), store["note"].as_str()),
        (Some("ava"), Some("system"))
    );

    // Unknown ids, bad folders.
    let (code, v) = req(a, "GET", "/api/ps4/disk-usage/nope", b"").await;
    assert_eq!((code, v["reason"].as_str()), (404, Some("not_found")));
    for path in ["data", "/data/../system", "/dev", "/mnt/sandbox"] {
        let (code, v) = req(
            a,
            "POST",
            "/api/ps4/disk-usage",
            &body(json!({"addr": "127.0.0.1", "path": path})),
        )
        .await;
        assert_eq!(code, 400, "{path}: {v}");
    }
    // A folder that is not there: the walk fails in words.
    let (_, v) = req(
        a,
        "POST",
        "/api/ps4/disk-usage",
        &body(json!({"addr": "127.0.0.1", "path": "/nowhere"})),
    )
    .await;
    let v = scan_done(a, "/api/ps4/disk-usage", v["id"].as_str().unwrap()).await;
    assert_eq!(v["state"], "failed", "{v}");
}

#[tokio::test(flavor = "multi_thread")]
async fn one_scan_per_ps4_and_a_cancel_stops_it() {
    let node = TestNode::start().await;
    for i in 0..60 {
        node.put(&format!("/data/many/d{i}/e/f.bin"), data(1));
    }
    let a = start(state(Some(node.client.clone()))).await;
    let (_, v) = req(
        a,
        "POST",
        "/api/ps4/disk-usage",
        &body(json!({"addr": "127.0.0.1", "path": "/data"})),
    )
    .await;
    let id = v["id"].as_str().unwrap().to_string();
    // The same walk again joins it; another folder is refused while it runs.
    let (code, again) = req(
        a,
        "POST",
        "/api/ps4/disk-usage",
        &body(json!({"addr": "127.0.0.1", "path": "/data"})),
    )
    .await;
    if again["state"] == "running" {
        assert_eq!((code, again["id"].as_str()), (200, Some(id.as_str())));
        let (code, busy) = req(
            a,
            "POST",
            "/api/ps4/disk-usage",
            &body(json!({"addr": "127.0.0.1", "path": "/user"})),
        )
        .await;
        assert_eq!(
            (code, busy["reason"].as_str()),
            (409, Some("busy")),
            "{busy}"
        );
        assert_eq!(busy["id"], id.as_str());
    }
    let (code, v) = req(a, "POST", &format!("/api/ps4/disk-usage/{id}/cancel"), b"").await;
    assert_eq!(code, 200, "{v}");
    let v = scan_done(a, "/api/ps4/disk-usage", &id).await;
    // Cancelled, unless it was already done: either way it ended with a tree.
    assert!(v["state"] == "cancelled" || v["state"] == "done", "{v}");
    assert!(v["tree"].is_object(), "{v}");
}
