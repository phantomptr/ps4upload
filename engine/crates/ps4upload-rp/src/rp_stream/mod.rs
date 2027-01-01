// SPDX-License-Identifier: AGPL-3.0-only
// Ported from chiaki-ng: Copyright (C) the Chiaki and chiaki-ng authors. Rust port for
// ps5upload. Licensed under the GNU AGPL v3.0 (LICENSES/AGPL-3.0.txt).
// PS4 ("PS4_10", Takion version 9) changes for ps4upload, from the same source's lib/src/ctrl.c,
// lib/src/launchspec.c and lib/src/streamconnection.c.
//! Remote Play streaming: open a session with a paired PS4 and receive its video.
//!
//! The order, each step waiting on the last:
//! 1. **session-init** (TCP 9295, plain): the console hands out a nonce.
//! 2. **ctrl** (TCP 9295, our auth encrypted with the nonce + RP-Key): the
//!    console answers with a SESSION_ID and then heartbeats, which must be
//!    answered for the whole stream. A background thread does that.
//! 3. **Takion** (UDP 9296, version 9): INIT/COOKIE handshake, then BIG (our launch spec
//!    and ECDH key) → BANG (the console's key) → both sides switch on GKCrypt →
//!    STREAMINFO (resolutions + codec headers) → we ack, say a DualShock 4 is
//!    connected (and with the mic on, send its audio header) → video and audio flow; we
//!    heartbeat every second and report congestion every 200 ms.
//!
//! Senkusha (the MTU/RTT probe on 9297) is skipped: an MTU of 1454 and
//! 1 ms RTT are assumed, the values a client falls back to when the probe fails.
//!
//! What a PS4 does differently from a PS5 here: the `/sie/ps4/` paths and `RP-Version: 10.0`;
//! no `RP-StreamingType` and no `RP-PadProcNo` in the ctrl request (so four encrypted fields,
//! not five); a launch spec without `adaptiveStreamMode`, `videoCodec` and `dynamicRange`; Takion
//! version 9 in BIG; H.264 only; no DualSense haptics or trigger effects.

pub mod audio;
pub mod crypto;
pub mod fec;
pub mod feedback;
pub mod guard;
pub mod keyboard;
pub mod mic;
pub mod orientation;
pub mod pad_pace;
pub mod proto;
pub mod takion;
pub mod video;

use std::io::{Read, Write};
use std::net::{Shutdown, SocketAddr, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context, Result};
use base64::Engine as _;

use crate::rp_login_pin::{ctrl_message, PasscodePrompt, PinFlow, CTRL_LOGIN};
pub use crate::rp_login_pin::{
    valid_passcode, Passcode, MAX_WRONG_PASSCODES, PASSCODE_CANCELLED, PASSCODE_CONSOLE_GAVE_UP,
    PASSCODE_TIMEOUT, PASSCODE_TOO_MANY, PASSCODE_WAIT,
};
use crate::rp_regist::split_http;
use crate::rp_session::{
    ambassador, auth_decrypt, auth_encrypt, b64, bright, make_did, session_init, Ambassador, Nonce,
    SessionCreds, SESSION_PORT,
};
use crate::rp_version::RpVersion;

use self::crypto::{Ecdh, GkCrypt, HANDSHAKE_KEY_SIZE};
use self::proto::Message;
use self::takion::{Event, Takion, DATA_TYPE_PAD_INFO, DATA_TYPE_PROTOBUF, DATA_TYPE_RUMBLE};

pub use self::audio::{AudioAssembler, AudioHeader};
pub use self::feedback::{button, ControllerState, FeedbackSender};
pub use self::keyboard::{KeyboardEvent, KeyboardInput};
pub use self::mic::MicInput;
pub use self::proto::Resolution;
pub use self::video::{FrameAssembler, VideoStats};

const STREAM_PORT: u16 = 9296;
#[cfg(test)]
const MTU: u32 = takion::MTU_LAN;
const RTT_MS: u32 = 1;
/// Takion protocol version a PS4 speaks (`target_is_ps5(…) ? 12 : 9` in
/// streamconnection.c); sent as BIG's client version.
pub const TAKION_VERSION: u32 = 9;
/// A PS4's microphone packets have no extra byte after the header (a PS5's have one).
const MIC_PS5_FORM: bool = false;

const CTRL_SESSION_ID: u16 = 0x0033;
/// Tries at the ctrl connection for one nonce, a second apart.
const CTRL_ATTEMPTS: u32 = 8;
const CTRL_HEARTBEAT_REQ: u16 = 0x00fe;
const CTRL_HEARTBEAT_REP: u16 = 0x01fe;
/// How long the ctrl handshake waits for the session id (and, after a passcode went out, for
/// the console's verdict).
const CTRL_SESSION_WAIT: Duration = Duration::from_secs(15);
/// The console took the session (session init and ctrl answered) and then never sent its session
/// id. The engine's "no_session_id".
pub const CTRL_NO_SESSION_ID: &str = "the console never sent a session id over ctrl";
/// The same, the console closing ctrl instead.
pub const CTRL_CLOSED_BEFORE_SESSION_ID: &str =
    "the console closed ctrl before sending a session id";
/// The page stopped while the session id was awaited: the stream ends as a stop.
const CTRL_STOPPED: &str = "stopped while the console's session id was awaited";

/// The video codec. A PS4 streams H.264 only (ctrl.c downgrades anything else for server
/// types 0 and 1, the PS4 and the PS4 Pro).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Codec {
    H264,
}

