//! `POST /api/bugreport`: one zip with what helps to understand a problem, addresses and user
//! names masked (after ps5upload's bug report, `client/src-tauri/src/commands/bug_report.rs`).
//!
//! - `report.json`: app and engine versions, this computer's OS, the console's status and
//!   firmware when it answers.
//! - `report.md`: the same, readable, with what the person wrote.
//! - `logs/engine.log`: the end of the engine's log; `logs/app.jsonl`: the app's lines.
//! - `crash-reports/*.txt`: what the engine or the app wrote when something in it failed, the
//!   newest ones (crash_reports.rs).
//! - `screenshots/1.png`...: pictures the person added (real image files only, at most 5).
//! - `console/startup.log`, `console/startup.log.old`, `console/stderr.log`,
//!   `console/stderr.log.old`, `console/ava1_events.log`: from the PS4's helper when it answers,
//!   else from the PS4's FTP server (port 2121) when one runs (`console_logs_via`: helper | ftp)
//!   (read with `fs.read`, at most [`CONSOLE_LOG_MAX`] each, the end kept). Also from there when
//!   they are there: `console/ava1_events.log.old`, `console/startup-fallback.log` (what the helper
//!   wrote while it could not make its folder) and `console/minion.log` (the Minion app's).
//! - `logs/events.jsonl`: the end of the event journal (event_journal.rs), what was done over the
//!   last days, also before the engine was started again.
//! - `logs/update.log`: the desktop app's own updates, when one went wrong
//!   (client/src-tauri/src/update_files.rs).
//! - `logs/ps4-start-kernel.log`: what the PS4's kernel said while the last payloads started there
//!   (the ELF loader, the helper), with a line for each send. Heard by the engine on the PS4's
//!   kernel log port, so it is there when no helper runs (`ps4upload_core::start_log`).
//!
//! Masked in every file: IPv4 and IPv6 addresses (`<ip-1>`, the same number for the
//! same address everywhere), MAC addresses (`<mac>`), home folders (`/Users/<name>`,
//! `/home/<name>`, `C:\Users\<name>` become `~`), PINs, and what looks like a password or key. No key is ever read into a report.
//!
//! Written to the Downloads folder (the same lookup the desktop app's own downloads use), else
//! the engine's data folder.

use std::io::Write;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use ps4upload_ava1::Client;

/// The most kept of each console log (its end). Lines that repeat are folded into one after that.
pub const CONSOLE_LOG_MAX: u64 = 4 << 20;
/// The most kept of the engine log (its end).
pub const ENGINE_LOG_MAX: u64 = 2 << 20;
/// The newest crash reports (crash_reports.rs) a bug report takes, and the most of each.
const CRASHES_MAX: usize = 10;
const CRASH_MAX_BYTES: usize = 64 * 1024;
/// What the PS4's kernel said while payloads started (`ps4upload_core::start_log`), in the zip.
pub const START_LOG: &str = "logs/ps4-start-kernel.log";
/// The most kept of what the app says about its device.
pub const DEVICE_MAX: usize = 900;
/// The console logs, as named in the zip.
pub const CONSOLE_LOGS: &[(&str, &str)] = &[
    ("/data/ps4upload/startup.log", "console/startup.log"),
    ("/data/ps4upload/startup.log.old", "console/startup.log.old"),
    ("/data/ps4upload/stderr.log", "console/stderr.log"),
    ("/data/ps4upload/stderr.log.old", "console/stderr.log.old"),
    ("/data/ps4upload/ava1_events.log", "console/ava1_events.log"),
    (
        "/data/ps4upload/ava1_events.log.old",
        "console/ava1_events.log.old",
    ),
    (
        crate::remove_helper::FALLBACK_LOG,
        "console/startup-fallback.log",
    ),
    ("/data/ps4upload-minion/log.txt", "console/minion.log"),
];
/// The most kept of the event journal and of the app's update log (their ends).
const EVENTS_MAX: usize = 1 << 20;
const UPDATE_LOG_MAX: usize = 256 << 10;

/// The desktop app's update log: beside its own data, not in the engine's folder
/// (update_files.rs `updates_dir`; the name is the app's identifier in tauri.conf.json).
fn update_log() -> Option<PathBuf> {
    // A test never reads the user's own.
    if cfg!(test) {
        return None;
    }
    dirs::data_local_dir().map(|d| d.join("com.phantomptr.ps4upload/updates/update.log"))
}

