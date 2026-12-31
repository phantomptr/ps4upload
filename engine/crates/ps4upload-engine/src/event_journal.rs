//! The event journal: one JSON line per event in `<data folder>/events/events-YYYYMMDD.jsonl`
//! (one file per UTC day), kept [`MAX_AGE_MS`] (7 days) and [`MAX_TOTAL`] (32 MB) at most, oldest
//! files deleted first. What goes in: state changes of transfers, queue items and folder scans,
//! installs, scheduled tasks, notices and the audit log's changes (`events.rs` decides). A bug
//! report or `GET /api/event-journal` reads it back after a restart.
//!
//! Lines reach one writer thread through a channel, so no caller waits on the disk; a failed
//! write drops the line and counts it.

use std::fs;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::{Mutex, OnceLock};

use axum::extract::Query;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::json;

pub const DIR: &str = "events";
pub const MAX_TOTAL: u64 = 32 << 20;
pub const MAX_AGE_MS: u64 = 7 * 86_400_000;
/// Old files are looked for this often (and when the day changes).
const PRUNE_EVERY_MS: u64 = 10 * 60 * 1000;
/// The most lines one read answers with.
pub const READ_MAX: usize = 5000;

/// One line of the journal.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct JournalLine {
    /// The event's number on the feed (`GET /api/events`), when it went out there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seq: Option<u64>,
    /// Milliseconds since 1970 (UTC).
    pub ts: u64,
    /// The feed's event name: `transfers`, `queue`, `jobs`, `install`, `notification`, `audit`.
    pub kind: String,
    /// `info`, `warn` or `error`.
    pub level: String,
    /// What happened, as a token (`transfer_done`, `install_start`, `schedule_failed`).
    pub code: String,
    /// The PS4 it is about.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub console: Option<String>,
    pub msg: String,
    /// The transfer, queue item, scan or task it is about.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
}

impl JournalLine {
    pub fn new(
        kind: &str,
        level: &str,
        code: &str,
        console: Option<&str>,
        msg: &str,
    ) -> JournalLine {
        JournalLine {
            seq: None,
            ts: crate::logs::now_ms(),
            kind: kind.into(),
            level: level.into(),
            code: code.into(),
            console: console.map(str::to_string),
            msg: ps4upload_core::secret_text::without_secrets(&links_shown(msg)).into_owned(),
            id: None,
        }
    }

    pub fn with_id(mut self, id: &str) -> JournalLine {
        self.id = Some(id.to_string());
        self
    }
}

/// `msg` with each link as [`crate::link::shown`] has it: a transfer from a link is named by its
/// address, any part of which can be the key to the file, and the journal is in bug reports.
fn links_shown(msg: &str) -> String {
    let mut out = String::with_capacity(msg.len());
    let mut rest = msg;
    while let Some(at) = [rest.find("http://"), rest.find("https://")]
        .into_iter()
        .flatten()
        .min()
    {
        let link = &rest[at..];
        let end = link
            .find(|c: char| c.is_whitespace() || c == '"')
            .unwrap_or(link.len());
        // What the sentence goes on with is not the link's.
        let own = link[..end].trim_end_matches([':', ',', ';', '.', ')']);
        out.push_str(&rest[..at]);
        out.push_str(&crate::link::shown(own));
        rest = &link[own.len()..];
    }
    out + rest
}

