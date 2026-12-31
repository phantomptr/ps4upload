//! Saved archive passwords: tried before one is asked for, and never given out.

use serde_json::Value;

use super::*;
use crate::archive_passwords::Saved;

const RIGHT: &str = "pässwörd RAR5";
const ROUTE: &str = "/api/archive-passwords";

fn rar(name: &str) -> String {
    let dir =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../ps4upload-ava1/testdata/rar");
    dir.join(name).to_str().unwrap().to_string()
}

fn helper_built() -> bool {
    let built = ps4upload_ava1::archive::rar_helper::helper_path().is_file();
    if !built {
        eprintln!("skipped: build ps4upload-unrar first (cargo build -p ps4upload-unrar)");
    }
    built
}

async fn engine(node: &TestNode, dir: &TempDir) -> SocketAddr {
    let mut st = state(Some(node.client.clone()));
    st.data_dir = Some(dir.0.clone());
    st.archive_passwords = Arc::new(Saved::from_data_dir(Some(&dir.0)));
    start(st).await
}

async fn save(a: SocketAddr, password: &str, archive: Option<&str>) -> (u16, Value) {
    let b = json!({ "password": password, "archive": archive });
    let (code, v) = req(a, "POST", ROUTE, &body(b)).await;
    assert!(!v.to_string().contains(password), "never given out: {v}");
    (code, v)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_saved_password_is_never_given_out_nor_written_as_it_is() {
    let node = TestNode::start().await;
    let dir = TempDir::new("archive-passwords");
    let a = engine(&node, &dir).await;
    let (code, v) = save(a, "Correct-Horse", None).await;
    assert_eq!(
        (code, &v["count"], &v["added"]),
        (200, &json!(1), &json!(true))
    );
    let one = v["passwords"][0].as_object().unwrap();
    let mut fields: Vec<&str> = one.keys().map(String::as_str).collect();
    fields.sort_unstable();
    assert_eq!(
        fields,
        ["added_at_ms", "id", "opened"],
        "nothing of the password"
    );
    let (_, again) = save(a, "Correct-Horse", None).await;
    assert_eq!(
        (&again["count"], &again["added"]),
        (&json!(1), &json!(false))
    );
    for (bad, code) in [("", 400), (&*"x".repeat(257), 400)] {
        let (got, _) = req(a, "POST", ROUTE, &body(json!({ "password": bad }))).await;
        assert_eq!(got, code);
    }
    for f in std::fs::read_dir(&dir.0).unwrap().flatten() {
        let bytes = std::fs::read(f.path()).unwrap_or_default();
        let text = String::from_utf8_lossy(&bytes);
        assert!(!text.contains("Correct-Horse"), "{:?}", f.path());
    }
    // The next engine has it, and a bug report only the number.
    let a = engine(&node, &dir).await;
    let (_, v) = req(a, "GET", ROUTE, b"").await;
    assert_eq!(v["count"], 1, "{v}");
    assert!(crate::archive_passwords::diag_summary().is_u64());
    // Nor does a backup of the settings have it.
    let (_, backup) = req(a, "GET", "/api/settings/backup", b"").await;
    assert!(
        !backup.to_string().contains("archive-passwords"),
        "{backup}"
    );
    // One goes, then all.
    let id = v["passwords"][0]["id"].as_str().unwrap();
    let (code, v) = req(a, "DELETE", &format!("{ROUTE}/{id}"), b"").await;
    assert_eq!((code, &v["count"]), (200, &json!(0)));
    let (code, _) = req(a, "DELETE", &format!("{ROUTE}/{id}"), b"").await;
    assert_eq!(code, 404);
    save(a, "one-of-two", None).await;
    save(a, "two-of-two", None).await;
    let (_, v) = req(a, "DELETE", ROUTE, b"").await;
    assert_eq!(v["count"], 0);
    assert_eq!(Saved::from_data_dir(Some(&dir.0)).count_for_test(), 0);
}

/// A file that does not open with this computer's key is kept beside, never written over.
#[test]
fn passwords_of_another_key_are_set_aside() {
    let dir = TempDir::new("archive-passwords-key");
    let file = dir.0.join("archive-passwords.json");
    std::fs::write(&file, r#"{"version":1,"sealed":"bm90IG91cnMgYXQgYWxs"}"#).unwrap();
    assert_eq!(Saved::from_data_dir(Some(&dir.0)).count_for_test(), 0);
    assert!(!file.exists() && dir.0.join("archive-passwords.json.bad").is_file());
}

#[tokio::test(flavor = "multi_thread")]
async fn an_upload_tries_the_saved_ones_before_it_asks() {
    if !helper_built() {
        return;
    }
    let node = TestNode::start().await;
    let dir = TempDir::new("archive-passwords-upload");
    let a = engine(&node, &dir).await;
    let archive = rar("pw-rar5-data.rar");
    let ask = body(json!({ "addr": "127.0.0.1", "archive": archive, "dest": "/data/x" }));
    let check = "/api/transfers/archive/check";
    // None fits: asked for.
    save(a, "not it", None).await;
    let (code, v) = req(a, "POST", check, &ask).await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (400, Some("archive_password_required"))
    );
    // Typed for this archive and wrong: not saved.
    let (code, v) = save(a, "nor this", Some(&archive)).await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (422, Some("archive_password_wrong"))
    );
    let (code, v) = save(a, RIGHT, Some(&archive)).await;
    assert_eq!((code, &v["count"]), (200, &json!(2)), "{v}");
    assert_eq!(v["passwords"][1]["opened"], "pw-rar5-data.rar");
    let (code, v) = req(a, "POST", check, &ask).await;
    assert_eq!(code, 200, "{v}");
    let (code, v) = req(a, "POST", "/api/transfers/archive", &ask).await;
    assert_eq!(code, 200, "{v}");
    let id = v["id"].as_str().unwrap().to_string();
    let v = wait_for(a, &id, |t| t["state"] == "done" || t["state"] == "failed").await;
    assert_eq!(v["state"], "done", "{v}");
    assert!(!v.to_string().contains(RIGHT));
    // A password that was given is used, not replaced.
    let given =
        json!({ "addr": "127.0.0.1", "archive": archive, "dest": "/data/x", "password": "no" });
    let (_, v) = req(a, "POST", "/api/transfers/archive", &body(given)).await;
    let id = v["id"].as_str().unwrap().to_string();
    let v = wait_for(a, &id, |t| t["state"] == "failed" || t["state"] == "done").await;
    assert_eq!(v["reason"], "archive_password_wrong", "{v}");
}