/// The last `max` bytes of `text`, from the start of a line.
fn end_of(text: &str, max: usize) -> &str {
    let Some(from) = text.len().checked_sub(max).filter(|n| *n > 0) else {
        return text;
    };
    let from = text.as_bytes()[from..]
        .iter()
        .position(|b| *b == b'\n')
        .map_or(text.len(), |i| from + i + 1);
    &text[from..]
}

/// The event journal and the update log, as this computer keeps them.
fn kept_logs(
    data_dir: Option<&Path>,
    update_log: Option<&Path>,
    since_ms: u64,
) -> Vec<(&'static str, String)> {
    let mut out = Vec::new();
    if let Some(dir) = data_dir {
        crate::event_journal::flush_now();
        let lines = crate::event_journal::read_dir_lines(
            &dir.join(crate::event_journal::DIR),
            since_ms,
            crate::logs::now_ms(),
            None,
        );
        let text: String =
            crate::event_journal::select(lines, None, crate::event_journal::READ_MAX)
                .iter()
                .filter_map(|l| serde_json::to_string(l).ok())
                .map(|l| l + "\n")
                .collect();
        out.push(("logs/events.jsonl", end_of(&text, EVENTS_MAX).to_string()));
    }
    if let Some(bytes) = update_log.and_then(|p| std::fs::read(p).ok()) {
        let text = String::from_utf8_lossy(&bytes);
        out.push(("logs/update.log", end_of(&text, UPDATE_LOG_MAX).to_string()));
    }
    out.retain(|(_, text)| !text.is_empty());
    out
}

fn is_word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// A PIN after the word `pin`: `PIN: 12345678` becomes `PIN: <removed>`.
fn replace_pins(s: &str) -> String {
    let b = s.as_bytes();
    let lower = s.to_ascii_lowercase();
    let mut out = String::with_capacity(s.len());
    let (mut cursor, mut from) = (0, 0);
    while let Some(rel) = lower[from..].find("pin") {
        let at = from + rel;
        from = at + 3;
        if (at > 0 && is_word(b[at - 1])) || b.get(at + 3).is_some_and(|c| is_word(*c)) {
            continue;
        }
        let mut i = at + 3;
        while i < b.len()
            && i - (at + 3) < 8
            && matches!(b[i], b':' | b'=' | b'"' | b'\\' | b' ' | b'\t')
        {
            i += 1;
        }
        let digits = b[i..].iter().take_while(|c| c.is_ascii_digit()).count();
        if i > at + 3 && digits >= 4 {
            out.push_str(&s[cursor..i]);
            out.push_str("<removed>");
            cursor = i + digits;
            from = cursor;
        }
    }
    out.push_str(&s[cursor..]);
    out
}

/// `/Users/<name>`, `/home/<name>` and `X:\Users\<name>` (also JSON-escaped) become `~`.
fn replace_home_dirs(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let (mut cursor, mut i) = (0, 0);
    let end_of_name = |mut j: usize, sep: u8| {
        while j < b.len()
            && b[j] != sep
            && !b[j].is_ascii_whitespace()
            && b[j] != b'"'
            && b[j] != b'/'
            && b[j] != b'\\'
        {
            j += 1;
        }
        j
    };
    while i < b.len() {
        if !b[i].is_ascii() {
            i += 1;
            continue;
        }
        let rest = &s[i..];
        if let Some(p) = ["/Users/", "/home/"].iter().find(|p| rest.starts_with(**p)) {
            let name_end = end_of_name(i + p.len(), b'/');
            if name_end > i + p.len() {
                out.push_str(&s[cursor..i]);
                out.push('~');
                (cursor, i) = (name_end, name_end);
                continue;
            }
        }
        if i + 2 < b.len() && b[i].is_ascii_alphabetic() && b[i + 1] == b':' && b[i + 2] == b'\\' {
            let mut k = i + 2;
            while k < b.len() && b[k] == b'\\' {
                k += 1;
            }
            let sep = &s[i + 2..k];
            let users = s[k..]
                .get(.."Users".len())
                .is_some_and(|u| u.eq_ignore_ascii_case("Users"));
            if users && s[k + "Users".len()..].starts_with(sep) {
                let name_start = k + "Users".len() + sep.len();
                let name_end = windows_name_with_spaces(s, name_start)
                    .unwrap_or_else(|| end_of_name(name_start, b'\\'));
                if name_end > name_start {
                    out.push_str(&s[cursor..i]);
                    out.push('~');
                    (cursor, i) = (name_end, name_end);
                    continue;
                }
            }
        }
        i += 1;
    }
    out.push_str(&s[cursor..]);
    out
}

