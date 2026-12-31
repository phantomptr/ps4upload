//! Living beside nexHEN, a homebrew enabler some PS4s run.
//!
//! What it does that matters to a payload send (read from its source):
//! - Loading it replaces the console's payload loader on 9021 with its own, then sends its daemon
//!   through that loader. For a few seconds 9021 is closed or belongs to a loader about to be
//!   replaced, so a payload sent then can be refused or lost.
//! - Its daemon serves a package installer over HTTP, on 12800 on a PS4 (`GET /state` answers a
//!   JSON that starts with `"deleteAfter"`, which tells it from anything else on that port), and a
//!   kernel log server on 3232.
//!
//! Nothing here sends anything to nexHEN's control port, and nothing needs it to run.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use crate::payload::{join_host_port, port_is_open};

/// nexHEN's package installer (HTTP).
pub const INSTALLER_PORT: u16 = 12800;
/// The kernel log server nexHEN starts before its daemon.
pub const KLOG_PORT: u16 = 3232;
/// The longest a loader send waits for nexHEN to finish starting.
pub const SETTLE_MAX: Duration = Duration::from_secs(15);
/// How long a refused 9021 is retried while nexHEN may be starting (instead of the usual 8 s).
pub const PATIENT_REFUSED_RETRY: Duration = Duration::from_secs(15);
const SETTLE_POLL: Duration = Duration::from_millis(500);
/// After its installer answers, the daemon has just started: its loader has been in place for
/// a while by then, but give the bootstrapper a moment to exit.
const SETTLE_GRACE: Duration = Duration::from_secs(1);
const PROBE_CONNECT: Duration = Duration::from_millis(700);
const PROBE_IO: Duration = Duration::from_secs(2);

/// How long a sighting of nexHEN counts. A console where it ran once and that later boots
/// without it would otherwise make every loader send wait for it.
pub const SEEN_TTL: Duration = Duration::from_secs(4 * 3600);

/// Consoles nexHEN's installer has answered on, and when it last did.
fn seen_map() -> MutexGuard<'static, HashMap<String, Instant>> {
    static SEEN: OnceLock<Mutex<HashMap<String, Instant>>> = OnceLock::new();
    SEEN.get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

/// Consoles whose saved record was already taken in by [`note_seen_from_record`] in this run.
fn seeded() -> MutexGuard<'static, std::collections::HashSet<String>> {
    static SEEDED: OnceLock<Mutex<std::collections::HashSet<String>>> = OnceLock::new();
    SEEDED
        .get_or_init(|| Mutex::new(std::collections::HashSet::new()))
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

fn key(host: &str) -> String {
    host.trim().to_ascii_lowercase()
}

/// Remember that nexHEN runs on `host` (its installer answered just now).
pub fn note_seen(host: &str) {
    seen_map().insert(key(host), Instant::now());
}

/// Take in a saved record that nexHEN ran on `host` (from an earlier engine run): once per run,
/// so the record does not keep a sighting alive past [`SEEN_TTL`] or past [`forget`].
pub fn note_seen_from_record(host: &str) {
    let k = key(host);
    if seeded().insert(k.clone()) {
        seen_map().entry(k).or_insert_with(Instant::now);
    }
}

/// Drop what is known of nexHEN on `host`: a wait for it ended without its installer answering,
/// so it no longer runs there. Its installer answering again marks it anew.
pub fn forget(host: &str) {
    seen_map().remove(&key(host));
}

/// Whether nexHEN's installer answered on `host` within [`SEEN_TTL`] (or a saved record says it
/// ran there, see [`note_seen_from_record`]).
pub fn seen(host: &str) -> bool {
    seen_within(host, SEEN_TTL)
}

fn seen_within(host: &str, ttl: Duration) -> bool {
    let k = key(host);
    let mut m = seen_map();
    match m.get(&k) {
        Some(at) if at.elapsed() < ttl => true,
        Some(_) => {
            m.remove(&k);
            false
        }
        None => false,
    }
}

/// Whether a `GET /state` body is nexHEN's installer: it starts its JSON with `"deleteAfter"`.
pub fn is_installer_state(body: &[u8]) -> bool {
    let head = &body[..body.len().min(64)];
    head.windows(b"\"deleteAfter\"".len())
        .any(|w| w == b"\"deleteAfter\"")
}

/// `GET http://host:12800/state` when it is nexHEN's installer; `None` otherwise. Marks the
/// console as running nexHEN when it answers.
pub fn installer_state(host: &str) -> Option<Vec<u8>> {
    installer_state_on(host, INSTALLER_PORT)
}