/// What an earlier engine left without its password (a typed one is not kept): a saved one that
/// opens the archive lets it go on, on the queue and among the transfers.
#[tokio::test(flavor = "multi_thread")]
async fn work_from_before_a_restart_goes_on_with_a_saved_password() {
    if !helper_built() {
        return;
    }
    let node = TestNode::start().await;
    let dir = TempDir::new("archive-passwords-restart");
    let line = dir.0.join("line.json");
    let job = "ab".repeat(16);
    let item = json!({ "id": "q1", "console": "127.0.0.1", "addr": "127.0.0.1", "kind": "archive",
        "label": "x", "status": "interrupted", "code": "secret_not_kept", "needs_password": true,
        "added_at_ms": 1,
        "request": { "archive": rar("pw-rar5-data.rar"), "dest": "/data/x", "job_id": job } });
    std::fs::write(&line, json!({ "version": 1, "items": [item] }).to_string()).unwrap();
    let mut st = state(Some(node.client.clone()));
    let quick = queue::Timing {
        tick: Duration::from_millis(20),
        settle: Duration::ZERO,
        install_poll: Duration::from_millis(20),
        back: Duration::from_millis(400),
    };
    let answers: queue::Probe = Arc::new(|_| Box::pin(async { true }));
    st.queue = Arc::new(queue::Queue::build(Some(line), answers, quick));
    let transfers = st.transfers.clone();
    let client = node.client.clone();
    let a = start(st).await;
    let (code, v) = req(a, "POST", "/api/queue/q1/resume", b"").await;
    assert_eq!((code, v["reason"].as_str()), (409, Some("secret_not_kept")));
    save(a, RIGHT, None).await;
    let (code, v) = req(a, "POST", "/api/queue/q1/resume", b"").await;
    assert_eq!(code, 200, "{v}");
    let v = queue_wait(a, "q1", |v| {
        v["status"] == "done" || v["status"] == "failed"
    })
    .await;
    assert_eq!(v["status"], "done", "{v}");
    // A transfer that came back without one.
    let id = transfers
        .add_archive(
            client,
            "127.0.0.1".into(),
            rar("pw-rar5-data.rar").into(),
            ps4upload_ava1::archive::Format::Rar,
            Default::default(),
            "/data/y".into(),
            None,
            false,
        )
        .unwrap();
    let v = wait_for(a, &id, |t| t["state"] == "done" || t["state"] == "failed").await;
    assert_eq!(v["state"], "done", "{v}");
}
