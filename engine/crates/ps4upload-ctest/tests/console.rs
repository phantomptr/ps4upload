//! The helper's console methods (MgmtText JSON) over the fake PS4: games (launch, running,
//! stop), power, temperatures, drives, processes, notifications, users and the registry, package
//! installs through the background installer, USB eject, the kernel log, the fan, Remote Play
//! readiness. Each answer is the helper's real C; only the Sony calls under it are fakes.
#![cfg(unix)]

use std::ffi::CString;

use ps4upload_ava1::gen;
use ps4upload_ctest::{bgft_tasks, c_text, count, ffi, helper, text, Count, Trust, CONSOLE};
use serde_json::{json, Value};

const USER_ID: u32 = 0x0780_0100;
const USER_NAME: u32 = 0x0780_0200;
const ACCOUNT_ID: u32 = 0x0780_0500;
const NP_ENV: u32 = 0x0780_B007;
const LOGIN_FLAG: u32 = 0x0780_0800;
const STRIDE: u32 = 0x10000;

fn key(base: u32, slot: u32) -> u32 {
    base + (slot - 1) * STRIDE
}

/// Two users in the registry: Alice (slot 1, signed in to PSN), Bob (slot 2, offline).
fn seed_users() {
    unsafe {
        ffi::ctest_reg_set_fail(0);
        ffi::ctest_reg_clear();
        ffi::ctest_reg_put_int(key(USER_ID, 1), 0x1000_0001);
        ffi::ctest_reg_put_int(key(USER_ID, 2), 0x1000_0002);
        let a = CString::new("Alice").unwrap();
        let b = CString::new("Bob").unwrap();
        ffi::ctest_reg_put_str(key(USER_NAME, 1), a.as_ptr());
        ffi::ctest_reg_put_str(key(USER_NAME, 2), b.as_ptr());
        let id = [0x11u8, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88];
        ffi::ctest_reg_put_bin(key(ACCOUNT_ID, 1), id.as_ptr(), 8);
        let np = CString::new("np").unwrap();
        ffi::ctest_reg_put_str(key(NP_ENV, 1), np.as_ptr());
        ffi::ctest_reg_put_int(key(LOGIN_FLAG, 1), 1);
        ffi::ctest_set_foreground_user(0x1000_0001);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn launch_running_and_stop_a_game() {
    let h = helper(Trust::Launcher);
    let c = h.client();
    unsafe {
        ffi::ctest_set_big_app(0);
        ffi::ctest_set_launch_rc(0);
    }
    let r = text(&c, gen::METHOD_APP_LIFECYCLE, json!({"op":"running"}))
        .await
        .unwrap();
    assert_eq!(r, json!({"ok":true,"running":false,"app_id":0}));
    let launches = count(Count::Launches);
    let r = text(&c, gen::METHOD_APP_LAUNCH, json!({"title_id":"CUSA00001"}))
        .await
        .unwrap();
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(r["app_id"], 0x6000_0101);
    assert_eq!(count(Count::Launches), launches + 1);
    assert_eq!(
        c_text(|p, n| unsafe { ffi::ctest_last_launch(p, n) }),
        "CUSA00001"
    );
    let r = text(&c, gen::METHOD_APP_LIFECYCLE, json!({"op":"running"}))
        .await
        .unwrap();
    assert_eq!(r, json!({"ok":true,"running":true,"app_id":0x6000_0101}));
    // One game at a time.
    let r = text(&c, gen::METHOD_APP_LAUNCH, json!({"title_id":"CUSA00002"}))
        .await
        .unwrap();
    assert_eq!(r["err"], "game_running", "{r}");
    let r = text(&c, gen::METHOD_APP_LIFECYCLE, json!({"op":"stop"}))
        .await
        .unwrap();
    assert_eq!(r, json!({"ok":true,"stopped":true}));
    let r = text(&c, gen::METHOD_APP_LIFECYCLE, json!({"op":"stop"}))
        .await
        .unwrap();
    assert_eq!(r, json!({"ok":true,"stopped":false}), "nothing running");
}

#[tokio::test(flavor = "multi_thread")]
async fn launch_refuses_a_bad_title_id_and_reports_the_launchers_code() {
    let h = helper(Trust::Launcher);
    let c = h.client();
    unsafe { ffi::ctest_set_big_app(0) };
    for bad in [
        json!({}),
        json!({"title_id":"../x"}),
        json!({"title_id":"CUSA1"}),
    ] {
        let r = text(&c, gen::METHOD_APP_LAUNCH, bad.clone()).await.unwrap();
        assert_eq!(r["err"], "bad_request", "{bad}: {r}");
    }
    unsafe { ffi::ctest_set_launch_rc(0x8094_0002u32 as i32) };
    let r = text(&c, gen::METHOD_APP_LAUNCH, json!({"title_id":"CUSA00003"}))
        .await
        .unwrap();
    unsafe { ffi::ctest_set_launch_rc(0) };
    assert_eq!(r["ok"], false);
    assert_eq!(r["err"], "refused");
    assert_eq!(r["code"], "0x80940002");
    let r = text(&c, gen::METHOD_APP_LIFECYCLE, json!({"op":"fly"}))
        .await
        .unwrap();
    assert_eq!(r["err"], "bad_request");
}

#[tokio::test(flavor = "multi_thread")]
async fn power_control_reaches_the_ps4s_calls() {
    let h = helper(Trust::Launcher);
    let c = h.client();
    let (reboots, offs) = (count(Count::Reboots), count(Count::PowerOffs));
    let r = text(&c, gen::METHOD_POWER_CONTROL, json!({"op":"reboot"}))
        .await
        .unwrap();
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(count(Count::Reboots), reboots + 1);
    // It is on its way down now: nothing new until it is back, and the reason is said. (The fake
    // PS4 never goes: as if it had said no.)
    let e = text(&c, gen::METHOD_POWER_CONTROL, json!({"op":"off"}))
        .await
        .unwrap_err();
    assert!(e.to_string().contains("falling_asleep"), "{e}");
    assert_eq!(count(Count::PowerOffs), offs);
    unsafe { ffi::wake_rest_refused() };
    let r = text(&c, gen::METHOD_POWER_CONTROL, json!({"op":"off"}))
        .await
        .unwrap();
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(count(Count::PowerOffs), offs + 1);
    unsafe { ffi::wake_rest_refused() };
    let r = text(&c, gen::METHOD_POWER_CONTROL, json!({"op":"explode"}))
        .await
        .unwrap();
    assert_eq!(r["ok"], false, "{r}");
}

#[tokio::test(flavor = "multi_thread")]
async fn temperatures_and_their_absence() {
    let h = helper(Trust::Launcher);
    let c = h.client();
    unsafe { ffi::ctest_set_temps(61, 55, 0) };
    let r = text(&c, gen::METHOD_HW_TEMPS, Value::Null).await.unwrap();
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(r["cpu"], 61);
    assert_eq!(r["soc"], 55);
    // The fake PS4 has no usage calls: it says so, and the temperatures still read.
    assert_eq!(r.get("cpu_usage_pct"), Some(&Value::Null), "{r}");
    unsafe { ffi::ctest_set_temps(0, 0, -1) };
    let r = text(&c, gen::METHOD_HW_TEMPS, Value::Null).await.unwrap();
    unsafe { ffi::ctest_set_temps(52, 48, 0) };
    assert!(r["cpu"].is_null() && r["soc"].is_null(), "{r}");
}

#[tokio::test(flavor = "multi_thread")]
async fn volumes_lists_the_drives_a_user_cares_about() {
    let h = helper(Trust::Launcher);
    let c = h.client();
    unsafe { ffi::ctest_set_usb0(1, 0) };
    let r = text(&c, gen::METHOD_FS_VOLUMES, Value::Null).await.unwrap();
    assert_eq!(r["ok"], true, "{r}");
    let vols = r["volumes"].as_array().unwrap();
    let paths: Vec<_> = vols.iter().map(|v| v["path"].as_str().unwrap()).collect();
    assert_eq!(
        paths,
        vec!["/user", "/mnt/usb0"],
        "/system is not listed: {r}"
    );
    let usb = &vols[1];
    assert_eq!(usb["fs"], "exfatfs");
    assert_eq!(usb["total"], 4_000_000u64 * 32768);
    assert_eq!(usb["free"], 3_000_000u64 * 32768);
    assert_eq!(usb["writable"], true);
    assert_eq!(usb["device"], "/dev/da1s1");
    // Which drive it is: the partitions of one share `drive`. This computer has no such disk and
    // no marker file, so it gets no id, and the helper says what it tried.
    assert_eq!(usb["drive"], "da1");
    assert_eq!(vols[0]["drive_id"], "internal");
    assert_eq!(usb["drive_id"], "", "{usb}");
    assert!(
        usb["drive_id_why"].as_str().unwrap().contains("mark:"),
        "{usb}"
    );
    // Asked again: only the marker is looked at, and the answer stands.
    let again = text(&c, gen::METHOD_FS_VOLUMES, Value::Null).await.unwrap();
    assert_eq!(again["volumes"][1]["drive_id_why"], usb["drive_id_why"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn usb_eject_unmounts_once_and_answers_not_mounted_after() {
    let h = helper(Trust::Launcher);
    let c = h.client();
    unsafe { ffi::ctest_set_usb0(1, 0) };
    for bad in ["/mnt/usb8", "/user", "/mnt/usb0/x", ""] {
        let r = text(&c, gen::METHOD_USB_EJECT, json!({"mount_point": bad}))
            .await
            .unwrap();
        assert_eq!(r["err"], "bad_request", "{bad}: {r}");
    }
    unsafe { ffi::ctest_set_usb0(1, libc_ebusy()) };
    let r = text(
        &c,
        gen::METHOD_USB_EJECT,
        json!({"mount_point":"/mnt/usb0"}),
    )
    .await
    .unwrap();
    assert_eq!(r["err"], "busy", "{r}");
    unsafe { ffi::ctest_set_usb0(1, 0) };
    let before = unsafe { ffi::ctest_unmount_count() };
    let r = text(
        &c,
        gen::METHOD_USB_EJECT,
        json!({"mount_point":"/mnt/usb0"}),
    )
    .await
    .unwrap();
    assert_eq!(r, json!({"ok":true}));
    assert_eq!(unsafe { ffi::ctest_unmount_count() }, before + 1);
    assert!(ps4upload_ctest::last_notification().contains("/mnt/usb0 can be removed now"));
    let r = text(
        &c,
        gen::METHOD_USB_EJECT,
        json!({"mount_point":"/mnt/usb0"}),
    )
    .await
    .unwrap();
    assert_eq!(r["err"], "not_mounted", "{r}");
    unsafe { ffi::ctest_set_usb0(1, 0) };
}

fn libc_ebusy() -> i32 {
    16 // EBUSY on Linux, macOS and FreeBSD
}

#[tokio::test(flavor = "multi_thread")]
async fn process_list_marks_what_may_be_stopped() {
    let h = helper(Trust::Launcher);
    let c = h.client();
    let r = text(&c, gen::METHOD_PROC_LIST, Value::Null).await.unwrap();
    assert_eq!(r["ok"], true, "{r}");
    let procs = r["procs"].as_array().unwrap();
    let by = |name: &str| procs.iter().find(|p| p["name"] == name).cloned();
    if let Some(game) = by("eboot.bin") {
        assert_eq!(game["kind"], "app");
        assert_eq!(game["title_id"], "CUSA00001");
        assert!(game["protected"].is_null(), "{game}");
    }
    let init = by("init").expect("init");
    assert_eq!(init["protected"], "kernel");
    let shell = by("SceShellUI").expect("SceShellUI");
    assert_eq!(shell["kind"], "system");
    assert_eq!(shell["protected"], "system");
    let me = by("ps4upload.elf").expect("the helper");
    assert_eq!(me["is_self"], true);
    assert_eq!(me["protected"], "helper");
    assert_eq!(r["self"], std::process::id());
}

#[tokio::test(flavor = "multi_thread")]
async fn proc_kill_stops_a_payload_and_refuses_the_rest() {
    let h = helper(Trust::Launcher);
    let c = h.client();
    let me = std::process::id() as i64;
    for (pid, why) in [(1i64, "kernel"), (50, "system"), (me, "helper")] {
        let r = text(&c, gen::METHOD_PROC_KILL, json!({"pid": pid}))
            .await
            .unwrap();
        assert_eq!(r["err"], "protected", "{pid}: {r}");
        assert_eq!(r["why"], why, "{pid}: {r}");
    }
    let r = text(
        &c,
        gen::METHOD_PROC_KILL,
        json!({"pid": 81, "name": "something-else"}),
    )
    .await
    .unwrap();
    assert_eq!(r["err"], "changed", "{r}");
    let r = text(&c, gen::METHOD_PROC_KILL, json!({"pid": 99999}))
        .await
        .unwrap();
    assert_eq!(r["err"], "not_found", "{r}");
    let r = text(&c, gen::METHOD_PROC_KILL, json!({"pid": -3}))
        .await
        .unwrap();
    assert_eq!(r["err"], "bad_request", "{r}");
    let r = text(
        &c,
        gen::METHOD_PROC_KILL,
        json!({"pid": 81, "name": "ftpsrv-ps4.elf"}),
    )
    .await
    .unwrap();
    assert_eq!(r["ok"], true, "{r}");
    let mut killed = [0i32; 16];
    let n = unsafe { ffi::ctest_killed(killed.as_mut_ptr(), 16) };
    assert!(killed[..n as usize].contains(&81));
    let r = text(&c, gen::METHOD_PROC_KILL, json!({"pid": 81}))
        .await
        .unwrap();
    assert_eq!(r["err"], "not_found", "gone after the kill: {r}");
}

#[tokio::test(flavor = "multi_thread")]
async fn net_ports_answers_the_checked_list() {
    let h = helper(Trust::Launcher);
    let c = h.client();
    let r = text(&c, gen::METHOD_NET_PORTS, Value::Null).await.unwrap();
    assert_eq!(r["ok"], true, "{r}");
    let checked: Vec<i64> = r["checked"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_i64().unwrap())
        .collect();
    assert!(
        checked.contains(&9021) && checked.contains(&9130),
        "{checked:?}"
    );
    assert!(r["ports"].is_array());
    assert_eq!(r["next"], -1);
}

#[tokio::test(flavor = "multi_thread")]
async fn toasts_are_shown_listed_and_cleared() {
    let h = helper(Trust::Launcher);
    let c = h.client();
    let r = text(&c, gen::METHOD_NOTIF_CLEAR, Value::Null)
        .await
        .unwrap();
    assert_eq!(r["ok"], true);
    let r = text(
        &c,
        gen::METHOD_TOAST_SEND,
        json!({"text":"Upload finished"}),
    )
    .await
    .unwrap();
    assert_eq!(r, json!({"ok":true}));
    assert_eq!(ps4upload_ctest::last_notification(), "Upload finished");
    text(&c, gen::METHOD_TOAST_SEND, json!({"text":"Second"}))
        .await
        .unwrap();
    let l = text(&c, gen::METHOD_NOTIF_LIST, json!({})).await.unwrap();
    let texts: Vec<_> = l["notifications"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["text"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(
        texts,
        vec!["Upload finished".to_string(), "Second".to_string()],
        "{l}"
    );
    let first_seq = l["notifications"][0]["seq"].as_i64().unwrap();
    let since = text(&c, gen::METHOD_NOTIF_LIST, json!({"since_seq": first_seq}))
        .await
        .unwrap();
    assert_eq!(
        since["notifications"].as_array().unwrap().len(),
        1,
        "{since}"
    );
    let r = text(&c, gen::METHOD_NOTIF_CLEAR, Value::Null)
        .await
        .unwrap();
    assert_eq!(r["removed"], 2, "{r}");
    let l = text(&c, gen::METHOD_NOTIF_LIST, json!({})).await.unwrap();
    assert!(l["notifications"].as_array().unwrap().is_empty());
    let r = text(&c, gen::METHOD_TOAST_SEND, json!({"nope":1}))
        .await
        .unwrap();
    assert_eq!(r["err"], "bad_request");
}

#[tokio::test(flavor = "multi_thread")]
async fn user_list_reads_the_registry() {
    let h = helper(Trust::Launcher);
    let c = h.client();
    seed_users();
    let r = text(&c, gen::METHOD_USER_LIST, Value::Null).await.unwrap();
    assert_eq!(r["ok"], true, "{r}");
    let users = r["users"].as_array().unwrap();
    assert_eq!(users.len(), 2, "{r}");
    assert_eq!(users[0]["slot"], 1);
    assert_eq!(users[0]["user_id"], 0x1000_0001);
    assert_eq!(users[0]["name"], "Alice");
    assert_eq!(users[0]["activated"], true);
    assert_eq!(users[1]["name"], "Bob");
    assert_eq!(users[1]["activated"], false);
}

#[tokio::test(flavor = "multi_thread")]
async fn activation_writes_the_offline_account_keys() {
    let h = helper(Trust::Launcher);
    let c = h.client();
    seed_users();
    let r = text(
        &c,
        gen::METHOD_PROFILE_ACTIVATE,
        json!({"op": "activate", "slot": 2, "account_id": "0102030405060708"}),
    )
    .await
    .unwrap();
    assert_eq!(r["ok"], true, "{r}");
    let r = text(&c, gen::METHOD_USER_LIST, Value::Null).await.unwrap();
    assert_eq!(r["users"][1]["activated"], true, "{r}");
    // A refused registry write leaves nothing half done and says so.
    unsafe { ffi::ctest_reg_set_fail(0x800d_0001u32 as i32) };
    let r = text(
        &c,
        gen::METHOD_PROFILE_ACTIVATE,
        json!({"op": "activate", "slot": 2, "account_id": "1111111111111111"}),
    )
    .await
    .unwrap();
    unsafe { ffi::ctest_reg_set_fail(0) };
    assert_eq!(r["ok"], false, "{r}");
    let r = text(
        &c,
        gen::METHOD_PROFILE_ACTIVATE,
        json!({"op": "activate", "slot": 99, "account_id": "0102030405060708"}),
    )
    .await
    .unwrap();
    assert_eq!(r["ok"], false, "{r}");
}

#[tokio::test(flavor = "multi_thread")]
async fn rename_and_delete_a_local_user() {
    let h = helper(Trust::Launcher);
    let c = h.client();
    seed_users();
    let r = text(
        &c,
        gen::METHOD_PROFILE_SET_LOCAL_USERNAME,
        json!({"slot": 2, "user_id": 0x1000_0002, "name": "Robert"}),
    )
    .await
    .unwrap();
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(r["before"], "Bob");
    assert_eq!(r["after"], "Robert");
    // The app's list is old: slot 2 holds someone else.
    let r = text(
        &c,
        gen::METHOD_PROFILE_SET_LOCAL_USERNAME,
        json!({"slot": 2, "user_id": 0x1000_0009, "name": "X"}),
    )
    .await
    .unwrap();
    assert_eq!(r["err"], "changed", "{r}");
    // The signed-in user is never deleted.
    let r = text(
        &c,
        gen::METHOD_USER_DELETE,
        json!({"slot": 1, "user_id": 0x1000_0001}),
    )
    .await
    .unwrap();
    assert_eq!(r["err"], "user_signed_in", "{r}");
    let r = text(
        &c,
        gen::METHOD_USER_DELETE,
        json!({"slot": 2, "user_id": 0x1000_0002}),
    )
    .await
    .unwrap();
    assert_eq!(r["ok"], true, "{r}");
    let users = c_text(|p, n| unsafe { ffi::ctest_users(p, n) });
    assert!(!users.contains("Robert"), "{users}");
    let r = text(
        &c,
        gen::METHOD_USER_DELETE,
        json!({"slot": 5, "user_id": 1}),
    )
    .await
    .unwrap();
    assert_eq!(r["err"], "no_user", "{r}");
}

#[tokio::test(flavor = "multi_thread")]
async fn reg_read_answers_keys_and_hides_account_ids() {
    let h = helper(Trust::Launcher);
    let c = h.client();
    seed_users();
    let q = format!(
        "i:{},s:{},b8:{},i:0x7fff0000",
        key(USER_ID, 1),
        key(USER_NAME, 1),
        key(ACCOUNT_ID, 1)
    );
    let r = text(&c, gen::METHOD_REG_READ, json!({"q": q, "misses": true}))
        .await
        .unwrap();
    assert_eq!(r["ok"], true, "{r}");
    let entries = r["entries"].as_array().unwrap();
    let int = entries
        .iter()
        .find(|e| e["key"] == key(USER_ID, 1))
        .expect("the int");
    assert_eq!(int["value"], 0x1000_0001);
    let s = entries
        .iter()
        .find(|e| e["key"] == key(USER_NAME, 1))
        .expect("the string");
    assert_eq!(s["value"], "Alice");
    let id = entries
        .iter()
        .find(|e| e["key"] == key(ACCOUNT_ID, 1))
        .expect("the account id");
    assert_eq!(id["redacted"], true, "an account id is never sent: {id}");
    assert!(id.get("hex").is_none());
    assert_eq!(r["found"], 3);
    let r = text(&c, gen::METHOD_REG_READ, json!({"q": "zz:1"})).await;
    assert!(r.is_err() || r.as_ref().unwrap()["ok"] == false, "{r:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn rp_readiness_names_the_signed_in_users_account() {
    let h = helper(Trust::Launcher);
    let c = h.client();
    seed_users();
    let r = text(&c, gen::METHOD_RP_READINESS, Value::Null)
        .await
        .unwrap();
    assert_eq!(r["ok"], true, "{r}");
    let s = r.to_string();
    assert!(
        s.contains("0x10000001") || s.contains("268435457"),
        "the foreground user: {s}"
    );
}

/// A PS4 package header (0x438 bytes): magic, content id, type, flags, size.
fn pkg_header(content_id: &str, content_type: u32, flags: u32, size: u64) -> Vec<u8> {
    let mut b = vec![0u8; 0x438];
    b[..4].copy_from_slice(b"\x7FCNT");
    b[0x40..0x40 + 36].copy_from_slice(content_id.as_bytes());
    b[0x74..0x78].copy_from_slice(&content_type.to_be_bytes());
    b[0x78..0x7c].copy_from_slice(&flags.to_be_bytes());
    b[0x430..0x438].copy_from_slice(&size.to_be_bytes());
    b
}

#[tokio::test(flavor = "multi_thread")]
async fn install_a_package_from_the_ps4s_drive() {
    let h = helper(Trust::Launcher);
    let c = h.client();
    seed_users();
    let d = h.dir("install");
    let cid = "UP0001-CUSA00010_00-GAMEGAMEGAMEGAME";
    let pkg = format!("{d}/game.pkg");
    std::fs::write(&pkg, pkg_header(cid, 0x1A, 0, 5_000_000)).unwrap();
    // Still being copied: refused, and nothing reaches the PS4's installer.
    for op in ["check", "start"] {
        let r = text(&c, gen::METHOD_PKG_INSTALL, json!({"op": op, "path": pkg}))
            .await
            .unwrap();
        assert_eq!(r["err"], "not_a_package", "{r}");
        assert_eq!(r["cut_short"], true, "{r}");
    }
    assert!(!bgft_tasks().iter().any(|t| t["url"] == pkg));
    let f = std::fs::File::options().write(true).open(&pkg).unwrap();
    f.set_len(5_000_000).unwrap();
    let r = text(&c, gen::METHOD_PKG_INSTALL, json!({"op":"probe"}))
        .await
        .unwrap();
    // "addon": this helper removes one add-on (pkg.install op uninstall_addon).
    assert_eq!(r, json!({"ok":true,"available":true,"why":"","addon":true}));
    let r = text(
        &c,
        gen::METHOD_PKG_INSTALL,
        json!({"op":"start","path": pkg}),
    )
    .await
    .unwrap();
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(r["content_id"], cid);
    assert_eq!(r["title_id"], "CUSA00010");
    assert_eq!(r["type"], "PS4GD");
    assert_eq!(r["size"], 5_000_000);
    assert_eq!(r["patch"], false);
    let task = r["task"].as_i64().unwrap();
    let t = bgft_tasks()
        .into_iter()
        .find(|t| t["task"] == task)
        .expect("the installer's task");
    assert_eq!(
        t["url"], pkg,
        "a path outside /data goes to the installer as it is"
    );
    assert_eq!(t["started"], 1);
    assert_eq!(t["user"], 0x1000_0001, "for the signed-in user");
    let st = text(
        &c,
        gen::METHOD_PKG_INSTALL,
        json!({"op":"status","task": task.to_string()}),
    )
    .await
    .unwrap();
    assert_eq!(st["ok"], true, "{st}");
    assert_eq!(st["transferred"], 5_000_000);
    assert_eq!(st["length"], 5_000_000);
    // A download of it is on the PS4's list already: refused, but that is no installed game, and
    // "install over it" asks for nothing more.
    unsafe { ffi::ctest_mark_listed(CString::new(cid).unwrap().as_ptr()) };
    for over in ["0", "1"] {
        let r = text(
            &c,
            gen::METHOD_PKG_INSTALL,
            json!({"op":"start","path": pkg, "over": over}),
        )
        .await
        .unwrap();
        assert_eq!(r["err"], "refused", "{r}");
        assert_eq!(r["code"], "0x80990015");
        assert_eq!(r["already_installed"], false);
    }
    unsafe { ffi::ctest_mark_listed(c"".as_ptr()) };
    // Already installed: the installer's own code, called out.
    unsafe { ffi::ctest_mark_installed(CString::new(cid).unwrap().as_ptr()) };
    let r = text(
        &c,
        gen::METHOD_PKG_INSTALL,
        json!({"op":"start","path": pkg}),
    )
    .await
    .unwrap();
    assert_eq!(r["err"], "refused", "{r}");
    assert_eq!(r["already_installed"], true);
    assert_eq!(r["code"], "0x80990088");
    // The installer was set up once for all of it.
    assert_eq!(unsafe { ffi::ctest_bgft_inits() }, 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn install_refuses_what_is_not_a_game_package() {
    let h = helper(Trust::Launcher);
    let c = h.client();
    let d = h.dir("install-bad");
    std::fs::write(format!("{d}/junk.pkg"), vec![0u8; 0x500]).unwrap();
    let r = text(
        &c,
        gen::METHOD_PKG_INSTALL,
        json!({"op":"start","path": format!("{d}/junk.pkg")}),
    )
    .await
    .unwrap();
    assert_eq!(r["err"], "not_a_package", "{r}");
    std::fs::write(format!("{d}/short.pkg"), b"\x7FCNT").unwrap();
    let r = text(
        &c,
        gen::METHOD_PKG_INSTALL,
        json!({"op":"start","path": format!("{d}/short.pkg")}),
    )
    .await
    .unwrap();
    assert_eq!(r["err"], "not_a_package", "{r}");
    std::fs::write(
        format!("{d}/theme.pkg"),
        pkg_header("UP0001-CUSA00011_00-THEMETHEMETHEME0", 0x1F, 0, 10),
    )
    .unwrap();
    let r = text(
        &c,
        gen::METHOD_PKG_INSTALL,
        json!({"op":"start","path": format!("{d}/theme.pkg")}),
    )
    .await
    .unwrap();
    assert_eq!(r["err"], "unsupported_type", "{r}");
    for body in [
        json!({"op":"start"}),
        json!({"op":"start","path":"/data/ps4upload/ava/peers"}),
        json!({"op":"what"}),
        json!({}),
    ] {
        let r = text(&c, gen::METHOD_PKG_INSTALL, body.clone())
            .await
            .unwrap();
        assert_eq!(r["err"], "bad_request", "{body}: {r}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn install_from_the_network_and_cancel() {
    let h = helper(Trust::Launcher);
    let c = h.client();
    let cid = "UP0001-CUSA00020_00-STREAMSTREAMSTRE";
    let r = text(
        &c,
        gen::METHOD_PKG_INSTALL,
        json!({"op":"start_url","url":"http://192.168.1.2:19311/pkg-host/t/x.pkg","content_id":cid,"type":"PS4GD","size":"123456"}),
    )
    .await
    .unwrap();
    assert_eq!(r["ok"], true, "{r}");
    let task = r["task"].as_i64().unwrap();
    let t = bgft_tasks()
        .into_iter()
        .find(|t| t["task"] == task)
        .unwrap();
    assert_eq!(t["url"], "http://192.168.1.2:19311/pkg-host/t/x.pkg");
    assert_eq!(t["size"], 123456);
    let r = text(&c, gen::METHOD_INSTALL_CANCEL, json!({"task": task}))
        .await
        .unwrap();
    assert_eq!(r, json!({"ok":true,"task":task,"unregistered":true}));
    let t = bgft_tasks()
        .into_iter()
        .find(|t| t["task"] == task)
        .unwrap();
    assert_eq!(
        (t["stopped"].clone(), t["unregistered"].clone()),
        (json!(1), json!(1))
    );
    // Only http, a 36-character content id and a known type.
    for body in [
        json!({"op":"start_url","url":"ftp://x/y.pkg","content_id":cid,"type":"PS4GD","size":"1"}),
        json!({"op":"start_url","url":"http://x/y.pkg","content_id":"short","type":"PS4GD","size":"1"}),
    ] {
        let r = text(&c, gen::METHOD_PKG_INSTALL, body.clone())
            .await
            .unwrap();
        assert_eq!(r["err"], "bad_request", "{body}: {r}");
    }
    let r = text(
        &c,
        gen::METHOD_PKG_INSTALL,
        json!({"op":"start_url","url":"http://x/y.pkg","content_id":cid,"type":"PS5GD","size":"1"}),
    )
    .await
    .unwrap();
    assert_eq!(r["err"], "unsupported_type", "{r}");
    let r = text(&c, gen::METHOD_INSTALL_CANCEL, json!({"task": -1}))
        .await
        .unwrap();
    assert_eq!(r["err"], "bad_request", "{r}");
}

/// What the installer gets at `url`, with this range: (status line, body).
fn fetch(url: &str, range: &str) -> (String, Vec<u8>) {
    use std::io::{Read, Write};
    let rest = url.strip_prefix("http://").unwrap();
    let (host, path) = rest.split_once('/').unwrap();
    let mut s = std::net::TcpStream::connect(host).unwrap();
    write!(
        s,
        "GET /{path} HTTP/1.1\r\nHost: x\r\nRange: {range}\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let mut out = Vec::new();
    s.read_to_end(&mut out).unwrap();
    let at = out.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
    let head = String::from_utf8_lossy(&out[..at]).to_string();
    (head.lines().next().unwrap().to_string(), out.split_off(at))
}

/// A set counted from .001, a whole package with such a name, a later part sent alone, and `check`,
/// which starts nothing.
#[tokio::test(flavor = "multi_thread")]
async fn install_a_counted_set_and_refuse_a_later_part_alone() {
    let h = helper(Trust::Launcher);
    let c = h.client();
    let d = h.dir("counted");
    let mut whole = pkg_header("UP0001-CUSA00051_00-COUNTCOUNTCOUNTC", 0x1A, 0, 90_000);
    whole.resize(90_000, 7);
    let ask = |op: &'static str, name: &str| {
        let (c, path) = (&c, format!("{d}/{name}"));
        async move {
            text(c, gen::METHOD_PKG_INSTALL, json!({"op": op, "path": path}))
                .await
                .unwrap()
        }
    };
    let tasks = bgft_tasks().len();
    std::fs::write(format!("{d}/Game.pkg.001"), &whole[..50_000]).unwrap();
    let r = ask("check", "Game.pkg.001").await;
    assert_eq!(
        (r["err"].as_str(), r["part"].as_str()),
        (Some("part_missing"), Some("Game.pkg.002")),
        "{r}"
    );
    std::fs::write(format!("{d}/Game.pkg.002"), &whole[50_000..]).unwrap();
    std::fs::write(format!("{d}/Alone_2.pkg"), &whole[50_000..]).unwrap();
    for name in ["Game.pkg.002", "Alone_2.pkg"] {
        for op in ["check", "start"] {
            let r = ask(op, name).await;
            assert_eq!(
                (r["err"].as_str(), r["part"].as_str()),
                (Some("later_part"), Some(name)),
                "{r}"
            );
        }
    }
    assert_eq!(ask("check", "Game.pkg.001").await, json!({"ok": true}));
    std::fs::write(format!("{d}/Named_2.pkg"), &whole).unwrap();
    assert_eq!(ask("check", "Named_2.pkg").await, json!({"ok": true}));
    assert_eq!(bgft_tasks().len(), tasks, "a check starts nothing");
    assert_eq!(ask("start", "Named_2.pkg").await["ok"], true);

    std::fs::write(format!("{d}/One.pkg.001"), &whole).unwrap();
    for (name, parts) in [("Game.pkg.001", 2), ("One.pkg.001", 1)] {
        let r = ask("start", name).await;
        assert_eq!(
            (&r["ok"], &r["parts"]),
            (&json!(true), &json!(parts)),
            "{r}"
        );
        let t = bgft_tasks().into_iter().find(|t| t["task"] == r["task"]);
        let url = t.unwrap()["url"].as_str().unwrap().to_string();
        assert!(url.ends_with(".pkg"), "{url}");
        assert!(fetch(&url, "bytes=0-89999").1 == whole, "{name}");
        let r = text(&c, gen::METHOD_INSTALL_CANCEL, json!({"task": r["task"]}))
            .await
            .unwrap();
        assert_eq!(r["ok"], true, "{r}");
    }
}

/// A package in parts on a drive: the installer reads the one package they make from the PS4's own
/// address, and nothing is served any more once it is done, cancelled or refused.
#[tokio::test(flavor = "multi_thread")]
async fn install_a_package_from_its_parts() {
    let h = helper(Trust::Launcher);
    let c = h.client();
    let d = h.dir("parts");
    let cid = "UP0001-CUSA00050_00-PARTSPARTSPARTSP";
    let mut whole = pkg_header(cid, 0x1A, 0, 90_000);
    whole.resize(90_000, 7);
    for (i, b) in whole.iter_mut().enumerate().skip(0x500) {
        *b = (i % 251) as u8;
    }
    // A name that is no trouble in a file, and would be in JSON or in an address.
    let name = |i: u32| format!("{d}/It's 100% <a>&b?#_{i}.pkg");
    let write = |n: u32| {
        for (i, part) in whole.chunks(40_000).enumerate().take(n as usize) {
            std::fs::write(name(i as u32), part).unwrap();
        }
    };
    let start = |path: String| {
        let c = &c;
        async move {
            text(
                c,
                gen::METHOD_PKG_INSTALL,
                json!({"op":"start","path": path}),
            )
            .await
            .unwrap()
        }
    };
    write(2);
    let r = start(name(0)).await;
    assert_eq!(
        (r["err"].as_str(), r["part"].as_str()),
        (Some("part_missing"), Some("It's 100% <a>&b?#_2.pkg")),
        "{r}"
    );
    write(3);
    std::fs::write(name(1), &whole[40_000..70_000]).unwrap();
    let r = start(name(0)).await;
    assert_eq!(
        (r["err"].as_str(), r["part"].as_str()),
        (Some("part_size"), Some("It's 100% <a>&b?#_1.pkg")),
        "{r}"
    );
    write(3);
    let served = |task: &serde_json::Value| {
        let t = bgft_tasks().into_iter().find(|t| t["task"] == *task);
        t.expect("the installer's task")["url"]
            .as_str()
            .unwrap()
            .to_string()
    };
    let gone = |url: &str| {
        let host = url["http://".len()..]
            .split('/')
            .next()
            .unwrap()
            .to_string();
        for _ in 0..200 {
            if std::net::TcpStream::connect(&host).is_err() {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        false
    };
    // Done.
    let r = start(name(0)).await;
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(
        (&r["parts"], &r["size"], &r["title_id"], &r["type"]),
        (
            &json!(3),
            &json!(90_000),
            &json!("CUSA00050"),
            &json!("PS4GD")
        )
    );
    let url = served(&r["task"]);
    assert!(
        url.starts_with("http://127.0.0.1:") && url.ends_with(&format!("/{cid}.pkg")),
        "{url}"
    );
    let (status, body) = fetch(&url, "bytes=39990-80009");
    assert!(status.contains("206"), "{status}");
    assert_eq!(body, whole[39_990..=80_009]);
    // The helper says that a newer one in its place would cut this off.
    let st = c.node_status(CONSOLE).await.unwrap();
    assert!(st.caps.unwrap().contains("\"install\":1"));
    let ask = json!({"op":"status","task": r["task"].to_string()});
    let st = text(&c, gen::METHOD_PKG_INSTALL, ask).await.unwrap();
    assert_eq!(st["transferred"], 90_000, "{st}");
    assert!(gone(&url));
    // Cancelled.
    let r = start(name(0)).await;
    let url = served(&r["task"]);
    assert!(fetch(&url, "bytes=0-3").0.contains("206"));
    let r = text(&c, gen::METHOD_INSTALL_CANCEL, json!({"task": r["task"]}))
        .await
        .unwrap();
    assert_eq!(r["ok"], true, "{r}");
    assert!(gone(&url));
    // Refused by the PS4. The parts are as they were, and nothing was put beside them.
    unsafe { ffi::ctest_mark_installed(CString::new(cid).unwrap().as_ptr()) };
    let r = start(name(0)).await;
    assert_eq!(
        (r["err"].as_str(), r["already_installed"].as_bool()),
        (Some("refused"), Some(true)),
        "{r}"
    );
    let st = c.node_status(CONSOLE).await.unwrap();
    assert!(st.caps.unwrap().contains("\"install\":0"));
    assert_eq!(std::fs::read_dir(&d).unwrap().count(), 3);
    for (i, part) in whole.chunks(40_000).enumerate() {
        assert_eq!(std::fs::read(name(i as u32)).unwrap(), part);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn uninstall_a_game_or_its_patch() {
    let h = helper(Trust::Launcher);
    let c = h.client();
    unsafe { ffi::ctest_mark_installed(CString::new("CUSA00030").unwrap().as_ptr()) };
    let (games, patches) = unsafe { (ffi::ctest_uninstalls(0), ffi::ctest_uninstalls(1)) };
    let r = text(
        &c,
        gen::METHOD_PKG_INSTALL,
        json!({"op":"uninstall","title_id":"CUSA00030","what":"patch"}),
    )
    .await
    .unwrap();
    assert_eq!(r, json!({"ok":true,"title_id":"CUSA00030"}));
    assert_eq!(unsafe { ffi::ctest_uninstalls(1) }, patches + 1);
    let r = text(
        &c,
        gen::METHOD_PKG_INSTALL,
        json!({"op":"uninstall","title_id":"CUSA00030"}),
    )
    .await
    .unwrap();
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(unsafe { ffi::ctest_uninstalls(0) }, games + 1);
    let r = text(
        &c,
        gen::METHOD_PKG_INSTALL,
        json!({"op":"uninstall","title_id":"CUSA00031"}),
    )
    .await
    .unwrap();
    assert_eq!(r["err"], "not_installed", "{r}");
    // The update a game left behind goes without the game.
    let r = text(
        &c,
        gen::METHOD_PKG_INSTALL,
        json!({"op":"uninstall","title_id":"CUSA00031","what":"patch"}),
    )
    .await
    .unwrap();
    assert_eq!(r["ok"], true, "{r}");
    let r = text(
        &c,
        gen::METHOD_PKG_INSTALL,
        json!({"op":"uninstall","title_id":"../etc"}),
    )
    .await
    .unwrap();
    assert_eq!(r["err"], "bad_request", "{r}");
}

#[tokio::test(flavor = "multi_thread")]
async fn syslog_answers_the_newest_kernel_lines() {
    let h = helper(Trust::Launcher);
    let c = h.client();
    let text_in = "<6>one\n<6>two\n<6>three is the newest\n";
    unsafe { ffi::ctest_set_msgbuf(CString::new(text_in).unwrap().as_ptr()) };
    let r = c
        .call(
            CONSOLE,
            gen::METHOD_LOG_SYSLOG,
            b"{}",
            std::time::Duration::from_secs(10),
        )
        .await
        .expect("log.syslog");
    let s = String::from_utf8(r).unwrap();
    assert!(s.contains("three is the newest"), "{s:?}");
    let r = c
        .call(
            CONSOLE,
            gen::METHOD_LOG_SYSLOG,
            br#"{"max_bytes":30}"#,
            std::time::Duration::from_secs(10),
        )
        .await
        .unwrap();
    assert!(r.len() <= 30, "{}", r.len());
    assert!(String::from_utf8(r).unwrap().ends_with("newest\n"));
}

#[tokio::test(flavor = "multi_thread")]
async fn klog_without_the_device_is_an_io_error() {
    let h = helper(Trust::Launcher);
    let c = h.client();
    match c
        .call(
            CONSOLE,
            gen::METHOD_LOG_KLOG,
            b"{}",
            std::time::Duration::from_secs(10),
        )
        .await
    {
        Err(ava1::Ava1Error::Refused { code, message }) => {
            assert_eq!(code, ava1::gen::ERR_IO);
            assert!(message.starts_with("klog_"), "{message}");
        }
        other => panic!("{other:?}"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn fan_threshold_checks_its_range_before_the_device() {
    let h = helper(Trust::Launcher);
    let c = h.client();
    for bad in [
        json!({"op":"set","celsius":59}),
        json!({"op":"set","celsius":80}),
        json!({"op":"set"}),
    ] {
        let r = text(&c, gen::METHOD_HW_FAN_THRESHOLD, bad.clone())
            .await
            .unwrap();
        assert_eq!(r["ok"], false, "{bad}: {r}");
        assert!(
            r["err"] == "out_of_range" || r["err"] == "bad_request",
            "{bad}: {r}"
        );
    }
    // This computer has no fan device: the helper says so instead of pretending.
    let r = text(&c, gen::METHOD_HW_FAN_THRESHOLD, json!({"op":"get"}))
        .await
        .unwrap();
    assert_eq!(r["ok"], false, "{r}");
    assert_eq!(r["err"], "unavailable", "{r}");
}

#[tokio::test(flavor = "multi_thread")]
async fn methods_answer_concurrently_without_mixing_replies() {
    let h = helper(Trust::Launcher);
    let c = std::sync::Arc::new(h.client());
    c.node_status(CONSOLE).await.unwrap(); // one session for all of them
                                           // Each reply must be its own call's: time.get has "unix", hw.temps "cpu", app.lifecycle
                                           // "running". The helper runs at most 8 calls of one session at once and answers "busy"
                                           // to more: the client keeps under that and asks again, so all of them are answered.
    let round = |n: usize| {
        let c = c.clone();
        async move {
            let mut tasks = Vec::new();
            for i in 0..n {
                let c = c.clone();
                tasks.push(tokio::spawn(async move {
                    let (m, body, field) = match i % 3 {
                        0 => (gen::METHOD_TIME_GET, Value::Null, "unix"),
                        1 => (gen::METHOD_HW_TEMPS, Value::Null, "cpu"),
                        _ => (
                            gen::METHOD_APP_LIFECYCLE,
                            json!({"op":"running"}),
                            "running",
                        ),
                    };
                    let v = text(&c, m, body)
                        .await
                        .unwrap_or_else(|e| panic!("method {m}: {e}"));
                    assert!(v.get(field).is_some(), "method {m} got another reply: {v}");
                }));
            }
            for t in tasks {
                t.await.unwrap();
            }
        }
    };
    round(8).await;
    round(40).await;
}