impl Codec {
    /// The codec a start message names ("h264"), or None.
    pub fn from_name(name: &str) -> Option<Codec> {
        match name {
            "h264" => Some(Codec::H264),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct StreamConfig {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub bitrate_kbps: u32,
    pub codec: Codec,
    /// Wake a console found in rest mode before opening the session.
    pub wake: bool,
    /// Set up the microphone (see mic.rs). Off, the session sends nothing for it.
    pub mic: bool,
    /// Switch on typing into the console's on-screen keyboard (see keyboard.rs).
    pub keyboard: bool,
}

impl Default for StreamConfig {
    fn default() -> Self {
        // 720p60.
        Self {
            width: 1280,
            height: 720,
            fps: 60,
            bitrate_kbps: 10000,
            codec: Codec::H264,
            wake: true,
            mic: false,
            keyboard: false,
        }
    }
}

impl StreamConfig {
    /// A resolution and frame rate with the AGPL source's bitrate for it
    /// (`connect_video_profile_preset`): 360p 2000, 540p 6000, 720p 10000, 1080p 15000
    /// kbps. A PS4 Pro streams up to 1080p60; a plain PS4 up to 720p.
    pub fn preset(height: u32, fps: u32) -> Self {
        let (width, height, bitrate_kbps) = match height {
            ..=360 => (640, 360, 2000),
            361..=540 => (960, 540, 6000),
            541..=720 => (1280, 720, 10000),
            _ => (1920, 1080, 15000),
        };
        Self {
            width,
            height,
            fps: if fps > 30 { 60 } else { 30 },
            bitrate_kbps,
            ..Self::default()
        }
    }
}

/// What to ask a console of this server type for (0 a PS4, 1 a PS4 Pro; None: it did not say).
/// Only a PS4 Pro streams 1080p, so a plain PS4 is asked for 720p; a 1080p session's own bitrate
/// comes down to 720p's with it, one the user chose stays.
pub fn fit_to_console(cfg: StreamConfig, server_type: Option<u8>) -> StreamConfig {
    if server_type != Some(0) || cfg.height <= 720 {
        return cfg;
    }
    let (from, to) = (
        StreamConfig::preset(cfg.height, cfg.fps),
        StreamConfig::preset(720, cfg.fps),
    );
    StreamConfig {
        width: to.width,
        height: to.height,
        bitrate_kbps: if cfg.bitrate_kbps == from.bitrate_kbps {
            to.bitrate_kbps
        } else {
            cfg.bitrate_kbps
        },
        ..cfg
    }
}

/// Milestones, for a caller that wants to time or log them.
#[derive(Debug, Clone)]
pub enum Progress {
    /// The console was in rest mode and is being woken (takes ~20 s).
    Waking,
    Nonce,
    /// The console's server type from the ctrl reply (`RP-Server-Type`): 0 a PS4, 1 a PS4 Pro.
    ServerType(u8),
    SessionId,
    TakionConnected,
    Bang,
    StreamInfo(Vec<(u32, u32)>),
    FirstFrame(usize),
    /// Once a second while streaming.
    Stats(LiveStats),
}

/// What the stream did in the last second, for a stats overlay.
#[derive(Debug, Clone, Copy, Default, serde::Serialize)]
pub struct LiveStats {
    pub frames: u64,
    pub frames_rebuilt: u64,
    pub frames_lost: u64,
    pub video_bytes: u64,
    pub units: u64,
    pub units_lost: u64,
    /// The round trip to the console and back, ms (Takion DATA out, its ack in; see
    /// `Takion::rtt`). Absent until measured.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub console_rtt_ms: Option<f64>,
    /// Sound since the start: Opus frames passed on, packets in a format we don't play (and the
    /// last such codec), and whether the stream's info carried a sound header.
    pub audio_frames_total: u64,
    pub audio_other_codec: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audio_last_other_codec: Option<u8>,
    pub audio_header: bool,
    /// The console's last connection-quality report, raw (see `proto::ConnectionQuality`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quality: Option<proto::ConnectionQuality>,
}

/// Ctrl: our auth, the console's SESSION_ID, then heartbeats until stopped.
struct Ctrl {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    stream: TcpStream,
    /// With the mic or the keyboard on, writes go through here: the heartbeat thread and the
    /// stream both send. Off, the heartbeat thread writes alone.
    writer: Option<Arc<Mutex<TcpStream>>>,
    /// Our rpcrypt counter: one per payload we send (the auth headers took
    /// the first four), and the keys it runs on.
    counter_local: u64,
    brt: [u8; 16],
    amb: Ambassador,
    /// The console's keyboard opening, changing and closing (sessions with `keyboard`).
    keyboard: Option<mpsc::Receiver<KeyboardEvent>>,
    /// The number of our last keyboard text message.
    keyboard_counter: u32,
}

impl Ctrl {
    /// A message with a payload, encrypted on our counter. Used for the microphone (see mic.rs)
    /// and the keyboard.
    fn send(&mut self, kind: u16, payload: &[u8]) -> Result<()> {
        let msg = ctrl_message(kind, payload, &self.brt, &self.amb, self.counter_local);
        self.counter_local += 1;
        let Some(writer) = self.writer.as_ref() else {
            bail!("ctrl messages are for a session with the mic or keyboard set up");
        };
        let mut w = writer.lock().map_err(|_| anyhow!("ctrl writer poisoned"))?;
        w.write_all(&msg)?;
        Ok(())
    }

    /// The heartbeat thread stopped on its own: the console closed ctrl, or it broke. The
    /// console's heartbeats then go unanswered and the session is over.
    fn ended(&self) -> bool {
        self.thread.as_ref().is_some_and(|t| t.is_finished())
    }
}

impl Drop for Ctrl {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = self.stream.shutdown(Shutdown::Both);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn resolve(host: &str, port: u16) -> Result<SocketAddr> {
    crate::rp_regist::resolve(host, port)
}

/// The ctrl request (ctrl.c's `request_fmt` for a PS4_10 target: `RP-StartBitrate`, no
/// `RP-PadProcNo`, no `RP-StreamingType`; before 8.0 no `RP-StartBitrate` either: `None`).
fn ctrl_request(
    host: &str,
    version: RpVersion,
    auth: &str,
    did: &str,
    ostype: &str,
    bitrate: Option<&str>,
) -> String {
    let bitrate = bitrate
        .map(|b| format!("RP-StartBitrate: {b}\r\n"))
        .unwrap_or_default();
    format!(
        "GET {} HTTP/1.1\r\n\
         Host: {host}:{SESSION_PORT}\r\n\
         User-Agent: remoteplay Windows\r\n\
         Connection: keep-alive\r\n\
         Content-Length: 0\r\n\
         RP-Auth: {auth}\r\n\
         RP-Version: {}\r\n\
         RP-Did: {did}\r\n\
         RP-ControllerType: 3\r\n\
         RP-ClientType: 11\r\n\
         RP-OSType: {ostype}\r\n\
         RP-ConPath: 1\r\n\
         {bitrate}\r\n",
        version.ctrl_path(),
        version.as_str()
    )
}

/// `RP-Server-Type` from the ctrl reply, decrypted, and the console's counter after it.
///
/// ctrl.c takes the header when it decodes to 16 bytes and decrypts it on the console's counter
/// 0, so the console's first ctrl message is then on 1; without it the first message is on 0.
/// Byte 0 is the server type: 0 a PS4, 1 a PS4 Pro, 2 a PS5.
fn server_type(
    reply: &crate::rp_regist::HttpReply,
    brt: &[u8; 16],
    amb: &Ambassador,
) -> (Option<u8>, u64) {
    let decoded = reply
        .headers
        .iter()
        .find(|(k, _)| k == "rp-server-type")
        .and_then(|(_, v)| {
            base64::engine::general_purpose::STANDARD
                .decode(v.trim())
                .ok()
        })
        .filter(|b| b.len() == 16);
    match decoded {
        Some(b) => (auth_decrypt(brt, amb, 0, &b).first().copied(), 1),
        // UNCONFIRMED: a PS5 was measured always starting at 1 (ps5upload); with no valid
        // RP-Server-Type, the AGPL source's ctrl.c leaves the console's counter at 0, as done here.
        None => (None, 0),
    }
}

fn ctrl_open(
    host: &str,
    creds: &SessionCreds,
    nonce: &Nonce,
    shared_writer: bool,
    keyboard: bool,
    sink: &mut dyn StreamSink,
) -> Result<(Ctrl, String, [u8; 16], Ambassador)> {
    let version = nonce.version;
    let amb = ambassador(version, &nonce.bytes);
    let brt = bright(version, &nonce.bytes, &creds.morning);
    let mut counter = 0u64;
    let mut next = |data: &[u8]| {
        let enc = auth_encrypt(&brt, &amb, counter, data);
        counter += 1;
        b64(&enc)
    };
    let auth = next(&creds.regist_key);
    let did = next(&make_did(&creds.regist_key));
    let ostype = next(b"Win10.0.0\0");
    // All zero: "let the console decide". Not asked before 8.0, and not counted.
    let bitrate = (!version.pre10()).then(|| next(&[0u8; 4]));
    let mut counter_local = counter;

    let addr = crate::rp_session::session_addr(host)?;
    let t0 = Instant::now();
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_secs(10))
        .context("connecting for ctrl")?;
    s.set_nodelay(true).ok();
    crate::core_debug!(
        "rp ctrl: {host}: connected in {} ms",
        t0.elapsed().as_millis()
    );
    let host_only = crate::net::console_host(host);
    s.write_all(
        ctrl_request(
            &host_only,
            version,
            &auth,
            &did,
            &ostype,
            bitrate.as_deref(),
        )
        .as_bytes(),
    )?;
    let reply_wait = Duration::from_secs(15);
    s.set_read_timeout(Some(reply_wait))?;

    let mut raw = Vec::new();
    let mut buf = [0u8; 2048];
    let header_end = loop {
        // A read timeout said as one, not "os error 11".
        let n = s.read(&mut buf).map_err(|e| {
            anyhow!(
                "reading the ctrl reply: {}",
                crate::net::read_error_words(&e, reply_wait)
            )
        })?;
        if n == 0 {
            bail!("the console closed the control connection without answering");
        }
        raw.extend_from_slice(&buf[..n]);
        if let Some(i) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
            break i + 4;
        }
        if raw.len() > 64 * 1024 {
            bail!("the ctrl reply is larger than 64 KiB");
        }
    };
    let reply = split_http(&raw[..header_end])?;
    crate::core_debug!(
        "rp ctrl: {host}: {} in {} ms",
        crate::rp_regist::reply_for_log(&reply),
        t0.elapsed().as_millis()
    );
    if reply.code != 200 {
        let reason = reply
            .headers
            .iter()
            .find(|(k, _)| k == "rp-application-reason")
            .map(|(_, v)| v.clone())
            .unwrap_or_default();
        bail!(
            "the console refused the control session (HTTP {}) {reason}",
            reply.code
        );
    }
    let (kind, mut remote_counter) = server_type(&reply, &brt, &amb);
    if let Some(k) = kind {
        crate::core_debug!("rp ctrl: {host}: server type {k}");
        sink.progress(Progress::ServerType(k));
    }
    let mut pending = raw[header_end..].to_vec();

    let session_id = await_session_id(
        &mut s,
        &mut pending,
        &brt,
        &amb,
        &mut counter_local,
        &mut remote_counter,
        sink,
    )?;

    // Keep answering heartbeats for the life of the stream.
    let stop = Arc::new(AtomicBool::new(false));
    let mut ts = s.try_clone()?;
    let writer = if shared_writer {
        Some(Arc::new(Mutex::new(s.try_clone()?)))
    } else {
        None
    };
    let tw = writer.clone();
    let stop_t = stop.clone();
    // With the keyboard on, the console's messages are read, not only its heartbeats: each
    // payload is decrypted on its counter, which carries on from the session id's.
    let (kb_tx, kb_rx) = if keyboard {
        let (tx, rx) = mpsc::channel();
        (Some(tx), Some(rx))
    } else {
        (None, None)
    };
    let thread = std::thread::Builder::new()
        .name("rp-ctrl".into())
        .spawn(move || {
            let mut pending = pending;
            let mut buf = [0u8; 2048];
            while !stop_t.load(Ordering::Relaxed) {
                while pending.len() >= 8 {
                    let size = u32::from_be_bytes(pending[0..4].try_into().unwrap()) as usize;
                    // Out of step: nothing after this can be read, heartbeats included.
                    if size > 8192 {
                        return;
                    }
                    if pending.len() < 8 + size {
                        break;
                    }
                    let kind = u16::from_be_bytes([pending[4], pending[5]]);
                    if let Some(tx) = kb_tx.as_ref() {
                        let mut p = Vec::new();
                        if size > 0 {
                            p = auth_decrypt(&brt, &amb, remote_counter, &pending[8..8 + size]);
                            remote_counter += 1;
                        }
                        if let Some(ev) = keyboard::parse(kind, &p) {
                            let _ = tx.send(ev);
                        }
                    }
                    pending.drain(..8 + size);
                    if kind == CTRL_HEARTBEAT_REQ && !heartbeat_reply(&mut ts, tw.as_deref()) {
                        return;
                    }
                }
                match ts.read(&mut buf) {
                    Ok(0) => return,
                    Ok(n) => pending.extend_from_slice(&buf[..n]),
                    Err(e)
                        if matches!(
                            e.kind(),
                            std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                        ) => {}
                    Err(_) => return,
                }
            }
        })?;
    Ok((
        Ctrl {
            stop,
            thread: Some(thread),
            stream: s,
            writer,
            counter_local,
            brt,
            amb,
            keyboard: kb_rx,
            keyboard_counter: 0,
        },
        session_id,
        brt,
        amb,
    ))
}

/// Read ctrl until the console's SESSION_ID, answering its heartbeats; when it asks for the
/// user's passcode first, ask the page and pass the answer on, again after a wrong one.
/// The passcode never leaves this function except encrypted on the wire.
fn await_session_id(
    s: &mut TcpStream,
    pending: &mut Vec<u8>,
    brt: &[u8; 16],
    amb: &Ambassador,
    counter_local: &mut u64,
    remote_counter: &mut u64,
    sink: &mut dyn StreamSink,
) -> Result<String> {
    let mut buf = [0u8; 2048];
    let mut deadline = Instant::now() + CTRL_SESSION_WAIT;
    let mut flow = PinFlow::new(PASSCODE_WAIT);
    let mut page = SinkPrompt(sink);
    let mut heard = Heard::default();
    s.set_read_timeout(Some(Duration::from_millis(250)))?;
    loop {
        if pending.len() >= 8 {
            let size = u32::from_be_bytes(pending[0..4].try_into().unwrap()) as usize;
            if size > 8192 {
                bail!("ctrl stream desynced");
            }
            if pending.len() >= 8 + size {
                let kind = u16::from_be_bytes([pending[4], pending[5]]);
                let raw_payload = pending[8..8 + size].to_vec();
                pending.drain(..8 + size);
                let mut payload = Vec::new();
                if !raw_payload.is_empty() {
                    payload = auth_decrypt(brt, amb, *remote_counter, &raw_payload);
                    *remote_counter += 1;
                }
                heard.add(kind);
                if flow.on_message(kind, &payload, &mut page)? {
                    continue;
                }
                match kind {
                    CTRL_HEARTBEAT_REQ => s.write_all(&ctrl_msg(CTRL_HEARTBEAT_REP))?,
                    CTRL_SESSION_ID => {
                        // A length byte, then the id. The console's id is taken only when it is
                        // 24+ alphanumeric characters (ctrl.c's check); otherwise one is made
                        // up, which the console accepts (`ctrl_message_set_fallback_session_id`).
                        if session_id_ok(&payload) {
                            return Ok(String::from_utf8_lossy(&payload[1..]).into_owned());
                        }
                        return fallback_session_id();
                    }
                    // LOGIN success: the session id follows.
                    CTRL_LOGIN => {}
                    _ => {}
                }
                continue;
            }
        }
        // Every whole message is read first: the console may say "incorrect" and ask again.
        if flow.asking() {
            if flow.poll(s, brt, amb, counter_local, &mut page)? {
                deadline = Instant::now() + CTRL_SESSION_WAIT;
            }
        } else if Instant::now() > deadline {
            // What it did send, for the log: what it was busy with.
            bail!("{CTRL_NO_SESSION_ID} (heard: {heard})");
        } else if page.stopped() {
            // A Stop while a slow console takes its time: not held for the whole wait.
            bail!(CTRL_STOPPED);
        }
        match s.read(&mut buf) {
            Ok(0) if flow.involved() => bail!(PASSCODE_CONSOLE_GAVE_UP),
            Ok(0) => bail!("{CTRL_CLOSED_BEFORE_SESSION_ID} (heard: {heard})"),
            Ok(n) => pending.extend_from_slice(&buf[..n]),
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) => {}
            Err(e) => return Err(anyhow!("reading ctrl: {e}")),
        }
    }
}

/// The ctrl messages a console sent while the session id was awaited, by kind, in the order first
/// seen: "0x00fe x3, 0x0030" ("nothing" when it stayed silent).
#[derive(Default)]
struct Heard(Vec<(u16, u32)>);

impl Heard {
    fn add(&mut self, kind: u16) {
        match self.0.iter_mut().find(|(k, _)| *k == kind) {
            Some((_, n)) => *n += 1,
            None => self.0.push((kind, 1)),
        }
    }
}

impl std::fmt::Display for Heard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.0.is_empty() {
            return f.write_str("nothing");
        }
        for (i, (kind, n)) in self.0.iter().enumerate() {
            if i > 0 {
                f.write_str(", ")?;
            }
            write!(f, "{kind:#06x}")?;
            if *n > 1 {
                write!(f, " x{n}")?;
            }
        }
        Ok(())
    }
}

/// The stream's consumer as the one who types the passcode.
struct SinkPrompt<'a>(&'a mut dyn StreamSink);

impl PasscodePrompt for SinkPrompt<'_> {
    fn passcode_needed(&mut self, retry: bool) {
        self.0.passcode_needed(retry);
    }
    fn passcode(&mut self) -> Option<Passcode> {
        self.0.passcode()
    }
    fn stopped(&mut self) -> bool {
        self.0.stopped()
    }
}

/// A stand-in session id: seconds of uptime, then 48 random bytes in base64.
fn fallback_session_id() -> Result<String> {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() % 1_000_000)
        .unwrap_or(0);
    let mut r = [0u8; 48];
    getrandom::fill(&mut r).map_err(|e| anyhow!("random: {e}"))?;
    Ok(format!("{secs}{}", b64(&r)))
}

