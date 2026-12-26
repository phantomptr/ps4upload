//! The engine's log: every `clog!` line goes to an in-memory ring (`GET /api/logs/recent`), to
//! `engine.log` in the data folder (kept under [`FILE_MAX`], the previous one as
//! `engine.log.old`) and to stderr.

use std::collections::VecDeque;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

use ps4upload_core::log::Lv;
use serde::Serialize;

/// Lines the ring keeps.
pub const RING_MAX: usize = 2000;
/// `engine.log` is started over (the old one kept beside it) past this size.
pub const FILE_MAX: u64 = 4 << 20;
pub const FILE_NAME: &str = "engine.log";

#[derive(Debug, Clone, Serialize)]
pub struct Line {
    /// ms since the Unix epoch.
    pub ts: u64,
    pub level: &'static str,
    pub source: String,
    pub message: String,
}

struct FileSink {
    path: PathBuf,
    file: Option<std::fs::File>,
    size: u64,
}

struct Log {
    ring: Mutex<VecDeque<Line>>,
    file: Mutex<Option<FileSink>>,
}

fn log() -> &'static Log {
    static L: OnceLock<Log> = OnceLock::new();
    L.get_or_init(|| Log {
        ring: Mutex::new(VecDeque::with_capacity(RING_MAX)),
        file: Mutex::new(None),
    })
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Installs the sink (once per process) and, with a data folder, `engine.log` in it.
pub fn init(data_dir: Option<&Path>) {
    if let Some(dir) = data_dir {
        let _ = std::fs::create_dir_all(dir);
        let path = dir.join(FILE_NAME);
        let file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .ok();
        let size = file
            .as_ref()
            .and_then(|f| f.metadata().ok())
            .map_or(0, |m| m.len());
        *log().file.lock().unwrap_or_else(|e| e.into_inner()) = Some(FileSink { path, file, size });
    }
    ps4upload_core::log::set_sink(|lv, cat, msg| {
        let msg = ps4upload_core::secret_text::without_secrets(msg);
        let _ = writeln!(std::io::stderr(), "[{}] {cat}: {msg}", lv.name());
        record(lv, cat, &msg);
    });
}

/// Adds a line to the ring and the file.
pub fn record(lv: Lv, cat: &str, msg: &str) {
    let line = Line {
        ts: now_ms(),
        level: lv.name(),
        source: cat.to_string(),
        // An error can quote the address, with its password, or the key it was given.
        message: ps4upload_core::secret_text::without_secrets(msg).into_owned(),
    };
    if let Some(sink) = log()
        .file
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_mut()
    {
        let text = format!(
            "{} [{}] {}: {}\n",
            line.ts, line.level, line.source, line.message
        );
        if sink.size + text.len() as u64 > FILE_MAX {
            // Closed first: Windows does not rename a file that is open, and the old log was
            // then emptied instead of kept.
            sink.file = None;
            let _ = std::fs::rename(&sink.path, sink.path.with_extension("log.old"));
            sink.file = std::fs::File::create(&sink.path).ok();
            sink.size = 0;
        }
        if let Some(f) = sink.file.as_mut() {
            if f.write_all(text.as_bytes()).is_ok() {
                sink.size += text.len() as u64;
            }
        }
    }
    let mut ring = log().ring.lock().unwrap_or_else(|e| e.into_inner());
    if ring.len() >= RING_MAX {
        ring.pop_front();
    }
    ring.push_back(line);
}

/// The newest `limit` lines, oldest first.
pub fn recent(limit: usize) -> Vec<Line> {
    let ring = log().ring.lock().unwrap_or_else(|e| e.into_inner());
    let skip = ring.len().saturating_sub(limit);
    ring.iter().skip(skip).cloned().collect()
}

/// The engine log for a bug report: the end of `engine.log` (at most `max` bytes, from a line
/// start), else the ring as text.
pub fn tail_text(max: u64) -> String {
    let path = log()
        .file
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .map(|s| s.path.clone());
    if let Some(path) = path {
        if let Some(text) = tail_of(&path, max) {
            return text;
        }
    }
    recent(RING_MAX)
        .iter()
        .map(|l| format!("{} [{}] {}: {}\n", l.ts, l.level, l.source, l.message))
        .collect()
}

