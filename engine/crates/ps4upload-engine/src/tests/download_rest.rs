//! A download that broke off goes on where it stopped, and never mixes two files.

use super::*;

const FILE: &str = "/api/ps4/fs/download?addr=127.0.0.1&path=/data/a.bin";

fn header<'a>(head: &'a str, name: &str) -> Option<&'a str> {
    let line = |l: &'a str| l.split_once(": ").filter(|(n, _)| *n == name);
    head.lines().find_map(line).map(|(_, v)| v)
}

#[tokio::test(flavor = "multi_thread")]
async fn the_rest_of_a_file_is_sent_while_it_is_the_same_file() {
    let node = TestNode::start().await;
    node.put("/data/a.bin", data(700_000));
    let a = start(state(Some(node.client.clone()))).await;
    let get = |more: String| async move { raw_with(a, "GET", FILE, &more, b"").await };

    let (code, head, bytes) = get(String::new()).await;
    assert_eq!((code, bytes.len()), (200, 700_000), "{head}");
    assert_eq!(header(&head, "accept-ranges"), Some("bytes"), "{head}");
    let mark = header(&head, "etag").expect("a mark").to_string();

    // Its rest, over more than one read, and one piece out of the middle.
    for (range, from, to) in [
        ("100000-", 100_000, 700_000),
        ("699999-", 699_999, 700_000),
        ("10-19", 10, 20),
    ] {
        let (code, head, bytes) =
            get(format!("Range: bytes={range}\r\nIf-Range: {mark}\r\n")).await;
        assert_eq!(code, 206, "{head}");
        let said = format!("bytes {from}-{}/700000", to - 1);
        assert_eq!(header(&head, "content-range"), Some(said.as_str()));
        let length = (to - from).to_string();
        assert_eq!(header(&head, "content-length"), Some(length.as_str()));
        assert!(bytes == data(700_000)[from..to], "{range}");
    }
    let (code, head, _) = get("Range: bytes=700000-\r\n".into()).await;
    assert_eq!(code, 416, "{head}");
    assert_eq!(header(&head, "content-range"), Some("bytes */700000"));

    // Another file of the same size: all of it, whatever was asked for.
    let new: Vec<u8> = data(700_000).iter().map(|b| b ^ 0xFF).collect();
    node.put("/data/a.bin", new.clone());
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(60);
    let on_disk = std::fs::File::options()
        .write(true)
        .open(node.local_path("/data/a.bin"))
        .unwrap();
    on_disk.set_modified(later).unwrap();
    let (code, head, bytes) = get(format!("Range: bytes=100000-\r\nIf-Range: {mark}\r\n")).await;
    assert_eq!(code, 200, "{head}");
    assert_ne!(header(&head, "etag"), Some(mark.as_str()));
    assert!(bytes == new);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_empty_file_and_a_folder_have_no_rest() {
    let node = TestNode::start().await;
    node.put("/data/a.bin", Vec::new());
    node.put("/data/x/b.bin", data(10));
    let a = start(state(Some(node.client.clone()))).await;
    let (code, head, bytes) = raw_with(a, "GET", FILE, "Range: bytes=0-\r\n", b"").await;
    assert_eq!((code, bytes.len()), (200, 0), "{head}");
    let zip = "/api/ps4/fs/download?addr=127.0.0.1&path=/data/x";
    let (code, head, _) = raw_with(a, "GET", zip, "Range: bytes=5-\r\n", b"").await;
    assert_eq!((code, header(&head, "etag")), (200, None), "{head}");
}

/// The app's pages may ask for the rest from another origin, and read what marks the file.
#[tokio::test(flavor = "multi_thread")]
async fn the_app_may_ask_for_the_rest() {
    let node = TestNode::start().await;
    node.put("/data/a.bin", data(10));
    let a = start(state(Some(node.client.clone()))).await;
    let ask = "Origin: tauri://localhost\r\nAccess-Control-Request-Method: GET\r\n\
               Access-Control-Request-Headers: if-range,range\r\n";
    let (_, head, _) = raw_with(a, "OPTIONS", FILE, ask, b"").await;
    let allowed = header(&head, "access-control-allow-headers").unwrap_or_default();
    assert!(allowed.contains("if-range"), "{head}");
    let (_, head, _) = raw_with(a, "GET", FILE, "Origin: tauri://localhost\r\n", b"").await;
    let shown = header(&head, "access-control-expose-headers").unwrap_or_default();
    assert!(
        shown.contains("etag") && shown.contains("content-range"),
        "{head}"
    );
}

/// The last question of a download, whether it is still the same file, waits for a PS4 that is not
/// heard for a moment: all of the file was there already.
#[tokio::test(flavor = "multi_thread")]
async fn a_break_at_the_very_end_does_not_stop_it() {
    use ps4upload_ava1::gen;
    let node = TestNode::start().await;
    node.put("/data/a.bin", data(5000));
    let (c, addr) = (&node.client, "127.0.0.1");
    let is = c.fs_stat(addr, "/data/a.bin").await.unwrap();
    let began = crate::folder_zip::Began::new((is.size, is.mtime), 0, &data(5000));
    node.refuse(gen::METHOD_FS_STAT, 2, gen::ERR_BUSY);
    let read = crate::folder_zip::read_on(c, addr, "/data/a.bin", 0, 5000, 0, &began).await;
    assert!(read.unwrap().data == data(5000));
}
