//! Keeps the computer from going to sleep while there is a reason to (the page's lib/holdAwake.ts:
//! a job that runs, a Remote Play stream, the owner's switch): a computer that slept in the middle
//! of a long upload ended it. Reasons are named, and the system's hold is on while any is left.
//! Desktop only.
//!
//!   macOS:   `caffeinate -disu -w <this app>`
//!   Linux:   `systemd-inhibit --what=idle:sleep ...` (nothing without systemd)
//!   Windows: a power request (`PowerCreateRequest`), system and display

use std::collections::HashSet;
#[cfg(target_os = "windows")]
use std::ffi::c_void;
use std::sync::{Mutex, PoisonError};

/// The system's hold, let go when dropped.
enum Handle {
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    // Held for its drop, which ends it.
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    Process(tokio::process::Child),
    /// The power request's HANDLE, kept as an integer so `Handle` stays `Send`.
    #[cfg(target_os = "windows")]
    WinPowerRequest(isize),
}

impl Drop for Handle {
    fn drop(&mut self) {
        match self {
            // The child's own drop kills it (`kill_on_drop`). On Linux what it started goes too:
            // a kill reaches only systemd-inhibit, and its `sh` would loop on until the app quit.
            #[cfg(target_os = "macos")]
            Handle::Process(_) => {}
            #[cfg(target_os = "linux")]
            Handle::Process(child) => {
                if let Some(pid) = child.id() {
                    kill_process_group(pid);
                }
            }
            #[cfg(target_os = "windows")]
            Handle::WinPowerRequest(request) => {
                let request = *request as *mut c_void;
                // SAFETY: our own open handle, closed once. A request that fails to clear is
                // dropped when its handle closes.
                unsafe {
                    PowerClearRequest(request, POWER_REQUEST_DISPLAY_REQUIRED);
                    PowerClearRequest(request, POWER_REQUEST_SYSTEM_REQUIRED);
                    CloseHandle(request);
                }
            }
        }
    }
}

struct Holder {
    handle: Option<Handle>,
    reasons: Option<HashSet<String>>,
}

static HOLDER: Mutex<Holder> = Mutex::new(Holder {
    handle: None,
    reasons: None,
});

/// The page starts or ends a reason to stay awake. Whether the computer is held awake now. Async:
/// starting a process needs the async runtime.
#[tauri::command]
pub async fn keep_awake(reason: String, on: bool) -> Result<bool, String> {
    let mut h = HOLDER.lock().unwrap_or_else(PoisonError::into_inner);
    let reasons = h.reasons.get_or_insert_with(HashSet::new);
    if on {
        reasons.insert(reason);
    } else {
        reasons.remove(&reason);
    }
    let want = !reasons.is_empty();
    if !want {
        h.handle = None;
    } else if h.handle.is_none() {
        h.handle = acquire_inhibitor()?;
    }
    Ok(h.handle.is_some())
}

/// Whether this computer can be held awake: Linux needs systemd.
#[tauri::command]
pub fn keep_awake_supported() -> bool {
    supported()
}

fn supported() -> bool {
    #[cfg(target_os = "linux")]
    {
        ["/usr/bin/systemd-inhibit", "/bin/systemd-inhibit"]
            .iter()
            .any(|p| std::path::Path::new(p).exists())
    }
    #[cfg(not(target_os = "linux"))]
    {
        true
    }
}

/// The app is quitting: a static is never dropped.
pub fn release_on_exit() {
    let mut h = HOLDER.lock().unwrap_or_else(PoisonError::into_inner);
    h.reasons = None;
    h.handle = None;
}

/// caffeinate's arguments: the four assertions, held only while `app_pid` runs (`-w`). Kill on
/// drop and the exit handler cover a clean exit only; after a crash, a Force Quit or a SIGTERM
/// caffeinate passed to launchd and kept the Mac and its display awake until a reboot.
#[cfg(any(target_os = "macos", test))]
fn caffeinate_args(app_pid: u32) -> Vec<String> {
    vec!["-disu".into(), "-w".into(), app_pid.to_string()]
}

#[cfg(target_os = "macos")]
fn acquire_inhibitor() -> Result<Option<Handle>, String> {
    use tokio::process::Command;
    // -d keep display awake, -i keep system awake, -s prevent system sleep,
    // -u assert user activity. Combined flags cover both idle sleep and
    // display sleep.
    let child = Command::new("caffeinate")
        .args(caffeinate_args(std::process::id()))
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("spawn caffeinate: {e}"))?;
    Ok(Some(Handle::Process(child)))
}

