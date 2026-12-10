//! The engine's log: every `clog!` line goes to an in-memory ring (`GET /api/logs/recent`), to
//! `engine.log` in the data folder (kept under [`FILE_MAX`], the previous one as
//! `engine.log.old`) and to stderr.

use std::collections::VecDeque;
use std::io::Write;
use std::path::{Path, PathBuf};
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
        let _ = writeln!(std::io::stderr(), "[{}] {cat}: {msg}", lv.name());
        record(lv, cat, msg);
    });
}

/// Adds a line to the ring and the file.
pub fn record(lv: Lv, cat: &str, msg: &str) {
    let line = Line {
        ts: now_ms(),
        level: lv.name(),
        source: cat.to_string(),
        message: msg.to_string(),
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
    if let Some(bytes) = path.and_then(|p| std::fs::read(p).ok()) {
        let start = bytes.len().saturating_sub(max as usize);
        let mut s = String::from_utf8_lossy(&bytes[start..]).into_owned();
        if start > 0 {
            if let Some(nl) = s.find('\n') {
                s.drain(..=nl);
            }
        }
        return s;
    }
    recent(RING_MAX)
        .iter()
        .map(|l| format!("{} [{}] {}: {}\n", l.ts, l.level, l.source, l.message))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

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
