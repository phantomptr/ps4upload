//! Alerts through the API: their addresses and tokens are in no answer, log, backup or report,
//! and an agent cannot change them.

use super::*;

const HOOK: &str = "https://discord.com/api/webhooks/123/hook-s3cret";
const TOKEN: &str = "tok-s3cret-0123456789";

fn call(id: u32, method: &str, path: &str, b: serde_json::Value) -> Vec<u8> {
    json!({"jsonrpc": "2.0", "id": id, "method": "tools/call", "params": {
        "name": "api_request", "arguments": {"method": method, "path": path, "body": b}}})
    .to_string()
    .into_bytes()
}

#[tokio::test(flavor = "multi_thread")]
async fn an_alerts_secrets_are_in_no_answer_log_backup_or_report() {
    let dir = TempDir::new("alerts-secrets");
    crate::logs::init(Some(&dir.0));
    // A service that says no, so that there is something to log.
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    std::thread::spawn(move || {
        use std::io::Write;
        for c in l.incoming() {
            let mut c = c.unwrap();
            let _ = c.read(&mut [0u8; 4096]);
            let _ =
                c.write_all(b"HTTP/1.1 403 X\r\ncontent-length: 0\r\nconnection: close\r\n\r\n");
        }
    });
    let mut st = state(None);
    st.data_dir = Some(dir.0.clone());
    st.report_dir = Some(dir.0.clone());
    st.alerts = Arc::new(crate::alerts::Alerts::load(Some(&dir.0)));
    let a = start(st.clone()).await;
    let mut said = String::new();
    let topic = format!("{base}/topic-s3cret");
    let mut ids = Vec::new();
    for b in [
        json!({"kind": "discord", "url": HOOK}),
        json!({"kind": "ntfy", "url": topic, "token": TOKEN}),
    ] {
        let (code, v) = req(a, "POST", "/api/alerts", &body(b)).await;
        assert_eq!(code, 200, "{v}");
        ids.push(v["id"].as_str().unwrap().to_string());
        said += &v.to_string();
    }
    let test = format!("/api/alerts/{}/test", ids[1]);
    let (code, v) = req(a, "POST", &test, b"").await;
    assert_eq!((code, v["code"].as_str()), (502, Some("not_sent")), "{v}");
    said += &v.to_string();
    // And one that is really told, and refused.
    st.alerts
        .tell(crate::alerts::What::InstallDone, "192.0.2.5", "Game", "");
    tokio::time::sleep(Duration::from_millis(500)).await;
    for path in [
        "/api/alerts",
        "/api/settings",
        "/api/settings/backup",
        "/api/settings-backup",
        "/api/logs/recent",
        "/api/audit",
        "/api/event-journal",
        "/api/ops",
    ] {
        let (code, v) = req(a, "GET", path, b"").await;
        assert_eq!(code, 200, "{path}");
        said += &v.to_string();
    }
    let (_, v) = req(
        a,
        "POST",
        "/mcp",
        &call(1, "GET", "/api/alerts", json!(null)),
    )
    .await;
    assert!(v.to_string().contains(&ids[0]), "an agent may look: {v}");
    said += &v.to_string();
    assert!(!said.contains("s3cret"), "{said}");
    assert!(
        said.contains("not sent"),
        "the log says that it did not go: {said}"
    );
    // The bug report, file by file.
    let (code, v) = req(a, "POST", "/api/bugreport", &body(json!({}))).await;
    assert_eq!(code, 200, "{v}");
    let zip = std::fs::read_dir(&dir.0)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|e| e == "zip"))
        .unwrap();
    let mut zip = zip::ZipArchive::new(std::fs::File::open(zip).unwrap()).unwrap();
    for n in 0..zip.len() {
        let mut f = zip.by_index(n).unwrap();
        let name = f.name().unwrap().into_owned();
        assert!(!name.contains("alerts"), "{name}");
        let mut b = Vec::new();
        f.read_to_end(&mut b).unwrap();
        assert!(!String::from_utf8_lossy(&b).contains("s3cret"), "{name}");
    }
    // On the disk, encrypted.
    let kept = std::fs::read_to_string(dir.0.join("alerts.json")).unwrap();
    assert!(!kept.contains("s3cret"), "{kept}");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_cannot_change_where_alerts_go() {
    let dir = TempDir::new("alerts-agent");
    let mut st = state(None);
    st.data_dir = Some(dir.0.clone());
    st.alerts = Arc::new(crate::alerts::Alerts::load(Some(&dir.0)));
    let a = start(st).await;
    let new = json!({"kind": "webhook", "url": "http://127.0.0.1:9/x"});
    let (_, v) = req(a, "POST", "/api/alerts", &body(new.clone())).await;
    let id = v["id"].as_str().unwrap().to_string();
    for (n, (method, path)) in [
        ("POST", "/api/alerts".to_string()),
        ("POST", format!("/api//Alerts/{id}")),
        ("POST", format!("/api/alerts/{id}/test")),
        ("DELETE", format!("/api/%61lerts/{id}")),
    ]
    .into_iter()
    .enumerate()
    {
        let c = call(n as u32, method, &path, new.clone());
        let (_, v) = req(a, "POST", "/mcp", &c).await;
        assert_eq!(v["result"]["isError"], true, "{method} {path}: {v}");
        assert!(v.to_string().contains("Settings › Notifications"), "{v}");
    }
    let (_, v) = req(a, "GET", "/api/alerts", b"").await;
    assert_eq!(v["targets"].as_array().unwrap().len(), 1, "{v}");
}

