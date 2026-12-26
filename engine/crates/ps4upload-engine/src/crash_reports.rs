//! What the engine leaves behind when something in it fails: every panic, on any thread, as a text
//! file in `<data folder>/crash-reports/`, which the bug report takes along (bugreport.rs). The
//! desktop and phone apps put theirs in the same folder (client/src-tauri/src/crash_hook.rs).
//!
//! The hook takes no lock and goes through nothing that may be what just failed: it writes the
//! file directly, and the usual panic lines to stderr come after.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::UNIX_EPOCH;

/// The folder's name in the data folder.
pub const DIR: &str = "crash-reports";
/// At most this many stay on disk, the newest.
const KEPT: usize = 20;
/// One run writes at most this many: something that fails on every look is one report's worth.
const MAX_PER_RUN: usize = 8;
/// A deep stack's text is long and only the top matters.
const MAX_BACKTRACE_CHARS: usize = 32 * 1024;

static WRITTEN: AtomicUsize = AtomicUsize::new(0);

/// Starts the reporting, for the engine as a program of its own.
pub fn install() {
    let Some(dir) = ps4upload_core::state_dir::state_dir().map(|d| d.join(DIR)) else {
        return;
    };
    prune(&dir, KEPT);
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let n = WRITTEN.fetch_add(1, Ordering::Relaxed);
        if n < MAX_PER_RUN {
            let payload = info.payload();
            let message = payload
                .downcast_ref::<&str>()
                .copied()
                .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
                .unwrap_or("a panic without a text message");
            let at = info.location().map(ToString::to_string);
            let thread = std::thread::current();
            let stack = std::backtrace::Backtrace::force_capture().to_string();
            let text = report_text(
                thread.name().unwrap_or("unnamed"),
                at.as_deref().unwrap_or("unknown"),
                message,
                &stack,
            );
            let name = format!(
                "ps4upload-report-{}-{}-engine{n}.txt",
                crate::logs::now_ms(),
                std::process::id()
            );
            let _ = std::fs::create_dir_all(&dir);
            let _ = std::fs::write(dir.join(name), text);
        }
        usual(info);
    }));
}

fn report_text(thread: &str, at: &str, message: &str, stack: &str) -> String {
    let stack: String = stack.chars().take(MAX_BACKTRACE_CHARS).collect();
    format!(
        "PS4Upload engine {} panic report\nos: {} {}\nthread: {thread}\nlocation: {at}\nmessage: {message}\n\nbacktrace:\n{stack}\n",
        crate::VERSION,
        std::env::consts::OS,
        std::env::consts::ARCH,
    )
}

/// The reports in `dir` with their times (Unix ms), oldest first.
fn list(dir: &Path) -> Vec<(u64, PathBuf)> {
    let mut v: Vec<(u64, PathBuf)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| {
            let name = e.file_name();
            let name = name.to_string_lossy();
            name.starts_with("ps4upload-report-") && name.ends_with(".txt")
        })
        .filter_map(|e| {
            let m = e.metadata().ok().filter(std::fs::Metadata::is_file)?;
            let at = m.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
            Some((at.as_millis() as u64, e.path()))
        })
        .collect();
    v.sort();
    v
}

fn prune(dir: &Path, keep: usize) {
    let all = list(dir);
    for (_, p) in all.iter().take(all.len().saturating_sub(keep)) {
        let _ = std::fs::remove_file(p);
    }
}

/// The newest reports for a bug report, as (name, text): at most `max` of them, only from
/// `since_ms` on when given, and at most `bytes` of each.
pub fn newest(
    data_dir: &Path,
    since_ms: Option<u64>,
    max: usize,
    bytes: usize,
) -> Vec<(String, String)> {
    let all = list(&data_dir.join(DIR));
    all.iter()
        .rev()
        .filter(|(at, _)| since_ms.is_none_or(|s| *at >= s))
        .take(max)
        .filter_map(|(_, p)| {
            let name = p.file_name()?.to_string_lossy().into_owned();
            let mut b = std::fs::read(p).ok()?;
            b.truncate(bytes);
            Some((name, String::from_utf8_lossy(&b).into_owned()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_reports_are_kept_and_given() {
        let tmp = crate::test_tmp::temp_path(format!("ps4u-crash-reports-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let dir = tmp.join(DIR);
        std::fs::create_dir_all(&dir).unwrap();
        let at = |n: u64| UNIX_EPOCH + std::time::Duration::from_secs(n);
        for n in 1..=5u64 {
            let p = dir.join(format!("ps4upload-report-{n}-1-0.txt"));
            std::fs::write(&p, format!("report {n}")).unwrap();
            let f = std::fs::File::options().write(true).open(&p).unwrap();
            f.set_modified(at(1000 + n)).unwrap();
        }
        std::fs::write(dir.join("notes.txt"), "not one").unwrap();
        prune(&dir, 4);
        let names: Vec<String> = newest(&tmp, None, 2, 1000)
            .into_iter()
            .map(|(_, t)| t)
            .collect();
        assert_eq!(names, ["report 5", "report 4"]);
        assert_eq!(newest(&tmp, None, 10, 6).len(), 4);
        assert_eq!(newest(&tmp, None, 1, 6)[0].1, "report");
        assert_eq!(newest(&tmp, Some(1_005_000), 10, 1000).len(), 1);
        assert!(dir.join("notes.txt").is_file());
        assert!(newest(Path::new("/nonexistent"), None, 5, 10).is_empty());
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn a_report_says_where_and_why() {
        let long = "x".repeat(MAX_BACKTRACE_CHARS * 2);
        let t = report_text("worker", "src/a.rs:1:2", "boom", &long);
        assert!(t.contains("thread: worker") && t.contains("location: src/a.rs:1:2"));
        assert!(t.contains("message: boom") && t.len() < MAX_BACKTRACE_CHARS + 1024);
    }
}
