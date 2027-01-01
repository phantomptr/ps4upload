//! Payloads that wait for an install (payload_wait.rs). Each test has a loopback address of its own:
//! the engine's record of installs is one for all of them. macOS has only 127.0.0.1, so there they
//! end early.

use std::io::Read;
use std::net::TcpListener;
use std::sync::Mutex;

use super::*;
use crate::install_runs::RunHandle;

const ELF: &[u8] = b"\x7FELF a user's payload";
const SEND: &str = "/api/ps4/payloads/send";

struct Here {
    st: AppState,
    a: SocketAddr,
    dir: TempDir,
    addr: &'static str,
    port: u16,
    got: Arc<Mutex<Vec<Vec<u8>>>>,
    path: String,
}

/// An engine, and a loader on `addr` that counts the payloads it got.
async fn here(tag: &str, addr: &'static str, st: AppState) -> Option<Here> {
    let l = TcpListener::bind((addr, 0)).ok()?;
    let port = l.local_addr().unwrap().port();
    let got: Arc<Mutex<Vec<Vec<u8>>>> = Arc::default();
    let into = got.clone();
    std::thread::spawn(move || {
        for c in l.incoming() {
            let mut image = Vec::new();
            let _ = c.unwrap().read_to_end(&mut image);
            into.lock().unwrap().push(image);
        }
    });
    let dir = TempDir::new(tag);
    let path = dir.file("menu.elf", ELF);
    let a = start(st.clone()).await;
    Some(Here {
        st,
        a,
        dir,
        addr,
        port,
        got,
        path,
    })
}

impl Here {
    fn install(&self) -> RunHandle {
        RunHandle::begin(&self.st, self.addr, "computer", "/pc/game.pkg")
    }

    async fn ask(&self, more: serde_json::Value) -> (u16, serde_json::Value) {
        let mut b = json!({ "addr": self.addr, "path": self.path, "port": self.port,
            "wait_for_install": true });
        for (k, v) in more.as_object().unwrap() {
            b[k] = v.clone();
        }
        req(self.a, "POST", SEND, &body(b)).await
    }

    /// Asks for one that is taken; its id.
    async fn wait(&self, more: serde_json::Value) -> String {
        let (code, v) = self.ask(more).await;
        assert_eq!((code, &v["sent"]), (202, &json!(false)), "{v}");
        assert_eq!(v["job"]["state"], "waiting");
        v["job_id"].as_str().unwrap().to_string()
    }

    async fn job(&self, id: &str) -> serde_json::Value {
        let way = format!("/api/ps4/payloads/waiting/{id}");
        req(self.a, "GET", &way, b"").await.1["job"].clone()
    }