/// UTC (year, month, day) of ms since the epoch (civil-from-days; no date crate).
pub fn ymd_from_ms(ts: u64) -> (i64, u32, u32) {
    let z = (ts / 86_400_000) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

pub fn day_file_name(ts: u64) -> String {
    let (y, m, d) = ymd_from_ms(ts);
    format!("events-{y:04}{m:02}{d:02}.jsonl")
}

/// The journal's files, written by one owner.
pub struct Journal {
    dir: PathBuf,
    max_total: u64,
    max_age_ms: u64,
    dropped: u64,
    last_prune_ms: u64,
    /// Today's file, kept open, and its name.
    open_file: Option<(String, fs::File)>,
    /// Today's file's size. It is never deleted, so it alone must stay under the limit.
    open_size: u64,
}

impl Journal {
    pub fn open(dir: PathBuf, max_total: u64, max_age_ms: u64) -> Journal {
        let _ = fs::create_dir_all(&dir);
        Journal {
            dir,
            max_total,
            max_age_ms,
            dropped: 0,
            last_prune_ms: 0,
            open_file: None,
            open_size: 0,
        }
    }

    pub fn dropped(&self) -> u64 {
        self.dropped
    }

    pub fn write(&mut self, line: &JournalLine) {
        let name = day_file_name(line.ts);
        if self.open_file.as_ref().map(|(n, _)| n) != Some(&name) {
            self.open_file = fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(self.dir.join(&name))
                .ok()
                .map(|f| (name, f));
            self.open_size = self
                .open_file
                .as_ref()
                .and_then(|(_, f)| f.metadata().ok())
                .map_or(0, |m| m.len());
            // A new day: old files may be due.
            self.last_prune_ms = 0;
        }
        let ok = match (&mut self.open_file, serde_json::to_string(line)) {
            // A day with more than the whole journal may hold: the rest of it is dropped.
            (Some(_), Ok(text)) if self.open_size + text.len() as u64 + 1 > self.max_total => {
                self.dropped += 1;
                return;
            }
            (Some((_, f)), Ok(text)) => {
                let ok = writeln!(f, "{text}").is_ok();
                if ok {
                    self.open_size += text.len() as u64 + 1;
                }
                ok
            }
            _ => false,
        };
        if !ok {
            self.dropped += 1;
            self.open_file = None;
        }
        if line.ts.saturating_sub(self.last_prune_ms) >= PRUNE_EVERY_MS {
            self.last_prune_ms = line.ts;
            self.prune(line.ts);
        }
    }

    fn files_oldest_first(&self) -> Vec<(PathBuf, u64)> {
        let mut files: Vec<(PathBuf, u64)> = fs::read_dir(&self.dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| {
                let n = e.file_name();
                let n = n.to_string_lossy();
                n.starts_with("events-") && n.ends_with(".jsonl")
            })
            .map(|e| (e.path(), e.metadata().map(|m| m.len()).unwrap_or(0)))
            .collect();
        // The names sort by date.
        files.sort();
        files
    }

    /// Deletes files older than the age limit, then the oldest until under the size limit.
    /// Today's file is never deleted.
    pub fn prune(&mut self, now_ms: u64) {
        let today = day_file_name(now_ms);
        let oldest_kept = day_file_name(now_ms.saturating_sub(self.max_age_ms));
        let files = self.files_oldest_first();
        let mut total: u64 = files.iter().map(|(_, n)| n).sum();
        for (path, size) in files {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            if name == today {
                break;
            }
            if name < oldest_kept || total > self.max_total {
                if fs::remove_file(&path).is_ok() {
                    total = total.saturating_sub(size);
                }
                if self.open_file.as_ref().is_some_and(|(n, _)| *n == name) {
                    self.open_file = None;
                }
            }
        }
    }
}

/// The lines in `dir` from `since` to `until` (ms), of `kinds` when given, oldest first. Lines a
/// newer engine wrote that this one cannot read are skipped.
pub fn read_dir_lines(
    dir: &Path,
    since: u64,
    until: u64,
    kinds: Option<&[String]>,
) -> Vec<JournalLine> {
    let first = day_file_name(since);
    let last = day_file_name(until);
    let mut names: Vec<String> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with("events-") && n.ends_with(".jsonl"))
        .filter(|n| *n >= first && *n <= last)
        .collect();
    names.sort();
    let mut out = Vec::new();
    for name in names {
        let Ok(f) = fs::File::open(dir.join(&name)) else {
            continue;
        };
        for text in std::io::BufReader::new(f).lines().map_while(Result::ok) {
            let Ok(line) = serde_json::from_str::<JournalLine>(&text) else {
                continue;
            };
            if line.ts < since || line.ts > until {
                continue;
            }
            if kinds.is_some_and(|k| !k.contains(&line.kind)) {
                continue;
            }
            out.push(line);
        }
    }
    out
}

enum Msg {
    JournalLine(JournalLine),
    Flush(mpsc::Sender<()>),
}

struct Installed {
    dir: PathBuf,
    tx: Mutex<mpsc::Sender<Msg>>,
}

fn installed() -> &'static OnceLock<Installed> {
    static J: OnceLock<Installed> = OnceLock::new();
    &J
}