/// [`installer_state`] on another port (tests).
pub fn installer_state_on(host: &str, port: u16) -> Option<Vec<u8>> {
    let addr = join_host_port(host, port);
    let (status, body) = http(&addr, "GET", "/state", None, PROBE_IO).ok()?;
    if status == 200 && is_installer_state(&body) {
        note_seen(host);
        Some(body)
    } else {
        None
    }
}

/// What to do before sending to the loader.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettleStep {
    /// Send now.
    Go,
    /// Send now, but keep retrying a refused loader for [`PATIENT_REFUSED_RETRY`]: a kernel log
    /// server answers and nexHEN's installer does not, which is what a console looks like while
    /// nexHEN starts, and also what one with only a log server looks like. So no wait up front.
    Patient,
    /// nexHEN ran here and its installer does not answer: it is (re)starting. Wait for it.
    Wait,
}

/// The decision, from what answered: nexHEN's installer (`installer_up`), whether nexHEN was
/// seen on this console before (`seen`) and whether something listens on the kernel log port
/// (`klog_open`; only asked when the other two say nothing).
pub fn settle_step(installer_up: bool, seen: bool, klog_open: bool) -> SettleStep {
    if installer_up {
        SettleStep::Go
    } else if seen {
        SettleStep::Wait
    } else if klog_open {
        SettleStep::Patient
    } else {
        SettleStep::Go
    }
}

/// What [`settle_before_loader_send`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settled {
    /// Retry a refused loader for [`PATIENT_REFUSED_RETRY`].
    pub patient: bool,
    /// One line for the log when it waited or decided anything; `None` when nexHEN plays no part.
    pub note: Option<String>,
}

/// Before anything is sent to `host`'s loader (9021): if nexHEN is starting there, wait up to
/// [`SETTLE_MAX`] for its installer to answer, which it does once its own loader and daemon are
/// in place. Our helper is usually not running at this point, so the console's process list and
/// files cannot be asked: only what answers on the network says anything. Never waits on a
/// console nexHEN was not seen on.
/// `klog`: whether the kernel log port answered, where the caller has just connected to it
/// (`start_log`): it is not asked again then, which could take a line from that connection.
pub fn settle_before_loader_send(host: &str, klog: Option<bool>) -> Settled {
    settle_knowing(host, INSTALLER_PORT, KLOG_PORT, SETTLE_MAX, klog)
}

/// [`settle_before_loader_send`] with its ports and limit (tests).
pub fn settle_with(host: &str, installer_port: u16, klog_port: u16, max: Duration) -> Settled {
    settle_knowing(host, installer_port, klog_port, max, None)
}

fn settle_knowing(
    host: &str,
    installer_port: u16,
    klog_port: u16,
    max: Duration,
    klog: Option<bool>,
) -> Settled {
    let none = Settled {
        patient: false,
        note: None,
    };
    if host.trim().is_empty() {
        return none;
    }
    let installer_up = installer_state_on(host, installer_port).is_some();
    let was_seen = seen(host);
    let klog_open = !installer_up
        && !was_seen
        && klog.unwrap_or_else(|| port_is_open(host, klog_port, PROBE_CONNECT));
    match settle_step(installer_up, was_seen, klog_open) {
        SettleStep::Go => none,
        SettleStep::Patient => Settled {
            patient: true,
            note: Some(format!(
                "a kernel log server answers on {host}:{klog_port} and no package installer does: \
                 a homebrew enabler may be starting, so a refused loader is retried for {} s",
                PATIENT_REFUSED_RETRY.as_secs()
            )),
        },
        SettleStep::Wait => {
            let started = Instant::now();
            let up = loop {
                std::thread::sleep(SETTLE_POLL);
                if installer_state_on(host, installer_port).is_some() {
                    break true;
                }
                if started.elapsed() >= max {
                    break false;
                }
            };
            if up {
                std::thread::sleep(SETTLE_GRACE);
            }
            let waited = started.elapsed().as_secs_f32();
            if !up {
                // It did not come back: it no longer runs here. Later sends do not wait for it
                // (its installer answering again marks it anew). This send stays patient.
                forget(host);
            }
            Settled {
                patient: true,
                note: Some(if up {
                    format!("waited {waited:.1} s for nexHEN on {host} to finish starting")
                } else {
                    format!(
                        "nexHEN ran on {host} and its installer did not answer within {waited:.0} s; \
                         sending anyway, and not waiting for it again until it answers"
                    )
                }),
            }
        }
    }
}