/// `[len][len alphanumeric bytes]` with at least 24 characters.
fn session_id_ok(p: &[u8]) -> bool {
    p.len() >= 25
        && p[0] as usize == p.len() - 1
        && p[1..].iter().all(|c| c.is_ascii_alphanumeric())
}

/// Answer a heartbeat: straight on the socket, or through the shared writer when the mic or
/// keyboard is set up (they send ctrl messages too).
fn heartbeat_reply(ts: &mut TcpStream, shared: Option<&Mutex<TcpStream>>) -> bool {
    match shared {
        None => ts.write_all(&ctrl_msg(CTRL_HEARTBEAT_REP)).is_ok(),
        Some(m) => m
            .lock()
            .is_ok_and(|mut w| w.write_all(&ctrl_msg(CTRL_HEARTBEAT_REP)).is_ok()),
    }
}

/// What a session sends on ctrl right after the session id: the keyboard's switch-on, when
/// asked for; with the mic set up, the mic muted twice. Without either, nothing.
fn start_ctrl_messages(mic: bool, keyboard: bool) -> Vec<(u16, Vec<u8>)> {
    let mut v = Vec::new();
    if keyboard {
        v.extend(keyboard::enable_messages());
    }
    if mic {
        v.push((mic::CTRL_MIC_TOGGLE, mic::toggle_payload(false).to_vec()));
        v.push((mic::CTRL_MIC_TOGGLE, mic::toggle_payload(false).to_vec()));
    }
    v
}

/// The Takion messages after STREAMINFO, as (channel, protobuf): the ack, the controller (a
/// DualShock 4), and with the mic the uplink audio header.
fn after_streaminfo_messages(mic: bool) -> Vec<(u16, Vec<u8>)> {
    let mut v = vec![
        (9, proto::bare(proto::kind::STREAMINFOACK)),
        (1, proto::controller_connection(false)),
    ];
    if mic {
        v.push((1, proto::stream_info_mic(&mic::stream_info_audio_header())));
    }
    v
}

/// The player number the console gives this pad, from pad info: byte 8 in the 0x19-byte form,
/// byte 0 in the 0x11-byte one. Counted from 0.
// UNCONFIRMED: which pad info form a PS4 sends; both are read, as the AGPL source's
// streamconnection.c reads both without telling the targets apart.
fn pad_info_player(b: &[u8]) -> Option<u8> {
    match b.len() {
        0x19 => Some(b[8]),
        0x11 => Some(b[0]),
        _ => None,
    }
}

/// An empty ctrl message: just the 8-byte header.
fn ctrl_msg(kind: u16) -> [u8; 8] {
    let mut h = [0u8; 8];
    h[4..6].copy_from_slice(&kind.to_be_bytes());
    h
}

/// The launch spec, PS4 form (launchspec.c with a non-PS5 target: no `adaptiveStreamMode`,
/// `videoCodec` or `dynamicRange`).
fn launch_spec(cfg: &StreamConfig, handshake_key: &[u8; HANDSHAKE_KEY_SIZE], mtu: u32) -> String {
    format!(
        "{{\"sessionId\":\"sessionId4321\",\"streamResolutions\":[{{\"resolution\":{{\"width\":{w},\"height\":{h}}},\
\"maxFps\":{fps},\"score\":10}}],\"network\":{{\"bwKbpsSent\":{bw},\"bwLoss\":0.001000,\"mtu\":{mtu},\"rtt\":{rtt},\
\"ports\":[53,2053]}},\"slotId\":1,\"appSpecification\":{{\"minFps\":30,\"minBandwidth\":0,\"extTitleId\":\"ps3\",\
\"version\":1,\"timeLimit\":1,\"startTimeout\":100,\"afkTimeout\":100,\"afkTimeoutDisconnect\":100}},\"konan\":{{\
\"ps3AccessToken\":\"accessToken\",\"ps3RefreshToken\":\"refreshToken\"}},\"requestGameSpecification\":{{\
\"model\":\"bravia_tv\",\"platform\":\"android\",\"audioChannels\":\"5.1\",\"language\":\"sp\",\"acceptButton\":\"X\",\
\"connectedControllers\":[\"xinput\",\"ds3\",\"ds4\"],\"yuvCoefficient\":\"bt601\",\"videoEncoderProfile\":\"hw4.1\",\
\"audioEncoderProfile\":\"audio1\"}},\"userProfile\":{{\"onlineId\":\"psnId\",\
\"npId\":\"npId\",\"region\":\"US\",\"languagesUsed\":[\"en\",\"jp\"]}},\"handshakeKey\":\"{hk}\"}}",
        w = cfg.width,
        h = cfg.height,
        fps = cfg.fps,
        bw = cfg.bitrate_kbps,
        mtu = mtu,
        rtt = RTT_MS,
        hk = b64(handshake_key),
    )
}

/// Where a stream's output goes and its input comes from.
pub trait StreamSink {
    fn progress(&mut self, _p: Progress) {}
    /// One Annex-B H.264 access unit (`header` = the SPS/PPS from STREAMINFO). False stops.
    fn video(&mut self, au: &[u8], header: bool) -> bool;
    /// One whole frame's access unit with the console's 16-bit frame index (it wraps). A sink
    /// that has no use for the index keeps this default. False stops.
    fn video_frame(&mut self, au: &[u8], _index: u16) -> bool {
        self.video(au, false)
    }
    /// Frames `from..=to` (16-bit, wrapping) will never come: the frames after them may show
    /// damage until the next keyframe, which the stream asks the console for.
    fn video_lost(&mut self, _from: u16, _to: u16) {}
    /// One audio frame: its frame index (u16 BE) then one Opus packet; or, with
    /// `header`, the 14-byte audio header (channels, bits, rate, frame size).
    /// False stops.
    fn audio(&mut self, _frame: &[u8], _header: bool) -> bool {
        true
    }
    /// The next pad state the user produced, oldest first; None when none is waiting.
    fn input(&mut self) -> Option<ControllerState> {
        None
    }
    /// The console's rumble, 0-255 for the strong (left) and weak (right) motor.
    fn rumble(&mut self, _left: u8, _right: u8) {}
    /// The console's light-bar colour for this pad.
    fn light_bar(&mut self, _rgb: [u8; 3]) {}
    /// The player number the console gives this pad (from 0), when it changes.
    fn player_index(&mut self, _index: u8) {}
    /// True once the consumer has gone; the stream then ends.
    fn stopped(&mut self) -> bool {
        false
    }
    /// True when the consumer needs a keyframe now (it joined mid-stream, or
    /// dropped frames to keep up); asked of the console at most every 500 ms.
    fn wants_keyframe(&mut self) -> bool {
        false
    }
    /// True while the link past this engine (a Play Together player's, or the app's own page)
    /// falls behind the stream: the congestion report then tells the console of the most loss it
    /// is ever told of, so it sends a lighter picture by itself, with no restart, and raises it
    /// again once this is over.
    fn link_struggles(&mut self) -> bool {
        false
    }
    /// The page's microphone, oldest first (see mic.rs); None when nothing
    /// is waiting.
    fn mic(&mut self) -> Option<MicInput> {
        None
    }
    /// The console's on-screen keyboard opened, changed or closed (sessions with `keyboard`).
    fn keyboard(&mut self, _ev: KeyboardEvent) {}
    /// What the page typed into the console's keyboard, oldest first; None when nothing is
    /// waiting.
    fn keyboard_input(&mut self) -> Option<KeyboardInput> {
        None
    }
    /// The console asks for the user's sign-in passcode before it starts the session; `retry`:
    /// the last one sent was wrong. Answer through `passcode`.
    fn passcode_needed(&mut self, _retry: bool) {}
    /// The answer to `passcode_needed`, once there is one. A sink that cannot ask says Cancel.
    fn passcode(&mut self) -> Option<Passcode> {
        Some(Passcode::Cancel)
    }
}

/// Records how a session ended (and the console's hold-off after it), however it ends.
struct ReleaseHold {
    host: String,
    /// Dropped until the session says otherwise.
    end: std::cell::RefCell<guard::SessionEnd>,
}

impl ReleaseHold {
    fn ended(&self, end: guard::SessionEnd) {
        *self.end.borrow_mut() = end;
    }
}

impl Drop for ReleaseHold {
    fn drop(&mut self) {
        guard::session_ended(&self.host, self.end.get_mut().clone());
    }
}

/// How a stream we closed with a goodbye ended: the console's own DISCONNECT (its reason), or
/// ctrl the console closed, or else us (a stop, or an error on our side).
fn clean_end(console_reason: Option<&str>, result: &Result<()>) -> guard::SessionEnd {
    match (console_reason, result) {
        (Some(r), _) => guard::SessionEnd::ByConsole(r.to_string()),
        (None, Err(e)) if format!("{e:#}").contains(CTRL_CLOSED_BY_CONSOLE) => {
            guard::SessionEnd::ByConsole(CTRL_CLOSED_BY_CONSOLE.to_string())
        }
        (None, _) => guard::SessionEnd::Stopped,
    }
}

const CTRL_CLOSED_BY_CONSOLE: &str = "the console closed the Remote Play control connection";

/// Puts video packets back in order: a
/// missing packet is waited for up to 16 ms (about a frame), then skipped.
#[derive(Default)]
struct VideoReorder {
    next: Option<u16>,
    waiting_since: Option<Instant>,
    buf: std::collections::HashMap<u16, takion::AvPacket>,
}

impl VideoReorder {
    const TIMEOUT: Duration = Duration::from_millis(16);
    const CAPACITY: usize = 64;

    fn push(&mut self, p: takion::AvPacket) {
        let next = *self
            .next
            .get_or_insert(p.packet_index.wrapping_sub(p.unit_index));
        if (p.packet_index.wrapping_sub(next) as i16) < 0 {
            return; // older than what was already handed on
        }
        self.buf.insert(p.packet_index, p);
    }

    fn pull(&mut self, now: Instant) -> Vec<takion::AvPacket> {
        let mut out = Vec::new();
        let Some(mut next) = self.next else {
            return out;
        };
        loop {
            if let Some(p) = self.buf.remove(&next) {
                out.push(p);
                next = next.wrapping_add(1);
                self.waiting_since = None;
                continue;
            }
            if self.buf.is_empty() {
                break;
            }
            let since = *self.waiting_since.get_or_insert(now);
            if now.duration_since(since) < Self::TIMEOUT && self.buf.len() < Self::CAPACITY {
                break;
            }
            // Give up on the gap: jump to the oldest packet we hold.
            next = *self
                .buf
                .keys()
                .min_by_key(|k| k.wrapping_sub(next))
                .expect("not empty");
            self.waiting_since = None;
        }
        self.next = Some(next);
        out
    }
}

/// What a finished stream run saw.
#[derive(Debug, Default, Clone)]
pub struct StreamReport {
    pub resolutions: Vec<(u32, u32)>,
    /// The console's server type from the ctrl reply: 0 a PS4, 1 a PS4 Pro.
    pub server_type: Option<u8>,
    pub video: VideoStats,
    pub av_packets: u64,
    pub av_bad_mac: u64,
    pub audio_frames: u64,
    /// Audio packets in a format other than Opus, and whether the stream info had a header.
    pub audio_other_codec: u64,
    pub audio_header: bool,
    pub av_dropped_on_purpose: u64,
    /// Units the congestion reports covered, lost as seen, and lost as reported.
    pub units_seen: u64,
    pub loss_seen: u64,
    pub loss_reported: u64,
    /// Congestion reports (every 200 ms) that told the console of loss because a link past this
    /// engine fell behind ([`StreamSink::link_struggles`]).
    pub loss_eased: u64,
    pub bytes_received: u64,
    pub disconnect_reason: Option<String>,
    /// After our stop: how long the console took to acknowledge our DISCONNECT, or None when
    /// it never did (or the stream ended another way).
    pub disconnect_acked_ms: Option<u64>,
    /// Our DATA chunks sent again because the console had not acknowledged them, and given up on.
    pub data_resent: u64,
    pub data_given_up: u64,
    /// Sends that failed for a passing reason and were carried on from.
    pub io_soft_errors: u64,
    /// The console gave this session its one Remote Play slot (session init answered), which
    /// it keeps for a while after. False for a stream stopped before that (during the wake).
    pub slot_taken: bool,
}

