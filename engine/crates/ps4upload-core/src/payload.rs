//! Sending a payload (an ELF) to the PS4's loader, and replacing a running helper safely.
//!
//! Carried over from ps5upload-core's payload_lifecycle.rs, essentials only:
//!
//! - **Guards**: a size cap and the ELF magic, checked before anything connects. The loader has
//!   no length prefix and runs whatever it read at EOF, so a wrong file must stop here.
//! - **Probes end with a reset**: a loader takes EOF on a connection as "run what you read", so a
//!   connection that only checks a port is closed with RST ([`abort_with_rst`]), never FIN. A send
//!   that fails half-way is reset too, so the loader never runs part of an image.
//! - **Connect first, then evict, then stream**: stopping the running helper and only then finding
//!   the loader closed would leave a console with no helper and no way to send one.
//! - **Evict the running helper** with `node.shutdown` (the caller's `shutdown`, over AVA1), then
//!   wait until the old helper has really gone: port 9130 closes when its stop begins, seconds
//!   before its process ends; the "still running" port 9131 closes only when the process is gone
//!   (ps5upload #903: a new helper sent while the old one was still exiting took a console down).
//!   A helper without 9131 cannot say when it is gone, so a fixed wait follows instead.

use std::io::Write;
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::{HELPER_PORT, LIFE_PORT};

/// The most a payload may be (ps5upload's loader cap).
pub const PAYLOAD_MAX_BYTES: u64 = 64 * 1024 * 1024;
/// What a loader takes, by file extension: a send by path reads nothing else.
pub const PAYLOAD_EXTENSIONS: &[&str] = &["elf", "bin"];
/// The AVA1 trust slot (`ava1::trust::MAGIC`) every AVA1 helper carries.
const AVA1_TRUST_MAGIC: &[u8] = b"AVA1TRUST";
/// The marker the PS4 helper carries in its read-only data, followed by its version and a `;`.
pub const HELPER_VERSION_MARKER: &[u8] = b"PS4UPLOAD_HELPER_VERSION=";

/// What came of asking a running helper to stop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asked {
    /// It agreed to exit.
    Agreed,
    /// It said no (it does not know this computer, say): asking again changes nothing.
    Refused,
    /// Nothing answered, so it may never have been asked.
    NoAnswer,
}

type InstanceOf = Arc<dyn Fn(&str) -> Option<u64> + Send + Sync>;

/// The caller's calls to the helper at a host. Both are blocking and give up by themselves.
#[derive(Clone)]
pub struct Shutdown {
    /// `node.shutdown`.
    stop: Arc<dyn Fn(&str) -> Asked + Send + Sync>,
    /// The number of the helper that answers now (`node.status`, `instance_id`): every start of a
    /// helper has its own. None when nothing says it.
    instance: InstanceOf,
}

impl Shutdown {
    pub fn new(
        stop: impl Fn(&str) -> Asked + Send + Sync + 'static,
        instance: impl Fn(&str) -> Option<u64> + Send + Sync + 'static,
    ) -> Self {
        Self {
            stop: Arc::new(stop),
            instance: Arc::new(instance),
        }
    }
}

/// The timings of a send. [`Lifecycle::default`] is what the engine uses; tests shorten them.
#[derive(Debug, Clone)]
pub struct Lifecycle {
    /// The helper's AVA1 port and its "still running" port.
    pub helper_port: u16,
    pub life_port: u16,
    pub max_bytes: u64,
    pub connect_timeout: Duration,
    /// How long a refused loader is tried again before it counts as closed (elfldr is closed for
    /// about a second whenever it is replaced).
    pub refused_retry: Duration,
    /// The longest the running helper is given to answer `node.shutdown`.
    pub evict_budget: Duration,
    /// How long a helper that runs and gave no answer is asked again, and how often.
    pub ask_again_for: Duration,
    pub ask_again_every: Duration,
    /// For the OS to free 9130 after the old helper exits.
    pub evict_grace: Duration,
    /// How long a helper that agreed to stop is given to close 9130.
    pub exit_wait: Duration,
    /// The longest 9131 is waited for (the old helper's exit watchdog allows up to 60 s).
    pub life_wait: Duration,
    /// After 9131 closes: the kernel's last clean-up of the process.
    pub life_settle: Duration,
    /// A helper without 9131: a fixed wait after 9130 closes.
    pub no_life_settle: Duration,
    pub poll: Duration,
    /// How often the helper that answers is asked for its number while the old one is waited for.
    pub instance_every: Duration,
    /// One port probe.
    pub probe: Duration,
    /// A send making no progress for this long is given up.
    pub stall: Duration,
    /// Asked before every connect to the loader: a send nobody waits for may have to hold back.
    pub gate: Option<Gate>,
}

/// Whether a send may still go, asked right before each connect to the loader. (Not after it: a
/// loader that takes a connection and gets nothing may run that nothing.)
#[derive(Clone)]
pub struct Gate {
    /// From a yes on, the send counts as under way.
    pub take: std::sync::Arc<dyn Fn() -> bool + Send + Sync>,
    /// That connect failed: nothing was sent, and nothing is under way.
    pub give_back: std::sync::Arc<dyn Fn() + Send + Sync>,
}

impl std::fmt::Debug for Gate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Gate")
    }
}

const HELD: &str = "held back by the sender";

/// Whether a send failed because its [`Gate`] said no. Nothing was sent then.
pub fn was_held(err: &str) -> bool {
    err == HELD
}