/// One small HTTP/1.1 exchange: the status and the body. Never an `Origin` header: nexHEN refuses
/// a request whose origin is not its own page.
fn http(
    addr: &str,
    method: &str,
    path: &str,
    json: Option<&str>,
    io: Duration,
) -> Result<(u16, Vec<u8>), String> {
    use std::io::{Read, Write};
    use std::net::ToSocketAddrs;
    let err = |e: std::io::Error| format!("{addr}: {e}");
    let target = addr
        .to_socket_addrs()
        .map_err(err)?
        .min_by_key(|a| !a.is_ipv4())
        .ok_or_else(|| format!("{addr}: no address"))?;
    let mut s = std::net::TcpStream::connect_timeout(&target, PROBE_CONNECT).map_err(err)?;
    s.set_write_timeout(Some(io)).map_err(err)?;
    let body = json.unwrap_or("");
    let ctype = if json.is_some() {
        "Content-Type: application/json\r\n"
    } else {
        ""
    };
    let head = format!(
        "{method} {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n{ctype}Content-Length: {}\r\n\r\n",
        body.len()
    );
    s.write_all(format!("{head}{body}").as_bytes())
        .map_err(err)?;
    // Whatever answers may be something else entirely: bounded in time and size.
    let until = Instant::now() + io;
    let mut raw = Vec::new();
    let mut buf = [0u8; 8192];
    loop {
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(format!("{addr}: no answer in time"));
        }
        s.set_read_timeout(Some(left)).map_err(err)?;
        match s.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => raw.extend_from_slice(&buf[..n]),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(err(e)),
        }
        if raw.len() > 1 << 20 {
            return Err(format!("{addr}: its answer is too long"));
        }
        // A server that keeps the connection open: its whole body is here.
        if whole_answer(&raw) {
            break;
        }
    }
    let end = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or_else(|| format!("{addr}: not an HTTP answer"))?;
    let status = std::str::from_utf8(&raw[..end])
        .ok()
        .and_then(|h| h.split(' ').nth(1))
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| format!("{addr}: not an HTTP answer"))?;
    Ok((status, raw.split_off(end + 4)))
}

/// Whether an answer's headers name a length and that much of the body has come.
fn whole_answer(raw: &[u8]) -> bool {
    let Some(end) = raw.windows(4).position(|w| w == b"\r\n\r\n") else {
        return false;
    };
    let Ok(head) = std::str::from_utf8(&raw[..end]) else {
        return false;
    };
    head.lines()
        .filter_map(|l| l.split_once(':'))
        .find(|(k, _)| k.trim().eq_ignore_ascii_case("content-length"))
        .and_then(|(_, v)| v.trim().parse::<usize>().ok())
        .is_some_and(|n| raw.len() - (end + 4) >= n)
}

// ── Its package installer, the last fallback for an install ──────────────────────────────────

/// What nexHEN's installer accepts and is handed: an absolute `.pkg` path on the PS4, or an
/// http(s) link.
pub fn install_target_ok(target: &str) -> bool {
    let t = target.trim();
    if t != target || t.is_empty() || t.contains(['\n', '\r', '"', '\\']) {
        return false;
    }
    let lower = t.to_ascii_lowercase();
    (t.starts_with('/') && lower.ends_with(".pkg") && !t.contains("/../"))
        || ((lower.starts_with("http://") || lower.starts_with("https://")) && !t.contains(' '))
}

/// Queues `target` (checked with [`install_target_ok`]): its answer's body, or why it refused.
pub fn submit_install_on(host: &str, port: u16, target: &str) -> Result<Vec<u8>, String> {
    if !install_target_ok(target) {
        return Err(format!(
            "not a package path or link nexHEN can install: {target}"
        ));
    }
    // install_target_ok leaves nothing in it that JSON would have to escape.
    let body = format!("{{\"target\":\"{target}\"}}");
    let (status, reply) = http(
        &join_host_port(host, port),
        "POST",
        "/api/install",
        Some(&body),
        Duration::from_secs(10),
    )?;
    if status == 200 {
        Ok(reply)
    } else {
        Err(format!(
            "nexHEN's installer refused it ({status}): {}",
            String::from_utf8_lossy(&reply).trim()
        ))
    }
}