/// The last `max` bytes of the log at `path`, from a whole line on. A log that was started over a
/// moment ago holds next to nothing: the one kept before it is read first.
fn tail_of(path: &Path, max: u64) -> Option<String> {
    let mut bytes = std::fs::read(path).ok()?;
    let max = usize::try_from(max).unwrap_or(usize::MAX);
    if bytes.len() < max {
        if let Ok(mut old) = std::fs::read(path.with_extension("log.old")) {
            old.append(&mut bytes);
            bytes = old;
        }
    }
    let start = bytes.len().saturating_sub(max);
    let mut s = String::from_utf8_lossy(&bytes[start..]).into_owned();
    if start > 0 {
        if let Some(nl) = s.find('\n') {
            s.drain(..=nl);
        }
    }
    Some(s)
}

// ── Detailed logs ────────────────────────────────────────────────────────────────────────────

/// Detailed logs turn off by themselves after this long.
const DETAILED_FOR_MS: u64 = 24 * 3600 * 1000;
/// Holds when they turn off (Unix ms), so a restart keeps them on until then.
const DETAILED_FILE: &str = "log-detailed-until";

/// When detailed logs turn off (Unix ms; 0: they are off).
static DETAILED_UNTIL: AtomicU64 = AtomicU64::new(0);

fn set_detailed(until: u64) {
    DETAILED_UNTIL.store(until, Ordering::Relaxed);
    let left = until.saturating_sub(now_ms());
    ps4upload_core::log::set_level(if left > 0 { Lv::Debug } else { Lv::Info });
    if left == 0 {
        return;
    }
    if let Ok(rt) = tokio::runtime::Handle::try_current() {
        rt.spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(left)).await;
            // Not when they were turned off, or on again, meanwhile.
            if DETAILED_UNTIL.load(Ordering::Relaxed) == until {
                set_detailed(0);
            }
        });
    }
}

/// Goes on with the detailed logs an earlier run was asked for.
pub fn restore_detailed(data_dir: Option<&Path>) {
    let until = data_dir
        .and_then(|d| std::fs::read_to_string(d.join(DETAILED_FILE)).ok())
        .and_then(|t| t.trim().parse::<u64>().ok());
    if let Some(until) = until {
        set_detailed(until.min(now_ms() + DETAILED_FOR_MS));
    }
}

fn detailed_json() -> axum::Json<serde_json::Value> {
    let until = DETAILED_UNTIL.load(Ordering::Relaxed);
    let on = until > now_ms();
    axum::Json(serde_json::json!({ "detailed": on, "until_ms": on.then_some(until) }))
}

/// `GET /api/logs/level` → `{detailed, until_ms}`: whether the engine writes detailed logs, and
/// when it stops by itself (Unix ms, or null).
pub async fn level_get() -> axum::Json<serde_json::Value> {
    detailed_json()
}

#[derive(serde::Deserialize)]
pub struct LevelBody {
    detailed: bool,
}

/// `POST /api/logs/level {detailed}` → the same as `GET`: turns the engine's detailed logs on
/// (they turn off by themselves after a day) or off.
pub async fn level_set(
    axum::extract::State(st): axum::extract::State<crate::AppState>,
    axum::Json(b): axum::Json<LevelBody>,
) -> axum::Json<serde_json::Value> {
    let until = if b.detailed {
        now_ms() + DETAILED_FOR_MS
    } else {
        0
    };
    set_detailed(until);
    if let Some(dir) = st.data_dir.as_deref() {
        let file = dir.join(DETAILED_FILE);
        let kept = if b.detailed {
            std::fs::write(file, until.to_string())
        } else {
            std::fs::remove_file(file)
        };
        if let Err(e) = kept.or_else(|e| match e.kind() {
            std::io::ErrorKind::NotFound => Ok(()),
            _ => Err(e),
        }) {
            ps4upload_core::clog!(
                Warn,
                "engine",
                "detailed logs will not outlast a restart: {e}"
            );
        }
    }
    detailed_json()
}

