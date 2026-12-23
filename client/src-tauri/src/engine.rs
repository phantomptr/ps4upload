//! The `ps4upload-engine` sidecar: find it, start it, wait until `/api/version` answers, stop it
//! when the app exits. The same lifecycle as PS5Upload's shell, trimmed to the essentials.
//!
//! The engine listens on 127.0.0.1:19310 (PS5Upload's is 19113, so both can run on one computer).
//! An engine of this version already answering there is used as it is and never stopped by this
//! app: one the developer runs from `make engine`, say. Anything else on that port (another
//! program, an engine of another version) is left alone too: this app's engine then goes on a
//! port of its own from [`SPARE_PORTS`], which the page is told ([`page_script`]).
//!
//! An engine that ends by itself is started again ([`watch`]).

use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::Duration;

use tokio::process::{Child, Command};
use tokio::sync::Mutex;
use tokio::time::{sleep, timeout, Instant};

pub use crate::engine_probe::ENGINE_HOST;
use crate::engine_probe::{
    answer_on, note_start, version_on, Answer, ENGINE_PORT, READINESS_PROBE,
};

const READINESS_TIMEOUT: Duration = Duration::from_secs(30);
const READINESS_POLL: Duration = Duration::from_millis(200);
/// How long `stop()` gives the engine to exit on its own after its stdin closes.
const SHUTDOWN_EOF_GRACE: Duration = Duration::from_secs(2);

#[cfg(windows)]
const ENGINE_FILE: &str = "ps4upload-engine.exe";
#[cfg(not(windows))]
const ENGINE_FILE: &str = "ps4upload-engine";

/// Tried in order when 19310 is taken. PS4Upload's own block (engine lib.rs, DEFAULT_PORT), then
/// some far from it: Windows sets ports aside a hundred at a time (Hyper-V, WSL, Docker), and one
/// such range takes the whole block. Also what the page may connect to (tauri.conf.json,
/// `connect-src`).
const SPARE_PORTS: &[u16] = &[
    19314, 19315, 19316, 19317, 19318, 19319, 14310, 24310, 29310,
];
/// An engine that ended by itself is started again this many times in [`RESTART_WINDOW`]: one
/// that cannot stay up is left for the page's Restart button.
const MAX_RESTARTS: usize = 3;
const RESTART_WINDOW: Duration = Duration::from_secs(10 * 60);
const WATCH_EVERY: Duration = Duration::from_secs(2);

/// The engine's version when it is this app's: they are released together.
const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Where the engine listens this run: chosen once, before the window opens.
static PORT: OnceLock<u16> = OnceLock::new();

/// The engine this app started, if any.
static CHILD: Mutex<Option<Child>> = Mutex::const_new(None);

/// The bundled helper the first start was given, kept for a restart.
static HELPER_ELF: OnceLock<Option<PathBuf>> = OnceLock::new();