impl Default for Lifecycle {
    fn default() -> Self {
        Lifecycle {
            helper_port: HELPER_PORT,
            life_port: LIFE_PORT,
            max_bytes: PAYLOAD_MAX_BYTES,
            connect_timeout: Duration::from_secs(5),
            refused_retry: Duration::from_secs(8),
            evict_budget: Duration::from_secs(5),
            ask_again_for: Duration::from_secs(14),
            ask_again_every: Duration::from_millis(500),
            evict_grace: Duration::from_millis(600),
            exit_wait: Duration::from_secs(20),
            life_wait: Duration::from_secs(75),
            life_settle: Duration::from_secs(1),
            no_life_settle: Duration::from_secs(15),
            poll: Duration::from_millis(100),
            instance_every: Duration::from_millis(500),
            probe: Duration::from_millis(800),
            stall: Duration::from_secs(20),
            gate: None,
        }
    }
}

/// A send that reached the loader.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SentPayload {
    pub bytes: u64,
    /// The image was the helper.
    pub helper: bool,
    /// A running helper agreed to stop for it.
    pub evicted: bool,
    /// One line for the user or a log.
    pub status: String,
}

/// Whether `path` names a payload file by its extension (any case).
pub fn is_payload_file_name(path: &str) -> bool {
    std::path::Path::new(path.trim())
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| {
            PAYLOAD_EXTENSIONS
                .iter()
                .any(|ok| e.eq_ignore_ascii_case(ok))
        })
}

/// The size cap and the ELF magic.
pub fn check_image(image: &[u8], max_bytes: u64) -> Result<(), String> {
    let size = image.len() as u64;
    if size > max_bytes {
        return Err(format!(
            "payload is too large ({size} bytes > {max_bytes} cap)"
        ));
    }
    if size < 4 {
        return Err(format!("not an ELF file (only {size} bytes)"));
    }
    if &image[..4] != b"\x7FELF" {
        return Err(format!(
            "not an ELF file (first 4 bytes {:02x?})",
            &image[..4]
        ));
    }
    Ok(())
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty()
        && haystack.len() >= needle.len()
        && haystack.windows(needle.len()).any(|w| w == needle)
}

/// Whether `image` is the PS4Upload helper: its version marker, or the AVA1 trust slot (only the
/// helper binds 9130, so only it contends with a running helper and is stamped).
pub fn is_helper_image(image: &[u8]) -> bool {
    helper_image_version(image).is_some() || contains(image, AVA1_TRUST_MAGIC)
}

/// What the helper's own banner starts with (`PS4Upload helper 0.0.9`, config.h).
const HELPER_BANNER: &[u8] = b"PS4Upload helper ";

/// The version the PS4Upload helper in `image` has, from its banner (or the marker).
pub fn helper_version_in(image: &[u8]) -> Option<String> {
    helper_image_version(image).or_else(|| {
        let n = HELPER_BANNER.len();
        image.windows(n).enumerate().find_map(|(at, w)| {
            if w != HELPER_BANNER || !image.get(at + n)?.is_ascii_digit() {
                return None;
            }
            let v: Vec<u8> = image[at + n..]
                .iter()
                .take(32)
                .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'+'))
                .copied()
                .collect();
            String::from_utf8(v).ok()
        })
    })
}

/// The version a helper image says it is, from [`HELPER_VERSION_MARKER`].
pub fn helper_image_version(image: &[u8]) -> Option<String> {
    let m = HELPER_VERSION_MARKER;
    let at = image.windows(m.len()).position(|w| w == m)?;
    let rest = &image[at + m.len()..];
    let end = rest.iter().take(65).position(|&b| b == b';')?;
    let v = &rest[..end];
    let ok = !v.is_empty()
        && v.iter()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'+'));
    ok.then(|| String::from_utf8_lossy(v).into_owned())
}

/// Ends a connection with a reset (RST) instead of a normal close (FIN): a loader takes EOF as
/// "run what you read"; a reset is a broken connection, which nothing executes.
pub fn abort_with_rst(stream: &TcpStream) {
    let _ = socket2::SockRef::from(stream).set_linger(Some(Duration::ZERO));
}

/// Joins a bare host and a port, bracketing a bare IPv6 literal.
pub fn join_host_port(host: &str, port: u16) -> String {
    if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    }
}

fn resolve(addr: &str) -> Result<Vec<SocketAddr>, String> {
    addr.to_socket_addrs()
        .map(|it| it.collect())
        .map_err(|e| format!("resolve {addr}: {e}"))
}

/// True when `host:port` accepts a TCP connection within `timeout`. The probe is reset, never
/// closed normally.
pub fn port_is_open(host: &str, port: u16, timeout: Duration) -> bool {
    let Ok(targets) = resolve(&join_host_port(host, port)) else {
        return false;
    };
    targets.iter().any(|sa| {
        TcpStream::connect_timeout(sa, timeout)
            .map(|s| abort_with_rst(&s))
            .is_ok()
    })
}

/// Waits until `port` on `host` stops accepting connections, at most `limit`. True when it did.
pub fn wait_port_closed(host: &str, port: u16, limit: Duration, lc: &Lifecycle) -> bool {
    let started = Instant::now();
    loop {
        if !port_is_open(host, port, lc.probe) {
            return true;
        }
        if started.elapsed() >= limit {
            return false;
        }
        std::thread::sleep(lc.poll);
    }
}

/// How the wait for an old helper ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Wait {
    Gone,
    /// Another helper answers in its place: nobody has asked that one to stop.
    Replaced,
    TimedOut,
}

