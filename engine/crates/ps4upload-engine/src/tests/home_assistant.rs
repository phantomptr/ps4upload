//! Home Assistant through the API, with a broker of our own: it hears of a PS4, its password is
//! nowhere else, and it may do nothing until the person allows it.

use super::*;

fn call(method: &str, b: serde_json::Value) -> Vec<u8> {
    json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {
        "name": "api_request",
        "arguments": {"method": method, "path": "/api/home-assistant", "body": b}}})
    .to_string()
    .into_bytes()
}

/// Takes one connection, says yes, and keeps what it hears; `press` is sent once a PS4 was told.
fn broker(l: TcpListener, press: &'static str) -> Arc<std::sync::Mutex<Vec<u8>>> {
    use std::io::Write;
    let heard: Arc<std::sync::Mutex<Vec<u8>>> = Arc::default();
    let h = heard.clone();
    std::thread::spawn(move || {
        for c in l.incoming() {
            let mut c = c.unwrap();
            let mut buf = [0u8; 8192];
            let mut pressed = false;
            let mut greeted = false;
            while let Ok(n) = c.read(&mut buf) {
                if n == 0 {
                    break;
                }
                h.lock().unwrap().extend(&buf[..n]);
                if !greeted {
                    let _ = c.write_all(&[0x20, 2, 0, 0]);
                    greeted = true;
                }
                let told = String::from_utf8_lossy(&h.lock().unwrap()).contains("/state{");
                if told && !pressed {
                    pressed = true;
                    let topic = b"ps4upload/ps4_aabbccddeeff/command";
                    let mut p = vec![0x30, (2 + topic.len() + press.len()) as u8, 0];
                    p.push(topic.len() as u8);
                    p.extend(topic);
                    p.extend(press.as_bytes());
                    let _ = c.write_all(&p);
                }
            }
        }
    });
    heard
}

async fn heard(b: &Arc<std::sync::Mutex<Vec<u8>>>, what: &str) -> String {
    for _ in 0..200 {
        let text = String::from_utf8_lossy(&b.lock().unwrap()).into_owned();
        if text.contains(what) {
            return text;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("not heard: {what}");
}

#[tokio::test(flavor = "multi_thread")]
async fn home_assistant_hears_of_a_ps4_and_does_nothing_it_was_not_allowed() {
    let dir = TempDir::new("ha-route");
    crate::logs::init(Some(&dir.0));
    let node = TestNode::start().await;
    // A helper that says what it does and who uses the PS4: nothing, nobody.
    node.with_devices(None);
    node.set_activity(serde_json::json!([]));
    node.set_busy(serde_json::json!({"uploads": 0, "install": 0, "extract": 0, "saves": 0}));
    let mut st = state(Some(node.client.clone()));
    st.data_dir = Some(dir.0.clone());
    st.report_dir = Some(dir.0.clone());
    st.home_assistant = Arc::new(crate::home_assistant::HomeAssistant::load(Some(&dir.0)));
    st.looks = Arc::new(console_look::Looks::asking(Arc::new(|_| {
        Some(ps4upload_core::ddp::DdpStatus {
            code: 200,
            host_id: "AABBCCDDEEFF".into(),
            host_name: "Den".into(),
            system_version: "09008031".into(),
            ..Default::default()
        })
    })));
    let a = start(st.clone()).await;
    let ps4s = json!({"base_rev": 0, "consoles": [{"addr": "127.0.0.1", "name": "Living room"}]});
    let (code, v) = req(a, "PUT", "/api/consoles/shared", &body(ps4s)).await;
    assert_eq!(code, 200, "{v}");
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let b = broker(l, "rest");
    // An agent cannot set it up.
    let new = json!({"enabled": true, "host": "127.0.0.1", "port": port, "user": "ha",
                     "password": "mqtt-s3cret"});
    let (_, v) = req(a, "POST", "/mcp", &call("PUT", new.clone())).await;
    assert_eq!(v["result"]["isError"], true, "{v}");
    assert!(v.to_string().contains("Settings › Home Assistant"), "{v}");
    let (code, v) = req(a, "PUT", "/api/home-assistant", &body(new)).await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(
        (&v["has_password"], &v["control"]),
        (&json!(true), &json!(false))
    );
    let mut said = v.to_string();
    let text = heard(&b, "/state{").await;
    assert!(text.contains("Living room") && text.contains("mqtt-s3cret"));
    assert!(text.contains(r#""state":"on""#), "{text}");
    assert!(!text.contains("ps4upload/+/command"), "it does not listen");
    // The press it sent all the same came to nothing.
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let (_, log) = req(a, "GET", "/api/audit", b"").await;
    assert!(!log.to_string().contains("/api/ps4/power"), "{log}");
    said += &log.to_string();
    for path in [
        "/api/home-assistant",
        "/api/settings",
        "/api/settings/backup",
        "/api/settings-backup",
        "/api/logs/recent",
        "/api/event-journal",
    ] {
        let (code, v) = req(a, "GET", path, b"").await;
        assert_eq!(code, 200, "{path}");
        said += &v.to_string();
    }
    let (_, v) = req(a, "POST", "/mcp", &call("GET", json!(null))).await;
    assert!(v.to_string().contains("has_password"), "it may look: {v}");
    said += &v.to_string();
    assert!(!said.contains("s3cret"), "{said}");
    // Allowed: the same press puts the PS4, which nobody uses, in rest mode.
    let (_, v) = req(
        a,
        "PUT",
        "/api/home-assistant",
        &body(json!({"control": true})),
    )
    .await;
    assert_eq!(v["control"], true);
    for _ in 0..200 {
        let (_, log) = req(a, "GET", "/api/audit", b"").await;
        let rest = log["entries"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["path"] == "/api/ps4/power")
            .cloned();
        if let Some(e) = rest {
            assert_eq!(e["via"], "home_assistant");
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("the PS4 was not put in rest mode");
}