/// Where the engine binary is, first found wins:
/// 1. `PS4UPLOAD_ENGINE_BIN` (a developer's own build anywhere);
/// 2. next to this app's executable (where a bundle puts its sidecar);
/// 3. in a debug build, the repo's `engine/target/{debug,release}` (`make engine`).
pub fn find_engine_binary() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("PS4UPLOAD_ENGINE_BIN").map(PathBuf::from) {
        if p.is_file() {
            return Some(p);
        }
    }
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|d| d.to_path_buf()))
    {
        let beside = dir.join(ENGINE_FILE);
        if beside.is_file() {
            return Some(beside);
        }
    }
    if cfg!(debug_assertions) {
        // client/src-tauri -> repo root.
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        for profile in ["debug", "release"] {
            let p = root.join("engine/target").join(profile).join(ENGINE_FILE);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

/// The engine's port.
pub fn port() -> u16 {
    PORT.get().copied().unwrap_or(ENGINE_PORT)
}

/// Choose the engine's port, before the window (whose page is told of it) opens.
pub fn choose_port() {
    let port = tauri::async_runtime::block_on(pick_port(
        ENGINE_PORT,
        SPARE_PORTS,
        port_free,
        |p| async move { answer_on(p).await.is_some_and(|a| usable(&a, false)) },
    ));
    if port != ENGINE_PORT {
        eprintln!("[engine] port {ENGINE_PORT} is taken: using {port}");
    }
    let _ = PORT.set(port);
}

/// Whether the engine that answered is one this app can use. `started`: the app started it itself,
/// which may be inside a container too (a toolbox).
fn usable(a: &Answer, started: bool) -> bool {
    a.version == VERSION && (started || !a.container)
}

/// Whether the engine can listen on `port`. Binding alone does not tell on macOS and Windows: it
/// works beside a program that listens on every interface (the engine asks the same way, net.rs).
fn port_free(port: u16) -> bool {
    let here = std::net::SocketAddr::from((std::net::Ipv4Addr::LOCALHOST, port));
    if std::net::TcpStream::connect_timeout(&here, std::time::Duration::from_millis(300)).is_ok() {
        return false;
    }
    // Closed again before the next question, or it would be in its own way.
    let here_free = std::net::TcpListener::bind(here).is_ok();
    here_free && every_interface_free(port)
}

/// Whether `port` can be had on every interface, as the engine takes it: a program on one of this
/// computer's other addresses can be in the way there alone. Only bound, never listened on: that
/// is what makes a firewall ask about the app itself.
fn every_interface_free(port: u16) -> bool {
    let Ok(s) = tokio::net::TcpSocket::new_v4() else {
        return true;
    };
    // As a listener does there: a port whose last connections are still closing is free.
    #[cfg(unix)]
    let _ = s.set_reuseaddr(true);
    s.bind((std::net::Ipv4Addr::UNSPECIFIED, port).into())
        .is_ok()
}

/// The usual port when it is free or an engine this app can use has it; else the first spare
/// one that is free or has such an engine; else the usual one, where the start then says what
/// is wrong.
async fn pick_port<F, O, R>(usual: u16, spare: &[u16], free: F, ours: O) -> u16
where
    F: Fn(u16) -> bool,
    O: Fn(u16) -> R,
    R: std::future::Future<Output = bool>,
{
    for p in std::iter::once(usual).chain(spare.iter().copied()) {
        if free(p) || ours(p).await {
            return p;
        }
    }
    usual
}

/// Tells the page where the engine is (api/engine.ts), before any of its own scripts run.
pub fn page_script() -> String {
    format!("window.__PS4U_ENGINE_PORT__ = {};", port())
}

/// Start the engine and wait until it answers. Idempotent: an engine already answering (ours
/// or not) is used as it is.
///
/// `helper_elf`: the helper the app bundles (`<resource dir>/ps4upload.elf` in a release build),
/// passed as `PS4UPLOAD_HELPER_ELF` for "Send helper". None (a dev build without it) leaves the
/// engine to its own lookup.
pub async fn start(helper_elf: Option<PathBuf>) -> Result<(), String> {
    let res = start_engine(helper_elf).await;
    note_start(res.as_ref().err().map(String::as_str));
    if let Err(e) = &res {
        let _ = crate::crash_hook::write_report(&format!(
            "PS4Upload {VERSION}: the engine did not start\nos: {} {}\nport: {}\nerror: {e}\n",
            std::env::consts::OS,
            std::env::consts::ARCH,
            port(),
        ));
    }
    res
}

async fn start_engine(helper_elf: Option<PathBuf>) -> Result<(), String> {
    let _ = HELPER_ELF.set(helper_elf.clone());
    let mut guard = CHILD.lock().await;
    if answer_on(port())
        .await
        .is_some_and(|a| usable(&a, guard.is_some()))
    {
        if guard.is_none() {
            eprintln!(
                "[engine] using the engine already answering on {ENGINE_HOST}:{}",
                port()
            );
        }
        return Ok(());
    }
    // Our child is registered but not answering: replace it.
    if let Some(mut old) = guard.take() {
        let _ = old.kill().await;
        let _ = old.wait().await;
    }

    let binary = find_engine_binary().ok_or_else(|| {
        format!("{ENGINE_FILE} not found: build it with `make engine`, or set PS4UPLOAD_ENGINE_BIN")
    })?;
    let mut cmd = Command::new(&binary);
    cmd.stdout(std::process::Stdio::inherit())
        .stderr(std::process::Stdio::piped())
        // Piped stdin: the engine's parent watch (PS4UPLOAD_PARENT_WATCH) exits on EOF, which the
        // OS delivers however this process ends (a crash, a forced quit), so no engine is left
        // holding the port.
        .stdin(std::process::Stdio::piped())
        .env("PS4UPLOAD_PARENT_WATCH", "1")
        .env("PS4UPLOAD_ENGINE_PORT", port().to_string())
        .env("RUST_BACKTRACE", "1")
        // The graceful path: the child is killed when its handle drops.
        .kill_on_drop(true);
    if let Some(elf) = &helper_elf {
        cmd.env("PS4UPLOAD_HELPER_ELF", elf);
    }
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("starting {}: {e}", binary.display()))?;
    eprintln!(
        "[engine] started {} (pid {:?})",
        binary.display(),
        child.id()
    );

    let last_lines = LastLines::default();
    if let Some(err) = child.stderr.take() {
        tauri::async_runtime::spawn(pass_on(err, last_lines.clone()));
    }

    let deadline = Instant::now() + READINESS_TIMEOUT;
    loop {
        // Our own, whatever version it says (a developer's build beside an older app).
        if version_on(port()).await.is_some() {
            *guard = Some(child);
            watch();
            return Ok(());
        }
        if let Ok(Some(status)) = child.try_wait() {
            // Its last words may still be on their way through the pipe.
            sleep(READINESS_POLL).await;
            return Err(format!(
                "the engine exited before answering ({status}){}",
                last_lines.after_colon()
            ));
        }
        if Instant::now() >= deadline {
            let _ = child.kill().await;
            let _ = child.wait().await;
            return Err(format!(
                "the engine did not answer {READINESS_PROBE} within {} s{}",
                READINESS_TIMEOUT.as_secs(),
                last_lines.after_colon()
            ));
        }
        sleep(READINESS_POLL).await;
    }
}

/// The engine's latest lines: what it said before it ended says why.
#[derive(Clone, Default)]
struct LastLines(std::sync::Arc<std::sync::Mutex<std::collections::VecDeque<String>>>);

impl LastLines {
    const KEPT: usize = 8;
    const LONGEST: usize = 400;

    fn push(&self, line: &str) {
        let line: String = line.trim().chars().take(Self::LONGEST).collect();
        if line.is_empty() {
            return;
        }
        let mut lines = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if lines.len() >= Self::KEPT {
            lines.pop_front();
        }
        lines.push_back(line);
    }

    /// `:` and the lines, or nothing when it said nothing.
    fn after_colon(&self) -> String {
        let lines = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if lines.is_empty() {
            return String::new();
        }
        format!(":\n{}", Vec::from_iter(lines.iter().cloned()).join("\n"))
    }
}

/// The engine's stderr on to this app's, read to its end whatever happens: an engine whose pipe
/// is full stops at its next line.
async fn pass_on(mut from: tokio::process::ChildStderr, last: LastLines) {
    use tokio::io::{AsyncBufReadExt, BufReader};
    let mut reader = BufReader::new(&mut from);
    let mut line = Vec::new();
    loop {
        line.clear();
        match reader.read_until(b'\n', &mut line).await {
            Ok(0) | Err(_) => return,
            Ok(_) => {
                let text = String::from_utf8_lossy(&line);
                last.push(&text);
                let _ = crate::crash_hook::stderr_line(text.trim_end());
            }
        }
    }
}

/// Start the engine again when it ends by itself (a crash, the system out of memory): without
/// it the app showed an engine that does not answer until someone pressed Restart.
fn watch() {
    static WATCHING: OnceLock<()> = OnceLock::new();
    if WATCHING.set(()).is_err() {
        return;
    }
    tauri::async_runtime::spawn(async {
        let mut restarts = Restarts::default();
        loop {
            sleep(WATCH_EVERY).await;
            let ended = {
                let mut guard = CHILD.lock().await;
                match guard.as_mut().map(Child::try_wait) {
                    Some(Ok(Some(status))) => {
                        // Gone and reaped: nothing left to stop.
                        *guard = None;
                        Some(status)
                    }
                    _ => None,
                }
            };
            let Some(status) = ended else { continue };
            if !restarts.allow(Instant::now()) {
                eprintln!("[engine] ended by itself ({status}), again: not started this time");
                continue;
            }
            eprintln!("[engine] ended by itself ({status}): starting it again");
            if let Err(e) = start(HELPER_ELF.get().cloned().flatten()).await {
                eprintln!("[engine] not started again: {e}");
            }
        }
    });
}

/// The latest restarts, for the limit on them.
#[derive(Default)]
struct Restarts(Vec<Instant>);

impl Restarts {
    fn allow(&mut self, now: Instant) -> bool {
        self.0.retain(|t| now.duration_since(*t) < RESTART_WINDOW);
        if self.0.len() >= MAX_RESTARTS {
            return false;
        }
        self.0.push(now);
        true
    }
}

/// Stop the engine this app started (never one it found running): close its stdin so it can
/// finish on its own terms, then kill it after a short grace. Safe to call twice.
pub async fn stop() {
    let Some(mut child) = CHILD.lock().await.take() else {
        return;
    };
    drop(child.stdin.take());
    if timeout(SHUTDOWN_EOF_GRACE, child.wait()).await.is_err() {
        let _ = child.kill().await;
        let _ = child.wait().await;
    }
}

/// Stop the engine this app started (if any) and start it again, waiting until it answers. An
/// engine this app did not start is never stopped: when one answers, it is used as it is.
pub async fn restart() -> Result<(), String> {
    stop().await;
    start(HELPER_ELF.get().cloned().flatten()).await
}

/// The page's Restart engine button (shown while the engine does not answer).
#[tauri::command]
pub async fn engine_restart() -> Result<(), String> {
    eprintln!("[engine] restart asked from the page");
    restart().await
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn pick(free: &[u16], ours: &[u16]) -> u16 {
        pick_port(
            19310,
            SPARE_PORTS,
            |p| free.contains(&p),
            |p| std::future::ready(ours.contains(&p)),
        )
        .await
    }

    #[tokio::test]
    async fn the_engine_moves_to_a_free_port_when_another_program_has_its_own() {
        assert_eq!(pick(&[19310, 19314], &[]).await, 19310);
        assert_eq!(pick(&[19314, 19315], &[]).await, 19314);
        assert_eq!(pick(&[19316], &[]).await, 19316);
        // Windows has set the whole block aside.
        assert_eq!(pick(&[24310, 29310], &[]).await, 24310);
        // Nothing free: the usual one, and the start says why it fails.
        assert_eq!(pick(&[], &[]).await, 19310);
    }

    #[tokio::test]
    async fn a_port_in_use_is_not_free() {
        // Below the range the system hands out itself, so no other test is given it in between.
        let base = 21000 + (std::process::id() % 8000) as u16;
        let port = (base..base + 100).find(|p| port_free(*p)).unwrap();
        let l = std::net::TcpListener::bind(("127.0.0.1", port)).unwrap();
        assert!(!port_free(port));
        drop(l);
    }

    #[tokio::test]
    async fn an_engine_of_this_version_already_there_is_used() {
        assert_eq!(pick(&[19314], &[19310]).await, 19310);
        assert_eq!(pick(&[19315], &[19314]).await, 19314);
    }

    #[test]
    fn the_page_may_connect_to_every_port_the_engine_can_be_on() {
        let conf: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        for key in ["csp", "devCsp"] {
            let csp = conf["app"]["security"][key].as_str().unwrap();
            for (directive, schemes) in
                [("connect-src", &["http", "ws"][..]), ("img-src", &["http"])]
            {
                let list = csp
                    .split(';')
                    .find(|d| d.trim().starts_with(directive))
                    .unwrap();
                for p in std::iter::once(ENGINE_PORT).chain(SPARE_PORTS.iter().copied()) {
                    for scheme in schemes {
                        let source = format!("{scheme}://127.0.0.1:{p}");
                        assert!(
                            list.split_whitespace().any(|s| s == source),
                            "{key}: {source}"
                        );
                    }
                }
            }
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn the_engines_last_words_are_kept() {
        let last = LastLines::default();
        assert_eq!(last.after_colon(), "");
        let mut child = Command::new("/bin/sh")
            .args(["-c", "for i in 1 2 3 4 5 6 7 8 9; do echo line $i >&2; done; printf 'cannot listen' >&2; exit 1"])
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        pass_on(child.stderr.take().unwrap(), last.clone()).await;
        let _ = child.wait().await;
        let said = last.after_colon();
        assert!(said.starts_with(":\nline 3\n"), "{said}");
        assert!(said.ends_with("\nline 9\ncannot listen"), "{said}");
    }

    #[tokio::test]
    async fn an_engine_that_cannot_stay_up_is_not_started_for_ever() {
        let mut r = Restarts::default();
        let t = Instant::now();
        assert!((0..MAX_RESTARTS).all(|_| r.allow(t)));
        assert!(!r.allow(t));
        assert!(r.allow(t + RESTART_WINDOW));
    }
}