/// Waits until the "still running" port closes, once 9130 has. The next helper may open both again
/// meanwhile (two sends in a row: it took over by itself), and waiting for 9131 to close would then
/// be waiting for a helper that is fine. Two things say so: 9130 answers after it was closed, or,
/// where no look came in between, `another` helper answers there.
fn wait_ports_closed(host: &str, mut another: impl FnMut() -> bool, lc: &Lifecycle) -> Wait {
    let started = Instant::now();
    let mut closed = None;
    loop {
        let up = port_is_open(host, lc.helper_port, lc.probe);
        if up && (closed.is_some() || another()) {
            return Wait::Replaced;
        }
        if !up && closed.is_none() {
            closed = Some(Instant::now());
        }
        let over = match closed {
            Some(at) => at.elapsed() >= lc.life_wait,
            None => started.elapsed() >= lc.exit_wait + lc.life_wait,
        };
        // Without 9130 closed too, a closed 9131 is an old helper about to close it.
        if !port_is_open(host, lc.life_port, lc.probe)
            && (closed.is_some() || started.elapsed() >= lc.exit_wait)
        {
            return Wait::Gone;
        }
        if over {
            return Wait::TimedOut;
        }
        std::thread::sleep(lc.poll);
    }
}

/// Whether the helper that answers with the number `now` is another one than the one asked to stop
/// (`was`, when it said its number). One that was already stopping says none, so whoever answers
/// then may be the next: it counts as another and is asked too, now with its number known.
fn is_another(was: Option<u64>, now: Option<u64>) -> bool {
    now.is_some() && now != was
}

/// After a helper agreed to stop: wait until it has really gone. `life`: it had the "still
/// running" port before it was told to stop; `was`: its number, when it said it.
fn wait_old_helper_gone(
    host: &str,
    life: bool,
    was: Option<u64>,
    instance: &InstanceOf,
    lc: &Lifecycle,
) -> Wait {
    if !life {
        let gone = wait_port_closed(host, lc.helper_port, lc.exit_wait, lc);
        crate::clog!(
            Info,
            "payload",
            "old helper on {host}: port {}; it cannot say when it is gone, so waiting {} ms",
            if gone { "closed" } else { "still open" },
            lc.no_life_settle.as_millis()
        );
        std::thread::sleep(lc.no_life_settle);
        return Wait::Gone;
    }
    let started = Instant::now();
    let mut looked: Option<Instant> = None;
    let another = || {
        if looked.is_some_and(|t| t.elapsed() < lc.instance_every) {
            return false;
        }
        let now = instance(host);
        looked = Some(Instant::now());
        is_another(was, now)
    };
    let end = wait_ports_closed(host, another, lc);
    let took = started.elapsed().as_secs_f32();
    match end {
        Wait::Replaced => crate::clog!(
            Info,
            "payload",
            "old helper on {host}: another one took over after {took:.1} s; it is asked to stop too"
        ),
        _ => {
            crate::clog!(
                Info,
                "payload",
                "old helper on {host}: process {} after {took:.1} s; waiting {} ms more",
                if end == Wait::Gone {
                    "gone"
                } else {
                    "still there"
                },
                lc.life_settle.as_millis()
            );
            std::thread::sleep(lc.life_settle);
        }
    }
    end
}

/// How many helpers in a row are asked to stop, when others take over in between. One more than
/// three: a helper whose number was not known may be asked twice ([`is_another`]).
const EVICT_ROUNDS: usize = 4;

/// [`evict_one`], and the same for a helper that took over meanwhile. True when one agreed.
fn evict_running_helper(host: &str, shutdown: &Shutdown, lc: &Lifecycle) -> bool {
    let mut evicted = false;
    for _ in 0..EVICT_ROUNDS {
        let (acked, another) = evict_one(host, shutdown, lc);
        evicted |= acked;
        if !another {
            break;
        }
    }
    evicted
}

/// Asks the running helper to stop (within [`Lifecycle::evict_budget`]) and waits until it has
/// gone: whether it agreed, and whether another one runs in its place now. A late answer changes nothing: a new helper that finds an old one
/// alive takes over by itself.
///
/// One that runs and gave no answer is asked again for a while: a helper that has just started may
/// not take connections yet, and the new one would then start next to it.
fn evict_one(host: &str, shutdown: &Shutdown, lc: &Lifecycle) -> (bool, bool) {
    let life = port_is_open(host, lc.life_port, lc.probe);
    let was = life.then(|| (shutdown.instance)(host)).flatten();
    let started = Instant::now();
    let mut again = 0;
    let acked = loop {
        let (tx, rx) = std::sync::mpsc::channel();
        let (h, f) = (host.to_string(), shutdown.stop.clone());
        std::thread::spawn(move || {
            let _ = tx.send(f(&h));
        });
        match rx.recv_timeout(lc.evict_budget).unwrap_or(Asked::NoAnswer) {
            Asked::Agreed => break true,
            Asked::Refused => break false,
            Asked::NoAnswer if !life || started.elapsed() >= lc.ask_again_for => break false,
            Asked::NoAnswer => {}
        }
        std::thread::sleep(lc.ask_again_every);
        // Closed by now: it stopped (one may exit before it answers).
        if !port_is_open(host, lc.life_port, lc.probe) {
            std::thread::sleep(lc.life_settle);
            break false;
        }
        again += 1;
    };
    if again > 0 {
        crate::clog!(
            Info,
            "payload",
            "old helper on {host}: asked {again} more times, agreed: {acked}"
        );
    }
    if !acked {
        std::thread::sleep(lc.evict_grace);
        return (false, false);
    }
    // Not known when it had only just started: it still answers for a moment after its yes.
    let was = was.or_else(|| life.then(|| (shutdown.instance)(host)).flatten());
    std::thread::sleep(lc.evict_grace);
    let end = wait_old_helper_gone(host, life, was, &shutdown.instance, lc);
    (true, end == Wait::Replaced)
}

