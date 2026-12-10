//! Who the helper lets in, and what several devices share through it (payload/src/mesh.c over the
//! real AVA1 server): first contact on the home network, a public address, "Ask before a new
//! device connects", removed and blocked devices, a trust store that is full or cannot be
//! written, the device list, locks, and two devices uploading to one place.
#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use ava1::send::Progress;
use ava1::Ava1Error;
use ps4upload_ava1::client::{not_in, NotIn};
use ps4upload_ava1::{gen, upload, Client, Tuning};
use ps4upload_ctest::{
    data, eventually, helper, last_notification, local_dir, new_devices_from, text, Trust, CONSOLE,
};
use serde_json::{json, Value};

fn hex(c: &Client) -> String {
    ava1::hex::encode(&c.public_key())
}

async fn device(c: &Client, op: &str, who: &Client) -> Value {
    text(
        c,
        gen::METHOD_MESH_DEVICE,
        json!({"op": op, "id": hex(who)}),
    )
    .await
    .expect("mesh.device")
}

async fn approval(c: &Client, on: bool) {
    let v = text(
        c,
        gen::METHOD_MESH_SETTINGS,
        json!({"require_approval": on}),
    )
    .await
    .expect("mesh.settings");
    assert_eq!(v["settings"]["require_approval"], on, "{v}");
}

async fn state(c: &Client) -> Value {
    let v = text(c, gen::METHOD_MESH_STATE, json!({}))
        .await
        .expect("mesh.state");
    assert_eq!(v["ok"], true, "{v}");
    v
}

fn listed<'a>(state: &'a Value, who: &Client) -> Option<&'a Value> {
    let id = hex(who);
    state["devices"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["id"] == id.as_str())
}

async fn refusal(c: &Client) -> NotIn {
    let e = c.node_status(CONSOLE).await.expect_err("not let in");
    not_in(&e).unwrap_or_else(|| panic!("{e}"))
}