/// Keeps what is posted to it: its address, and what came.
fn hook() -> (String, std::sync::mpsc::Receiver<String>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/hook", l.local_addr().unwrap());
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        use std::io::Write;
        for c in l.incoming() {
            let mut c = c.unwrap();
            c.set_read_timeout(Some(Duration::from_millis(300)))
                .unwrap();
            let mut all = Vec::new();
            let _ = c.read_to_end(&mut all);
            let _ =
                c.write_all(b"HTTP/1.1 200 X\r\ncontent-length: 0\r\nconnection: close\r\n\r\n");
            let _ = tx.send(String::from_utf8_lossy(&all).into_owned());
        }
    });
    (url, rx)
}

/// What the scheduler calls when a run is over.
#[tokio::test(flavor = "multi_thread")]
async fn a_scheduled_task_that_ends_is_told_in_its_own_words() {
    let dir = TempDir::new("alerts-task");
    let (url, rx) = hook();
    let mut st = state(None);
    st.alerts = Arc::new(crate::alerts::Alerts::load(Some(&dir.0)));
    let new = serde_json::from_value(json!({"kind": "webhook", "url": url,
        "events": ["backup_failed", "automation_done", "automation_failed", "reminder"]}));
    st.alerts.put(None, &new.unwrap()).unwrap();
    let ps4 = Some("192.0.2.5");
    crate::alerts::task_ended(
        &st,
        "save_backup",
        "Nightly",
        ps4,
        true,
        "games backed up: 2",
    );
    crate::alerts::task_ended(&st, "reminder", "Water the plants", None, true, "x");
    let busy = "the PS4 was busy (upload), so it was left on";
    crate::alerts::task_ended(&st, "rest", "Good night", ps4, false, busy);
    let mut got: Vec<String> = (0..2)
        .map(|_| rx.recv_timeout(Duration::from_secs(10)).unwrap())
        .collect();
    got.sort_by_key(|g| g.contains("reminder"));
    assert!(
        got[0].contains(&format!("Good night stopped on the PS4. {busy}")),
        "{got:?}"
    );
    assert!(got[1].contains(r#""text":"Water the plants""#), "{got:?}");
    assert!(rx.recv_timeout(Duration::from_millis(800)).is_err());
}

/// The whole way: an install ends, and the person's own server hears of it once.
#[tokio::test(flavor = "multi_thread")]
async fn an_install_that_ends_is_told_once() {
    let dir = TempDir::new("alerts-install");
    let (url, rx) = hook();
    let mut st = state(None);
    st.alerts = Arc::new(crate::alerts::Alerts::load(Some(&dir.0)));
    let a = start(st.clone()).await;
    let new = json!({"kind": "webhook", "url": url, "events": ["install_done"]});
    let (code, v) = req(a, "POST", "/api/alerts", &body(new)).await;
    assert_eq!(code, 200, "{v}");
    let mut seen = alert_watch::Ends::default();
    let now = std::time::Instant::now();
    alert_watch::look_once(&st, &mut seen, now);
    let run = crate::install_runs::RunHandle::begin(&st, "192.0.2.5", "stream", "/pc/Game.pkg");
    alert_watch::look_once(&st, &mut seen, now);
    run.finish("installed");
    for _ in 0..5 {
        alert_watch::look_once(&st, &mut seen, now);
    }
    let got = rx.recv_timeout(Duration::from_secs(10)).unwrap();
    assert!(got.contains(r#""event":"install_done""#), "{got}");
    assert!(got.contains("Game.pkg is installed on the PS4."), "{got}");
    assert!(!got.contains("192.0.2.5") && !got.contains("/pc/"), "{got}");
    assert!(rx.recv_timeout(Duration::from_millis(800)).is_err(), "once");
}
