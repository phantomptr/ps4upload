//! The PS4 helper's C (`payload/src`, the AVA1 library in `third_party/ava1/c`) built for this
//! computer (build.rs) and started in the test process on 127.0.0.1, with a fake PS4 under it
//! (`csrc/fake_ps4.c`). The tests drive it with the engine's own client (`ps4upload-ava1`), so the
//! C and the Rust are checked against each other over a real AVA1 session. Test-only.
//!
//! One helper per test process (the C server is a process-wide singleton): every test in a
//! `tests/*.rs` file shares it, and each test works in its own folder under [`Helper::data`].
#![cfg(unix)]

use std::ffi::{c_char, c_int, CStr, CString};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use ps4upload_ava1::Client;

/// The fake PS4 and the start shim (csrc/).
pub mod ffi {
    use super::*;

    extern "C" {
        pub static mut ava1_trust_slot: [u8; 64];
        pub fn path_policy_test_root(root: *const c_char);

        pub fn ctest_helper_start(firmware: *const c_char, elevated: c_int) -> c_int;
        pub fn ctest_helper_stop(wait_ms: c_int);
        pub fn ctest_port() -> u16;
        pub fn ctest_set_pairing_window(seconds: c_int);
        pub fn ctest_stop_requests() -> c_int;
        pub fn ctest_set_admit_ip(ip: u32);

        pub fn ctest_notification_count() -> u32;
        pub fn ctest_last_notification(out: *mut c_char, cap: usize);
        pub fn ctest_set_neo(neo: c_int);
        /// wake.c: the PS4 said no to the rest, restart or power-off just asked for.
        pub fn wake_rest_refused();
        pub fn ctest_set_temps(cpu: c_int, soc: c_int, rc: c_int);
        pub fn ctest_set_msgbuf(text: *const c_char);
        pub fn ctest_killed(out: *mut c_int, cap: u32) -> u32;
        pub fn ctest_set_usb0(mounted: c_int, unmount_errno: c_int);
        pub fn ctest_unmount_count() -> c_int;
        pub fn ctest_set_big_app(app_id: c_int);
        pub fn ctest_set_launch_rc(rc: c_int);
        pub fn ctest_set_launch_delay_ms(ms: c_int);
        pub fn ctest_count(what: c_int) -> c_int;
        pub fn ctest_last_launch(out: *mut c_char, cap: usize);
        pub fn ctest_set_foreground_user(u: i32);
        pub fn ctest_users(out: *mut c_char, cap: usize);
        pub fn ctest_reg_set_fail(rc: c_int);
        pub fn ctest_reg_clear();
        pub fn ctest_reg_put_int(key: u32, v: i32) -> c_int;
        pub fn ctest_reg_put_str(key: u32, s: *const c_char) -> c_int;
        pub fn ctest_reg_put_bin(key: u32, b: *const u8, n: u32) -> c_int;
        pub fn ctest_reg_get_int(key: u32, v: *mut i32) -> c_int;
        pub fn ctest_reg_get_str(key: u32, buf: *mut c_char, size: u32) -> c_int;
        pub fn ctest_mark_installed(id: *const c_char);
        pub fn ctest_mark_listed(id: *const c_char);
        pub fn ctest_bgft_tasks(out: *mut c_char, cap: usize) -> usize;
        pub fn ctest_bgft_inits() -> c_int;
        pub fn ctest_uninstalls(patches: c_int) -> c_int;
        pub fn ctest_set_modules_off(off: c_int);
    }
}

/// What the fake PS4 counts (`ctest_count`).
#[derive(Clone, Copy)]
pub enum Count {
    Launches = 0,
    Kills = 1,
    Reboots = 2,
    PowerOffs = 3,
    Rests = 4,
}

/// How the engine comes to be trusted by the helper.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Trust {
    /// The engine's key and a launch token stamped into the helper (as sending the ELF does).
    Launcher,
    /// Nothing stamped: the engine is a new device.
    PairingOnly,
}

/// The running helper.
pub struct Helper {
    /// The test process's working folder (`ps4upload-root` below it is the helper's folder).
    pub base: PathBuf,
    /// A folder the helper may write to (the path rules' host-test root), canonical.
    pub data: PathBuf,
    /// The engine's AVA1 folder (identity, trusted consoles, launch tokens).
    pub engine_dir: PathBuf,
    pub port: u16,
    pub trust: Trust,
}

static HELPER: OnceLock<Helper> = OnceLock::new();

/// The console address the client dials.
pub const CONSOLE: &str = "127.0.0.1";

static TURN: Mutex<()> = Mutex::new(());

