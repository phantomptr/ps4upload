//! Keeping this computer awake while it moves data for a PS4: an upload, a package the PS4
//! downloads from here, a backup, a copy from a network source or a package being made. A
//! computer left alone with a long upload otherwise went to sleep in the middle of it.
//!
//! Only automatic sleep is held off: the screen may go dark, and someone who puts the computer to
//! sleep or closes the lid still does. The hold ends with the work, and with this engine however
//! it ends:
//!
//! - macOS: `caffeinate -i -s -w <this engine>`;
//! - Linux: `systemd-inhibit ... cat`, whose input is ours (`cat` ends when it closes); none where
//!   systemd is not there, as in the Docker image;
//! - Windows: a power request, which the system drops with the process.
//!
//! Phones have their own way (the app's).

use std::time::{Duration, Instant};

use crate::AppState;

/// How often the engine looks whether there is work.
const LOOK: Duration = Duration::from_secs(5);
/// The hold stays this long after the last work: the next item of a list starts meanwhile.
const LINGER: Duration = Duration::from_secs(30);
/// A package the PS4 asked for within this long is still being downloaded.
const SERVED: Duration = Duration::from_secs(10 * 60);

/// Looks after the hold from now on.
pub fn start(st: AppState) {
    if !hold::POSSIBLE {
        return;
    }
    tokio::spawn(async move {
        let mut held: Option<hold::Hold> = None;
        let mut worked: Option<Instant> = None;
        // A computer that refuses is asked once for each stretch of work.
        let mut refused = false;
        loop {
            if busy(&st) {
                worked = Some(Instant::now());
            }
            let wanted = worked.is_some_and(|t| t.elapsed() < LINGER);
            match (wanted, held.is_some()) {
                (true, false) if !refused => match hold::Hold::take() {
                    Ok(h) => {
                        ps4upload_core::clog!(Info, "general", "keeping this computer awake");
                        held = Some(h);
                    }
                    Err(e) => {
                        ps4upload_core::clog!(
                            Warn,
                            "general",
                            "cannot keep this computer awake: {e}"
                        );
                        refused = true;
                    }
                },
                (false, true) => {
                    held = None;
                    ps4upload_core::clog!(Info, "general", "this computer may sleep again");
                }
                (false, false) => refused = false,
                _ => {}
            }
            tokio::time::sleep(LOOK).await;
        }
    });
}

/// Whether this computer moves data for a PS4 now.
pub fn busy(st: &AppState) -> bool {
    st.transfers.any_running()
        || st.pkg_host.any_served_within(SERVED)
        || st.saves_auto.any_running()
        || crate::console_backup::any_running()
        || st.schedules.any_running()
        || crate::sources::fetch::any_running()
        || st.fpkg.any_running()
        || !st.archive_links.working().is_empty()
        || !st.payload_waits.working().is_empty()
        // Someone plays through this computer from another device: nobody is at this one.
        || crate::join::self_play::playing().is_some()
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
mod hold {
    use std::process::{Child, Command, Stdio};

    pub const POSSIBLE: bool = true;

    /// Dropped: the computer may sleep again.
    pub struct Hold(Child);

    impl Hold {
        pub fn take() -> std::io::Result<Hold> {
            command()
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                // An AppImage's own libraries are not for the system's programs.
                .env_remove("LD_LIBRARY_PATH")
                .spawn()
                .map(Hold)
        }
    }

    impl Drop for Hold {
        fn drop(&mut self) {
            // Its input closes, which is what ends the Linux one whole.
            drop(self.0.stdin.take());
            if cfg!(target_os = "macos") {
                let _ = self.0.kill();
            }
            let _ = self.0.wait();
        }
    }

    #[cfg(target_os = "macos")]
    fn command() -> Command {
        let mut c = Command::new("/usr/bin/caffeinate");
        c.args(["-i", "-s", "-w", &std::process::id().to_string()]);
        c
    }

    #[cfg(target_os = "linux")]
    fn command() -> Command {
        let mut c = Command::new("systemd-inhibit");
        c.args([
            "--what=idle:sleep",
            "--who=PS4Upload",
            "--why=Sending files to a PS4",
            "cat",
        ]);
        c
    }
}

#[cfg(windows)]
mod hold {
    use std::ffi::c_void;

    pub const POSSIBLE: bool = true;

    #[allow(non_snake_case)]
    extern "system" {
        fn PowerCreateRequest(context: *const ReasonContext) -> *mut c_void;
        fn PowerSetRequest(request: *mut c_void, request_type: i32) -> i32;
        fn CloseHandle(handle: *mut c_void) -> i32;
    }

    /// `REASON_CONTEXT` with a simple string: the fields after it only give it the size of its
    /// larger form, and are not read.
    #[repr(C)]
    struct ReasonContext {
        version: u32,
        flags: u32,
        reason: *const u16,
        _id: u32,
        _count: u32,
        _strings: *const c_void,
    }

    const SIMPLE_STRING: u32 = 1;
    const SYSTEM_REQUIRED: i32 = 1;
    const INVALID_HANDLE: isize = -1;

    /// Dropped: the computer may sleep again. (A handle kept as a number is free to move between
    /// threads, and a power request may be let go from any of them.)
    pub struct Hold(isize);

    impl Hold {
        pub fn take() -> std::io::Result<Hold> {
            let reason: Vec<u16> = "PS4Upload: sending files to a PS4"
                .encode_utf16()
                .chain(Some(0))
                .collect();
            let context = ReasonContext {
                version: 0,
                flags: SIMPLE_STRING,
                reason: reason.as_ptr(),
                _id: 0,
                _count: 0,
                _strings: std::ptr::null(),
            };
            // SAFETY: `context` and its string live through the call, which copies them.
            let h = unsafe { PowerCreateRequest(&context) };
            if h as isize == INVALID_HANDLE {
                return Err(std::io::Error::last_os_error());
            }
            let hold = Hold(h as isize);
            // SAFETY: the handle was just made and is ours.
            if unsafe { PowerSetRequest(h, SYSTEM_REQUIRED) } == 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(hold)
        }
    }

    impl Drop for Hold {
        fn drop(&mut self) {
            // SAFETY: the handle is ours and closed once; closing it ends the request.
            unsafe { CloseHandle(self.0 as *mut c_void) };
        }
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
mod hold {
    pub const POSSIBLE: bool = false;

    pub struct Hold;

    impl Hold {
        pub fn take() -> std::io::Result<Hold> {
            Err(std::io::ErrorKind::Unsupported.into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_work_keeps_the_computer_awake() {
        let st = crate::tests::state(None);
        assert!(!st.pkg_host.any_served_within(SERVED) && !st.transfers.any_running());
        // A package that was only registered is not being downloaded yet; one asked for is.
        let token = st.pkg_host.register(std::path::Path::new("/x.pkg"), 1);
        assert!(!st.pkg_host.any_served_within(SERVED));
        st.pkg_host.ask_for(&token);
        assert!(st.pkg_host.any_served_within(SERVED));
        assert!(busy(&st));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_hold_ends_when_it_is_dropped() {
        let t = Instant::now();
        drop(hold::Hold::take().unwrap());
        assert!(t.elapsed() < Duration::from_secs(5));
    }
}