/// Writes a crash of the engine into its log before the usual words on stderr, so a bug report
/// says what went wrong. The engine program's own (the phone app's process is not ours to hook).
pub fn record_panics() {
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let what = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "no message".into());
        let at = info
            .location()
            .map_or_else(|| "?".into(), |l| format!("{}:{}", l.file(), l.line()));
        record_panic(&at, &what);
        usual(info);
    }));
}

fn record_panic(at: &str, what: &str) {
    // Never waits for a lock the crashing thread itself may hold.
    let free = log().file.try_lock().is_ok() && log().ring.try_lock().is_ok();
    if free {
        let thread = std::thread::current();
        let name = thread.name().unwrap_or("unnamed");
        record(
            Lv::Error,
            "engine",
            &format!("crash in {name} at {at}: {what}"),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_log_started_over_still_tells_what_came_before() {
        let dir = crate::test_tmp::temp_path(format!("ps4u-logtail-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(FILE_NAME);
        std::fs::write(path.with_extension("log.old"), "1 a\n2 b\n").unwrap();
        std::fs::write(&path, "3 c\n").unwrap();
        assert_eq!(tail_of(&path, 1000).unwrap(), "1 a\n2 b\n3 c\n");
        // Only so much of it, from a whole line.
        assert_eq!(tail_of(&path, 9).unwrap(), "2 b\n3 c\n");
        assert_eq!(tail_of(&path, 3).unwrap(), "");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_password_never_reaches_the_log() {
        record(
            Lv::Warn,
            "test",
            "cannot open ftp://me:hunter2-x@nas/a: token=hunter2-y",
        );
        let l = recent(RING_MAX);
        let line = l
            .iter()
            .rev()
            .find(|l| l.message.contains("@nas/a"))
            .unwrap();
        assert!(!line.message.contains("hunter2"), "{}", line.message);
    }

    #[tokio::test]
    async fn detailed_logs_outlast_a_restart_and_end_by_themselves() {
        let dir = crate::test_tmp::temp_path(format!("ps4u-logdetail-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut st = crate::tests::state(None);
        st.data_dir = Some(dir.clone());
        let set = |detailed| {
            level_set(
                axum::extract::State(st.clone()),
                axum::Json(LevelBody { detailed }),
            )
        };
        let v = set(true).await.0;
        assert_eq!(v["detailed"], true);
        assert!(v["until_ms"].as_u64().unwrap() <= now_ms() + DETAILED_FOR_MS);
        // The next run.
        set_detailed(0);
        assert_eq!(detailed_json().0["detailed"], false);
        restore_detailed(Some(&dir));
        assert_eq!(detailed_json().0["detailed"], true);
        assert!(ps4upload_core::log::enabled(Lv::Debug));
        // One whose day is over says nothing more.
        std::fs::write(dir.join(DETAILED_FILE), "1000").unwrap();
        restore_detailed(Some(&dir));
        assert_eq!(detailed_json().0["detailed"], false);
        assert_eq!(set(false).await.0["detailed"], false);
        assert!(!dir.join(DETAILED_FILE).exists());
        assert!(!ps4upload_core::log::enabled(Lv::Debug));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_crash_is_written_down() {
        record_panic("rooms.rs:12", "the pretend one");
        assert!(recent(RING_MAX)
            .iter()
            .any(|l| l.level == "error" && l.message.ends_with("rooms.rs:12: the pretend one")));
    }

    #[test]
    fn the_ring_keeps_the_newest() {
        record(Lv::Info, "test", "ring-a");
        record(Lv::Warn, "test", "ring-b");
        let last = recent(2);
        assert_eq!(last.len(), 2);
        let all = recent(RING_MAX);
        let a = all.iter().position(|l| l.message == "ring-a").unwrap();
        let b = all.iter().position(|l| l.message == "ring-b").unwrap();
        assert!(a < b);
        assert_eq!(all[b].level, "warn");
        assert!(tail_text(1 << 20).contains("ring-b"));
    }
}
