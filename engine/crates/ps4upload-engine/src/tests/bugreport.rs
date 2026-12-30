//! What a bug report takes along besides the usual logs.

use super::*;

/// The event journal, and the PS4's files that hold what came before: each was asked for by hand
/// when a report did not say enough.
#[tokio::test(flavor = "multi_thread")]
async fn a_report_holds_the_journal_and_the_ps4s_older_logs() {
    let node = TestNode::start().await;
    for (path, text) in [
        ("/data/ps4upload/ava1_events.log.old", "job from 10.0.0.7"),
        ("/data/ps4upload_startup.log", "no folder, 10.0.0.7"),
        ("/data/ps4upload-minion/log.txt", "page from 10.0.0.7"),
    ] {
        node.put(path, format!("{text}\n").into_bytes());
    }
    let mut st = state(Some(node.client.clone()));
    st.report_dir = Some(node.scratch().join("reports"));
    let data = node.scratch().join("report-data");
    let mut journal = crate::event_journal::Journal::open(
        data.join(crate::event_journal::DIR),
        crate::event_journal::MAX_TOTAL,
        crate::event_journal::MAX_AGE_MS,
    );
    journal.write(&crate::event_journal::JournalLine::new(
        "transfers",
        "error",
        "transfer_failed",
        Some("10.0.0.7"),
        "/home/bob/game.pkg stopped",
    ));
    st.data_dir = Some(data);
    let a = start(st).await;
    let b = body(json!({"addr": "127.0.0.1"}));
    let (code, v) = req(a, "POST", "/api/bugreport", &b).await;
    assert_eq!(code, 200, "{v}");
    let zip = std::fs::File::open(v["path"].as_str().unwrap()).unwrap();
    let mut z = zip::ZipArchive::new(zip).unwrap();
    let mut read = |n: &str| {
        let mut s = String::new();
        z.by_name(n).unwrap().read_to_string(&mut s).unwrap();
        s
    };
    for (name, text) in [
        ("console/ava1_events.log.old", "job from <ip-"),
        ("console/startup-fallback.log", "no folder, <ip-"),
        ("console/minion.log", "page from <ip-"),
    ] {
        let got = read(name);
        assert!(got.starts_with(text), "{name}: {got}");
    }
    let events = read("logs/events.jsonl");
    assert!(events.contains("transfer_failed"), "{events}");
    assert!(events.contains("~/game.pkg stopped"), "{events}");
    assert!(!events.contains("10.0.0.7") && !events.contains("bob"));
}