#[cfg(target_os = "linux")]
fn acquire_inhibitor() -> Result<Option<Handle>, String> {
    use tokio::process::Command;
    if !supported() {
        return Ok(None);
    }
    // Held only while this app runs: a `sleep infinity` would outlive an app that was killed and
    // keep the computer from sleeping until it restarts.
    let script = hold_while_alive_script(std::process::id());
    let mut cmd = Command::new("systemd-inhibit");
    cmd.args([
        "--what=idle:sleep",
        "--who=ps4upload",
        "--why=active transfer",
        "sh",
        "-c",
        script.as_str(),
    ])
    // A process group of its own, which dropping the hold ends as one.
    .process_group(0)
    .kill_on_drop(true);
    // The hold is a system shell: with an AppImage's library paths it died at once, and
    // the inhibitor ended with it while the app still showed the PC as kept awake.
    crate::self_install::without_appimage_env(
        cmd.as_std_mut(),
        std::env::var_os("APPIMAGE").is_some(),
    );
    let child = cmd
        .spawn()
        .map_err(|e| format!("spawn systemd-inhibit: {e}"))?;
    Ok(Some(Handle::Process(child)))
}

// ─── Windows: power request ────────────────────────────────────────
//
// Inline FFI declarations instead of pulling in the `windows` or
// `winapi` crates: four kernel32 calls and a few constants, and
// `extern "system"` with raw function prototypes keeps the desktop
// crate's dep graph lean (the windows crate family averages 20+
// transitive deps for a meaningful build).
//
// A power request is a kernel object owned by its handle, so the hold
// can be released from any thread. That matters here: these commands
// run on tokio worker threads, and the acquire and release of one hold
// usually land on different workers (`SetThreadExecutionState` is per
// thread). `powercfg /requests` lists it.
#[cfg(target_os = "windows")]
#[allow(non_snake_case)]
extern "system" {
    fn PowerCreateRequest(context: *const ReasonContext) -> *mut c_void;
    fn PowerSetRequest(request: *mut c_void, request_type: i32) -> i32;
    fn PowerClearRequest(request: *mut c_void, request_type: i32) -> i32;
    fn CloseHandle(handle: *mut c_void) -> i32;
}

/// `REASON_CONTEXT`. Its C `Reason` field is a union; with
/// `POWER_REQUEST_CONTEXT_SIMPLE_STRING` only the leading
/// `SimpleReasonString` pointer is read, and the unused fields after it
/// give the struct the size of the union's larger `Detailed` arm.
#[cfg(target_os = "windows")]
#[repr(C)]
struct ReasonContext {
    version: u32,
    flags: u32,
    simple_reason_string: *const u16,
    _localized_reason_id: u32,
    _reason_string_count: u32,
    _reason_strings: *const c_void,
}

#[cfg(target_os = "windows")]
const POWER_REQUEST_CONTEXT_VERSION: u32 = 0;
#[cfg(target_os = "windows")]
const POWER_REQUEST_CONTEXT_SIMPLE_STRING: u32 = 0x1;
#[cfg(target_os = "windows")]
const POWER_REQUEST_DISPLAY_REQUIRED: i32 = 0;
#[cfg(target_os = "windows")]
const POWER_REQUEST_SYSTEM_REQUIRED: i32 = 1;
#[cfg(target_os = "windows")]
const INVALID_HANDLE_VALUE: *mut c_void = -1isize as *mut c_void;