/// Before a send to the console's own loaders (9021, and 9090 for raw payloads): waits out nexHEN
/// starting there, which is about to replace them ([`crate::nexhen`]). The timings to send with: a
/// refused loader is tried again for longer while nexHEN may be starting. `klog`: whether the
/// PS4's kernel log port answered, where that is known already (it is not asked a second time).
fn settle_for_loader(host: &str, port: u16, lc: &Lifecycle, klog: Option<bool>) -> Lifecycle {
    let mut lc = lc.clone();
    if port != crate::LOADER_PORT && port != crate::BIN_LOADER_PORT {
        return lc;
    }
    let s = crate::nexhen::settle_before_loader_send(host, klog);
    if let Some(note) = &s.note {
        crate::clog!(Info, "payload", "loader {host}: {note}");
    }
    if s.patient {
        lc.refused_retry = lc.refused_retry.max(crate::nexhen::PATIENT_REFUSED_RETRY);
    }
    lc
}

/// Before a send to one of the PS4's loader ports: its kernel log is listened to from now on, for
/// what the payload says while it starts ([`crate::start_log`]). Whether this send is one of
/// those, and whether the log port answered (None: not asked).
fn hear_the_start(host: &str, port: u16) -> (bool, Option<bool>) {
    let loader = port == crate::LOADER_PORT || port == crate::BIN_LOADER_PORT;
    (
        loader,
        loader.then(|| crate::start_log::listen(host)).flatten(),
    )
}

/// How the send went, as a line among what the PS4 said.
fn note_the_send(heard: bool, host: &str, port: u16, what: &str, failed: Option<&String>) {
    if !heard {
        return;
    }
    crate::start_log::note(
        host,
        &match failed {
            None => format!("sent {what} to port {port}"),
            Some(e) => format!("sending {what} to port {port} failed: {e}"),
        },
    );
}

/// Whether a failed send never reached a loader: nothing took the connection on its port (refused,
/// or no answer in time). Nothing was sent then. Told by the words [`connect_loader`] fails with.
pub fn loader_not_answering(err: &str) -> bool {
    err.starts_with("connect ")
}

/// Connects to the loader, trying a refused one again for [`Lifecycle::refused_retry`].
fn connect_loader(host: &str, port: u16, lc: &Lifecycle) -> Result<TcpStream, String> {
    let addr = join_host_port(host, port);
    let targets = resolve(&addr)?;
    if targets.is_empty() {
        return Err(format!("resolve {addr}: no addresses"));
    }
    let until = Instant::now() + lc.refused_retry;
    loop {
        let mut last = String::new();
        let mut refused = false;
        if lc.gate.as_ref().is_some_and(|g| !(g.take)()) {
            return Err(HELD.into());
        }
        for sa in &targets {
            match TcpStream::connect_timeout(sa, lc.connect_timeout) {
                Ok(s) => return Ok(s),
                Err(e) => {
                    refused |= e.kind() == std::io::ErrorKind::ConnectionRefused;
                    last = format!("connect {addr}: {e}");
                }
            }
        }
        if let Some(g) = &lc.gate {
            (g.give_back)();
        }
        if !refused || Instant::now() >= until {
            return Err(last);
        }
        std::thread::sleep(Duration::from_millis(500).min(lc.refused_retry));
    }
}

/// The slowest whole send still waited for: 30 s plus one second per 32 KiB.
pub fn send_time_cap(len: usize) -> Duration {
    Duration::from_secs(30) + Duration::from_secs(len as u64 / (32 * 1024))
}

/// Writes `image`, giving up when nothing moves for `stall` or the whole send runs past
/// [`send_time_cap`]; a failure resets the connection.
fn write_image(
    stream: &mut TcpStream,
    image: &[u8],
    addr: &str,
    stall: Duration,
) -> Result<(), String> {
    let give_up = Instant::now() + send_time_cap(image.len());
    let r = (|| {
        stream
            .set_write_timeout(Some(stall))
            .map_err(|e| format!("set write timeout: {e}"))?;
        for chunk in image.chunks(64 * 1024) {
            if Instant::now() >= give_up {
                return Err(format!("send timed out: {addr}"));
            }
            stream.write_all(chunk).map_err(|e| match e.kind() {
                std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock => format!(
                    "send timed out: {addr} took nothing for {} s",
                    stall.as_secs()
                ),
                _ => format!("write {addr}: {e}"),
            })?;
        }
        stream.flush().map_err(|e| format!("flush {addr}: {e}"))
    })();
    if r.is_err() {
        abort_with_rst(stream);
    }
    r
}

/// Sends `image` to the loader at `host:port`. A helper image is stamped first (`stamp`: the
/// engine's AVA1 key and a launch token) and the running helper is asked to stop
/// (`shutdown`) once the loader's connection is open. Blocking.
pub fn send_payload(
    host: &str,
    port: u16,
    image: &[u8],
    stamp: &mut dyn FnMut(&mut Vec<u8>),
    shutdown: Shutdown,
) -> Result<SentPayload, String> {
    send_payload_with(host, port, image, stamp, shutdown, &Lifecycle::default())
}

/// [`send_payload`] with explicit timings.
pub fn send_payload_with(
    host: &str,
    port: u16,
    image: &[u8],
    stamp: &mut dyn FnMut(&mut Vec<u8>),
    shutdown: Shutdown,
    lc: &Lifecycle,
) -> Result<SentPayload, String> {
    check_image(image, lc.max_bytes)?;
    let helper = is_helper_image(image);
    let stamped;
    let to_send: &[u8] = if helper {
        let mut v = image.to_vec();
        stamp(&mut v);
        stamped = v;
        &stamped
    } else {
        image
    };
    let addr = join_host_port(host, port);
    // (The PS4's kernel log first: it is connected before anything else asks the PS4 anything.)
    let (heard, klog) = hear_the_start(host, port);
    let lc = &settle_for_loader(host, port, lc, klog);
    let n = to_send.len() as u64;
    let what = match helper.then(|| helper_version_in(to_send)).flatten() {
        Some(v) => format!("the helper {v} ({n} bytes)"),
        None if helper => format!("the helper ({n} bytes)"),
        None => format!("an ELF of {n} bytes"),
    };
    let sent = (|| {
        let mut stream = connect_loader(host, port, lc)?;
        let evicted = helper && evict_running_helper(host, &shutdown, lc);
        write_image(&mut stream, to_send, &addr, lc.stall)?;
        // EOF on the write side is the loader's "go": the bytes are already in the send buffer.
        stream
            .shutdown(std::net::Shutdown::Write)
            .map_err(|e| format!("half-close {addr}: {e}"))?;
        Ok::<bool, String>(evicted)
    })();
    note_the_send(heard, host, port, &what, sent.as_ref().err());
    let evicted = sent?;
    crate::clog!(
        Info,
        "payload",
        "sent {n} bytes to {addr} (helper: {helper}, old helper stopped: {evicted})"
    );
    Ok(SentPayload {
        bytes: n,
        helper,
        evicted,
        status: format!("sent {n} bytes to {addr}"),
    })
}