#[tokio::test(flavor = "multi_thread")]
async fn a_second_device_at_home_is_let_in_beside_the_first() {
    let h = helper(Trust::Launcher);
    let mac = h.client();
    mac.node_status(CONSOLE).await.unwrap();
    text(
        &mac,
        gen::METHOD_MESH_HELLO,
        json!({"name": "Mac", "kind": "desktop", "os": "macOS", "app": "0.0.9"}),
    )
    .await
    .unwrap();
    let phone = h.stranger("phone");
    phone.node_status(CONSOLE).await.expect("let in by itself");
    let v = text(
        &phone,
        gen::METHOD_MESH_HELLO,
        json!({"name": "Pixel", "kind": "android", "os": "Android", "app": "0.0.9",
               "play": {"port": 19310, "join_ws": "/a", "app_ws": "/b"}}),
    )
    .await
    .unwrap();
    assert_eq!((&v["you"], &v["new"]), (&json!(hex(&phone)), &json!(true)));
    // PS4Upload Play's part of the answer, and the settings 0.0.8 engines read.
    assert_eq!(v["app_api"], true);
    assert_eq!(v["settings"]["require_approval"], false);
    // Both are there at once: neither took the other's session.
    let s = state(&mac).await;
    for (c, name) in [(&mac, "Mac"), (&phone, "Pixel")] {
        let d = listed(&s, c).expect("listed");
        assert_eq!((&d["name"], &d["online"]), (&json!(name), &json!(true)));
    }
    assert_eq!(listed(&s, &phone).unwrap()["via"], "network");
    mac.node_status(CONSOLE).await.unwrap();
    // It is kept: the phone's app starts again.
    h.stranger("phone").node_status(CONSOLE).await.unwrap();
    // What one does, and that it restarts the helper, the other sees.
    text(
        &mac,
        gen::METHOD_MESH_ACTIVITY,
        json!({"items": [{"kind": "Upload", "title": "A"}]}),
    )
    .await
    .unwrap();
    text(
        &mac,
        gen::METHOD_MESH_ANNOUNCE,
        json!({"kind": "restart", "text": "sending helper v0.0.9"}),
    )
    .await
    .unwrap();
    let s = state(&phone).await;
    assert_eq!(listed(&s, &mac).unwrap()["activity"][0]["title"], "A");
    let events = s["events"].as_array().unwrap();
    assert!(
        events
            .iter()
            .any(|e| e["kind"] == "restart" && e["by"] == hex(&mac)),
        "{s}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_public_address_is_never_let_in_by_itself() {
    let h = helper(Trust::Launcher);
    let mac = h.client();
    mac.node_status(CONSOLE).await.unwrap();
    for (i, ip) in ["8.8.8.8", "172.32.0.1", "100.64.0.1"].iter().enumerate() {
        new_devices_from(Some(ip.parse().unwrap()));
        let far = h.stranger(&format!("far-{i}"));
        assert_eq!(refusal(&far).await, NotIn::Closed, "{ip}");
        assert!(listed(&state(&mac).await, &far).is_none());
    }
    // Someone already in can let it in.
    let far = h.stranger("far-0");
    let asks = state(&mac).await["asks"].clone();
    assert!(
        asks.as_array()
            .unwrap()
            .iter()
            .any(|a| a["id"] == hex(&far) && a["ip"] == "8.8.8.8"),
        "{asks}"
    );
    assert_eq!(device(&mac, "allow", &far).await["ok"], true);
    far.node_status(CONSOLE).await.expect("allowed");
    for i in 1..3 {
        device(&mac, "decline", &h.stranger(&format!("far-{i}"))).await;
    }
    new_devices_from(None);
}

#[tokio::test(flavor = "multi_thread")]
async fn with_approval_on_a_new_device_waits_for_allow() {
    let h = helper(Trust::Launcher);
    let mac = h.client();
    let old = h.stranger("approval-old");
    old.node_status(CONSOLE).await.expect("let in before");
    approval(&mac, true).await;
    let new = h.stranger("approval-new");
    assert_eq!(refusal(&new).await, NotIn::Closed);
    assert!(
        eventually(10, || last_notification().contains("wants to connect")).await,
        "{}",
        last_notification()
    );
    // Those already in stay in.
    old.forget(CONSOLE).await;
    old.node_status(CONSOLE).await.unwrap();
    // Declined: still out. (Not asked about again for a while.)
    assert_eq!(device(&old, "decline", &new).await["ok"], true);
    assert_eq!(refusal(&new).await, NotIn::Closed);
    assert_eq!(state(&mac).await["asks"], json!([]));
    // Another one, allowed.
    let third = h.stranger("approval-third");
    assert_eq!(refusal(&third).await, NotIn::Closed);
    assert_eq!(device(&old, "allow", &third).await["ok"], true);
    third.node_status(CONSOLE).await.expect("allowed");
    assert_eq!(
        listed(&state(&mac).await, &third).unwrap()["via"],
        "approved"
    );
    // Off again: the declined one gets in on its next try.
    approval(&mac, false).await;
    new.node_status(CONSOLE).await.expect("approval is off");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_blocked_or_removed_device_stays_out() {
    let h = helper(Trust::Launcher);
    let mac = h.client();
    let phone = h.stranger("blocked");
    phone.node_status(CONSOLE).await.unwrap();
    // Blocked: its session ends, and it is told so.
    assert_eq!(device(&mac, "block", &phone).await["ok"], true);
    phone.forget(CONSOLE).await;
    assert_eq!(refusal(&phone).await, NotIn::Blocked);
    assert_eq!(device(&mac, "unblock", &phone).await["ok"], true);
    phone.node_status(CONSOLE).await.expect("unblocked");
    // Removed: it has to be let in again.
    assert_eq!(device(&mac, "remove", &phone).await["ok"], true);
    phone.forget(CONSOLE).await;
    assert_eq!(refusal(&phone).await, NotIn::Closed);
    assert!(listed(&state(&mac).await, &phone).is_none());
    assert_eq!(device(&mac, "allow", &phone).await["ok"], true);
    phone.node_status(CONSOLE).await.expect("allowed back");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_trust_store_that_is_full_or_cannot_be_written() {
    let h = helper(Trust::Launcher);
    let mac = h.client();
    // Cannot be written: nobody new gets in, and those who are in stay in.
    let ava = h.helper_root().join("ava");
    let mode = |m: u32| std::fs::set_permissions(&ava, std::fs::Permissions::from_mode(m)).unwrap();
    mac.node_status(CONSOLE).await.unwrap();
    let unwritable = h.stranger("unwritable");
    mode(0o555);
    // (Root writes anywhere: nothing to see then.)
    let can_write = std::fs::write(ava.join("probe"), b"x").is_ok();
    let r = unwritable.node_status(CONSOLE).await;
    mode(0o700);
    let _ = std::fs::remove_file(ava.join("probe"));
    if !can_write {
        assert_eq!(not_in(&r.expect_err("not let in")), Some(NotIn::Closed));
    }
    mac.node_status(CONSOLE).await.unwrap();
    unwritable.node_status(CONSOLE).await.expect("now it is");
    // Full (64): the next device still gets in, the file stays bounded, and one that made room
    // comes back by itself.
    for i in 0..70 {
        let c = h.stranger(&format!("full-{i}"));
        c.node_status(CONSOLE)
            .await
            .unwrap_or_else(|e| panic!("device {i}: {e}"));
        c.forget(CONSOLE).await;
    }
    let peers = std::fs::read_to_string(ava.join("peers")).unwrap();
    assert!(peers.lines().count() <= 64, "{}", peers.lines().count());
    let devices = std::fs::read_to_string(ava.join("mesh/v1/devices")).unwrap();
    assert!(devices.lines().count() <= 64);
    h.stranger("full-0").node_status(CONSOLE).await.unwrap();
    mac.forget(CONSOLE).await;
    mac.node_status(CONSOLE).await.expect("the launcher too");
}

#[tokio::test(flavor = "multi_thread")]
async fn one_install_at_a_time_by_the_lock() {
    let h = helper(Trust::Launcher);
    let (mac, phone) = (h.client(), h.stranger("lock-phone"));
    for (c, name) in [(&mac, "Mac"), (&phone, "Pixel")] {
        text(c, gen::METHOD_MESH_HELLO, json!({"name": name, "app": "1"}))
            .await
            .unwrap();
    }
    let take = json!({"op": "take", "name": "install", "label": "a.pkg", "ttl": 90});
    let v = text(&mac, gen::METHOD_MESH_LOCK, take.clone())
        .await
        .unwrap();
    assert_eq!(v["got"], true);
    let v = text(&phone, gen::METHOD_MESH_LOCK, take.clone())
        .await
        .unwrap();
    assert_eq!(
        (&v["got"], &v["by_name"], &v["label"]),
        (&json!(false), &json!("Mac"), &json!("a.pkg"))
    );
    let give = json!({"op": "release", "name": "install"});
    text(&mac, gen::METHOD_MESH_LOCK, give.clone())
        .await
        .unwrap();
    let v = text(&phone, gen::METHOD_MESH_LOCK, take).await.unwrap();
    assert_eq!(v["got"], true);
    text(&phone, gen::METHOD_MESH_LOCK, give).await.unwrap();
}

/// Two devices upload the same file to the same place: the PS4 takes one, refuses the other as
/// busy while the first runs, and what lands is the first one's, whole.
#[tokio::test(flavor = "multi_thread")]
async fn two_uploads_to_one_place_never_mix() {
    let h = helper(Trust::Launcher);
    let (mac, phone) = (h.client(), h.stranger("upload-phone"));
    mac.node_status(CONSOLE).await.unwrap();
    phone.node_status(CONSOLE).await.unwrap();
    let dest = h.dir("two-uploads");
    let a = local_dir("two-a").join("game.pkg");
    let b = local_dir("two-b").join("game.pkg");
    let first = data(12_000_000);
    std::fs::write(&a, &first).unwrap();
    std::fs::write(&b, vec![0xEE; 3_000_000]).unwrap();
    let slow = Tuning {
        bandwidth_cap: Some(2 << 20),
        ..Tuning::default()
    };
    let progress: Arc<Progress> = Arc::default();
    let run = {
        let (dest, progress) = (dest.clone(), progress.clone());
        tokio::spawn(async move {
            upload(
                &mac,
                CONSOLE,
                ava1::keys::random_bytes().unwrap(),
                &a,
                &dest,
                progress,
                Arc::default(),
                &slow,
            )
            .await
        })
    };
    assert!(
        eventually(20, || std::fs::read_dir(&dest)
            .is_ok_and(|mut d| d.next().is_some()))
        .await,
        "the first upload did not start"
    );
    let stop = Arc::new(AtomicBool::new(false));
    let second = {
        let (dest, stop) = (dest.clone(), stop.clone());
        tokio::spawn(async move {
            upload(
                &phone,
                CONSOLE,
                ava1::keys::random_bytes().unwrap(),
                &b,
                &dest,
                Arc::default(),
                stop,
                &Tuning::default(),
            )
            .await
        })
    };
    tokio::time::sleep(Duration::from_millis(1500)).await;
    stop.store(true, Ordering::Relaxed);
    assert!(second.await.unwrap().is_err(), "both were taken");
    run.await.unwrap().expect("the first upload");
    let landed = std::fs::read(format!("{dest}/game.pkg")).unwrap();
    assert_eq!(landed.len(), first.len());
    assert!(landed == first, "the two uploads mixed");
}

/// A 0.0.8 app: it never says hello, and only knows the helper's older methods.
#[tokio::test(flavor = "multi_thread")]
async fn an_app_from_before_the_list_still_works() {
    let h = helper(Trust::Launcher);
    let (mac, old) = (h.client(), h.stranger("old-app"));
    old.node_status(CONSOLE).await.unwrap();
    let s = state(&mac).await;
    assert_eq!(listed(&s, &old).expect("listed")["app"], "");
    let e = text(&old, gen::METHOD_MESH_DOC_GET, json!({"name": "x"}))
        .await
        .expect_err("not on this helper");
    assert!(
        matches!(&e, Ava1Error::Refused { message, .. } if message.contains("unsupported")),
        "{e}"
    );
}