/// Nothing at all from the console for this long: it is gone (the network dropped, or it
/// ended the stream without a word). Video and audio packets arrive many times a second even
/// on a still picture, so a healthy stream is never this quiet.
const SILENCE_LIMIT: Duration = Duration::from_secs(15);
/// After ctrl closes, this long for the console's DISCONNECT (and its reason) to arrive.
const CTRL_GONE_GRACE: Duration = Duration::from_secs(3);
/// After our DISCONNECT, this long for the console to acknowledge it (resent meanwhile).
const DISCONNECT_WAIT: Duration = Duration::from_secs(1);

/// Wraps a sink to note the server type for the report.
struct NoteServerType<'a, S: StreamSink + ?Sized> {
    inner: &'a mut S,
    server_type: Option<u8>,
}

impl<S: StreamSink + ?Sized> StreamSink for NoteServerType<'_, S> {
    fn progress(&mut self, p: Progress) {
        if let Progress::ServerType(k) = p {
            self.server_type = Some(k);
        }
        self.inner.progress(p)
    }
    fn video(&mut self, au: &[u8], header: bool) -> bool {
        self.inner.video(au, header)
    }
    fn stopped(&mut self) -> bool {
        self.inner.stopped()
    }
    fn passcode_needed(&mut self, retry: bool) {
        self.inner.passcode_needed(retry)
    }
    fn passcode(&mut self) -> Option<Passcode> {
        self.inner.passcode()
    }
}

/// How a Wake & sign in ended, when it did not fail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignIn {
    /// The PS4 took the session for the paired user: that user is signed in.
    SignedIn,
    /// The user has a login passcode and nobody was there to type it: the PS4 is awake at its
    /// passcode screen.
    PasscodeNeeded,
}

/// How long the control session is held after the PS4 took it, so the sign-in sticks.
const SIGN_IN_GRACE: Duration = Duration::from_secs(3);

/// The passcode asker for a sign-in (none: an automatic wake, which stops at the ask).
struct SignInSink<'a> {
    prompt: Option<&'a mut dyn PasscodePrompt>,
    /// The PS4 asked for the passcode and nobody could answer.
    needed: bool,
}

impl StreamSink for SignInSink<'_> {
    fn video(&mut self, _au: &[u8], _header: bool) -> bool {
        true
    }
    fn stopped(&mut self) -> bool {
        self.needed || self.prompt.as_mut().is_some_and(|p| p.stopped())
    }
    fn passcode_needed(&mut self, retry: bool) {
        match self.prompt.as_mut() {
            Some(p) => p.passcode_needed(retry),
            None => self.needed = true,
        }
    }
    fn passcode(&mut self) -> Option<Passcode> {
        self.prompt.as_mut().and_then(|p| p.passcode())
    }
}

/// Between two knocks on a Remote Play port nothing listens on yet.
const NOT_LISTENING_PAUSE: Duration = Duration::from_secs(2);
/// Knocks in all: about 8 s, for a PS4 whose Remote Play is still starting after a wake.
const NOT_LISTENING_TRIES: usize = 5;

/// `ask`, again while nothing listens on the PS4's Remote Play port: that takes no slot, unlike
/// every other failure, which is handed back at once.
fn once_listening<T>(
    pause: Duration,
    stop: &mut dyn FnMut() -> bool,
    mut ask: impl FnMut() -> Result<T>,
) -> Result<T> {
    let mut tries = 1;
    loop {
        match ask() {
            Err(e)
                if tries < NOT_LISTENING_TRIES
                    && format!("{e:#}").contains(crate::rp_session::NOT_LISTENING) =>
            {
                tries += 1;
                if guard::sleep_or_stop(pause, stop) {
                    return Err(e);
                }
            }
            r => return r,
        }
    }
}

/// Wake & sign in without a stream: wake the PS4 when it rests (`wake`), open a Remote Play
/// control session as the paired user (that is what signs the user in), hold it a moment so the
/// sign-in sticks, and let it go. A login passcode is asked of `prompt`; with none (an automatic
/// wake) the ask ends it with the PS4 awake at its passcode screen. Not tried on a PS4 yet.
pub fn sign_in(
    host: &str,
    creds: &SessionCreds,
    wake: bool,
    prompt: Option<&mut dyn PasscodePrompt>,
) -> Result<SignIn> {
    let host = &crate::net::console_host(host);
    let mut sink = SignInSink {
        prompt,
        needed: false,
    };
    let hooks = std::cell::RefCell::new(&mut sink);
    let ready = guard::prepare(
        host,
        creds,
        wake,
        Duration::from_secs(60),
        &mut || {},
        &mut || hooks.borrow_mut().stopped(),
    );
    match ready {
        Err(e) if e.is::<guard::Cancelled>() => bail!(PASSCODE_CANCELLED),
        r => {
            r?;
        }
    }
    let asked = once_listening(NOT_LISTENING_PAUSE, &mut || sink.stopped(), || {
        session_init(host, &creds.regist_key)
    });
    let nonce = match asked {
        Ok(n) => n,
        Err(e) if format!("{e:#}").contains(guard::REASON_IN_USE) => {
            guard::hold_off(host, guard::IN_USE_BACKOFF);
            return Err(guard::NotReady::InUse(guard::IN_USE_BACKOFF).into());
        }
        Err(e) if format!("{e:#}").contains(crate::rp_session::SESSION_INIT_CLOSED) => {
            return Err(guard::closed_answer(host).into());
        }
        Err(e) => return Err(e),
    };
    guard::slot_answered(host);
    // The PS4 holds a slot for this session: no new one until it has let go.
    let release = ReleaseHold {
        host: host.to_string(),
        end: std::cell::RefCell::new(guard::SessionEnd::Dropped),
    };
    let mut attempt = 0;
    let opened = loop {
        attempt += 1;
        match ctrl_open(host, creds, &nonce, false, false, &mut sink) {
            Err(e)
                if attempt < CTRL_ATTEMPTS
                    && !sink.needed
                    && (format!("{e:#}").contains("ctrl reply")
                        || format!("{e:#}").contains("connecting for ctrl")) =>
            {
                crate::core_debug!(
                    "rp sign-in: {host}: ctrl attempt {attempt}/{CTRL_ATTEMPTS} failed: {e:#}; again in 1 s"
                );
                std::thread::sleep(Duration::from_secs(1));
            }
            r => break r,
        }
    };
    match opened {
        Ok((ctrl, _session_id, _, _)) => {
            // Heartbeats are answered on the ctrl thread meanwhile.
            std::thread::sleep(SIGN_IN_GRACE);
            drop(ctrl);
            release.ended(guard::SessionEnd::Stopped);
            Ok(SignIn::SignedIn)
        }
        Err(_) if sink.needed => Ok(SignIn::PasscodeNeeded),
        Err(e) => Err(e),
    }
}