/// Starts the writer for `<data_dir>/events` (once per process; without a data folder nothing is
/// kept).
pub fn install(data_dir: Option<&Path>) {
    let Some(data_dir) = data_dir else { return };
    let dir = data_dir.join(DIR);
    let (tx, rx) = mpsc::channel::<Msg>();
    let mut journal = Journal::open(dir.clone(), MAX_TOTAL, MAX_AGE_MS);
    if installed()
        .set(Installed {
            dir,
            tx: Mutex::new(tx),
        })
        .is_err()
    {
        return;
    }
    let spawned = std::thread::Builder::new()
        .name("event-journal".into())
        .spawn(move || {
            journal.prune(crate::logs::now_ms());
            for msg in rx {
                match msg {
                    Msg::JournalLine(l) => journal.write(&l),
                    Msg::Flush(done) => {
                        let _ = done.send(());
                    }
                }
            }
        });
    if let Err(e) = spawned {
        ps4upload_core::clog!(Warn, "events", "no event journal: {e}");
    }
}

/// Queues a line for the journal (nothing when there is none).
pub fn record(line: JournalLine) {
    if let Some(j) = installed().get() {
        let _ =
            j.tx.lock()
                .unwrap_or_else(|e| e.into_inner())
                .send(Msg::JournalLine(line));
    }
}

/// Waits (a second at most) for the lines queued so far to be written.
pub fn flush_now() {
    let Some(j) = installed().get() else { return };
    let (tx, rx) = mpsc::channel();
    if j.tx
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .send(Msg::Flush(tx))
        .is_ok()
    {
        let _ = rx.recv_timeout(std::time::Duration::from_secs(1));
    }
}

/// The journal's folder, when there is one.
pub fn dir() -> Option<PathBuf> {
    installed().get().map(|j| j.dir.clone())
}

#[derive(Deserialize)]
pub struct JournalQuery {
    /// From this time (ms since 1970); default: 24 hours ago.
    pub since: Option<u64>,
    /// Up to this time (ms); default: now.
    pub until: Option<u64>,
    /// Only these kinds, comma-separated (`transfers,install`).
    pub kinds: Option<String>,
    /// Only lines numbered after this (a cursor: pass the last `seq` you got).
    pub since_seq: Option<u64>,
    /// The newest this many (default and at most 5000).
    pub limit: Option<usize>,
}

/// The newest `limit` lines numbered after `since_seq`, oldest first.
pub fn select(
    mut lines: Vec<JournalLine>,
    since_seq: Option<u64>,
    limit: usize,
) -> Vec<JournalLine> {
    if let Some(s) = since_seq {
        lines.retain(|l| l.seq.is_some_and(|n| n > s));
    }
    let skip = lines.len().saturating_sub(limit);
    lines.split_off(skip)
}