/// Where a Windows user name that may hold spaces ("John Smith") ends: at the next backslash,
/// when one follows within what a folder name can be (40 UTF-16 units, none of the characters
/// a file name cannot have). `None`: no separator follows, and the name ends at a space as any
/// other.
fn windows_name_with_spaces(s: &str, from: usize) -> Option<usize> {
    let mut units = 0;
    for (at, c) in s[from..].char_indices() {
        if c == '\\' {
            return (at > 0).then_some(from + at);
        }
        units += c.len_utf16();
        if units > 40
            || matches!(
                c,
                '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\r' | '\n'
            )
        {
            return None;
        }
    }
    None
}

/// `aa:bb:cc:dd:ee:ff` (not inside a longer word) becomes `<mac>`.
fn replace_macs(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let (mut cursor, mut i) = (0, 0);
    while i + 17 <= b.len() {
        let w = &b[i..i + 17];
        let is_mac = (0..6)
            .all(|k| w[k * 3].is_ascii_hexdigit() && w[k * 3 + 1].is_ascii_hexdigit())
            && (0..5).all(|k| w[k * 3 + 2] == b':');
        let bounded = (i == 0 || !is_word(b[i - 1])) && (i + 17 == b.len() || !is_word(b[i + 17]));
        if is_mac && bounded {
            out.push_str(&s[cursor..i]);
            out.push_str("<mac>");
            cursor = i + 17;
            i += 17;
        } else {
            i += 1;
        }
    }
    out.push_str(&s[cursor..]);
    out
}

/// Masks one report's text; an address keeps its number across every file of the report.
#[derive(Default)]
pub struct Redactor {
    ips: Vec<String>,
}

impl Redactor {
    fn ip(&mut self, addr: &str) -> String {
        let n = match self.ips.iter().position(|a| a == addr) {
            Some(i) => i + 1,
            None => {
                self.ips.push(addr.to_string());
                self.ips.len()
            }
        };
        format!("<ip-{n}>")
    }

    fn replace_ipv6(&mut self, s: &str) -> String {
        let b = s.as_bytes();
        let mut out = String::with_capacity(s.len());
        let (mut cursor, mut i) = (0, 0);
        while i < b.len() {
            if b[i] != b'[' {
                i += 1;
                continue;
            }
            let Some(close) = b[i + 1..]
                .iter()
                .position(|c| *c == b']')
                .map(|p| i + 1 + p)
            else {
                break;
            };
            let inner = &s[i + 1..close];
            if inner.contains(':') && inner.bytes().all(|c| c.is_ascii_hexdigit() || c == b':') {
                out.push_str(&s[cursor..i]);
                out.push('[');
                let p = self.ip(inner);
                out.push_str(&p);
                out.push(']');
                cursor = close + 1;
            }
            i = close + 1;
        }
        out.push_str(&s[cursor..]);
        out
    }

    /// An IPv6 address written without brackets (`refused from 2001:db8::7`, as an address alone
    /// prints): a run of hex digits and colons, not part of a longer word, that is an address
    /// and either holds `::` or has all eight groups. A time (`12:34:56`) is neither.
    fn replace_bare_ipv6(&mut self, s: &str) -> String {
        let b = s.as_bytes();
        let part = |c: u8| c.is_ascii_hexdigit() || c == b':';
        let mut out = String::with_capacity(s.len());
        let (mut cursor, mut i) = (0, 0);
        while i < b.len() {
            if !part(b[i]) {
                i += 1;
                continue;
            }
            let start = i;
            while i < b.len() && part(b[i]) {
                i += 1;
            }
            let bounded =
                (start == 0 || !is_word(b[start - 1])) && (i == b.len() || !is_word(b[i]));
            // The address, and the same without the colon a sentence puts after it
            // (`from 2001:db8::7: refused`).
            let found = [&s[start..i], s[start..i].strip_suffix(':').unwrap_or("")]
                .into_iter()
                .find(|run| {
                    let whole =
                        run.contains("::") || run.bytes().filter(|c| *c == b':').count() == 7;
                    // `::` alone and `::1` name no one.
                    whole && run.len() > 3 && run.parse::<std::net::Ipv6Addr>().is_ok()
                });
            if let (true, Some(run)) = (bounded, found) {
                out.push_str(&s[cursor..start]);
                let p = self.ip(run);
                out.push_str(&p);
                cursor = start + run.len();
            }
        }
        out.push_str(&s[cursor..]);
        out
    }