#[cfg(target_os = "windows")]
fn acquire_inhibitor() -> Result<Option<Handle>, String> {
    // Shown next to the process in `powercfg /requests`.
    let reason: Vec<u16> = "PS4Upload: keeping the computer awake"
        .encode_utf16()
        .chain(Some(0))
        .collect();
    let context = ReasonContext {
        version: POWER_REQUEST_CONTEXT_VERSION,
        flags: POWER_REQUEST_CONTEXT_SIMPLE_STRING,
        simple_reason_string: reason.as_ptr(),
        _localized_reason_id: 0,
        _reason_string_count: 0,
        _reason_strings: std::ptr::null(),
    };
    let request = unsafe { PowerCreateRequest(&context) };
    if request == INVALID_HANDLE_VALUE {
        return Err(format!(
            "PowerCreateRequest failed: {}",
            std::io::Error::last_os_error()
        ));
    }
    // SystemRequired prevents automatic sleep; DisplayRequired prevents
    // screen blanking. Matches macOS `caffeinate -d -i -s` semantics.
    for request_type in [
        POWER_REQUEST_SYSTEM_REQUIRED,
        POWER_REQUEST_DISPLAY_REQUIRED,
    ] {
        if unsafe { PowerSetRequest(request, request_type) } == 0 {
            // Rare; restrictive Group Policy is the usual cause. Surface
            // it as a UI-visible error so users know why the toggle
            // bounced back off.
            let err = std::io::Error::last_os_error();
            unsafe { CloseHandle(request) };
            return Err(format!("PowerSetRequest failed: {err}"));
        }
    }
    Ok(Some(Handle::WinPowerRequest(request as isize)))
}

/// Ends the process group `leader` leads (it was started with `process_group(0)`).
#[cfg(any(target_os = "linux", all(test, unix)))]
fn kill_process_group(leader: u32) {
    if let Ok(pgid) = i32::try_from(leader) {
        // SAFETY: plain syscall; the group is one this app started and has not reaped the leader of.
        unsafe {
            libc::killpg(pgid, libc::SIGKILL);
        }
    }
}

/// The command `systemd-inhibit` runs: it holds the inhibitor until process `pid` (this app) is
/// gone, checking every few seconds.
#[cfg(any(target_os = "linux", test))]
fn hold_while_alive_script(pid: u32) -> String {
    format!("while kill -0 {pid} 2>/dev/null; do sleep 5; done")
}

#[cfg(test)]
mod hold_tests {
    use super::hold_while_alive_script;

    #[cfg(unix)]
    #[tokio::test]
    async fn ending_the_group_ends_the_process_the_hold_started() {
        // Killing systemd-inhibit alone left its `sh` and `sleep` behind, one pair per
        // transfer. Stands in for it: a shell that starts a child and waits for it.
        use super::kill_process_group;
        use tokio::io::AsyncBufReadExt;
        let mut leader = tokio::process::Command::new("sh")
            .args(["-c", "sleep 300 & echo $!; wait"])
            .stdout(std::process::Stdio::piped())
            .process_group(0)
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let mut lines = tokio::io::BufReader::new(leader.stdout.take().unwrap()).lines();
        let sleeper: i32 = lines.next_line().await.unwrap().unwrap().parse().unwrap();
        let alive = |pid: i32| unsafe { libc::kill(pid, 0) } == 0;
        assert!(alive(sleeper));

        kill_process_group(leader.id().unwrap());
        leader.wait().await.unwrap();
        let started = std::time::Instant::now();
        while alive(sleeper) && started.elapsed() < std::time::Duration::from_secs(5) {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        assert!(!alive(sleeper), "the child went with the group");
    }

    #[test]
    fn the_hold_ends_when_the_app_is_gone() {
        let script = hold_while_alive_script(4_000_000);
        assert_eq!(
            script,
            "while kill -0 4000000 2>/dev/null; do sleep 5; done"
        );
        // A pid that doesn't exist: the loop ends at once.
        let out = std::process::Command::new("sh")
            .args(["-c", &script])
            .status()
            .unwrap();
        assert!(out.success());
    }

    /// macOS: caffeinate lets go when the app is gone, however it went.
    #[test]
    fn caffeinate_holds_only_while_the_app_runs() {
        assert_eq!(super::caffeinate_args(4321), ["-disu", "-w", "4321"]);
    }

    /// The real caffeinate, told to wait for a process that ends: it ends with it.
    #[cfg(target_os = "macos")]
    #[test]
    fn caffeinate_ends_with_the_process_it_waits_for() {
        let mut stand_in = std::process::Command::new("sleep")
            .arg("1")
            .spawn()
            .unwrap();
        let mut c = std::process::Command::new("caffeinate")
            .args(super::caffeinate_args(stand_in.id()))
            .spawn()
            .unwrap();
        stand_in.wait().unwrap();
        let started = std::time::Instant::now();
        let ended = loop {
            if c.try_wait().unwrap().is_some() {
                break true;
            }
            if started.elapsed() > std::time::Duration::from_secs(10) {
                let _ = c.kill();
                let _ = c.wait();
                break false;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        };
        assert!(ended, "caffeinate outlived the process it held for");
    }
}