/// Whether `image` starts with the ELF magic.
pub fn is_elf(image: &[u8]) -> bool {
    image.starts_with(b"\x7FELF")
}

/// Whether an ELF `image` ends its section headers past its own header. The ELF loader works out
/// from them how much to read; without them it writes past its buffer and may stop.
pub fn has_section_table(image: &[u8]) -> bool {
    const HEADER: u64 = 64;
    let (Some(at), Some(n)) = (image.get(40..48), image.get(60..62)) else {
        return false;
    };
    let at = u64::from_le_bytes(at.try_into().unwrap_or_default());
    let n = u16::from_le_bytes(n.try_into().unwrap_or_default());
    n > 0 && at >= HEADER && at < image.len() as u64
}

/// Sends a raw (non-ELF) payload, such as a `.bin` for a loader that takes raw code, as it is:
/// the size cap, then the same connect, stream and half-close as [`send_payload_with`]. Never
/// the helper, so nothing is stamped or stopped. Blocking.
pub fn send_raw_with(
    host: &str,
    port: u16,
    image: &[u8],
    lc: &Lifecycle,
) -> Result<SentPayload, String> {
    let size = image.len() as u64;
    if size > lc.max_bytes {
        return Err(format!(
            "payload is too large ({size} bytes > {} cap)",
            lc.max_bytes
        ));
    }
    if image.is_empty() {
        return Err("the payload is empty".into());
    }
    let addr = join_host_port(host, port);
    let (heard, klog) = hear_the_start(host, port);
    let lc = &settle_for_loader(host, port, lc, klog);
    let sent = (|| {
        let mut stream = connect_loader(host, port, lc)?;
        write_image(&mut stream, image, &addr, lc.stall)?;
        stream
            .shutdown(std::net::Shutdown::Write)
            .map_err(|e| format!("half-close {addr}: {e}"))
    })();
    let what = format!("raw code of {size} bytes");
    note_the_send(heard, host, port, &what, sent.as_ref().err());
    sent?;
    crate::clog!(Info, "payload", "sent {size} raw bytes to {addr}");
    Ok(SentPayload {
        bytes: size,
        helper: false,
        evicted: false,
        status: format!("sent {size} bytes to {addr}"),
    })
}