/// Open a stream and run it into `sink` (video, audio, status; pad input back)
/// until the sink stops, `max` time passes, or the console disconnects.
pub fn run_stream(
    host: &str,
    creds: &SessionCreds,
    cfg: StreamConfig,
    max: Duration,
    sink: &mut impl StreamSink,
) -> Result<StreamReport> {
    // Stopped already (the page left, or Stop): no need to touch the console at all.
    if sink.stopped() {
        return Ok(StreamReport::default());
    }
    let host = &crate::net::console_host(host);
    // Readiness without touching the Remote Play slot (see guard.rs).
    let hooks = std::cell::RefCell::new(&mut *sink);
    let ready = guard::prepare(
        host,
        creds,
        cfg.wake,
        Duration::from_secs(60),
        &mut || hooks.borrow_mut().progress(Progress::Waking),
        &mut || hooks.borrow_mut().stopped(),
    );
    let ready = match ready {
        Err(e) if e.is::<guard::Cancelled>() => return Ok(StreamReport::default()),
        r => r?,
    };
    // A stop during the wake: a session init would reserve the console's one slot for nobody.
    if sink.stopped() {
        return Ok(StreamReport::default());
    }
    let asked = once_listening(NOT_LISTENING_PAUSE, &mut || sink.stopped(), || {
        session_init(host, &creds.regist_key)
    });
    let nonce = match asked {
        Ok(n) => n,
        Err(e) if format!("{e:#}").contains(guard::REASON_IN_USE) => {
            guard::hold_off(host, guard::IN_USE_BACKOFF);
            return Err(guard::NotReady::InUse(guard::IN_USE_BACKOFF).into());
        }
        // Closed with no answer: the slot is still held. Asked again only after a wait that
        // grows with each closed answer in a row (a knock may itself keep the slot taken).
        Err(e) if format!("{e:#}").contains(crate::rp_session::SESSION_INIT_CLOSED) => {
            return Err(guard::closed_answer(host).into());
        }
        Err(e) => return Err(e),
    };
    guard::slot_answered(host);
    // From here the console holds a slot for us: whatever happens next, do
    // not ask again until it has had time to let go.
    let _release = ReleaseHold {
        host: host.to_string(),
        end: std::cell::RefCell::new(guard::SessionEnd::Dropped),
    };
    // Every report from here on: the slot was ours.
    let holding_report = |server_type| StreamReport {
        slot_taken: true,
        server_type,
        ..StreamReport::default()
    };
    sink.progress(Progress::Nonce);
    // Take the nonce once, then retry only the ctrl connection while the console
    // refuses or resets it: a second session-init would re-reserve the slot and lock us out
    // (measured by ps5upload on a PS5).
    let mut attempt = 0;
    let mut noted = NoteServerType {
        inner: &mut *sink,
        server_type: None,
    };
    let opened = loop {
        attempt += 1;
        match ctrl_open(
            host,
            creds,
            &nonce,
            cfg.mic || cfg.keyboard,
            cfg.keyboard,
            &mut noted,
        ) {
            Err(e)
                if attempt < CTRL_ATTEMPTS
                    && (format!("{e:#}").contains("ctrl reply")
                        || format!("{e:#}").contains("connecting for ctrl")) =>
            {
                crate::core_debug!(
                    "rp ctrl: {host}: attempt {attempt}/{CTRL_ATTEMPTS} failed: {e:#}; again in 1 s"
                );
                std::thread::sleep(Duration::from_secs(1));
                if noted.stopped() {
                    // The slot stays reserved for a while (`_release` holds off a new session).
                    return Ok(holding_report(noted.server_type));
                }
            }
            r => break r,
        }
    };
    let server_type = noted.server_type;
    let (mut ctrl, session_id, brt, amb) = match opened {
        Ok(c) => c,
        // Stopped while the console took its time: a stop, as above.
        Err(e) if format!("{e:#}").contains(CTRL_STOPPED) => {
            return Ok(holding_report(server_type));
        }
        // The console gave a nonce, then refused or reset ctrl: it is booting
        // (rule 2 in guard.rs) or still letting go of a session. Same answer as "in use":
        // wait, do not hammer it.
        Err(e)
            if format!("{e:#}").contains("ctrl reply")
                || format!("{e:#}").contains("connecting for ctrl") =>
        {
            // Only its Remote Play port answered before: it had not booted yet.
            if ready == guard::Ready::MaybeWaking {
                _release.ended(guard::SessionEnd::Stopped);
                guard::hold_off(host, guard::WAKING_BACKOFF);
                return Err(e.context(guard::NotReady::Waking(guard::WAKING_BACKOFF)));
            }
            guard::hold_off(host, guard::IN_USE_BACKOFF);
            // Keep the console's own words: the user sees "busy", a log the cause.
            return Err(e.context(guard::NotReady::Busy(guard::IN_USE_BACKOFF)));
        }
        Err(e) => return Err(e),
    };
    let asked = cfg.height;
    let cfg = fit_to_console(cfg, server_type);
    if cfg.height != asked {
        crate::clog!(
            Info,
            "rp",
            "rp_stream: {host}: not a PS4 Pro: asking for {}p instead of {asked}p",
            cfg.height
        );
    }
    sink.progress(Progress::SessionId);
    if sink.stopped() {
        return Ok(holding_report(server_type));
    }
    // The keyboard on, the mic muted twice; a failed send is not fatal.
    for (kind, payload) in start_ctrl_messages(cfg.mic, cfg.keyboard) {
        let _ = ctrl.send(kind, &payload);
    }

    // Away from home, through Tailscale (core's route.rs). The address is then usually a
    // 127.0.0.1 mapping, which looks like one network to path_mtu; the tunnel underneath carries
    // 1280-byte packets, so the routed size.
    let bare = crate::net::console_host(host);
    let routed = ps4upload_core::route::dial(&bare, STREAM_PORT, true);
    let mut takion = Takion::connect(match routed {
        Some(a) => a,
        None => resolve(host, STREAM_PORT)?,
    })?;
    if routed.is_some() && takion.mtu > takion::MTU_ROUTED {
        takion.mtu = takion::MTU_ROUTED;
        crate::clog!(
            Info,
            "rp",
            "rp_stream: packet size {} (through Tailscale)",
            takion.mtu
        );
    }
    crate::core_debug!("rp stream: {host}: takion connected (ctrl took {attempt} attempt(s))");
    sink.progress(Progress::TakionConnected);

    let mut handshake_key = [0u8; HANDSHAKE_KEY_SIZE];
    getrandom::fill(&mut handshake_key).map_err(|e| anyhow!("random: {e}"))?;
    let ecdh = Ecdh::new()?;
    let (pub_key, sig) = ecdh.public_key_and_sig(&handshake_key);

    // The launch spec is XORed with the ctrl cipher's keystream at counter 0
    // (zeros encrypted, then XORed), NUL terminator included.
    let mut spec = launch_spec(&cfg, &handshake_key, takion.mtu).into_bytes();
    spec.push(0);
    let ks = auth_encrypt(&brt, &amb, 0, &vec![0u8; spec.len()]);
    for (b, k) in spec.iter_mut().zip(ks) {
        *b ^= k;
    }
    let spec_b64 = b64(&spec);
    let big = proto::big(&proto::Big {
        client_version: TAKION_VERSION,
        session_key: &session_id,
        launch_spec_b64: &spec_b64,
        ecdh_pub_key: &pub_key,
        ecdh_sig: &sig,
    });
    takion.send_message(1, &big)?;

    let mut report = holding_report(server_type);
    let mut early_streaminfo: Option<Vec<u8>> = None;
    let mut have_bang = false;
    let mut stream_info: Option<proto::StreamInfo> = None;
    let deadline = Instant::now() + Duration::from_secs(10);
    while stream_info.is_none() {
        if sink.stopped() {
            // As a stop during the stream: DISCONNECT over Takion, then ctrl closes.
            report.disconnect_acked_ms = takion
                .close_and_wait(DISCONNECT_WAIT)
                .map(|d| d.as_millis() as u64);
            drop(ctrl);
            _release.ended(guard::SessionEnd::Stopped);
            return Ok(report);
        }
        if Instant::now() > deadline {
            bail!(if have_bang {
                "the console never sent STREAMINFO"
            } else {
                "the console never answered BIG with BANG"
            });
        }
        if have_bang {
            if let Some(buf) = early_streaminfo.take() {
                if let Message::StreamInfo(si) = proto::decode(&buf)? {
                    stream_info = Some(si);
                    continue;
                }
            }
        }
        let Some(ev) = takion.poll(Duration::from_millis(200))? else {
            continue;
        };
        let Event::Data(DATA_TYPE_PROTOBUF, buf) = ev else {
            continue;
        };
        match proto::decode(&buf)? {
            Message::Bang(b) if !have_bang => {
                if !b.version_accepted {
                    bail!("the console did not accept Takion version {TAKION_VERSION}");
                }
                if !b.encrypted_key_accepted {
                    bail!("the console did not accept our key");
                }
                let secret = ecdh.derive(&b.ecdh_pub_key, &b.ecdh_sig, &handshake_key)?;
                takion.gk_local = Some(GkCrypt::new(2, &handshake_key, &secret));
                takion.gk_remote = Some(GkCrypt::new(3, &handshake_key, &secret));
                have_bang = true;
                sink.progress(Progress::Bang);
            }
            Message::StreamInfo(si) if have_bang => stream_info = Some(si),
            Message::StreamInfo(_) => early_streaminfo = Some(buf),
            Message::Disconnect(r) => {
                crate::core_debug!(
                    "rp stream: {host}: the console disconnected during the handshake: {r}"
                );
                bail!("the console ended the stream: {r}")
            }
            _ => {}
        }
    }
    let si = stream_info.unwrap();
    crate::core_debug!(
        "rp stream: {host}: STREAMINFO resolutions {:?}",
        si.resolutions
            .iter()
            .map(|r| (r.width, r.height))
            .collect::<Vec<_>>()
    );
    report.resolutions = si.resolutions.iter().map(|r| (r.width, r.height)).collect();
    sink.progress(Progress::StreamInfo(report.resolutions.clone()));
    for (channel, msg) in after_streaminfo_messages(cfg.mic) {
        takion.send_message(channel, &msg)?;
    }
    let mut mic_sender = mic::AudioSender::new();
    let (mut mic_connected, mut mic_live) = (false, false);
    // Without a header the player never sets up its decoder, and every frame after is dropped
    // with no word: if Opus frames come anyway, the standard header is sent before the first.
    let mut audio_header_sent = AudioHeader::parse(&si.audio_header).is_some();
    let audio_header_from_console = audio_header_sent;
    if audio_header_sent {
        sink.audio(&si.audio_header, true);
    }
    let mut audio = AudioAssembler::default();
    let mut player: Option<u8> = None;

    let mut assembler = FrameAssembler::new();
    let mut profile: Option<u8> = None;
    let mut first_frame = true;
    let started = Instant::now();
    let mut last_heartbeat = Instant::now();
    let mut feedback = FeedbackSender::new();
    let mut pads = pad_pace::PadPacer::new();
    let mut reorder = VideoReorder::default();
    let mut last_congestion = Instant::now();
    let mut last_stats = Instant::now();
    let mut stats_prev = VideoStats::default();
    let (mut second_units, mut second_units_lost) = (0u64, 0u64);
    let mut last_idr: Option<Instant> = None;
    let (mut state_seq, mut history_seq) = (0u16, 0u16);
    let mut ctrl_gone: Option<Instant> = None;
    let mut quality: Option<proto::ConnectionQuality> = None;
    let result = loop {
        if started.elapsed() > max || sink.stopped() {
            break Ok(());
        }
        // A console that went quiet, or closed ctrl, would leave the page on a frozen picture
        // for as long as it stayed open: end the stream and say why.
        if takion.last_rx.elapsed() > SILENCE_LIMIT {
            break Err(anyhow!(
                "the console stopped sending: nothing for {} s (the network dropped, or the console ended the stream)",
                SILENCE_LIMIT.as_secs()
            ));
        }
        if ctrl.ended() {
            let since = *ctrl_gone.get_or_insert_with(Instant::now);
            if since.elapsed() > CTRL_GONE_GRACE {
                break Err(anyhow!(CTRL_CLOSED_BY_CONSOLE));
            }
        }
        if last_heartbeat.elapsed() >= Duration::from_secs(1) {
            last_heartbeat = Instant::now();
            takion.send_message(1, &proto::bare(proto::kind::HEARTBEAT))?;
        }
        // Every pad state, in order, paced so the console sees each press and release
        // (pad_pace.rs).
        while let Some(pad) = sink.input() {
            pads.push(pad);
        }
        while let Some(next) = pads.next(Instant::now()) {
            feedback.set(next);
        }
        // The microphone: CONNECT once, then unmute/mute; frames only while live.
        while let Some(m) = if cfg.mic { sink.mic() } else { None } {
            match m {
                MicInput::On if !mic_live => {
                    if !mic_connected {
                        mic_connected = true;
                        let _ = ctrl.send(mic::CTRL_MIC_CONNECT, &mic::connect_payload());
                    }
                    let _ = ctrl.send(mic::CTRL_MIC_TOGGLE, &mic::toggle_payload(true));
                    mic_live = true;
                }
                MicInput::Off if mic_live => {
                    let _ = ctrl.send(mic::CTRL_MIC_TOGGLE, &mic::toggle_payload(false));
                    mic_live = false;
                }
                MicInput::Frame(f) if mic_live => {
                    if let Some(mut pkt) = mic_sender.opus_data(&f, MIC_PS5_FORM) {
                        // A failed send is logged and the stream carries on.
                        let _ = takion.send_mic(&mut pkt, MIC_PS5_FORM);
                    }
                }
                _ => {}
            }
        }
        // The console's on-screen keyboard: what it did to the page, what the page typed back.
        if cfg.keyboard {
            while let Some(ev) = ctrl.keyboard.as_ref().and_then(|r| r.try_recv().ok()) {
                sink.keyboard(ev);
            }
            while let Some(k) = sink.keyboard_input() {
                let (kind, payload) = match k {
                    KeyboardInput::Text(t) => {
                        ctrl.keyboard_counter = ctrl.keyboard_counter.wrapping_add(1);
                        (
                            keyboard::CTRL_KEYBOARD_TEXT_CHANGE_REQ,
                            keyboard::set_text_payload(ctrl.keyboard_counter, &t),
                        )
                    }
                    KeyboardInput::Accept => (
                        keyboard::CTRL_KEYBOARD_CLOSE_REQ,
                        keyboard::close_payload(true).to_vec(),
                    ),
                    KeyboardInput::Reject => (
                        keyboard::CTRL_KEYBOARD_CLOSE_REQ,
                        keyboard::close_payload(false).to_vec(),
                    ),
                };
                let _ = ctrl.send(kind, &payload);
            }
        }
        for pkt in feedback.tick(Instant::now()) {
            match pkt {
                feedback::Packet::State(p) => {
                    takion.send_feedback(6, state_seq, 1, &p)?;
                    state_seq = state_seq.wrapping_add(1);
                }
                feedback::Packet::History(n, p) => {
                    takion.send_feedback(1, history_seq, n, &p)?;
                    history_seq = history_seq.wrapping_add(1);
                }
            }
        }
        if last_stats.elapsed() >= Duration::from_secs(1) {
            last_stats = Instant::now();
            let now = assembler.stats;
            sink.progress(Progress::Stats(LiveStats {
                frames: now.frames - stats_prev.frames,
                frames_rebuilt: now.frames_recovered - stats_prev.frames_recovered,
                frames_lost: now.frames_dropped - stats_prev.frames_dropped,
                video_bytes: now.bytes - stats_prev.bytes,
                units: std::mem::take(&mut second_units),
                units_lost: std::mem::take(&mut second_units_lost),
                console_rtt_ms: takion.rtt().map(|d| d.as_secs_f64() * 1000.0),
                audio_frames_total: audio.frames,
                audio_other_codec: audio.other_codec,
                audio_last_other_codec: audio.last_other_codec,
                audio_header: audio_header_from_console,
                quality,
            }));
            stats_prev = now;
        }
        // Every 200 ms: what arrived and what did not (congestion
        // control). Reported loss is capped at 5%:
        // the console cuts its bitrate on what it is told.
        if last_congestion.elapsed() >= Duration::from_millis(200) {
            last_congestion = Instant::now();
            let (vr, vl) = assembler.take_generation();
            let (ar, al) = audio.take_seq();
            let (mut received, mut lost) = (vr + ar, vl + al);
            let total = received + lost;
            if total > 0 && lost * 100 > total * 5 {
                lost = total * 5 / 100;
                received = total - lost;
            }
            // A link past this engine that can't keep up: the console hears of loss there too
            // (as much as it is told of here at most), so it lowers the picture's bitrate rather
            // than the picture skipping to a keyframe (choppy).
            if total > 0 && sink.link_struggles() && lost * 100 < total * 5 {
                lost = total * 5 / 100;
                received = total - lost;
                report.loss_eased += 1;
            }
            report.loss_reported += lost;
            report.loss_seen += vl + al;
            report.units_seen += total;
            second_units += total;
            second_units_lost += vl + al;
            takion.send_congestion(
                received.min(u16::MAX as u64) as u16,
                lost.min(u16::MAX as u64) as u16,
            )?;
        }
        // The gate first: asked inside it, the ask waits for it.
        if last_idr.is_none_or(|t: Instant| t.elapsed() > Duration::from_millis(500))
            && sink.wants_keyframe()
        {
            last_idr = Some(Instant::now());
            takion.send_message(2, &proto::bare(proto::kind::IDRREQUEST))?;
        }
        // Video packets in order (late ones waited for briefly) into frames.
        let mut stop = false;
        for p in reorder.pull(Instant::now()) {
            for out in assembler.push(&p) {
                match out {
                    video::Output::Frame { index, au: frame } => {
                        if first_frame {
                            first_frame = false;
                            sink.progress(Progress::FirstFrame(frame.len()));
                        }
                        if !sink.video_frame(&frame, index) {
                            stop = true;
                        }
                    }
                    video::Output::Lost { from, to } => {
                        sink.video_lost(from, to);
                        // Tell the console which frames are gone, and ask for a
                        // keyframe so the picture repairs itself quickly.
                        takion.send_message(2, &proto::corrupt_frame(from, to))?;
                        if last_idr
                            .is_none_or(|t: Instant| t.elapsed() > Duration::from_millis(500))
                        {
                            last_idr = Some(Instant::now());
                            takion.send_message(2, &proto::bare(proto::kind::IDRREQUEST))?;
                        }
                    }
                }
            }
        }
        if stop {
            break Ok(());
        }
        // Short waits: input is polled between packets, and video packets
        // arrive every few milliseconds anyway.
        let ev = match takion.poll(Duration::from_millis(4)) {
            Ok(Some(ev)) => ev,
            Ok(None) => continue,
            Err(e) => break Err(e),
        };
        match ev {
            Event::Data(DATA_TYPE_PROTOBUF, buf) => match proto::decode(&buf) {
                Ok(Message::Disconnect(r)) => {
                    report.disconnect_reason = Some(r);
                    break Ok(());
                }
                Ok(Message::ConnectionQuality(q)) => quality = Some(q),
                _ => {}
            },
            // Rumble: [?, left (strong), right (weak)].
            Event::Data(DATA_TYPE_RUMBLE, b) if b.len() >= 3 => sink.rumble(b[1], b[2]),
            // Pad info carries the light-bar colour: at 1..4 in the 0x11-byte
            // form, 9..12 in the 0x19-byte one.
            Event::Data(DATA_TYPE_PAD_INFO, b) => {
                match b.len() {
                    0x11 => sink.light_bar([b[1], b[2], b[3]]),
                    0x19 => sink.light_bar([b[9], b[10], b[11]]),
                    _ => {}
                }
                if let Some(p) = pad_info_player(&b) {
                    if player != Some(p) {
                        crate::core_debug!("rp stream: {host}: pad info player {p} (from 0)");
                        player = Some(p);
                        sink.player_index(p);
                    }
                }
            }
            Event::Data(..) => {}
            Event::Av(p) if p.is_video => {
                // The codec header goes out before the first frame of each profile.
                if profile != Some(p.adaptive_stream_index) {
                    let Some(r) = si.resolutions.get(p.adaptive_stream_index as usize) else {
                        continue;
                    };
                    profile = Some(p.adaptive_stream_index);
                    if !sink.video(&r.video_header, true) {
                        break Ok(());
                    }
                }
                reorder.push(p);
            }
            Event::Av(p) => {
                let frames = audio.push(&p);
                if !audio_header_sent && !frames.is_empty() {
                    audio_header_sent = true;
                    sink.audio(&AudioHeader::default_bytes(), true);
                }
                for (idx, frame) in frames {
                    let mut f = Vec::with_capacity(2 + frame.len());
                    f.extend_from_slice(&idx.to_be_bytes());
                    f.extend_from_slice(&frame);
                    if !sink.audio(&f, false) {
                        break;
                    }
                }
            }
        }
    };
    // Clean stop, in this order: DISCONNECT over Takion, then close ctrl. Ctrl stays open
    // until the console has the DISCONNECT (or a second passes).
    report.disconnect_acked_ms = takion
        .close_and_wait(DISCONNECT_WAIT)
        .map(|d| d.as_millis() as u64);
    crate::core_debug!(
        "rp stream: {host}: the console {} our DISCONNECT",
        match report.disconnect_acked_ms {
            Some(ms) => format!("took ({ms} ms)"),
            None => "never confirmed".to_string(),
        }
    );
    drop(ctrl);
    _release.ended(clean_end(report.disconnect_reason.as_deref(), &result));
    report.video = assembler.stats;
    report.av_packets = takion.av_received;
    report.av_bad_mac = takion.av_bad_mac;
    report.audio_frames = audio.frames;
    report.audio_other_codec = audio.other_codec;
    report.audio_header = audio_header_from_console;
    report.av_dropped_on_purpose = takion.av_dropped_on_purpose;
    report.bytes_received = takion.bytes_received;
    report.data_resent = takion.data_resent;
    report.data_given_up = takion.data_given_up;
    report.io_soft_errors = takion.io_soft_errors;
    result.map(|_| report)
}