    /// Exactly four dotted 1-3 digit parts; longer dotted runs (versions) are left alone.
    fn replace_ipv4(&mut self, s: &str) -> String {
        let b = s.as_bytes();
        let mut out = String::with_capacity(s.len());
        let (mut cursor, mut i) = (0, 0);
        while i < b.len() {
            let prev_ok = i == 0
                || (!b[i - 1].is_ascii_digit()
                    && (b[i - 1] != b'.'
                        || (i >= 2
                            && (b[i - 2].is_ascii_alphabetic()
                                || b[i - 2] == b'_'
                                || b[i - 2] == b'-'))));
            if !b[i].is_ascii_digit() || !prev_ok {
                i += 1;
                continue;
            }
            let start = i;
            while i < b.len() && (b[i].is_ascii_digit() || b[i] == b'.') {
                i += 1;
            }
            if i > start && b[i - 1] == b'.' {
                i -= 1;
            }
            let candidate = &s[start..i];
            let parts: Vec<&str> = candidate.split('.').collect();
            let is_ipv4 = parts.len() == 4
                && parts.iter().all(|p| {
                    !p.is_empty() && p.len() <= 3 && p.bytes().all(|c| c.is_ascii_digit())
                });
            if is_ipv4 {
                out.push_str(&s[cursor..start]);
                let p = self.ip(candidate);
                out.push_str(&p);
                cursor = i;
            }
        }
        out.push_str(&s[cursor..]);
        out
    }

    pub fn text(&mut self, s: &str) -> String {
        let out = replace_pins(s);
        // Passwords in addresses, tokens and stream keys: the helper's and the kernel's lines too.
        let out = ps4upload_core::secret_text::without_secrets(&out);
        let out = replace_home_dirs(&out);
        let out = replace_macs(&out);
        let out = self.replace_ipv6(&out);
        let out = self.replace_bare_ipv6(&out);
        self.replace_ipv4(&out)
    }
}

/// `YYYYMMDD-HHMMSS` (UTC) of a Unix time in seconds.
pub fn stamp(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}{m:02}{d:02}-{:02}{:02}{:02}",
        rem / 3600,
        rem / 60 % 60,
        rem % 60
    )
}

/// What the request asked for.
#[derive(Debug, Default, serde::Deserialize)]
pub struct Request {
    #[serde(alias = "host", alias = "console")]
    pub addr: Option<String>,
    pub what_happened: Option<String>,
    pub app_log: Option<Vec<Value>>,
    pub app_version: Option<String>,
    /// One line from the app about the device it runs on: which kind of app, what its browser part
    /// calls itself, the screen, the controllers it sees. At most [`DEVICE_MAX`] characters are
    /// kept, on one line.
    pub device: Option<String>,
    /// Pictures the person added (PNG, JPEG, WebP or GIF), base64; at most [`SCREENSHOTS_MAX`],
    /// each at most [`SCREENSHOT_MAX_BYTES`]. Anything else is left out.
    pub screenshots: Option<Vec<Screenshot>>,
    /// Unix milliseconds: keep only engine log lines from then on ("when did it happen?").
    /// Left out: the end of the log, as before.
    pub since_ms: Option<u64>,
}

/// The lines of an engine log from `since_ms` on. A line starts with its Unix milliseconds; a
/// line without one (a continuation) goes with the line before it.
pub fn log_since(text: &str, since_ms: u64) -> String {
    let mut keep = false;
    let mut out = String::new();
    for line in text.split_inclusive('\n') {
        let stamp = line
            .split_once(' ')
            .and_then(|(t, _)| t.parse::<u64>().ok())
            .filter(|t| *t > 1_000_000_000_000);
        if let Some(t) = stamp {
            keep = t >= since_ms;
        }
        if keep {
            out.push_str(line);
        }
    }
    out
}

/// One picture for the report.
#[derive(Debug, Default, serde::Deserialize)]
pub struct Screenshot {
    pub name: Option<String>,
    pub data_base64: String,
}

/// The most pictures a report keeps.
pub const SCREENSHOTS_MAX: usize = 5;
/// The largest picture a report keeps (the request body is capped at 24 MiB).
pub const SCREENSHOT_MAX_BYTES: usize = 3 << 20;

/// The pictures to put in the zip, as `screenshots/<n>.<ext>`: only real image files (by their
/// first bytes, whatever their name says), the first [`SCREENSHOTS_MAX`], none too big. Their
/// names are never used as paths.
pub fn screenshot_files(list: &[Screenshot]) -> Vec<(String, Vec<u8>)> {
    use base64::Engine;
    let mut out = Vec::new();
    for s in list {
        if out.len() >= SCREENSHOTS_MAX {
            break;
        }
        let b64 = s.data_base64.trim();
        // A data: URL's header is allowed.
        let b64 = b64.split_once("base64,").map(|(_, d)| d).unwrap_or(b64);
        if b64.len() > SCREENSHOT_MAX_BYTES.div_ceil(3) * 4 {
            continue;
        }
        let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(b64) else {
            continue;
        };
        if bytes.is_empty() || bytes.len() > SCREENSHOT_MAX_BYTES {
            continue;
        }
        let ext = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            "png"
        } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
            "jpg"
        } else if bytes.starts_with(b"GIF8") {
            "gif"
        } else if bytes.len() > 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
            "webp"
        } else {
            continue;
        };
        out.push((format!("screenshots/{}.{ext}", out.len() + 1), bytes));
    }
    out
}

