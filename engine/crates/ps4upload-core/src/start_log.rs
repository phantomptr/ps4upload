//! What the PS4 itself says while a payload starts.
//!
//! GoldHEN and nexHEN serve the kernel's messages on port 3232 (their "Klog Server"). The ELF
//! loader and the helper print there why they stop: a firmware they do not know, a kernel call
//! that failed, a crash. The helper cannot be asked while it does not run, and somebody whose
//! loader never starts has nothing else to show us. So a send to a loader port listens there for a
//! while, and a bug report carries what came (the engine's `logs/ps4-start-kernel.log`), with a
//! line for each send and how it went.
//!
//! Nothing is ever written to that port. A PS4 without such a server costs one refused connection.
//! The connection is made before the payload goes out, and it is the only one: a server that gives
//! each line to one reader would lose lines to a second look at the port.
//! `PS4UPLOAD_START_LOG=0` turns the listening off (the lines about the sends stay).

use std::collections::HashMap;
use std::io::Read;
use std::net::TcpStream;
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// How long a send is listened after. A second send meanwhile starts the time again.
pub const LISTEN: Duration = Duration::from_secs(40);
/// Switches the listening off when set to `0`.
pub const ENV: &str = "PS4UPLOAD_START_LOG";
/// The newest bytes kept for each PS4.
const KEEP: usize = 96 * 1024;
/// How many PS4s are kept: the ones sent to last.
const HOSTS: usize = 8;
/// The send waits for this connection, so it is short: a closed port says no at once, and only a
/// PS4 that drops the packets costs the whole of it.
const CONNECT: Duration = Duration::from_millis(700);
const READ_STEP: Duration = Duration::from_millis(400);

struct Entry {
    text: Vec<u8>,
    /// Until when the listener goes on.
    until: Instant,
    listening: bool,
    /// Said already that the port does not answer: once is enough, until it does.
    said_closed: bool,
    touched: Instant,
}

fn map() -> MutexGuard<'static, HashMap<String, Entry>> {
    static M: OnceLock<Mutex<HashMap<String, Entry>>> = OnceLock::new();
    M.get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

/// The PS4 an address is of: without a port, lower case.
fn key(host: &str) -> String {
    let h = host.trim();
    let h = h.strip_prefix('[').unwrap_or(h);
    let h = match h.split_once(']') {
        Some((v6, _)) => v6,
        // (One colon: a port. More: an IPv6 address written without brackets.)
        None if h.matches(':').count() == 1 => h.split(':').next().unwrap_or(h),
        None => h,
    };
    h.to_ascii_lowercase()
}

/// The entry of `k`, made when it is new: the PS4 not sent to for the longest goes then.
fn entry<'a>(m: &'a mut HashMap<String, Entry>, k: &str) -> &'a mut Entry {
    if !m.contains_key(k) && m.len() >= HOSTS {
        let oldest = m
            .iter()
            .filter(|(_, e)| !e.listening)
            .min_by_key(|(_, e)| e.touched)
            .map(|(name, _)| name.clone());
        if let Some(name) = oldest {
            m.remove(&name);
        }
    }
    let now = Instant::now();
    let e = m.entry(k.to_string()).or_insert(Entry {
        text: Vec::new(),
        until: now,
        listening: false,
        said_closed: false,
        touched: now,
    });
    e.touched = now;
    e
}

/// Adds to what is kept, and lets go of the oldest lines past [`KEEP`].
fn push(e: &mut Entry, bytes: &[u8]) {
    e.text.extend_from_slice(bytes);
    if e.text.len() > KEEP {
        let cut = e.text.len() - KEEP;
        // Up to the end of the line the cut falls in.
        let cut = e.text[cut..]
            .iter()
            .position(|b| *b == b'\n')
            .map_or(cut, |at| cut + at + 1);
        e.text.drain(..cut);
    }
}

fn clock() -> String {
    let s = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    format!("{:02}:{:02}:{:02}", (s / 3600) % 24, (s / 60) % 60, s % 60)
}

fn note_key(k: &str, line: &str) {
    let mut m = map();
    let e = entry(&mut m, k);
    if e.text.last().is_some_and(|b| *b != b'\n') {
        e.text.push(b'\n');
    }
    let line = format!("[engine {} UTC] {}\n", clock(), line.replace('\n', " "));
    push(e, line.as_bytes());
}

/// A line of the engine's own among what `host` says: what was sent, and how that went.
pub fn note(host: &str, line: &str) {
    note_key(&key(host), line);
}

/// Whether listening is switched off ([`ENV`]).
fn off() -> bool {
    std::env::var(ENV).is_ok_and(|v| v.trim() == "0")
}