/// `GET /api/event-journal?since=&until=&kinds=&since_seq=&limit=` — the journal's lines.
pub async fn journal_handler(Query(q): Query<JournalQuery>) -> Response {
    let now = crate::logs::now_ms();
    let until = q.until.unwrap_or(now);
    let since = q.since.unwrap_or(now.saturating_sub(86_400_000));
    let kinds: Option<Vec<String>> = q.kinds.as_deref().map(|k| {
        k.split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect()
    });
    let limit = q.limit.unwrap_or(READ_MAX).clamp(1, READ_MAX);
    let Some(dir) = dir() else {
        return Json(
            json!({ "enabled": false, "lines": [], "last_seq": crate::events::bus().last_seq() }),
        )
        .into_response();
    };
    let lines = tokio::task::spawn_blocking(move || {
        flush_now();
        read_dir_lines(&dir, since, until, kinds.as_deref())
    })
    .await
    .unwrap_or_default();
    let lines = select(lines, q.since_seq, limit);
    Json(json!({
        "enabled": true,
        "lines": lines,
        "last_seq": crate::events::bus().last_seq(),
    }))
    .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(tag: &str) -> PathBuf {
        let d = crate::test_tmp::temp_path(format!(
            "ps4u-journal-{tag}-{}-{}",
            std::process::id(),
            crate::logs::now_ms()
        ));
        let _ = fs::remove_dir_all(&d);
        d
    }

    fn line(ts: u64, kind: &str, seq: u64) -> JournalLine {
        JournalLine {
            seq: Some(seq),
            ts,
            ..JournalLine::new(kind, "info", "x", Some("192.168.1.9"), "m")
        }
    }

    const DAY: u64 = 86_400_000;

    #[test]
    fn a_links_key_is_not_in_the_journal() {
        let line = |msg: &str| JournalLine::new("transfers", "info", "transfer_started", None, msg);
        assert_eq!(
            line("https://h.example/k3y/g.pkg?hm=s3cret -> /data/pkg: failed").msg,
            "https://h.example/.../g.pkg -> /data/pkg: failed"
        );
        assert_eq!(
            line("reading http://me:pw@h/d/0123abcd: HTTP 403 (https://h/a.pkg)").msg,
            "reading http://h/...: HTTP 403 (https://h/a.pkg)"
        );
        // One that is shown already, and none.
        for same in [
            "https://h/.../g.pkg: HTTP 403",
            "https://h/...",
            "Game: done",
            "",
        ] {
            assert_eq!(line(same).msg, same);
        }
    }

    #[test]
    fn day_file_names_are_utc_dates() {
        assert_eq!(day_file_name(0), "events-19700101.jsonl");
        // 2026-12-09 12:00 UTC.
        assert_eq!(day_file_name(1_796_817_600_000), "events-20261209.jsonl");
    }

    #[test]
    fn lines_are_read_back_by_range_and_kind() {
        let dir = tmp("read");
        let mut j = Journal::open(dir.clone(), MAX_TOTAL, MAX_AGE_MS);
        let t = 1_796_817_600_000;
        j.write(&line(t, "transfers", 1));
        j.write(&line(t + 1, "install", 2));
        j.write(&line(t + DAY, "queue", 3));
        assert_eq!(read_dir_lines(&dir, t, t + 2 * DAY, None).len(), 3);
        let only = read_dir_lines(&dir, t, t + 2 * DAY, Some(&["install".to_string()]));
        assert_eq!(only.len(), 1);
        assert_eq!(only[0].code, "x");
        assert_eq!(read_dir_lines(&dir, t + 1, t + 1, None)[0].seq, Some(2));
        // A line this engine cannot read is skipped, not an error.
        fs::write(dir.join(day_file_name(t + 2 * DAY)), "not json\n").unwrap();
        assert_eq!(read_dir_lines(&dir, t, t + 3 * DAY, None).len(), 3);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn old_files_go_and_the_total_stays_under_the_cap() {
        let dir = tmp("prune");
        let t = 1_796_817_600_000;
        let mut j = Journal::open(dir.clone(), 400, 7 * DAY);
        for d in 0..10 {
            j.write(&line(t + d * DAY, "transfers", d));
        }
        j.prune(t + 9 * DAY);
        let names: Vec<String> = j
            .files_oldest_first()
            .iter()
            .map(|(p, _)| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert!(
            !names.contains(&day_file_name(t)),
            "older than 7 days: {names:?}"
        );
        assert!(names.contains(&day_file_name(t + 9 * DAY)), "today stays");
        let total: u64 = j.files_oldest_first().iter().map(|(_, n)| n).sum();
        assert!(total <= 400, "{total}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn one_day_alone_stays_under_the_cap() {
        let dir = tmp("day");
        let t = 1_796_817_600_000;
        let mut j = Journal::open(dir.clone(), 400, 7 * DAY);
        for n in 0..50 {
            j.write(&line(t + n, "transfers", n));
        }
        let size = fs::metadata(dir.join(day_file_name(t))).unwrap().len();
        assert!(size <= 400, "{size}");
        assert!(j.dropped() > 0);
        // Opened again (a restart): what is there already counts.
        let mut j = Journal::open(dir.clone(), 400, 7 * DAY);
        j.write(&line(t + 99, "transfers", 99));
        assert_eq!(
            fs::metadata(dir.join(day_file_name(t))).unwrap().len(),
            size
        );
        // The next day starts a new file.
        j.write(&line(t + DAY, "transfers", 100));
        assert!(dir.join(day_file_name(t + DAY)).exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn since_seq_is_a_cursor_and_limit_keeps_the_newest() {
        let lines: Vec<JournalLine> = (1..=10).map(|n| line(n, "queue", n)).collect();
        let after = select(lines.clone(), Some(7), 100);
        assert_eq!(
            after.iter().map(|l| l.seq.unwrap()).collect::<Vec<_>>(),
            [8, 9, 10]
        );
        let newest = select(lines, None, 2);
        assert_eq!(
            newest.iter().map(|l| l.seq.unwrap()).collect::<Vec<_>>(),
            [9, 10]
        );
    }

    #[test]
    fn a_failed_write_is_counted_not_raised() {
        let dir = tmp("fail");
        let mut j = Journal::open(dir.clone(), MAX_TOTAL, MAX_AGE_MS);
        // The folder is gone and a file stands in its place: nothing can be written.
        fs::remove_dir_all(&dir).unwrap();
        fs::write(&dir, b"x").unwrap();
        j.write(&line(1_796_817_600_000, "queue", 1));
        assert_eq!(j.dropped(), 1);
        let _ = fs::remove_file(&dir);
    }
}