/// The finished report.
#[derive(Debug, serde::Serialize)]
pub struct Written {
    pub path: String,
    pub name: String,
    pub bytes: u64,
}

/// The end of a console file: its size and its last `max` bytes (all of it when shorter).
pub(crate) async fn console_tail(
    client: &Client,
    addr: &str,
    path: &str,
    max: u64,
) -> Result<(u64, Vec<u8>), ava1::Ava1Error> {
    let size = client.fs_stat(addr, path).await?.size;
    let mut offset = size.saturating_sub(max);
    let mut out = Vec::new();
    loop {
        let r = client
            .fs_read(addr, path, offset, ps4upload_ava1::gen::FS_READ_MAX)
            .await?;
        offset += r.data.len() as u64;
        out.extend_from_slice(&r.data);
        if r.eof != 0 || r.data.is_empty() || out.len() as u64 >= max {
            out.truncate(max as usize);
            return Ok((size, out));
        }
    }
}

/// Whether `name` is one this module gives a report (`ps4upload-report-YYYYMMDD-HHMMSS.zip`, with
/// `-2`, `-3`... for one made in the same second). Only such a name is ever read back.
pub fn is_report_name(name: &str) -> bool {
    let Some(rest) = name
        .strip_prefix("ps4upload-report-")
        .and_then(|r| r.strip_suffix(".zip"))
    else {
        return false;
    };
    let digits = |s: &str, n: std::ops::RangeInclusive<usize>| {
        n.contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit())
    };
    let mut parts = rest.split('-');
    let (Some(day), Some(time), again, None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    digits(day, 8..=8) && digits(time, 6..=6) && again.is_none_or(|n| digits(n, 1..=4))
}

/// The most of a report that is given out again: more is none of ours.
pub const REPORT_FILE_MAX: u64 = 96 << 20;

/// The folder a report goes to: `explicit`, else Downloads, else the data folder.
pub fn report_dir(explicit: Option<&Path>, data_dir: Option<&Path>) -> Option<PathBuf> {
    if let Some(d) = explicit {
        return Some(d.to_path_buf());
    }
    dirs::download_dir()
        .filter(|d| d.is_dir())
        .or_else(|| data_dir.map(Path::to_path_buf))
}