/// Listens to `host`'s kernel log for [`LISTEN`] from now. The connection is made before this
/// returns, so what a payload says in its first moment is heard; the reading goes on in the
/// background. Where it listens already, it goes on for that long. Whether the PS4's log port
/// answered; None when listening is switched off.
pub fn listen(host: &str) -> Option<bool> {
    (!off()).then(|| listen_on(host, crate::nexhen::KLOG_PORT, LISTEN))
}

/// [`listen`] with its port and time (tests).
pub fn listen_on(host: &str, port: u16, how_long: Duration) -> bool {
    let k = key(host);
    if k.is_empty() {
        return false;
    }
    {
        let mut m = map();
        let e = entry(&mut m, &k);
        e.until = Instant::now() + how_long;
        if e.listening {
            return true;
        }
        e.listening = true;
    }
    let free = |k: &str| {
        if let Some(e) = map().get_mut(k) {
            e.listening = false;
        }
    };
    let Some(stream) = connect(&k, port) else {
        free(&k);
        return false;
    };
    let for_thread = k.clone();
    let started = std::thread::Builder::new()
        .name("ps4-start-log".into())
        .spawn(move || {
            read(&for_thread, stream);
            if let Some(e) = map().get_mut(&for_thread) {
                e.listening = false;
            }
        });
    if started.is_err() {
        free(&k);
        return false;
    }
    true
}

fn until_of(k: &str) -> Option<Instant> {
    map().get(k).map(|e| e.until)
}

/// The connection to `k`'s kernel log (`k`: the PS4's name or address, as [`key`] has it), and a
/// line about it. A port that does not answer is said once, until it does.
fn connect(k: &str, port: u16) -> Option<TcpStream> {
    let addr = crate::payload::join_host_port(k, port);
    let target = std::net::ToSocketAddrs::to_socket_addrs(&addr)
        .ok()
        .and_then(|mut all| all.next());
    let Some(target) = target else {
        note_key(k, &format!("the PS4's kernel log: {addr} is no address"));
        return None;
    };
    match TcpStream::connect_timeout(&target, CONNECT) {
        Ok(stream) => {
            if let Some(x) = map().get_mut(k) {
                x.said_closed = false;
            }
            note_key(
                k,
                &format!("listening to the PS4's kernel log on port {port}"),
            );
            Some(stream)
        }
        Err(e) => {
            // Every send tries again (the server may have been turned on meanwhile), and says
            // it once.
            let said = map()
                .get_mut(k)
                .is_some_and(|x| std::mem::replace(&mut x.said_closed, true));
            if !said {
                note_key(
                    k,
                    &format!(
                        "the PS4's kernel log did not answer on port {port} ({e}). With \
                         GoldHEN, Klog Server under Server Settings turns it on"
                    ),
                );
            }
            None
        }
    }
}

/// Reads `k`'s kernel log until its time is up.
fn read(k: &str, mut stream: TcpStream) {
    let _ = stream.set_read_timeout(Some(READ_STEP));
    let mut buf = [0u8; 8192];
    loop {
        if until_of(k).is_none_or(|until| Instant::now() >= until) {
            note_key(k, "stopped listening to the PS4's kernel log");
            return;
        }
        match stream.read(&mut buf) {
            Ok(0) => {
                note_key(k, "the PS4 closed its kernel log");
                return;
            }
            Ok(n) => {
                if let Some(e) = map().get_mut(k) {
                    push(e, &buf[..n]);
                }
            }
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) => {}
            Err(e) => {
                note_key(k, &format!("the PS4's kernel log broke off: {e}"));
                return;
            }
        }
    }
}

