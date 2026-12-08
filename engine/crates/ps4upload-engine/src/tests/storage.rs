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