/// Builds the report and writes it into `dir`.
pub async fn build(
    client: Option<&Client>,
    req: Request,
    dir: &Path,
    status: Option<Value>,
    data_dir: Option<&Path>,
) -> Result<Written, String> {
    let mut red = Redactor::default();
    let now = crate::logs::now_ms() / 1000;
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    let mut shots = screenshot_files(req.screenshots.as_deref().unwrap_or_default());
    let mut console_files = Vec::new();
    let mut logs_via = None;
    if let (Some(c), Some(addr)) = (client, req.addr.as_deref()) {
        if status.is_some() {
            for (remote, name) in CONSOLE_LOGS {
                if let Ok((_, b)) = console_tail(c, addr, remote, CONSOLE_LOG_MAX).await {
                    let text = String::from_utf8_lossy(&b);
                    let text = red.text(&crate::console_logs::fold_repeats(&text));
                    console_files.push(*name);
                    files.push((name.to_string(), text.into_bytes()));
                }
            }
            logs_via = Some("helper");
            // The kernel's message buffer (reading it takes nothing away from anyone).
            if let Ok(text) =
                crate::console_logs::syslog_text(c, addr, crate::console_logs::LOG_DEFAULT).await
            {
                if !text.is_empty() {
                    console_files.push("logs/ps4-kernel.log");
                    files.push((
                        "logs/ps4-kernel.log".to_string(),
                        red.text(&text).into_bytes(),
                    ));
                }
            }
        }
    }
    // The helper does not answer: its logs say why, and many jailbroken PS4s run an FTP server.
    if status.is_none() {
        if let Some(addr) = req.addr.as_deref() {
            let host = addr.split(':').next().unwrap_or(addr);
            for (remote, name) in CONSOLE_LOGS {
                let got = crate::ftp_fetch::fetch_tail(
                    host,
                    crate::ftp_fetch::FTP_PORT,
                    remote,
                    CONSOLE_LOG_MAX as usize,
                )
                .await;
                match got {
                    Ok(b) => {
                        let text = String::from_utf8_lossy(&b);
                        let text = red.text(&crate::console_logs::fold_repeats(&text));
                        console_files.push(*name);
                        files.push((name.to_string(), text.into_bytes()));
                        logs_via = Some("ftp");
                    }
                    // No FTP server at all: stop asking for the other files.
                    Err(_) if console_files.is_empty() && *name == CONSOLE_LOGS[0].1 => break,
                    Err(_) => {}
                }
            }
        }
    }
    // What the PS4 said while the last payloads started there: there also when no helper answers.
    if let Some(text) = req
        .addr
        .as_deref()
        .and_then(ps4upload_core::start_log::text)
    {
        console_files.push(START_LOG);
        files.push((START_LOG.to_string(), red.text(&text).into_bytes()));
    }
    let (dir_of_data, since) = (data_dir.map(Path::to_path_buf), req.since_ms.unwrap_or(0));
    let kept = tokio::task::spawn_blocking(move || {
        kept_logs(dir_of_data.as_deref(), update_log().as_deref(), since)
    });
    for (name, text) in kept.await.unwrap_or_default() {
        files.push((name.to_string(), red.text(&text).into_bytes()));
    }
    // What the engine or the app left behind when something in it failed.
    let crashes = data_dir
        .map(|d| crate::crash_reports::newest(d, req.since_ms, CRASHES_MAX, CRASH_MAX_BYTES))
        .unwrap_or_default();
    let crash_count = crashes.len();
    for (name, text) in crashes {
        files.push((
            format!("{}/{name}", crate::crash_reports::DIR),
            red.text(&text).into_bytes(),
        ));
    }
    // What the app says of its device, as one bounded line: it is typed by nobody, but a report
    // takes no more than it needs.
    let device: Option<String> = req
        .device
        .as_deref()
        .map(|d| {
            d.chars()
                .map(|c| if c.is_control() { ' ' } else { c })
                .take(DEVICE_MAX)
                .collect::<String>()
                .trim()
                .to_string()
        })
        .filter(|d| !d.is_empty());
    let report = json!({
        "app_version": req.app_version,
        "app_device": device,
        "engine_version": crate::VERSION,
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "created_unix": now,
        "logs_since_ms": req.since_ms,
        "console": {
            "asked": req.addr.is_some(),
            "reachable": status.is_some(),
            "firmware": status.as_ref().and_then(|s| s.get("firmware")).cloned(),
            "status": status,
        },
        "console_logs": console_files,
        "screenshots": shots.len(),
        "crash_reports": crash_count,
        // "helper" (over AVA1), "ftp" (the helper did not answer), or null.
        "console_logs_via": logs_via,
        // Go live: each site as its service and host only, never a key or a label.
        "go_live": crate::rp_golive::diag_summary(),
        // Play Together and phones as controllers: counts and switches, never a name, key or
        // address.
        "play_together": crate::join::diag_summary(),
        "play_together_feeds": crate::room_rp::diag_summary(),
        // Remote Play: how the last sessions started, what the page's decoder did, how they ended.
        "remote_play": crate::room_rp::rp().map(|rp| rp.diag_summary()),
        // PS4Upload Play: paired apps, sockets, grants (counts only), and the package it installs.
        "play_app": crate::play_app::diag(),
        "play_app_package": crate::play_app_install::summary(),
        "minion_app_package": crate::play_app_install::summary_of(&crate::play_app_install::MINION),
        "pad_link": crate::pad_link::diag_summary(),
    });
    let report_text = red.text(&serde_json::to_string_pretty(&report).unwrap_or_default());
    let what = red.text(req.what_happened.as_deref().unwrap_or("").trim());
    let md = format!(
        "# PS4Upload bug report\n\n- Created: {} UTC\n- App: {}\n- App's device: {}\n- Engine: {}\n- Computer: {} ({})\n- Console: {}\n- Firmware: {}\n\n## What happened\n\n{}\n",
        stamp(now),
        req.app_version.as_deref().unwrap_or("unknown"),
        device.as_deref().unwrap_or("not said"),
        crate::VERSION,
        std::env::consts::OS,
        std::env::consts::ARCH,
        if req.addr.is_none() {
            "not asked"
        } else if status.is_some() {
            "answered"
        } else {
            "did not answer"
        },
        status
            .as_ref()
            .and_then(|s| s.get("firmware"))
            .and_then(Value::as_str)
            .unwrap_or("unknown"),
        if what.is_empty() { "(not given)" } else { &what },
    );
    let since_ms = req.since_ms;
    let engine_log = crate::logs::tail_text(ENGINE_LOG_MAX);
    let engine_log = red.text(&match since_ms {
        Some(ms) => log_since(&engine_log, ms),
        None => engine_log,
    });
    let app_log: String = req
        .app_log
        .unwrap_or_default()
        .iter()
        .map(|v| {
            let line = match v {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            };
            red.text(&line.replace('\n', " ")) + "\n"
        })
        .collect();
    let mut all = vec![
        ("report.json".to_string(), report_text.into_bytes()),
        ("report.md".to_string(), red.text(&md).into_bytes()),
        ("logs/engine.log".to_string(), engine_log.into_bytes()),
        ("logs/app.jsonl".to_string(), app_log.into_bytes()),
        // Saved network sources: kinds and servers, never passwords, user names or paths.
        (
            "sources.json".to_string(),
            red.text(
                &serde_json::to_string_pretty(&crate::sources::api::diag_summary())
                    .unwrap_or_default(),
            )
            .into_bytes(),
        ),
        // Lists of links: how far each is and why it stopped, never a link or a password.
        (
            "links.json".to_string(),
            red.text(
                &serde_json::to_string_pretty(&json!({
                    "lists": crate::archive_links::diag_summary()["lists"],
                    "saved_passwords": crate::archive_passwords::diag_summary(),
                }))
                .unwrap_or_default(),
            )
            .into_bytes(),
        ),
    ];
    all.append(&mut files);
    // The pictures go in as they are: they are not text, so nothing in them can be masked.
    all.append(&mut shots);

    std::fs::create_dir_all(dir).map_err(|e| format!("cannot use {}: {e}", dir.display()))?;
    let base = format!("ps4upload-report-{}", stamp(now));
    let (mut name, mut n) = (format!("{base}.zip"), 1);
    while dir.join(&name).exists() {
        n += 1;
        name = format!("{base}-{n}.zip");
    }
    let path = dir.join(&name);
    let write = || -> Result<u64, String> {
        let f =
            std::fs::File::create(&path).map_err(|e| format!("create {}: {e}", path.display()))?;
        let mut z = zip::ZipWriter::new(f);
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        for (n, body) in &all {
            z.start_file(n.as_str(), opts).map_err(|e| e.to_string())?;
            z.write_all(body).map_err(|e| e.to_string())?;
        }
        let f = z.finish().map_err(|e| e.to_string())?;
        f.metadata().map(|m| m.len()).map_err(|e| e.to_string())
    };
    match write() {
        Ok(bytes) => Ok(Written {
            path: path.to_string_lossy().into_owned(),
            name,
            bytes,
        }),
        Err(e) => {
            let _ = std::fs::remove_file(&path);
            Err(e)
        }
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn the_log_keeps_only_lines_from_the_chosen_time() {
        let log = "1796800000000 [info] a: old\n  more of old\n1796800005000 [info] b: new\n  more of new\n";
        let kept = super::log_since(log, 1796800001000);
        assert_eq!(kept, "1796800005000 [info] b: new\n  more of new\n");
        assert_eq!(super::log_since(log, 0), log);
    }

    use super::*;

    #[test]
    fn the_logs_this_computer_keeps_are_capped_from_the_start_of_a_line() {
        assert_eq!(end_of("one\ntwo\nthree\n", 8), "three\n");
        assert_eq!(end_of("one\n", 8), "one\n");
        assert_eq!(end_of("\u{e9}\u{e9}\u{e9}", 3), "", "no line begins there");
        let dir = crate::sources::test_dir("report-logs");
        let log = dir.join("update.log");
        std::fs::write(
            &log,
            "x".repeat(UPDATE_LOG_MAX) + "\n1798000000 it failed\n",
        )
        .unwrap();
        let kept = kept_logs(None, Some(&log), 0);
        assert_eq!(
            kept,
            [("logs/update.log", "1798000000 it failed\n".to_string())]
        );
        assert!(kept_logs(Some(&dir), Some(&dir.join("none")), 0).is_empty());
    }

    #[test]
    fn addresses_and_names_are_masked() {
        let mut r = Redactor::default();
        let t = r.text(r"at C:\Users\John Smith\AppData\x and C:\Users\amy said so");
        assert_eq!(t, r"at ~\AppData\x and ~ said so");
        let t = r.text("to 192.168.1.20:9130 from /Users/bob/x and C:\\Users\\amy\\y, v1.2.3.4.5");
        assert_eq!(t, "to <ip-1>:9130 from ~/x and ~\\y, v1.2.3.4.5");
        let t =
            r.text("again 192.168.1.20, [fe80::1], aa:bb:cc:dd:ee:ff, /home/eve/x PIN: 12345678");
        assert_eq!(t, "again <ip-1>, [<ip-2>], <mac>, ~/x PIN: <removed>");
        assert_eq!(r.text("version 0.1.0"), "version 0.1.0");
    }

    #[test]
    fn passwords_and_keys_are_masked() {
        let mut r = Redactor::default();
        let t = r.text(
            "smb://me:hunter2@nas/x failed, rtmp://live.example/app/hunter2 {\"password\":\"hunter2\"}",
        );
        assert!(!t.contains("hunter2"), "{t}");
        assert!(t.contains("@nas/x failed"), "{t}");
    }

    #[test]
    fn an_ipv6_address_without_brackets_is_masked_too() {
        let mut r = Redactor::default();
        let t = r.text(
            "refused /minion from 2001:db8:85a3::8a2e:370:7334: not let in; \
             peer fe80::1c2b:3aff:fe4d:5e6f%en0, again [2001:db8:85a3::8a2e:370:7334]:9130, \
             whole 2001:db8:0:0:0:0:0:1.",
        );
        assert_eq!(
            t,
            "refused /minion from <ip-1>: not let in; peer <ip-2>%en0, again [<ip-1>]:9130, \
             whole <ip-3>."
        );
        // What only looks like one stays: a time, a Rust path, a hex word, a loopback.
        for same in [
            "at 12:34:56 it ran",
            "serde::de::Error and std::fmt::Display",
            "sha256 ab::cdz, id dead:beef, x::y",
            "to ::1 and ::",
            "1796800005000 [info] a: b",
        ] {
            assert_eq!(r.text(same), same);
        }
    }

    #[test]
    fn only_real_pictures_go_in_numbered_and_capped() {
        use base64::Engine;
        let enc = |b: &[u8]| base64::engine::general_purpose::STANDARD.encode(b);
        let png = b"\x89PNG\r\n\x1a\nrest".to_vec();
        let jpg = vec![0xFF, 0xD8, 0xFF, 0xE0, 1, 2];
        let shot = |name: &str, data: String| Screenshot {
            name: Some(name.to_string()),
            data_base64: data,
        };
        let list = vec![
            shot("../../evil.png", enc(&png)),
            shot("text.png", enc(b"not a picture")),
            shot("bad", "%%%".to_string()),
            shot("j.jpg", format!("data:image/jpeg;base64,{}", enc(&jpg))),
            shot(
                "big.png",
                enc(&[png.clone(), vec![0; SCREENSHOT_MAX_BYTES]].concat()),
            ),
        ];
        let out = screenshot_files(&list);
        let names: Vec<_> = out.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["screenshots/1.png", "screenshots/2.jpg"]);
        assert_eq!(out[0].1, png);
        let many: Vec<_> = (0..9).map(|_| shot("p", enc(&png))).collect();
        assert_eq!(screenshot_files(&many).len(), SCREENSHOTS_MAX);
    }

    #[test]
    fn only_a_reports_own_name_is_one() {
        for ok in [
            "ps4upload-report-20261230-195812.zip",
            "ps4upload-report-20261230-195812-2.zip",
            "ps4upload-report-20261230-195812-1234.zip",
        ] {
            assert!(is_report_name(ok), "{ok}");
        }
        for bad in [
            "",
            "report.zip",
            "ps4upload-report-.zip",
            "ps4upload-report-20261230-195812",
            "ps4upload-report-20261230-195812.zip.exe",
            "ps4upload-report-2026123-195812.zip",
            "ps4upload-report-20261230-19581a.zip",
            "ps4upload-report-20261230-195812-.zip",
            "ps4upload-report-20261230-195812-12345.zip",
            "ps4upload-report-20261230-195812-2-3.zip",
            "../ps4upload-report-20261230-195812.zip",
            "ps4upload-report-20261230-195812/../x.zip",
            "ps4upload-report-20261230-195812\\x.zip",
            "/tmp/ps4upload-report-20261230-195812.zip",
            "ps4upload-report-٢٠٢٦١٢٣٠-195812.zip",
        ] {
            assert!(!is_report_name(bad), "{bad}");
        }
    }

    #[test]
    fn stamps_are_utc_dates() {
        assert_eq!(stamp(0), "19700101-000000");
        assert_eq!(stamp(1_796_601_600 + 3661), "20261207-010101");
    }
}