/// A stream running on its own thread ([`start_stream`]): pad input in, stop.
pub struct StreamHandle {
    input: mpsc::Sender<ControllerState>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<Result<StreamReport>>>,
}

impl StreamHandle {
    /// Queue one pad state (DS4 buttons, sticks, triggers, touch). States are sent in order and
    /// paced so the console sees every press and release (pad_pace.rs). False once the stream
    /// has ended.
    pub fn input(&self, state: ControllerState) -> bool {
        self.input.send(state).is_ok()
    }

    /// The stream has ended (stopped, failed, or the console ended it).
    pub fn finished(&self) -> bool {
        self.thread.as_ref().is_none_or(|t| t.is_finished())
    }

    /// Stop the stream (a DISCONNECT, then ctrl closed) and wait for its report.
    pub fn stop(mut self) -> Result<StreamReport> {
        self.stop.store(true, Ordering::Relaxed);
        match self.thread.take() {
            Some(t) => t
                .join()
                .map_err(|_| anyhow!("the stream thread panicked"))?,
            None => bail!("the stream was already stopped"),
        }
    }
}

impl Drop for StreamHandle {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// A sink given to [`start_stream`], with the handle's input queue and stop flag around it.
struct HandleSink<S> {
    inner: S,
    input: mpsc::Receiver<ControllerState>,
    stop: Arc<AtomicBool>,
}

impl<S: StreamSink> StreamSink for HandleSink<S> {
    fn progress(&mut self, p: Progress) {
        self.inner.progress(p)
    }
    fn video(&mut self, au: &[u8], header: bool) -> bool {
        self.inner.video(au, header)
    }
    fn video_frame(&mut self, au: &[u8], index: u16) -> bool {
        self.inner.video_frame(au, index)
    }
    fn video_lost(&mut self, from: u16, to: u16) {
        self.inner.video_lost(from, to)
    }
    fn audio(&mut self, frame: &[u8], header: bool) -> bool {
        self.inner.audio(frame, header)
    }
    fn input(&mut self) -> Option<ControllerState> {
        self.input.try_recv().ok().or_else(|| self.inner.input())
    }
    fn rumble(&mut self, left: u8, right: u8) {
        self.inner.rumble(left, right)
    }
    fn light_bar(&mut self, rgb: [u8; 3]) {
        self.inner.light_bar(rgb)
    }
    fn player_index(&mut self, index: u8) {
        self.inner.player_index(index)
    }
    fn stopped(&mut self) -> bool {
        self.stop.load(Ordering::Relaxed) || self.inner.stopped()
    }
    fn wants_keyframe(&mut self) -> bool {
        self.inner.wants_keyframe()
    }
    fn mic(&mut self) -> Option<MicInput> {
        self.inner.mic()
    }
    fn keyboard(&mut self, ev: KeyboardEvent) {
        self.inner.keyboard(ev)
    }
    fn keyboard_input(&mut self) -> Option<KeyboardInput> {
        self.inner.keyboard_input()
    }
    fn passcode_needed(&mut self, retry: bool) {
        self.inner.passcode_needed(retry)
    }
    fn passcode(&mut self) -> Option<Passcode> {
        self.inner.passcode()
    }
}

/// Start a stream from `host` with stored pairing `creds` on a thread of its own. Frames, sound
/// and rumble go to `sink`; pad input and stop go through the returned handle. Fails at once
/// only when the keys cannot be read; anything the console says comes back from
/// [`StreamHandle::stop`].
pub fn start_stream<S: StreamSink + Send + 'static>(
    host: &str,
    creds: &crate::Credentials,
    cfg: StreamConfig,
    sink: S,
) -> Result<StreamHandle> {
    let session = SessionCreds::from_hex(&creds.regist_key, &creds.rp_key)?;
    let (tx, rx) = mpsc::channel();
    let stop = Arc::new(AtomicBool::new(false));
    let mut handle_sink = HandleSink {
        inner: sink,
        input: rx,
        stop: stop.clone(),
    };
    let host = host.to_string();
    let thread = std::thread::Builder::new()
        .name("rp-stream".into())
        .spawn(move || run_stream(&host, &session, cfg, Duration::MAX, &mut handle_sink))?;
    Ok(StreamHandle {
        input: tx,
        stop,
        thread: Some(thread),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_port_nothing_listens_on_is_asked_again_and_other_failures_are_not() {
        let off = || anyhow!("{} (x)", crate::rp_session::NOT_LISTENING);
        // Starting after a wake: the third knock is answered.
        let mut n = 0;
        let r = once_listening(Duration::ZERO, &mut || false, || {
            n += 1;
            if n < 3 {
                Err(off())
            } else {
                Ok(n)
            }
        });
        assert_eq!(r.unwrap(), 3);
        // Off: an end to it.
        let mut n = 0;
        let r: Result<()> = once_listening(Duration::ZERO, &mut || false, || {
            n += 1;
            Err(off())
        });
        assert!(r.is_err());
        assert_eq!(n, NOT_LISTENING_TRIES);
        // Anything else may have taken the slot: once.
        let mut n = 0;
        let r: Result<()> = once_listening(Duration::ZERO, &mut || false, || {
            n += 1;
            Err(anyhow!("session init: no reply"))
        });
        assert!(r.is_err());
        assert_eq!(n, 1);
        // Stopped meanwhile.
        let mut n = 0;
        let r: Result<()> = once_listening(Duration::from_secs(60), &mut || true, || {
            n += 1;
            Err(off())
        });
        assert!(r.is_err());
        assert_eq!(n, 1);
    }

    fn v10(bytes: [u8; 16]) -> Ambassador {
        Ambassador {
            version: RpVersion::V10,
            bytes,
        }
    }

    /// An automatic Wake & sign in (nobody to type the passcode) stops at the PS4's ask; with
    /// someone there, the ask and the answer go through.
    #[test]
    fn a_sign_in_with_nobody_to_ask_stops_at_the_passcode() {
        let mut s = SignInSink {
            prompt: None,
            needed: false,
        };
        assert!(!s.stopped());
        s.passcode_needed(false);
        assert!(s.needed && s.stopped());
        assert!(s.passcode().is_none());

        let mut typist = crate::rp_login_pin::test_support::Typist::new(vec![Some(
            Passcode::Digits("1234".into()),
        )]);
        let mut s = SignInSink {
            prompt: Some(&mut typist),
            needed: false,
        };
        s.passcode_needed(false);
        assert!(!s.needed && !s.stopped());
        assert!(matches!(s.passcode(), Some(Passcode::Digits(d)) if d == "1234"));
    }

    /// A page that already said stop: nothing goes to the console, not even discovery.
    #[test]
    fn a_stream_stopped_before_it_starts_never_touches_the_console() {
        struct Stopped;
        impl StreamSink for Stopped {
            fn progress(&mut self, _: Progress) {
                panic!("nothing to report");
            }
            fn video(&mut self, _: &[u8], _: bool) -> bool {
                false
            }
            fn stopped(&mut self) -> bool {
                true
            }
        }
        let creds = SessionCreds {
            regist_key: [0; 16],
            morning: [0; 16],
        };
        let t0 = Instant::now();
        // An address nothing answers on: a probe would take its 2 s.
        let r = run_stream(
            "192.0.2.1",
            &creds,
            StreamConfig::default(),
            Duration::MAX,
            &mut Stopped,
        )
        .unwrap();
        assert_eq!(r.video.frames, 0);
        // Never given the console's slot: not remembered as a session it still holds.
        assert!(!r.slot_taken);
        assert!(t0.elapsed() < Duration::from_secs(1));
    }

    /// The handle's stop reaches a stream before it touches the console, and its report comes
    /// back. Bad keys fail at once.
    #[test]
    fn a_handle_stops_its_stream_and_refuses_bad_keys() {
        struct Quiet;
        impl StreamSink for Quiet {
            fn video(&mut self, _: &[u8], _: bool) -> bool {
                true
            }
        }
        assert!(start_stream(
            "192.0.2.1",
            &crate::Credentials::default(),
            StreamConfig::default(),
            Quiet
        )
        .is_err());
        let creds = crate::Credentials {
            regist_key: "31613262000000000000000000000000".into(),
            rp_key: "00112233445566778899aabbccddeeff".into(),
            ..Default::default()
        };
        // Stopped before it starts: the sink's own stop, through the handle's wrapper.
        struct StopAtOnce;
        impl StreamSink for StopAtOnce {
            fn video(&mut self, _: &[u8], _: bool) -> bool {
                true
            }
            fn stopped(&mut self) -> bool {
                true
            }
        }
        let h = start_stream("192.0.2.1", &creds, StreamConfig::default(), StopAtOnce).unwrap();
        let r = h.stop().unwrap();
        assert!(!r.slot_taken);
    }

    #[test]
    fn a_session_the_console_ended_is_told_from_our_stop() {
        assert_eq!(
            clean_end(Some("Server shutting down"), &Ok(())),
            guard::SessionEnd::ByConsole("Server shutting down".into())
        );
        assert_eq!(
            clean_end(None, &Err(anyhow!(CTRL_CLOSED_BY_CONSOLE))),
            guard::SessionEnd::ByConsole(CTRL_CLOSED_BY_CONSOLE.into())
        );
        assert_eq!(clean_end(None, &Ok(())), guard::SessionEnd::Stopped);
        assert_eq!(
            clean_end(None, &Err(anyhow!("the console stopped sending"))),
            guard::SessionEnd::Stopped
        );
    }

    /// The PS4 launch spec is the AGPL source's format with a non-PS5 target: no adaptiveStreamMode,
    /// videoCodec or dynamicRange; the audio profile closes requestGameSpecification.
    #[test]
    fn launch_spec_is_the_ps4_form() {
        let s = launch_spec(&StreamConfig::default(), &[0u8; 16], MTU);
        let v: serde_json::Value = serde_json::from_str(&s).unwrap();
        assert_eq!(v["network"]["mtu"], 1454);
        assert_eq!(v["network"]["rtt"], 1);
        assert_eq!(v["streamResolutions"][0]["resolution"]["width"], 1280);
        assert_eq!(v["streamResolutions"][0]["maxFps"], 60);
        assert_eq!(v["handshakeKey"], "AAAAAAAAAAAAAAAAAAAAAA==");
        for absent in ["videoCodec", "dynamicRange"] {
            assert!(v.get(absent).is_none(), "{absent}");
        }
        assert!(v["requestGameSpecification"]
            .get("adaptiveStreamMode")
            .is_none());
        assert!(s.contains(
            "\"audioEncoderProfile\":\"audio1\"},\"userProfile\":{\"onlineId\":\"psnId\""
        ));
        assert!(s.ends_with(
            "\"languagesUsed\":[\"en\",\"jp\"]},\"handshakeKey\":\"AAAAAAAAAAAAAAAAAAAAAA==\"}"
        ));
    }

    #[test]
    fn presets_follow_the_c_source() {
        let p = StreamConfig::preset(1080, 60);
        assert_eq!(
            (p.width, p.height, p.fps, p.bitrate_kbps),
            (1920, 1080, 60, 15000)
        );
        let p = StreamConfig::preset(720, 30);
        assert_eq!(
            (p.width, p.height, p.fps, p.bitrate_kbps),
            (1280, 720, 30, 10000)
        );
        let p = StreamConfig::preset(540, 60);
        assert_eq!((p.width, p.height, p.bitrate_kbps), (960, 540, 6000));
        let p = StreamConfig::preset(360, 60);
        assert_eq!((p.width, p.height, p.bitrate_kbps), (640, 360, 2000));
        assert_eq!(p.codec, Codec::H264);
    }

    #[test]
    fn codec_names() {
        assert_eq!(Codec::from_name("h264"), Some(Codec::H264));
        assert_eq!(Codec::from_name("h265"), None);
        assert_eq!(TAKION_VERSION, 9);
    }

    /// ctrl.c's request for a PS4_10 target: the PS4 path and version, a start bitrate, and no
    /// streaming type or pad proc number (those are a PS5's).
    #[test]
    fn the_ctrl_request_is_the_ps4_form() {
        let form = |v, bitrate| ctrl_request("192.0.2.9", v, "AUTH", "DID", "OS", bitrate);
        let old = form(RpVersion::V9, None);
        assert!(
            old.starts_with("GET /sce/rp/session/ctrl HTTP/1.1\r\n"),
            "{old}"
        );
        assert!(old.contains("RP-Version: 9.0\r\n"), "{old}");
        assert!(old.ends_with("RP-ConPath: 1\r\n\r\n"), "{old}");
        let r = form(RpVersion::V10, Some("BR"));
        assert_eq!(
            r,
            "GET /sie/ps4/rp/sess/ctrl HTTP/1.1\r\n\
             Host: 192.0.2.9:9295\r\n\
             User-Agent: remoteplay Windows\r\n\
             Connection: keep-alive\r\n\
             Content-Length: 0\r\n\
             RP-Auth: AUTH\r\n\
             RP-Version: 10.0\r\n\
             RP-Did: DID\r\n\
             RP-ControllerType: 3\r\n\
             RP-ClientType: 11\r\n\
             RP-OSType: OS\r\n\
             RP-ConPath: 1\r\n\
             RP-StartBitrate: BR\r\n\r\n"
        );
        assert!(!r.contains("RP-StreamingType") && !r.contains("RP-PadProcNo"));
    }

    /// RP-Server-Type, when it decodes to 16 bytes, is decrypted on the console's counter 0 and
    /// the console's messages start at 1; without it they start at 0 (ctrl.c).
    #[test]
    fn only_a_ps4_pro_is_asked_for_1080p() {
        let hd = StreamConfig::preset(1080, 60);
        let cut = fit_to_console(hd, Some(0));
        assert_eq!((cut.width, cut.height, cut.fps), (1280, 720, 60));
        assert_eq!(cut.bitrate_kbps, 10_000);
        // A bitrate the user chose stays.
        let chosen = StreamConfig {
            bitrate_kbps: 20_000,
            ..hd
        };
        assert_eq!(fit_to_console(chosen, Some(0)).bitrate_kbps, 20_000);
        // A Pro, one that did not say, and 720p: as asked.
        for (cfg, kind) in [
            (hd, Some(1)),
            (hd, None),
            (StreamConfig::preset(720, 30), Some(0)),
        ] {
            let got = fit_to_console(cfg, kind);
            assert_eq!(
                (got.height, got.bitrate_kbps),
                (cfg.height, cfg.bitrate_kbps)
            );
        }
    }

    #[test]
    fn the_server_type_sets_the_consoles_first_counter() {
        let (brt, amb) = ([3u8; 16], v10([5u8; 16]));
        let mut plain = [0u8; 16];
        plain[0] = 1; // a PS4 Pro
        let enc = auth_encrypt(&brt, &amb, 0, &plain);
        let reply = split_http(
            format!(
                "HTTP/1.1 200 OK\r\nRP-Server-Type: {}\r\nRP-Version: 10.0\r\n\r\n",
                b64(&enc)
            )
            .as_bytes(),
        )
        .unwrap();
        assert_eq!(server_type(&reply, &brt, &amb), (Some(1), 1));
        let none = split_http(b"HTTP/1.1 200 OK\r\nRP-Version: 10.0\r\n\r\n").unwrap();
        assert_eq!(server_type(&none, &brt, &amb), (None, 0));
        // Not 16 bytes: not taken.
        let short = split_http(b"HTTP/1.1 200 OK\r\nRP-Server-Type: AAAA\r\n\r\n").unwrap();
        assert_eq!(server_type(&short, &brt, &amb), (None, 0));
    }

    /// Without the mic or the keyboard: nothing extra on ctrl, STREAMINFOACK on channel 9 and
    /// a DualShock 4 (controller type 2) on channel 1, then nothing.
    #[test]
    fn without_the_mic_the_setup_is_the_bare_one() {
        assert!(start_ctrl_messages(false, false).is_empty());
        assert_eq!(
            after_streaminfo_messages(false),
            vec![
                (9, vec![0x08, 0x0e]),
                (
                    1,
                    vec![0x08, 0x15, 0xb2, 0x01, 0x04, 0x10, 0x01, 0x18, 0x02]
                ),
            ]
        );
        // The launch spec does not depend on the mic or the keyboard.
        let on = StreamConfig {
            mic: true,
            keyboard: true,
            ..Default::default()
        };
        assert_eq!(
            launch_spec(&on, &[0u8; 16], MTU),
            launch_spec(&StreamConfig::default(), &[0u8; 16], MTU)
        );
        assert!(!StreamConfig::default().mic);
        assert!(!StreamConfig::default().keyboard);
    }

    #[test]
    fn with_the_keyboard_it_is_switched_on_before_the_mics_mutes() {
        let kb = start_ctrl_messages(false, true);
        assert_eq!(kb, keyboard::enable_messages());
        assert_eq!(kb.iter().map(|m| m.0).collect::<Vec<_>>(), vec![0x0d, 0x20]);
        let all = start_ctrl_messages(true, true);
        let kinds: Vec<u16> = all.iter().map(|m| m.0).collect();
        assert_eq!(kinds, vec![0x0d, 0x20, 0x36, 0x36]);
    }

    #[test]
    fn pad_info_player_reads_both_forms() {
        let mut p = vec![0u8; 0x19];
        p[8] = 2;
        assert_eq!(pad_info_player(&p), Some(2));
        let mut p = vec![0u8; 0x11];
        p[0] = 1;
        assert_eq!(pad_info_player(&p), Some(1));
        assert_eq!(pad_info_player(&[0u8; 0x19]), Some(0));
        assert_eq!(pad_info_player(&[0u8; 5]), None);
    }

    #[test]
    fn with_the_mic_setup_adds_mutes_and_audio_header() {
        let ctrl = start_ctrl_messages(true, false);
        assert_eq!(
            ctrl,
            vec![(0x36, vec![0, 1, 1, 89]), (0x36, vec![0, 1, 1, 89])]
        );
        let tk = after_streaminfo_messages(true);
        assert_eq!(&tk[..2], &after_streaminfo_messages(false)[..]);
        assert_eq!(tk[2].0, 1);
        assert_eq!(&tk[2].1[..6], &[0x08, 0x0d, 0x7a, 0x10, 0x12, 0x0e]);
    }

    #[test]
    fn ctrl_message_layout_matches_the_protocol() {
        let (brt, amb) = ([3u8; 16], v10([5u8; 16]));
        // ctrl_message_toggle_microphone(ctrl, false), sent as the fifth payload (counter 4,
        // after a PS4's four auth headers).
        let m = ctrl_message(0x36, &[0, 1, 1, 89], &brt, &amb, 4);
        assert_eq!(&m[..8], &[0, 0, 0, 4, 0x00, 0x36, 0, 0]);
        assert_eq!(&m[8..], &auth_encrypt(&brt, &amb, 4, &[0, 1, 1, 89])[..]);
        assert_eq!(auth_decrypt(&brt, &amb, 4, &m[8..]), vec![0, 1, 1, 89]);
        assert_ne!(ctrl_message(0x36, &[0, 1, 1, 89], &brt, &amb, 5), m);
    }

    /// A page that answers the console's passcode request from a list.
    struct PinPage {
        asked: Vec<bool>,
        answers: std::collections::VecDeque<Option<Passcode>>,
    }

    impl StreamSink for PinPage {
        fn video(&mut self, _au: &[u8], _header: bool) -> bool {
            true
        }
        fn passcode_needed(&mut self, retry: bool) {
            self.asked.push(retry);
        }
        fn passcode(&mut self) -> Option<Passcode> {
            self.answers.pop_front().flatten()
        }
    }

    use crate::rp_login_pin::test_support::{console_msg, read_msg, read_pin, AMB, BRT};
    use crate::rp_login_pin::{CTRL_LOGIN_PIN_REP, CTRL_LOGIN_PIN_REQ, LOGIN_STATE_PIN_INCORRECT};

    const SESSION: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ0123";
    /// Our counter after a PS4's four ctrl request fields.
    const OURS: u64 = 4;

    fn session_id_payload() -> Vec<u8> {
        let mut p = vec![SESSION.len() as u8];
        p.extend_from_slice(SESSION);
        p
    }

    /// A Stop while a silent console takes its time over the session id ends the wait within a
    /// read, not after CTRL_SESSION_WAIT.
    #[test]
    fn a_stop_ends_the_wait_for_the_session_id() {
        struct StopSoon(u32);
        impl StreamSink for StopSoon {
            fn video(&mut self, _: &[u8], _: bool) -> bool {
                true
            }
            fn stopped(&mut self) -> bool {
                self.0 += 1;
                self.0 > 2
            }
        }
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        let t = std::thread::spawn(move || {
            let (mut c, _) = l.accept().unwrap();
            c.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
            // Says nothing until we hang up.
            let mut b = [0u8; 64];
            while matches!(c.read(&mut b), Ok(n) if n > 0) {}
        });
        let mut s = TcpStream::connect(addr).unwrap();
        let (mut ours, mut theirs) = (OURS, 1u64);
        let t0 = Instant::now();
        let r = await_session_id(
            &mut s,
            &mut Vec::new(),
            &BRT,
            &AMB,
            &mut ours,
            &mut theirs,
            &mut StopSoon(0),
        );
        drop(s);
        t.join().unwrap();
        let e = format!("{:#}", r.unwrap_err());
        assert!(e.contains(CTRL_STOPPED), "{e}");
        assert!(t0.elapsed() < Duration::from_secs(5));
    }

    /// Run `await_session_id` against a fake console thread; returns the result and our
    /// counter after.
    fn with_console(
        page: &mut PinPage,
        console: impl FnOnce(TcpStream) + Send + 'static,
    ) -> (Result<String>, u64) {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        let t = std::thread::spawn(move || {
            let (c, _) = l.accept().unwrap();
            c.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            console(c);
        });
        let mut s = TcpStream::connect(addr).unwrap();
        let mut pending = Vec::new();
        let (mut ours, mut theirs) = (OURS, 1u64);
        let r = await_session_id(
            &mut s,
            &mut pending,
            &BRT,
            &AMB,
            &mut ours,
            &mut theirs,
            page,
        );
        drop(s);
        t.join().unwrap();
        (r, ours)
    }

    #[test]
    fn a_passcode_request_is_answered() {
        let mut page = PinPage {
            asked: vec![],
            answers: [None, None, None, Some(Passcode::Digits("1234".into()))].into(),
        };
        let (r, ours) = with_console(&mut page, |mut c| {
            let mut n = 1u64;
            c.write_all(&console_msg(CTRL_LOGIN_PIN_REQ, &[], &mut n))
                .unwrap();
            // Heartbeats keep being answered while the page types.
            c.write_all(&console_msg(CTRL_HEARTBEAT_REQ, &[], &mut n))
                .unwrap();
            let mut heartbeat = false;
            let (kind, payload) = loop {
                match read_msg(&mut c) {
                    (CTRL_HEARTBEAT_REP, _) => heartbeat = true,
                    m => break m,
                }
            };
            assert!(heartbeat, "the heartbeat went unanswered");
            // LOGIN_PIN_REP (0x8004): the digits as ASCII, encrypted on our next counter (4,
            // after a PS4's four auth headers).
            let mut raw = (payload.len() as u32).to_be_bytes().to_vec();
            raw.extend_from_slice(&kind.to_be_bytes());
            raw.extend_from_slice(&[0, 0]);
            raw.extend_from_slice(&payload);
            assert_eq!(&raw[..8], &[0, 0, 0, 4, 0x80, 0x04, 0, 0]);
            assert_eq!(&raw[8..], &auth_encrypt(&BRT, &AMB, OURS, b"1234")[..]);
            c.write_all(&console_msg(CTRL_LOGIN, &[0], &mut n)).unwrap();
            c.write_all(&console_msg(CTRL_SESSION_ID, &session_id_payload(), &mut n))
                .unwrap();
        });
        assert_eq!(r.unwrap().as_bytes(), SESSION);
        assert_eq!(page.asked, vec![false]);
        assert_eq!(ours, OURS + 1, "the reply used one counter");
    }

    /// A console that takes ctrl and never sends its session id. The error names what it did
    /// send (for the log), and keeps the words the engine's "no_session_id" is picked by.
    #[test]
    fn no_session_id_says_what_the_console_sent() {
        let mut page = PinPage {
            asked: vec![],
            answers: Default::default(),
        };
        let (r, _) = with_console(&mut page, |mut c| {
            let mut n = 1u64;
            c.write_all(&console_msg(CTRL_HEARTBEAT_REQ, &[], &mut n))
                .unwrap();
            c.write_all(&console_msg(CTRL_HEARTBEAT_REQ, &[], &mut n))
                .unwrap();
            c.write_all(&console_msg(0x0099, &[7], &mut n)).unwrap();
            for _ in 0..2 {
                assert_eq!(read_msg(&mut c).0, CTRL_HEARTBEAT_REP);
            }
        });
        let e = format!("{:#}", r.unwrap_err());
        assert!(e.contains(CTRL_CLOSED_BEFORE_SESSION_ID), "{e}");
        assert!(e.ends_with("(heard: 0x00fe x2, 0x0099)"), "{e}");
        let mut h = Heard::default();
        assert_eq!(h.to_string(), "nothing");
        h.add(CTRL_LOGIN);
        assert_eq!(h.to_string(), "0x0005");
    }

    #[test]
    fn a_wrong_passcode_asks_again() {
        let mut page = PinPage {
            asked: vec![],
            answers: [
                Some(Passcode::Digits("0000".into())),
                Some(Passcode::Digits("4321".into())),
            ]
            .into(),
        };
        let (r, ours) = with_console(&mut page, |mut c| {
            let mut n = 1u64;
            c.write_all(&console_msg(CTRL_LOGIN_PIN_REQ, &[], &mut n))
                .unwrap();
            let (k, p) = read_msg(&mut c);
            assert_eq!(k, CTRL_LOGIN_PIN_REP);
            assert_eq!(auth_decrypt(&BRT, &AMB, OURS, &p), b"0000");
            // Incorrect, and a fresh request in the same read: one prompt.
            let mut both = console_msg(CTRL_LOGIN, &[LOGIN_STATE_PIN_INCORRECT], &mut n);
            both.extend(console_msg(CTRL_LOGIN_PIN_REQ, &[], &mut n));
            c.write_all(&both).unwrap();
            let (k, p) = read_msg(&mut c);
            assert_eq!(k, CTRL_LOGIN_PIN_REP);
            assert_eq!(auth_decrypt(&BRT, &AMB, OURS + 1, &p), b"4321");
            c.write_all(&console_msg(CTRL_LOGIN, &[0], &mut n)).unwrap();
            c.write_all(&console_msg(CTRL_SESSION_ID, &session_id_payload(), &mut n))
                .unwrap();
        });
        assert!(r.is_ok(), "{r:?}");
        assert_eq!(page.asked, vec![false, true]);
        assert_eq!(ours, OURS + 2);
    }

    #[test]
    fn cancelling_the_passcode_ends_the_start() {
        let mut page = PinPage {
            asked: vec![],
            answers: [Some(Passcode::Cancel)].into(),
        };
        let (r, ours) = with_console(&mut page, |mut c| {
            let mut n = 1u64;
            c.write_all(&console_msg(CTRL_LOGIN_PIN_REQ, &[], &mut n))
                .unwrap();
            // Nothing is sent: the engine just closes ctrl.
            let mut b = [0u8; 1];
            assert_eq!(c.read(&mut b).unwrap_or(0), 0);
        });
        assert!(format!("{:#}", r.unwrap_err()).contains(PASSCODE_CANCELLED));
        assert_eq!(page.asked, vec![false]);
        assert_eq!(ours, OURS);
    }

    #[test]
    fn the_console_giving_up_on_the_passcode_is_said() {
        let mut page = PinPage {
            asked: vec![],
            answers: Default::default(),
        };
        let (r, _) = with_console(&mut page, |mut c| {
            let mut n = 1u64;
            c.write_all(&console_msg(CTRL_LOGIN_PIN_REQ, &[], &mut n))
                .unwrap();
            std::thread::sleep(Duration::from_millis(300));
        });
        assert!(format!("{:#}", r.unwrap_err()).contains(PASSCODE_CONSOLE_GAVE_UP));
    }

    #[test]
    fn without_a_request_the_session_id_comes_straight() {
        let mut page = PinPage {
            asked: vec![],
            answers: Default::default(),
        };
        let (r, ours) = with_console(&mut page, |mut c| {
            let mut n = 1u64;
            c.write_all(&console_msg(CTRL_SESSION_ID, &session_id_payload(), &mut n))
                .unwrap();
        });
        assert_eq!(r.unwrap().as_bytes(), SESSION);
        assert!(page.asked.is_empty());
        assert_eq!(ours, OURS);
    }

    #[test]
    fn a_short_session_id_is_replaced_by_a_made_up_one() {
        assert!(session_id_ok(&session_id_payload()));
        let mut short = vec![16u8];
        short.extend_from_slice(b"ABCDEFGHIJKLMNOP");
        assert!(!session_id_ok(&short));
        let made = fallback_session_id().unwrap();
        assert!(made.len() > 64, "{made}");
    }

    #[test]
    fn five_wrong_passcodes_stop_the_asking() {
        let mut page = PinPage {
            asked: vec![],
            answers: (0..6)
                .map(|_| Some(Passcode::Digits("0000".into())))
                .collect(),
        };
        let (r, ours) = with_console(&mut page, |mut c| {
            let mut n = 1u64;
            c.write_all(&console_msg(CTRL_LOGIN_PIN_REQ, &[], &mut n))
                .unwrap();
            for i in 0..5u64 {
                assert_eq!(read_pin(&mut c, OURS + i), b"0000");
                c.write_all(&console_msg(
                    CTRL_LOGIN,
                    &[LOGIN_STATE_PIN_INCORRECT],
                    &mut n,
                ))
                .unwrap();
            }
            // No sixth passcode: ctrl just closes.
            let mut b = [0u8; 1];
            assert_eq!(c.read(&mut b).unwrap_or(0), 0);
        });
        assert!(format!("{:#}", r.unwrap_err()).contains(PASSCODE_TOO_MANY));
        assert_eq!(page.asked, vec![false, true, true, true, true]);
        assert_eq!(ours, OURS + 5);
    }
}