/// Asks nexHEN to cancel the entry `id` of its queue.
pub fn cancel_on(host: &str, port: u16, id: i64) -> Result<(), String> {
    let (status, reply) = http(
        &join_host_port(host, port),
        "POST",
        &format!("/cancel?id={id}"),
        None,
        PROBE_IO,
    )?;
    if (200..300).contains(&status) {
        Ok(())
    } else {
        Err(format!(
            "nexHEN's installer answered {status}: {}",
            String::from_utf8_lossy(&reply).trim()
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    #[test]
    fn the_installer_is_told_by_its_state_reply() {
        assert!(is_installer_state(br#"{"deleteAfter":false,"items":[]}"#));
        assert!(!is_installer_state(br#"{"items":[]}"#));
        assert!(!is_installer_state(b"<html>deleteAfter</html>"));
        assert!(!is_installer_state(b""));
    }

    #[test]
    fn the_send_waits_only_where_nexhen_ran_and_its_installer_is_quiet() {
        use SettleStep::*;
        assert_eq!(settle_step(true, true, true), Go);
        assert_eq!(settle_step(true, false, false), Go);
        assert_eq!(settle_step(false, true, false), Wait);
        // Never seen: only a log server answers, which may be another payload's. No wait.
        assert_eq!(settle_step(false, false, true), Patient);
        assert_eq!(settle_step(false, false, false), Go);
    }

    /// An HTTP server answering like nexHEN's installer, from `ready_after` on (`keep` requests
    /// after that); the requests it got.
    fn fake_installer(
        ready_after: Duration,
        keep: usize,
    ) -> (u16, std::thread::JoinHandle<Vec<String>>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let start = Instant::now();
        let h = std::thread::spawn(move || {
            let mut got = Vec::new();
            for s in l.incoming() {
                let Ok(mut s) = s else { continue };
                let mut req = Vec::new();
                let mut buf = [0u8; 1024];
                while !whole_answer(&req) {
                    match s.read(&mut buf) {
                        Ok(n) if n > 0 => req.extend_from_slice(&buf[..n]),
                        _ => break,
                    }
                }
                let ready = start.elapsed() >= ready_after;
                let (status, body) = if ready {
                    (200, r#"{"deleteAfter":false,"items":[]}"#)
                } else {
                    (503, "starting")
                };
                let _ = write!(
                    s,
                    "HTTP/1.1 {status} X\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                );
                if ready {
                    got.push(String::from_utf8_lossy(&req).into_owned());
                    if got.len() == keep {
                        return got;
                    }
                }
            }
            got
        });
        (port, h)
    }

    fn closed_port() -> u16 {
        TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port()
    }

    #[test]
    fn a_ps4_where_nexhen_ran_waits_until_its_installer_answers() {
        // Spelled apart from the other tests' hosts, so their sightings do not mix.
        let host = "127.0.0.1";
        note_seen(host);
        let (port, server) = fake_installer(Duration::from_millis(1200), 1);
        let s = settle_with(host, port, closed_port(), Duration::from_secs(30));
        server.join().unwrap();
        assert!(s.patient);
        assert!(s.note.unwrap().contains("finish starting"));
        forget(host);
    }

    #[test]
    fn a_wait_ends_at_its_limit_sends_anyway_and_forgets_nexhen() {
        let host = "Localhost";
        note_seen(host);
        let s = settle_with(
            host,
            closed_port(),
            closed_port(),
            Duration::from_millis(600),
        );
        assert!(s.patient);
        assert!(s.note.unwrap().contains("sending anyway"));
        assert!(!seen(host));
        // And the next one does not wait.
        let t = Instant::now();
        let s = settle_with(host, closed_port(), closed_port(), Duration::from_secs(30));
        assert!(!s.patient && s.note.is_none());
        assert!(t.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn a_saved_record_counts_once_and_a_sighting_expires() {
        let host = "192.0.2.77";
        note_seen_from_record(host);
        assert!(seen(host));
        forget(host);
        note_seen_from_record(host);
        assert!(!seen(host), "the record is taken in once per run");
        note_seen(host);
        assert!(!seen_within(host, Duration::ZERO));
        assert!(!seen(host), "an old sighting is dropped");
    }

    #[test]
    fn only_console_paths_and_links_are_handed_over() {
        assert!(install_target_ok("/data/pkg/a.PKG"));
        assert!(install_target_ok("http://10.0.0.2:19311/pkg-host/ab/x.pkg"));
        for bad in [
            "a.pkg",
            "/data/a.bin",
            "/data/../etc/a.pkg",
            "/data/a\".pkg",
            " /data/a.pkg",
            "http://x/a b.pkg",
            "",
        ] {
            assert!(!install_target_ok(bad), "{bad}");
        }
    }

    #[test]
    fn an_install_is_queued_without_an_origin() {
        let (port, server) = fake_installer(Duration::ZERO, 2);
        submit_install_on("127.0.0.1", port, "/data/pkg/a.pkg").unwrap();
        cancel_on("127.0.0.1", port, 7).unwrap();
        let got = server.join().unwrap();
        assert!(
            got[0].starts_with("POST /api/install HTTP/1.1\r\n"),
            "{got:?}"
        );
        assert!(got[0].ends_with(r#"{"target":"/data/pkg/a.pkg"}"#));
        assert!(!got[0].to_ascii_lowercase().contains("origin"));
        assert!(got[1].starts_with("POST /cancel?id=7 HTTP/1.1\r\n"));
        // Nothing is sent for a target it does not take.
        assert!(submit_install_on("127.0.0.1", closed_port(), "a.pkg")
            .unwrap_err()
            .contains("not a package path"));
    }
}