/// One test's turn with the helper. The helper keeps one session per device: two tests of one
/// process talking to it at once with the engine's key would replace each other's session, so
/// the tests of a file take turns (whatever `--test-threads` says).
pub struct Turn {
    _g: MutexGuard<'static, ()>,
    h: &'static Helper,
}

impl std::ops::Deref for Turn {
    type Target = Helper;
    fn deref(&self) -> &Helper {
        self.h
    }
}

/// The helper of this test process, started on first use with `trust` (later calls get the same
/// one, whatever they ask), for this test's turn.
pub fn helper(trust: Trust) -> Turn {
    let g = TURN.lock().unwrap_or_else(|e| e.into_inner());
    Turn {
        _g: g,
        h: HELPER.get_or_init(|| start(trust, -1)),
    }
}

/// Like [`helper`], with the pairing window the helper opens while nothing is paired (seconds).
pub fn helper_with_pairing_window(trust: Trust, seconds: i32) -> Turn {
    let g = TURN.lock().unwrap_or_else(|e| e.into_inner());
    Turn {
        _g: g,
        h: HELPER.get_or_init(|| start(trust, seconds)),
    }
}

fn start(trust: Trust, pairing_window: i32) -> Helper {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let base = std::env::temp_dir().join(format!("ps4upload-ctest-{}-{nanos}", std::process::id()));
    std::fs::create_dir_all(&base).expect("the test folder");
    // The path rules compare where a path really leads: the folder must be spelled canonically
    // (macOS's temporary folder is a link into /private).
    let base = base.canonicalize().expect("canonical test folder");
    std::env::set_current_dir(&base).expect("enter the test folder");
    let data = base.join("w");
    std::fs::create_dir_all(&data).unwrap();
    // main.c makes the helper's folder before the AVA1 start.
    std::fs::create_dir_all(base.join("ps4upload-root")).unwrap();
    // The C keeps the pointer: the string lives as long as the process. A static holds it, so that
    // the leak check of the weekly soak doesn't count it.
    static ROOT: std::sync::OnceLock<CString> = std::sync::OnceLock::new();
    let root = ROOT.get_or_init(|| CString::new(data.to_str().unwrap()).unwrap());
    unsafe { ffi::path_policy_test_root(root.as_ptr()) };
    let engine_dir = base.join("engine");
    if trust == Trust::Launcher {
        let client = Client::open(&engine_dir).expect("engine identity");
        // SAFETY: before the helper starts nothing else reads the slot.
        let slot: &mut [u8; 64] = unsafe { &mut *std::ptr::addr_of_mut!(ffi::ava1_trust_slot) };
        client.stamp_helper(slot).expect("stamp the launcher key");
    }
    unsafe {
        ffi::ctest_set_pairing_window(pairing_window);
        let rc = ffi::ctest_helper_start(c"9.00".as_ptr(), 1);
        assert_eq!(rc, 0, "the helper did not start");
    }
    let port = unsafe { ffi::ctest_port() };
    assert_ne!(port, 0, "the helper has no port");
    if trust == Trust::Launcher {
        // The first session proves the launch token (the engine trusts a helper it launched).
        // Then the engine keeps the helper's key, as it does after a send, so the tests' many
        // clients (each opened from this folder) all trust it.
        // On its own thread: the caller may be inside a test's runtime.
        let dir = engine_dir.clone();
        let client = std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            let client = Client::open(&dir).unwrap().with_port(port);
            rt.block_on(client.node_status(CONSOLE))
                .expect("the launching engine is trusted through its launch token");
            client
        })
        .join()
        .expect("first session");
        let key = ava1::keys::Identity::load_or_create(&base.join("ps4upload-root/ava/identity"))
            .expect("the helper's identity")
            .public();
        client.trust(key, "PS4").unwrap();
    }
    unsafe { atexit(remove_test_folder) };
    Helper {
        base,
        data,
        engine_dir,
        port,
        trust,
    }
}

impl Helper {
    /// The engine's client (its own identity in [`Helper::engine_dir`]), dialling the helper.
    pub fn client(&self) -> Client {
        Client::open(&self.engine_dir)
            .expect("engine identity")
            .with_port(self.port)
    }

    /// Another device's client, in its own folder: the helper has not met it.
    pub fn stranger(&self, name: &str) -> Client {
        Client::open(&self.base.join(name))
            .expect("identity")
            .with_port(self.port)
    }

    /// A fresh folder for one test under the writable root; its console path.
    pub fn dir(&self, name: &str) -> String {
        let p = self.data.join(name);
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        p.to_str().unwrap().to_string()
    }