    async fn until(&self, id: &str, key: &str, want: &str) -> serde_json::Value {
        for _ in 0..800 {
            let j = self.job(id).await;
            if j[key] == want {
                return j;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("never {want}: {}", self.job(id).await);
    }

    fn sent(&self) -> Vec<Vec<u8>> {
        self.got.lock().unwrap().clone()
    }
}

/// Long enough for many looks of a waiting job.
async fn a_while() {
    tokio::time::sleep(Duration::from_millis(250)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn it_goes_once_when_the_install_is_over_however_it_ended() {
    let Some(h) = here("pw-once", "127.0.15.1", state(None)).await else {
        return;
    };
    for failed in [false, true] {
        let before = h.sent().len();
        let install = h.install();
        let id = h.wait(json!({})).await;
        a_while().await;
        let j = h.job(&id).await;
        assert_eq!(
            (&j["state"], &j["waiting_for"]),
            (&json!("waiting"), &json!("install")),
            "{j}"
        );
        assert_eq!(j["payload"], "menu.elf");
        assert_eq!(h.sent().len(), before);
        // The computer stays awake for it, as long as the install runs.
        assert!(crate::keep_awake::busy(&h.st));
        assert!(crate::background::jobs(&h.st)
            .iter()
            .any(|j| j.label == "menu.elf"));
        if failed {
            install.fail("install_failed", "no", None);
        } else {
            install.finish("ok");
        }
        let j = h.until(&id, "state", "sent").await;
        assert_eq!(
            (&j["status"], &j["bytes_sent"]),
            (&json!("done"), &json!(ELF.len()))
        );
        a_while().await;
        assert_eq!(h.sent().len(), before + 1);
        assert_eq!(h.sent()[before], ELF);
    }
    assert!(h.st.payload_waits.working().is_empty());
    // Nothing to wait for: it goes at once, as a job all the same.
    let id = h.wait(json!({})).await;
    h.until(&id, "state", "sent").await;
    let (_, v) = req(h.a, "GET", "/api/jobs", b"").await;
    let rows = v["jobs"].as_array().unwrap();
    assert!(rows
        .iter()
        .any(|r| r["id"] == format!("payload:{id}") && r["state"] == "done"));
    let (_, v) = req(h.a, "GET", "/api/ps4/payloads/waiting", b"").await;
    assert_eq!(v["jobs"].as_array().unwrap().len(), 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn cancel_and_the_limit_send_nothing() {
    let Some(h) = here("pw-stop", "127.0.15.2", state(None)).await else {
        return;
    };
    let install = h.install();
    let id = h.wait(json!({})).await;
    let way = format!("/api/ps4/payloads/waiting/{id}/cancel");
    let (code, v) = req(h.a, "POST", &way, b"").await;
    assert_eq!((code, &v["cancelled"]), (200, &json!(true)), "{v}");
    assert_eq!(v["job"]["state"], "cancelled");
    assert_eq!(req(h.a, "POST", &way, b"").await.1["cancelled"], false);
    let late = h.wait(json!({ "wait_s": 1 })).await;
    h.until(&late, "state", "expired").await;
    install.finish("ok");
    a_while().await;
    assert!(h.sent().is_empty());
    assert_eq!(
        req(h.a, "POST", "/api/ps4/payloads/waiting/nope/cancel", b"")
            .await
            .0,
        404
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn two_for_one_ps4_go_in_turn_and_another_ps4s_install_holds_nothing_up() {
    let Some(h) = here("pw-turn", "127.0.15.3", state(None)).await else {
        return;
    };
    let elsewhere = RunHandle::begin(&h.st, "127.0.15.4", "computer", "/pc/x.pkg");
    let install = h.install();
    let first = h.wait(json!({})).await;
    let second = h.dir.file("second.elf", b"\x7FELF the second");
    let second = h.wait(json!({ "path": second })).await;
    h.until(&second, "waiting_for", "another_send").await;
    install.finish("ok");
    h.until(&first, "state", "sent").await;
    h.until(&second, "state", "sent").await;
    for _ in 0..200 {
        if h.sent().len() == 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(h.sent(), [ELF.to_vec(), b"\x7FELF the second".to_vec()]);
    elsewhere.finish("ok");
}

#[tokio::test(flavor = "multi_thread")]
async fn another_build_in_the_files_place_and_a_loader_that_is_away_send_nothing() {
    let Some(h) = here("pw-changed", "127.0.15.5", state(None)).await else {
        return;
    };
    let install = h.install();
    let id = h.wait(json!({})).await;
    let gone = h.dir.file("gone.elf", ELF);
    let gone_id = h.wait(json!({ "path": gone })).await;
    std::fs::write(&h.path, b"\x7FELF another build").unwrap();
    std::fs::remove_file(&gone).unwrap();
    install.finish("ok");
    let j = h.until(&id, "state", "failed").await;
    assert_eq!(j["error_reason"], "payload_changed", "{j}");
    let j = h.until(&gone_id, "state", "failed").await;
    assert_eq!(j["error_reason"], "payload_unreadable", "{j}");
    let away = h.wait(json!({ "port": closed_port() })).await;
    let j = h.until(&away, "state", "failed").await;
    assert_eq!(j["error_reason"], "loader_unreachable", "{j}");
    assert!(h.sent().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn only_with_the_named_game_when_asked_so() {
    let node = TestNode::start().await;
    let Some(mut h) = here("pw-game", "127.0.0.1", state(Some(node.client.clone()))).await else {
        return;
    };
    h.addr = "localhost";
    // CUSA00001 runs on the stand-in.
    let id = h.wait(json!({ "only_if_running": "cusa00002" })).await;
    let j = h.until(&id, "state", "cancelled").await;
    assert_eq!(j["error_reason"], "game_not_running", "{j}");
    assert!(h.sent().is_empty());
    let id = h.wait(json!({ "only_if_running": "CUSA00001" })).await;
    h.until(&id, "state", "sent").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn what_can_not_wait_is_refused_and_nothing_goes() {
    let Some(h) = here("pw-no", "127.0.15.6", state(None)).await else {
        return;
    };
    for more in [
        json!({ "wait_s": 0 }),
        json!({ "wait_s": 43_201 }),
        json!({ "only_if_running": "../x" }),
        json!({ "wait_for_install": false, "wait_s": 5 }),
        json!({ "wait_for_install": false, "only_if_running": "CUSA00001" }),
    ] {
        let (code, v) = h.ask(more.clone()).await;
        assert_eq!(
            (code, v["reason"].as_str()),
            (400, Some("bad_request")),
            "{more}: {v}"
        );
    }
    let plain = body(json!({ "addr": h.addr, "path": h.path, "port": h.port }));
    let in_query = format!("{SEND}?wait_for_install=true");
    assert_eq!(req(h.a, "POST", &in_query, &plain).await.0, 400);
    let with_port = format!("{}:9130", h.addr);
    assert_eq!(h.ask(json!({ "addr": with_port })).await.0, 400);
    let empty = h.dir.file("empty.bin", b"");
    assert_eq!(h.ask(json!({ "path": empty })).await.0, 400);
    let helper = h.dir.file("helper.elf", b"\x7FELF..AVA1TRUST..");
    let (code, v) = h.ask(json!({ "path": helper })).await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (409, Some("helper_never_waits")),
        "{v}"
    );
    let install = h.install();
    for _ in 0..8 {
        h.wait(json!({})).await;
    }
    let (code, v) = h.ask(json!({})).await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (409, Some("too_many_waiting")),
        "{v}"
    );
    let (_, v) = req(h.a, "GET", "/api/ps4/payloads/waiting", b"").await;
    for j in v["jobs"].as_array().unwrap() {
        let id = j["job_id"].as_str().unwrap();
        req(
            h.a,
            "POST",
            &format!("/api/ps4/payloads/waiting/{id}/cancel"),
            b"",
        )
        .await;
    }
    install.finish("ok");
    a_while().await;
    assert!(h.sent().is_empty());
}

/// A loader that is closed for a moment is tried for a while. Meanwhile the send is not under way:
/// an install that begins then is waited for, and it can be cancelled.
#[tokio::test(flavor = "multi_thread")]
async fn a_closed_loader_is_tried_but_not_past_a_new_install_or_a_cancel() {
    let mut st = state(None);
    st.lifecycle = Arc::new(Lifecycle {
        refused_retry: Duration::from_secs(20),
        ..(*st.lifecycle).clone()
    });
    let Some(h) = here("pw-gate", "127.0.15.7", st).await else {
        return;
    };
    let port = closed_port();
    let id = h.wait(json!({ "port": port })).await;
    h.until(&id, "waiting_for", "loader").await;
    let install = h.install();
    h.until(&id, "waiting_for", "install").await;
    // Now it opens, and nothing goes into the install.
    let l = TcpListener::bind((h.addr, port)).unwrap();
    l.set_nonblocking(true).unwrap();
    a_while().await;
    assert!(l.accept().is_err(), "not even a connect");
    install.finish("ok");
    h.until(&id, "state", "sent").await;
    drop(l);

    let id = h.wait(json!({ "port": port })).await;
    h.until(&id, "waiting_for", "loader").await;
    let way = format!("/api/ps4/payloads/waiting/{id}/cancel");
    let mut cancelled = false;
    // (Not in the moment of a connect.)
    for _ in 0..50 {
        cancelled = req(h.a, "POST", &way, b"").await.1["cancelled"] == true;
        if cancelled {
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert!(cancelled);
    let l = TcpListener::bind((h.addr, port)).unwrap();
    l.set_nonblocking(true).unwrap();
    tokio::time::sleep(Duration::from_millis(1200)).await;
    assert!(l.accept().is_err());
    assert_eq!(h.job(&id).await["state"], "cancelled");
}

/// The PS4's installer may go on after the helper is gone.
#[tokio::test(flavor = "multi_thread")]
async fn an_install_nobody_hears_of_any_more_ends_the_wait() {
    let Some(h) = here("pw-lost", "127.0.15.8", state(None)).await else {
        return;
    };
    let install = h.install();
    let id = h.wait(json!({})).await;
    h.until(&id, "waiting_for", "install").await;
    install.fail("install_lost", "no answer", None);
    let j = h.until(&id, "state", "failed").await;
    assert_eq!(j["error_reason"], "install_lost", "{j}");
    assert!(h.sent().is_empty());
}

/// An install route looks at the PS4 for some seconds before its install is on record.
#[tokio::test(flavor = "multi_thread")]
async fn a_request_that_changes_the_ps4_is_waited_for() {
    let Some(h) = here("pw-request", "127.0.15.9", state(None)).await else {
        return;
    };
    let request = crate::audit::Changing::begin([h.addr.to_string()]);
    let id = h.wait(json!({})).await;
    h.until(&id, "waiting_for", "loader").await;
    a_while().await;
    assert!(h.sent().is_empty());
    assert!(
        h.st.payload_waits.working().is_empty(),
        "no install runs: nothing stays awake for it"
    );
    drop(request);
    h.until(&id, "state", "sent").await;
}