/// [`send_payload`] for a file on this computer: only a payload file is read.
pub fn send_payload_file(
    host: &str,
    port: u16,
    path: &str,
    stamp: &mut dyn FnMut(&mut Vec<u8>),
    shutdown: Shutdown,
) -> Result<SentPayload, String> {
    if !is_payload_file_name(path) {
        return Err(format!(
            "{path} is not a payload file: send a .elf or .bin file"
        ));
    }
    let size = std::fs::metadata(path)
        .map_err(|e| format!("open {path}: {e}"))?
        .len();
    if size > PAYLOAD_MAX_BYTES {
        return Err(format!(
            "payload is too large ({size} bytes > {PAYLOAD_MAX_BYTES} cap)"
        ));
    }
    let image = std::fs::read(path).map_err(|e| format!("read {path}: {e}"))?;
    send_payload(host, port, &image, stamp, shutdown)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;
    use std::net::TcpListener;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Mutex;

    fn fast() -> Lifecycle {
        Lifecycle {
            refused_retry: Duration::ZERO,
            connect_timeout: Duration::from_secs(2),
            evict_budget: Duration::from_secs(2),
            ask_again_for: Duration::from_millis(600),
            ask_again_every: Duration::from_millis(20),
            evict_grace: Duration::from_millis(20),
            exit_wait: Duration::from_secs(3),
            life_wait: Duration::from_secs(3),
            life_settle: Duration::from_millis(20),
            no_life_settle: Duration::from_millis(300),
            poll: Duration::from_millis(20),
            instance_every: Duration::from_millis(40),
            probe: Duration::from_millis(200),
            stall: Duration::from_secs(3),
            ..Lifecycle::default()
        }
    }

    fn listener() -> (TcpListener, u16) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let p = l.local_addr().unwrap().port();
        (l, p)
    }

    /// A port nothing listens on.
    fn closed_port() -> u16 {
        listener().1
    }

    fn elf(extra: &[u8]) -> Vec<u8> {
        let mut v = b"\x7FELF".to_vec();
        v.extend_from_slice(&[0u8; 60]);
        v.extend_from_slice(extra);
        v
    }

    /// A stand-in loader: reads one connection to EOF; the bytes and when the first came.
    fn fake_loader() -> (u16, std::thread::JoinHandle<(Vec<u8>, Instant)>) {
        let (l, port) = listener();
        let h = std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            let mut first = [0u8; 1];
            s.read_exact(&mut first).unwrap();
            let at = Instant::now();
            let mut rest = Vec::new();
            s.read_to_end(&mut rest).unwrap();
            let mut all = first.to_vec();
            all.extend(rest);
            (all, at)
        });
        (port, h)
    }

    fn never_called() -> Shutdown {
        Shutdown::new(
            |_: &str| panic!("shutdown must not be called"),
            |_: &str| panic!("no helper must be asked"),
        )
    }

    #[test]
    fn guards() {
        assert_eq!(PAYLOAD_MAX_BYTES, 64 * 1024 * 1024);
        assert!(check_image(&elf(&[]), 1 << 20).is_ok());
        assert!(check_image(&elf(&[]), 10)
            .unwrap_err()
            .contains("too large"));
        assert!(check_image(b"\x7FEL", 100)
            .unwrap_err()
            .contains("only 3 bytes"));
        assert!(check_image(b"MZ\x90\x00", 100)
            .unwrap_err()
            .contains("not an ELF"));
        assert!(is_payload_file_name("/x/ps4upload.ELF"));
        assert!(is_payload_file_name("goldhen.bin"));
        assert!(!is_payload_file_name("/home/u/.ssh/id_ed25519"));
    }

    #[test]
    fn the_size_cap_stops_a_send_before_it_connects() {
        let lc = Lifecycle {
            max_bytes: 16,
            ..fast()
        };
        // Nothing listens there either way: the cap answers before any connect.
        let e = send_payload_with(
            "127.0.0.1",
            closed_port(),
            &elf(&[]),
            &mut |_| panic!("no stamp"),
            never_called(),
            &lc,
        )
        .unwrap_err();
        assert!(e.contains("too large"), "{e}");
    }

    #[test]
    fn a_loader_that_never_answered_is_told_apart() {
        let lc = Lifecycle {
            refused_retry: Duration::ZERO,
            ..fast()
        };
        let e = send_raw_with("127.0.0.1", closed_port(), b"raw", &lc).unwrap_err();
        assert!(loader_not_answering(&e), "{e}");
        let e = send_payload_with(
            "127.0.0.1",
            closed_port(),
            &elf(&[]),
            &mut |_| (),
            never_called(),
            &lc,
        )
        .unwrap_err();
        assert!(loader_not_answering(&e), "{e}");
        // Failures after the connect, or before it for other reasons, are not this.
        assert!(!loader_not_answering("write 1.2.3.4:9021: broken pipe"));
        assert!(!loader_not_answering("send timed out: 1.2.3.4:9021"));
        assert!(!loader_not_answering(
            "payload is too large (9 bytes > 4 cap)"
        ));
    }

    #[test]
    fn a_raw_payload_is_sent_as_it_is() {
        let (port, loader) = fake_loader();
        let image = b"raw code, no ELF header".to_vec();
        let sent = send_raw_with("127.0.0.1", port, &image, &fast()).unwrap();
        assert_eq!(sent.bytes, image.len() as u64);
        assert!(!sent.helper && !sent.evicted);
        assert_eq!(loader.join().unwrap().0, image);
        let lc = Lifecycle {
            max_bytes: 4,
            ..fast()
        };
        let e = send_raw_with("127.0.0.1", closed_port(), &image, &lc).unwrap_err();
        assert!(e.contains("too large"), "{e}");
        assert!(send_raw_with("127.0.0.1", closed_port(), b"", &fast()).is_err());
        assert!(is_elf(&elf(&[])) && !is_elf(b"MZ"));
    }

    #[test]
    fn the_helpers_version_is_read_from_its_banner() {
        let image = elf(b"PS4Upload helper is already running\0PS4Upload helper 0.0.9\0x");
        assert_eq!(helper_version_in(&image).as_deref(), Some("0.0.9"));
        assert_eq!(
            helper_version_in(&elf(b"PS4UPLOAD_HELPER_VERSION=1.2.3;")).as_deref(),
            Some("1.2.3")
        );
        assert_eq!(helper_version_in(&elf(b"PS4Upload helper")), None);
    }

    #[test]
    fn helper_images_are_told_apart() {
        assert!(!is_helper_image(&elf(b"just a payload")));
        assert!(is_helper_image(&elf(b"..AVA1TRUST..")));
        let v = elf(b"PS4UPLOAD_HELPER_VERSION=0.1.0;rest");
        assert!(is_helper_image(&v));
        assert_eq!(helper_image_version(&v).as_deref(), Some("0.1.0"));
        assert_eq!(
            helper_image_version(&elf(b"PS4UPLOAD_HELPER_VERSION=;")),
            None
        );
        assert_eq!(
            helper_image_version(&elf(b"PS4UPLOAD_HELPER_VERSION=0 1;")),
            None
        );
    }

    #[test]
    fn join_host_port_brackets_ipv6() {
        assert_eq!(join_host_port("10.0.0.2", 9021), "10.0.0.2:9021");
        assert_eq!(join_host_port("fe80::1", 9021), "[fe80::1]:9021");
        assert_eq!(join_host_port("[fe80::1]", 9021), "[fe80::1]:9021");
    }

    #[test]
    fn a_port_wait_ends_when_the_listener_goes() {
        let lc = fast();
        let (l, port) = listener();
        assert!(port_is_open("127.0.0.1", port, lc.probe));
        let t = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            drop(l);
        });
        let started = Instant::now();
        assert!(wait_port_closed(
            "127.0.0.1",
            port,
            Duration::from_secs(3),
            &lc
        ));
        assert!(started.elapsed() >= Duration::from_millis(250));
        t.join().unwrap();
        assert!(!port_is_open("127.0.0.1", port, lc.probe));
    }

    #[test]
    fn a_port_wait_gives_up_on_a_port_that_stays_open() {
        let lc = fast();
        let (_l, port) = listener();
        assert!(!wait_port_closed(
            "127.0.0.1",
            port,
            Duration::from_millis(200),
            &lc
        ));
    }

    #[test]
    fn a_closed_loader_stops_nothing() {
        let e = send_payload_with(
            "127.0.0.1",
            closed_port(),
            &elf(b"AVA1TRUST"),
            &mut |_| {},
            never_called(),
            &fast(),
        )
        .unwrap_err();
        assert!(e.starts_with("connect "), "{e}");
    }

    #[test]
    fn another_payload_is_sent_as_it_is_and_no_helper_is_stopped() {
        let (port, loader) = fake_loader();
        let image = elf(b"some other payload");
        let sent = send_payload_with(
            "127.0.0.1",
            port,
            &image,
            &mut |_| panic!("only the helper is stamped"),
            never_called(),
            &fast(),
        )
        .unwrap();
        assert!(!sent.helper && !sent.evicted);
        assert_eq!(loader.join().unwrap().0, image);
    }

    #[test]
    fn the_helper_streams_only_after_the_old_one_is_gone() {
        let (helper_l, helper_port) = listener();
        let (life_l, life_port) = listener();
        let (port, loader) = fake_loader();
        let life_closed: Arc<Mutex<Option<Instant>>> = Arc::default();
        let asked = Arc::new(AtomicBool::new(false));
        let lc = Lifecycle {
            helper_port,
            life_port,
            ..fast()
        };
        let held = Arc::new(Mutex::new(Some((helper_l, life_l))));
        let shutdown: Shutdown = {
            let (held, life_closed, asked) = (held.clone(), life_closed.clone(), asked.clone());
            Shutdown::new(
                move |host: &str| {
                    assert_eq!(host, "127.0.0.1");
                    asked.store(true, Ordering::SeqCst);
                    let (h, l) = held.lock().unwrap().take().unwrap();
                    let life_closed = life_closed.clone();
                    // The old helper's stop: 9130 closes first, its process (9131) ends later.
                    std::thread::spawn(move || {
                        std::thread::sleep(Duration::from_millis(100));
                        drop(h);
                        std::thread::sleep(Duration::from_millis(500));
                        *life_closed.lock().unwrap() = Some(Instant::now());
                        drop(l);
                    });
                    Asked::Agreed
                },
                |_: &str| None,
            )
        };
        let image = elf(b"PS4UPLOAD_HELPER_VERSION=0.1.0;");
        let sent = send_payload_with(
            "127.0.0.1",
            port,
            &image,
            &mut |v| v.extend_from_slice(b"STAMP"),
            shutdown,
            &lc,
        )
        .unwrap();
        assert!(asked.load(Ordering::SeqCst));
        assert!(sent.helper && sent.evicted);
        let (got, first_byte_at) = loader.join().unwrap();
        assert!(got.ends_with(b"STAMP"), "the stamped image is sent");
        assert_eq!(got.len(), image.len() + 5);
        let closed_at = life_closed.lock().unwrap().expect("life port closed");
        assert!(
            first_byte_at >= closed_at,
            "the new helper must not stream while the old process runs"
        );
    }

    #[test]
    fn an_old_helper_without_the_life_port_gets_the_fixed_wait() {
        let (helper_l, helper_port) = listener();
        let (port, loader) = fake_loader();
        let lc = Lifecycle {
            helper_port,
            life_port: closed_port(),
            ..fast()
        };
        let held = Arc::new(Mutex::new(Some(helper_l)));
        let shutdown: Shutdown = {
            let held = held.clone();
            Shutdown::new(
                move |_: &str| {
                    drop(held.lock().unwrap().take());
                    Asked::Agreed
                },
                |_: &str| None,
            )
        };
        let started = Instant::now();
        let sent = send_payload_with(
            "127.0.0.1",
            port,
            &elf(b"AVA1TRUST"),
            &mut |_| {},
            shutdown,
            &lc,
        )
        .unwrap();
        assert!(sent.evicted);
        assert!(started.elapsed() >= lc.no_life_settle);
        loader.join().unwrap();
    }

    #[test]
    fn a_helper_that_does_not_answer_is_not_waited_for() {
        let (port, loader) = fake_loader();
        let lc = Lifecycle {
            life_port: closed_port(),
            ..fast()
        };
        let shutdown = Shutdown::new(|_: &str| Asked::NoAnswer, |_: &str| None);
        let started = Instant::now();
        let sent = send_payload_with(
            "127.0.0.1",
            port,
            &elf(b"AVA1TRUST"),
            &mut |_| {},
            shutdown,
            &lc,
        )
        .unwrap();
        assert!(sent.helper && !sent.evicted);
        assert!(started.elapsed() < lc.no_life_settle);
        loader.join().unwrap();
    }

    /// Sends the helper while one runs that gives these answers; how often it was asked, how long
    /// the send took and whether the old one agreed.
    fn asked_until(answers: Vec<Asked>) -> (usize, Duration, bool) {
        let (life_l, life_port) = listener();
        let (port, loader) = fake_loader();
        let lc = Lifecycle {
            helper_port: closed_port(),
            life_port,
            ..fast()
        };
        let state = Arc::new(Mutex::new((0usize, Some(life_l))));
        let shutdown: Shutdown = {
            let state = state.clone();
            Shutdown::new(
                move |_: &str| {
                    let mut s = state.lock().unwrap();
                    let a = answers[s.0.min(answers.len() - 1)];
                    s.0 += 1;
                    if a == Asked::Agreed {
                        s.1 = None;
                    }
                    a
                },
                |_: &str| None,
            )
        };
        let started = Instant::now();
        let sent = send_payload_with(
            "127.0.0.1",
            port,
            &elf(b"AVA1TRUST"),
            &mut |_| {},
            shutdown,
            &lc,
        )
        .unwrap();
        let took = started.elapsed();
        loader.join().unwrap();
        let n = state.lock().unwrap().0;
        (n, took, sent.evicted)
    }

    #[test]
    fn a_running_helper_that_gave_no_answer_is_asked_again() {
        use Asked::{Agreed, NoAnswer, Refused};
        let (n, _, agreed) = asked_until(vec![NoAnswer, NoAnswer, Agreed]);
        assert_eq!((n, agreed), (3, true));
        // A no is a no.
        let (n, _, agreed) = asked_until(vec![Refused]);
        assert_eq!((n, agreed), (1, false));
        // For good: it ends, and the new helper takes over by itself.
        let (n, took, agreed) = asked_until(vec![NoAnswer]);
        assert!(n > 1 && !agreed && took >= Duration::from_millis(600));
    }

    /// Two sends in a row: the helper between them opens both ports again while the old one is
    /// waited for (9131 so soon that no look sees it closed). It is not waited for as if it were the
    /// old one, and it is asked to stop as well.
    #[test]
    fn a_helper_that_took_over_meanwhile_is_asked_to_stop_too() {
        let (helper_l, helper_port) = listener();
        let (life_l, life_port) = listener();
        let (port, loader) = fake_loader();
        let lc = Lifecycle {
            helper_port,
            life_port,
            life_wait: Duration::from_secs(20),
            ..fast()
        };
        let held = Arc::new(Mutex::new((Some(helper_l), Some(life_l))));
        let asked = Arc::new(Mutex::new(0));
        let shutdown: Shutdown = {
            let (held, asked) = (held.clone(), asked.clone());
            Shutdown::new(
                move |_: &str| {
                    let mut n = asked.lock().unwrap();
                    *n += 1;
                    held.lock().unwrap().0 = None;
                    if *n > 1 {
                        held.lock().unwrap().1 = None;
                        return Asked::Agreed;
                    }
                    let held = held.clone();
                    std::thread::spawn(move || {
                        std::thread::sleep(Duration::from_millis(300));
                        let next = TcpListener::bind(("127.0.0.1", helper_port)).unwrap();
                        held.lock().unwrap().0 = Some(next);
                    });
                    Asked::Agreed
                },
                |_: &str| None,
            )
        };
        let started = Instant::now();
        let sent = send_payload_with(
            "127.0.0.1",
            port,
            &elf(b"AVA1TRUST"),
            &mut |_| {},
            shutdown,
            &lc,
        )
        .unwrap();
        assert!(sent.evicted);
        assert_eq!(*asked.lock().unwrap(), 2);
        assert!(started.elapsed() < Duration::from_secs(10));
        loader.join().unwrap();
    }

    /// The same, with both ports opened again before the first look: only the number of the helper
    /// that answers says that it is another one.
    #[test]
    fn a_helper_that_took_over_unseen_is_told_by_its_number() {
        let (helper_l, helper_port) = listener();
        let (life_l, life_port) = listener();
        let (port, loader) = fake_loader();
        let lc = Lifecycle {
            helper_port,
            life_port,
            exit_wait: Duration::from_secs(20),
            life_wait: Duration::from_secs(20),
            ..fast()
        };
        let held = Arc::new(Mutex::new(Some((helper_l, life_l))));
        let asked = Arc::new(Mutex::new(0u64));
        let shutdown = {
            let (stops, now) = (asked.clone(), asked.clone());
            Shutdown::new(
                move |_: &str| {
                    let mut n = stops.lock().unwrap();
                    *n += 1;
                    if *n == 3 {
                        *held.lock().unwrap() = None;
                    }
                    Asked::Agreed
                },
                // Each stop lets the next helper take over at once.
                move |_: &str| Some(100 + *now.lock().unwrap()),
            )
        };
        let started = Instant::now();
        let sent = send_payload_with(
            "127.0.0.1",
            port,
            &elf(b"AVA1TRUST"),
            &mut |_| {},
            shutdown,
            &lc,
        )
        .unwrap();
        assert!(sent.evicted);
        assert_eq!(*asked.lock().unwrap(), 3);
        assert!(started.elapsed() < Duration::from_secs(10));
        loader.join().unwrap();
    }

    /// The old helper was stopping already and said no number: whoever answers next is asked too,
    /// instead of being waited for as if it had agreed to stop.
    #[test]
    fn whoever_answers_for_a_helper_that_gave_no_number_is_asked_too() {
        assert!(is_another(Some(1), Some(2)));
        assert!(!is_another(Some(1), Some(1)));
        assert!(is_another(None, Some(2)));
        assert!(!is_another(Some(1), None));
        assert!(!is_another(None, None));

        let (helper_l, helper_port) = listener();
        let (life_l, life_port) = listener();
        let (port, loader) = fake_loader();
        let lc = Lifecycle {
            helper_port,
            life_port,
            exit_wait: Duration::from_secs(20),
            life_wait: Duration::from_secs(20),
            ..fast()
        };
        let held = Arc::new(Mutex::new(Some((helper_l, life_l))));
        let asked = Arc::new(Mutex::new(0));
        let looks = Arc::new(Mutex::new(0));
        let shutdown = {
            let stops = asked.clone();
            Shutdown::new(
                move |_: &str| {
                    let mut n = stops.lock().unwrap();
                    *n += 1;
                    if *n == 2 {
                        *held.lock().unwrap() = None;
                    }
                    Asked::Agreed
                },
                // No number before the stop nor right after its yes; then the next one says its own.
                move |_: &str| {
                    let mut n = looks.lock().unwrap();
                    *n += 1;
                    (*n > 2).then_some(7)
                },
            )
        };
        let started = Instant::now();
        let sent = send_payload_with(
            "127.0.0.1",
            port,
            &elf(b"AVA1TRUST"),
            &mut |_| {},
            shutdown,
            &lc,
        )
        .unwrap();
        assert!(sent.evicted);
        assert_eq!(*asked.lock().unwrap(), 2);
        assert!(started.elapsed() < Duration::from_secs(10));
        loader.join().unwrap();
    }
}