    /// The helper's own folder (`/data/ps4upload` on a PS4).
    pub fn helper_root(&self) -> PathBuf {
        self.base.join("ps4upload-root")
    }
}

extern "C" {
    fn atexit(f: extern "C" fn()) -> c_int;
}

/// At the process's exit the test folder goes (the helper is a static: never dropped).
extern "C" fn remove_test_folder() {
    if let Some(h) = HELPER.get() {
        let _ = std::fs::remove_dir_all(&h.base);
    }
}

/// A local folder (outside the helper's roots) for files to send.
pub fn local_dir(name: &str) -> PathBuf {
    let h = HELPER.get().expect("helper started");
    let p = h.base.join("pc").join(name);
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

/// Deterministic test bytes.
pub fn data(n: usize) -> Vec<u8> {
    (0..n).map(|i| (i * 31 + i / 251) as u8).collect()
}

/// A text (JSON) method: its answer parsed, or the refusal.
pub async fn text(
    c: &Client,
    method: u16,
    body: serde_json::Value,
) -> Result<serde_json::Value, ava1::Ava1Error> {
    let b = if body.is_null() {
        Vec::new()
    } else {
        body.to_string().into_bytes()
    };
    let r = c.call(CONSOLE, method, &b, Duration::from_secs(20)).await?;
    Ok(serde_json::from_slice(&r).unwrap_or_else(|e| {
        panic!(
            "method {method}: not JSON ({e}): {}",
            String::from_utf8_lossy(&r)
        )
    }))
}

/// New devices seem to connect from this address ([`None`]: their own, 127.0.0.1).
pub fn new_devices_from(ip: Option<std::net::Ipv4Addr>) {
    let v = ip.map_or(0, |ip| u32::from_ne_bytes(ip.octets()));
    unsafe { ffi::ctest_set_admit_ip(v) }
}

/// The newest notification the "TV" showed.
pub fn last_notification() -> String {
    let mut buf = vec![0 as c_char; 4096];
    unsafe {
        ffi::ctest_last_notification(buf.as_mut_ptr(), buf.len());
        CStr::from_ptr(buf.as_ptr()).to_string_lossy().into_owned()
    }
}

pub fn notification_count() -> u32 {
    unsafe { ffi::ctest_notification_count() }
}

/// The six-digit code in the newest pairing notification.
pub fn pairing_code() -> Option<u32> {
    let n = last_notification();
    let rest = n.split("enter ").nth(1)?;
    rest.get(..6)?.parse().ok()
}

pub fn count(what: Count) -> i32 {
    unsafe { ffi::ctest_count(what as c_int) }
}

/// A C string the fake PS4 fills.
pub fn c_text(f: impl FnOnce(*mut c_char, usize)) -> String {
    let mut buf = vec![0 as c_char; 16384];
    f(buf.as_mut_ptr(), buf.len());
    unsafe { CStr::from_ptr(buf.as_ptr()).to_string_lossy().into_owned() }
}

/// The background installer's tasks, one JSON object each.
pub fn bgft_tasks() -> Vec<serde_json::Value> {
    let mut buf = vec![0 as c_char; 16384];
    let n = unsafe { ffi::ctest_bgft_tasks(buf.as_mut_ptr(), buf.len()) };
    let bytes: Vec<u8> = buf[..n].iter().map(|&c| c as u8).collect();
    String::from_utf8(bytes)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

/// Waits (polling) until `f` holds, up to `secs`.
pub async fn eventually(secs: u64, mut f: impl FnMut() -> bool) -> bool {
    let end = std::time::Instant::now() + Duration::from_secs(secs);
    loop {
        if f() {
            return true;
        }
        if std::time::Instant::now() > end {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

/// `path` relative to the helper's folder exists.
pub fn helper_file(rel: &str) -> Option<Vec<u8>> {
    let h = HELPER.get()?;
    std::fs::read(h.helper_root().join(rel)).ok()
}

/// Waits for a job to end; its last status.
pub async fn wait_job(c: &Client, job: [u8; 16], secs: u64) -> ps4upload_ava1::gen::Status {
    let end = std::time::Instant::now() + Duration::from_secs(secs);
    loop {
        let s = c.job_status(CONSOLE, job).await.expect("job.status");
        // state: 0 running, 1 finished, 2 failed.
        if s.state.unwrap_or(0) != 0 || std::time::Instant::now() > end {
            return s;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

/// Whether `p` is inside the test folder.
pub fn inside(p: &Path) -> bool {
    HELPER.get().is_some_and(|h| p.starts_with(&h.base))
}