/// What `host` said and what was noted for it, oldest first. None when there is nothing.
pub fn text(host: &str) -> Option<String> {
    map()
        .get(&key(host))
        .filter(|e| !e.text.is_empty())
        .map(|e| String::from_utf8_lossy(&e.text).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::net::TcpListener;

    /// A kernel log server on loopback: says `lines` to whoever connects, then keeps the
    /// connection open until the test ends. How many connected.
    fn klog(
        lines: &'static [&'static str],
    ) -> (u16, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let count = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let c2 = count.clone();
        std::thread::spawn(move || {
            let mut kept = Vec::new();
            for s in l.incoming() {
                let Ok(mut s) = s else { return };
                c2.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                for line in lines {
                    let _ = s.write_all(line.as_bytes());
                    std::thread::sleep(Duration::from_millis(20));
                }
                kept.push(s);
            }
        });
        (port, count)
    }

    fn wait_for(what: &str, f: impl Fn() -> bool) {
        let until = Instant::now() + Duration::from_secs(5);
        while !f() {
            assert!(Instant::now() < until, "{what}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// (The one test that listens on 127.0.0.1: the records are per PS4 and shared by the tests.)
    #[test]
    fn what_the_ps4_says_is_kept_between_the_lines_about_the_sends() {
        let (port, count) = klog(&[
            "<118>[pid:57] Bootstrapping elfldr.elf...\n",
            "<118>Unsupported firmware (0x14500000)\n",
        ]);
        let connections = || count.load(std::sync::atomic::Ordering::SeqCst);
        note("127.0.0.1:9090", "next: elfldr.elf");
        // It is connected when this returns: what is said from now on is heard.
        assert!(listen_on("127.0.0.1", port, Duration::from_secs(3)));
        wait_for("the server saw it", || connections() == 1);
        note("127.0.0.1", "sent an ELF of 199984 bytes to port 9090");
        wait_for("the lines arrive", || {
            text("127.0.0.1").is_some_and(|t| t.contains("Unsupported firmware"))
        });
        // A second send while it listens: no second connection.
        assert!(listen_on("127.0.0.1", port, Duration::from_secs(3)));
        note(
            "127.0.0.1",
            "sending the helper to port 9021 failed: Connection refused",
        );
        let t = text("127.0.0.1").unwrap();
        assert_eq!(connections(), 1, "{t}");
        let at = |part: &str| {
            t.find(part)
                .unwrap_or_else(|| panic!("{part} is not in {t}"))
        };
        assert!(at("next: elfldr.elf") < at("listening to the PS4's kernel log"));
        assert!(at("listening to the PS4's kernel log") < at("sent an ELF of 199984 bytes"));
        assert!(at("Unsupported firmware") < at("sending the helper to port 9021 failed"));
        assert!(t.contains("[engine ") && t.contains(" UTC] "), "{t}");
        // Another PS4 has a record of its own.
        note("10.9.9.9", "sent the helper to port 9021");
        let other = text("10.9.9.9").unwrap();
        assert!(other.contains("sent the helper") && !other.contains("Bootstrapping"));

        // Its time is up: it stops by itself.
        assert!(listen_on("127.0.0.1", port, Duration::from_millis(200)));
        wait_for("it stops", || {
            text("127.0.0.1").is_some_and(|t| t.contains("stopped listening"))
        });
        wait_for("and is free again", || {
            !map().get("127.0.0.1").unwrap().listening
        });
        assert_eq!(connections(), 1);
    }

    #[test]
    fn a_ps4_without_the_log_port_gets_one_line_and_no_listener() {
        let closed = {
            let l = TcpListener::bind("127.0.0.1:0").unwrap();
            l.local_addr().unwrap().port()
        };
        assert!(!listen_on("localhost", closed, Duration::from_secs(3)));
        assert!(!map().get("localhost").unwrap().listening);
        let said = text("LOCALHOST").unwrap();
        assert!(
            said.contains("did not answer on port") && said.contains("Klog Server"),
            "{said}"
        );
        // The next send tries again, and does not say it a second time.
        note("localhost", "sent raw code of 202372 bytes to port 9090");
        assert!(!listen_on("localhost", closed, Duration::from_secs(3)));
        assert_eq!(
            text("localhost").unwrap().matches("did not answer").count(),
            1
        );
    }

    #[test]
    fn only_the_newest_lines_are_kept() {
        let mut m = HashMap::new();
        let e = entry(&mut m, "ring");
        for i in 0..4000 {
            push(
                e,
                format!("line {i} of a long night of kernel messages\n").as_bytes(),
            );
        }
        assert!(e.text.len() <= KEEP);
        let t = String::from_utf8_lossy(&e.text).into_owned();
        assert!(
            t.starts_with("line ") && t.ends_with("line 3999 of a long night of kernel messages\n")
        );
        assert!(!t.contains("line 0 of"));
    }

    #[test]
    fn a_ps4_is_named_without_its_port() {
        assert_eq!(key("192.168.1.5:9130"), "192.168.1.5");
        assert_eq!(key(" PS4-Pro.local "), "ps4-pro.local");
        assert_eq!(key("[fe80::1]:9021"), "fe80::1");
        assert_eq!(key("fe80::1"), "fe80::1");
    }

    #[test]
    fn only_the_last_ps4s_are_kept() {
        let mut m = HashMap::new();
        for i in 0..HOSTS + 3 {
            let e = entry(&mut m, &format!("h{i}"));
            push(e, b"x\n");
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(m.len(), HOSTS);
        assert!(!m.contains_key("h0") && m.contains_key(&format!("h{}", HOSTS + 2)));
    }
}
