// Portions ported from playactor, Copyright (c) Daniel Leong, under the ISC license
// (LICENSES/playactor-ISC.txt); the rest of this file is part of ps4upload (GPL-3.0).
//! Remote Play registration (pairing): how a PS4 hands us its keys.
//!
//! Ported from the ISC-licensed code named in the header, by way of ps5upload-core's
//! `rp_regist.rs`, with the PS4 ("PS4_10", system software 8.0 and later) parts of the
//! protocol checked against the AGPL source's `lib/src/regist.c` and `lib/src/rpcrypt.c`.
//!
//! Registration needs two things: the PSN account id of the user on the console (8 bytes,
//! base64), and the 8-digit PIN the PS4 shows under Settings › Remote Play Connection Settings ›
//! Add Device. It gives the regist key (the DDP wake credential derives from it), the RP-Key
//! (the session key), the console's MAC and its nickname.
//!
//! First a bare `SRC2` datagram on UDP 9295, answered with `RES2`. Then one HTTP POST on TCP
//! 9295 to `/sie/ps4/rp/sess/rgst` whose body is 480 bytes of padding followed by an
//! AES-128-CFB encrypted record. The console derives the decryption key from the PIN and from
//! two offsets it reads out of that padding, so the padding is part of the protocol rather than
//! filler. The reply is encrypted the same way and carries the keys.

use std::io::Write;
use std::net::{Shutdown, TcpStream, ToSocketAddrs, UdpSocket};
use std::time::Duration;

use aes::cipher::KeyIvInit;
use anyhow::{anyhow, bail, Context, Result};
use base64::Engine as _;
use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;

use crate::rp_regist_keys::{PS4_AERO_KEY, PS4_INIT_KEY};
use crate::rp_version::RpVersion;

type Aes128CfbEnc = cfb_mode::Encryptor<aes::Aes128>;
type Aes128CfbDec = cfb_mode::Decryptor<aes::Aes128>;

/// Registration listens here: TCP for the request, UDP for the search before it.
pub const REGIST_PORT: u16 = 9295;
/// The most of the console's registration reply that is read: a short HTTP answer.
const REGIST_REPLY_MAX: u64 = 1024 * 1024;

/// The search datagram and its answer on UDP 9295 (a PS5 uses SRC3/RES3).
const SEARCH: &[u8] = b"SRC2";
const SEARCH_ANSWER: &[u8] = b"RES2";

/// Identifies us as the Windows Remote Play client (the same value for PS4_10 and PS5).
const CLIENT_TYPE: &str = "dabfa2ec873de5839bee8d3f4c0239c4282c07c25c6077a2931afcf0adc0d34f";
/// The same before 8.0 (`client_type_ps4_pre10` in regist.c).
const CLIENT_TYPE_PRE10: &str = "Windows";

/// HMAC key the IV is derived with, PS4 on system software 8.0 and later (`hmac_key_ps4` in
/// rpcrypt.c, `RemotePlayVersion.PS4_10` in the ISC source: the same bytes).
const HMAC_KEY_PS4: [u8; 16] = [
    0x20, 0xd6, 0x6f, 0x59, 0x04, 0xea, 0x7c, 0x14, 0xe5, 0x57, 0xff, 0xc5, 0x2e, 0x48, 0x8a, 0xc8,
];
/// The same before 8.0 (`hmac_key_ps4_pre10`; both sources have these bytes).
const HMAC_KEY_PRE10: [u8; 16] = [
    0xac, 0x07, 0x88, 0x83, 0xc8, 0x3a, 0x1f, 0xe8, 0x11, 0x46, 0x3a, 0xf3, 0x9e, 0xe3, 0xe3, 0x77,
];

/// Before 8.0 the registration key is one fixed key with the PIN in its first four bytes
/// (`chiaki_rpcrypt_init_regist_ps4_pre10`, the ISC source's legacy.ts).
const REGIST_KEY_PRE10: [u8; 16] = [
    0x3f, 0x1c, 0xc4, 0xb6, 0xdc, 0xbb, 0x3e, 0xcc, 0x50, 0xba, 0xed, 0xef, 0x97, 0x34, 0xc7, 0xc9,
];
/// `echo_b` in rpcrypt.c, `ECHO_B` in legacy.ts: the pre-8.0 aeropause and session key.
pub(crate) const ECHO_B: [u8; 16] = [
    0xe1, 0xec, 0x9c, 0x3a, 0xdd, 0xbd, 0x08, 0x85, 0xfc, 0x0e, 0x1d, 0x78, 0x90, 0x32, 0xc0, 0x04,
];
/// Where the pre-8.0 aeropause sits in the preface, in one piece.
const AEROPAUSE_AT_PRE10: usize = 0x11c;

/// What the aeropause adds to each byte on a PS4 (`wurzelbert`; a PS5 uses -0x2d).
const AEROPAUSE_ADD: u8 = 0x29;

const NONCE_LEN: usize = 16;
const PADDING_BYTES: usize = 480;

/// Everything the console tells us when registration succeeds.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Registration {
    /// Hex, as sent (`PS4-RegistKey`). [`credential_from_regist_key`] turns it into the
    /// number a WAKEUP carries.
    pub regist_key: String,
    /// The session key (`RP-Key`), hex.
    pub rp_key: String,
    /// `PS4-Mac`, hex.
    pub mac: String,
    /// `PS4-Nickname`.
    pub nickname: String,
}

/// NUL-pad a key the console reported as bare text out to the 16-byte form.
///
/// `PS4-RegistKey` arrives as hex of the ASCII characters only (e.g. 16 hex chars for 8 bytes),
/// but a session key is always 16 bytes; `rp_session` truncates at the first NUL when it needs
/// the text back. Anything already 32 chars (or longer, or not hex) is returned unchanged so this
/// can never corrupt a value that was already in the right shape.
pub fn pad_session_key_hex(hex: &str) -> String {
    const WANT: usize = 32; // 16 bytes
    let t = hex.trim();
    if t.len() >= WANT || t.is_empty() || !t.chars().all(|c| c.is_ascii_hexdigit()) {
        return t.to_string();
    }
    let mut out = String::with_capacity(WANT);
    out.push_str(t);
    while out.len() < WANT {
        out.push('0');
    }
    out
}

/// The `user-credential` a DDP WAKEUP carries, derived from a regist key.
///
/// The conversion is genuinely strange, and both reference implementations do exactly this:
/// read the hex into bytes, read *those bytes* as ASCII, then parse that text as a hexadecimal
/// number.
pub fn credential_from_regist_key(regist_key_hex: &str) -> Result<u64> {
    let bytes = parse_hex(regist_key_hex)
        // Never the key itself in the message: errors reach logs and bug reports.
        .ok_or_else(|| anyhow!("regist key is not hex ({} chars)", regist_key_hex.len()))?;
    // The console pads the field with NULs; the meaningful part is the text before the first one.
    let end = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
    let text = std::str::from_utf8(&bytes[..end])
        .with_context(|| "regist key bytes are not text".to_string())?
        .trim();
    if text.is_empty() {
        bail!("regist key decoded to an empty string");
    }
    u64::from_str_radix(text, 16).context("regist key is not a hex number")
}

fn parse_hex(s: &str) -> Option<Vec<u8>> {
    let s = s.trim();
    // Hex digits only, before slicing in twos: a non-ASCII character put a slice inside it,
    // which panicked (`u8::from_str_radix` also takes a leading `+`).
    if !s.len().is_multiple_of(2) || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok())
        .collect()
}

/// The AES key for this exchange, mixed from a fixed table and the PIN.
///
/// `init_key_off` is not ours to choose: the console reads it back out of the padding we send,
/// so both sides land on the same key only if the padding is transmitted unchanged.
pub fn generate_seed(pin: u32, init_key_off: usize) -> [u8; 16] {
    let mut seed = [0u8; 16];
    for (i, out) in seed.iter_mut().enumerate() {
        *out = PS4_INIT_KEY[(i * 0x20 + init_key_off) % PS4_INIT_KEY.len()];
    }
    // The PIN only ever touches the last four bytes.
    seed[0xc] ^= ((pin >> 0x18) & 0xFF) as u8;
    seed[0xd] ^= ((pin >> 0x10) & 0xFF) as u8;
    seed[0xe] ^= ((pin >> 0x08) & 0xFF) as u8;
    seed[0xf] ^= (pin & 0xFF) as u8;
    seed
}

/// Obfuscate the nonce so it can travel inside the padding.
///
/// The console runs the inverse to recover the nonce, which is how it can derive the same IV
/// without us ever sending it in the clear.
fn generate_aeropause(nonce: &[u8; NONCE_LEN], padding: &[u8]) -> [u8; NONCE_LEN] {
    let aero_key_off = (padding[0] >> 3) as usize;
    let mut aeropause = [0u8; NONCE_LEN];
    for (i, out) in aeropause.iter_mut().enumerate() {
        let k = PS4_AERO_KEY[i * 0x20 + aero_key_off];
        *out = (nonce[i] ^ k)
            .wrapping_add(AEROPAUSE_ADD)
            .wrapping_add(i as u8);
    }
    aeropause
}

/// IV for the record cipher: HMAC-SHA256 over the nonce and a counter, truncated to the block
/// size. Registration always uses counter 0; the ctrl session uses one counter per field.
pub fn generate_iv(version: RpVersion, nonce: &[u8; NONCE_LEN], counter: u64) -> [u8; 16] {
    let key = if version.pre10() {
        &HMAC_KEY_PRE10
    } else {
        &HMAC_KEY_PS4
    };
    let mut mac =
        <Hmac<Sha256> as KeyInit>::new_from_slice(key).expect("HMAC accepts any key length");
    mac.update(nonce);
    mac.update(&counter.to_be_bytes());
    let digest = mac.finalize().into_bytes();
    let mut iv = [0u8; 16];
    iv.copy_from_slice(&digest[..16]);
    iv
}

/// The 480-byte preface, with the nonce woven into it.
///
/// Filled with `'A'`: the two offsets the console reads (`padding[0]` and `padding[0x18D]`) then
/// have known values, and neither is overwritten by the two aeropause halves that land at 0xc7
/// and 0x191.
fn build_preface(nonce: &[u8; NONCE_LEN]) -> ([u8; PADDING_BYTES], usize) {
    let mut padding = [b'A'; PADDING_BYTES];
    let init_key_off = (padding[0x18D] & 0x1F) as usize;

    let aeropause = generate_aeropause(nonce, &padding);
    // Deliberately swapped: the second half goes first. The console reassembles them in this
    // order.
    padding[0xc7..0xc7 + 8].copy_from_slice(&aeropause[8..16]);
    padding[0x191..0x191 + 8].copy_from_slice(&aeropause[0..8]);

    (padding, init_key_off)
}

/// A built request, with the key material the reply must be read back with.
pub struct RegistRequest {
    pub body: Vec<u8>,
    /// Kept because the console encrypts its reply with the same pair.
    pub seed: [u8; 16],
    pub iv: [u8; 16],
}

/// The preface and the key before 8.0.
fn preface_pre10(pin: u32, nonce: &[u8; NONCE_LEN]) -> ([u8; PADDING_BYTES], [u8; 16]) {
    let mut padding = [b'A'; PADDING_BYTES];
    for (i, k) in ECHO_B.iter().enumerate() {
        padding[AEROPAUSE_AT_PRE10 + i] =
            nonce[i].wrapping_sub(i as u8).wrapping_sub(AEROPAUSE_ADD) ^ k;
    }
    let mut seed = REGIST_KEY_PRE10;
    for (s, p) in seed.iter_mut().zip(pin.to_be_bytes()) {
        *s ^= p;
    }
    (padding, seed)
}

/// Who pairs: the user the PS4's Add Device screen is open for.
#[derive(Clone, Copy)]
pub enum Who<'a> {
    /// The PSN account id: the base64 of its 8 bytes.
    Account(&'a str),
    /// The online ID, before system software 7.00.
    OnlineId(&'a str),
}

/// Build the request body for a PIN and a user.
///
/// Split out from the network so it can be tested against the reference implementation's
/// vectors.
pub fn build_request_body(
    version: RpVersion,
    who: Who,
    pin: u32,
    nonce: &[u8; NONCE_LEN],
) -> RegistRequest {
    let (padding, seed) = if version.pre10() {
        preface_pre10(pin, nonce)
    } else {
        let (padding, init_key_off) = build_preface(nonce);
        (padding, generate_seed(pin, init_key_off))
    };
    let iv = generate_iv(version, nonce, 0);

    let client = if version.pre10() {
        CLIENT_TYPE_PRE10
    } else {
        CLIENT_TYPE
    };
    let record = match who {
        Who::Account(id) => format!("Client-Type: {client}\r\nNp-AccountId: {id}\r\n"),
        Who::OnlineId(id) => format!("Client-Type: {client}\r\nNp-Online-Id: {id}\r\n"),
    };
    let mut encrypted = record.into_bytes();
    Aes128CfbEnc::new(&seed.into(), &iv.into()).encrypt(&mut encrypted);

    let mut body = Vec::with_capacity(PADDING_BYTES + encrypted.len());
    body.extend_from_slice(&padding);
    body.extend_from_slice(&encrypted);
    RegistRequest { body, seed, iv }
}

/// Remote Play on the PS4 did not take the pairing at all: no answer to the search, or the
/// pairing port refused the connection. Nearly always Remote Play is off, or the console has no
/// pairing window open: its Add Device screen opens one, and only while it shows its PIN.
#[derive(Debug)]
pub struct NotAnswering {
    /// What the network said, kept for the log and bug reports.
    pub detail: String,
}

impl std::fmt::Display for NotAnswering {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Remote Play on the PS4 is not answering pairing ({}). Check two things. Remote Play \
             is on: Settings › Remote Play Connection Settings › Enable Remote Play. And the PIN \
             comes from Settings › Remote Play Connection Settings › Add Device, left open while \
             you pair",
            self.detail
        )
    }
}

impl std::error::Error for NotAnswering {}

/// Announce ourselves on 9295 before registering.
///
/// Not optional: without it the console rejects the registration. It is a bare `SRC2` datagram
/// answered with `RES2`. A failure to bind 9295 locally is tolerated: some hosts will not allow
/// it, and the console still answers a search from an ephemeral port.
fn regist_search(host: &str, timeout: Duration) -> Result<()> {
    let bare = crate::net::console_host(host);
    let away = || ps4upload_core::route::dial(&bare, REGIST_PORT, true);
    // Through Tailscale the search and its answer cross a relay that can take over a second each
    // way: it waits longer there.
    let away_wait = timeout.max(SEARCH_WAIT_TAILNET);
    match away() {
        Some(a) => search_at(a, away_wait)?,
        None => match search_at(resolve(host, REGIST_PORT)?, timeout) {
            Err(home) if home.downcast_ref::<NotAnswering>().is_some() => {
                match ps4upload_core::route::home_failed(&bare, "pairing")
                    .then(away)
                    .flatten()
                {
                    Some(a) => search_at(a, away_wait)?,
                    None => return Err(home),
                }
            }
            r => r?,
        },
    }
    // Both reference clients wait a moment here: a PS4 does not take the request at once.
    std::thread::sleep(SEARCH_SETTLE);
    Ok(())
}

/// The search's wait through Tailscale.
const SEARCH_WAIT_TAILNET: Duration = Duration::from_secs(10);

/// Where pairing's TCP request goes: the console, or the router's way to it when away.
fn regist_addr(host: &str) -> Result<std::net::SocketAddr> {
    match ps4upload_core::route::dial(&crate::net::console_host(host), REGIST_PORT, false) {
        Some(a) => Ok(a),
        None => resolve(host, REGIST_PORT),
    }
}

/// After the search's answer, before the request (`SEARCH_REQUEST_SLEEP_MS` in regist.c).
const SEARCH_SETTLE: Duration = Duration::from_millis(100);
/// A search with no answer yet is sent again this often.
const SEARCH_RESEND_EVERY: Duration = Duration::from_secs(1);

/// What a search that got nothing back says: a plain "no answer within" instead of the raw
/// EAGAIN text.
fn search_silence(addr: std::net::SocketAddr, timeout: Duration, e: &std::io::Error) -> String {
    if crate::net::is_read_timeout(e) {
        format!(
            "no answer to the search on {addr} within {} s",
            timeout.as_secs().max(1)
        )
    } else {
        format!("no answer to the search on {addr}: {e}")
    }
}

/// One search at `addr`.
fn search_at(addr: std::net::SocketAddr, timeout: Duration) -> Result<()> {
    let socket = UdpSocket::bind(("0.0.0.0", REGIST_PORT))
        .or_else(|_| UdpSocket::bind("0.0.0.0:0"))
        .map_err(|e| anyhow!("binding a socket for the registration search: {e}"))?;
    // The first RES2 is the answer. Asked again every second, so one datagram lost on Wi-Fi does
    // not end the search.
    let deadline = std::time::Instant::now() + timeout;
    let mut buf = [0u8; 1024];
    let n = loop {
        socket
            .send_to(SEARCH, addr)
            .map_err(|e| anyhow!("sending the registration search to {addr}: {e}"))?;
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        socket.set_read_timeout(Some(
            left.min(SEARCH_RESEND_EVERY).max(Duration::from_millis(1)),
        ))?;
        match socket.recv_from(&mut buf) {
            Ok((n, _)) => break n,
            Err(e) if crate::net::is_read_timeout(&e) && std::time::Instant::now() < deadline => {
                continue
            }
            Err(e) => {
                return Err(NotAnswering {
                    detail: search_silence(addr, timeout, &e),
                }
                .into())
            }
        }
    };
    if !buf[..n].starts_with(SEARCH_ANSWER) {
        bail!(
            "unexpected answer to the registration search: {:?}",
            String::from_utf8_lossy(&buf[..n.min(32)])
        );
    }
    Ok(())
}

pub(crate) fn resolve(host: &str, port: u16) -> Result<std::net::SocketAddr> {
    let bare = crate::net::console_host(host);
    let addrs = (bare.as_str(), port)
        .to_socket_addrs()
        .map_err(|e| anyhow!("resolving {bare}: {e}"))?;
    crate::net::ipv4_first(addrs).ok_or_else(|| anyhow!("{bare} resolved to nothing"))
}

/// A raw HTTP reply, taken apart.
pub(crate) struct HttpReply {
    pub(crate) code: u16,
    /// Header names lower-cased, so lookups do not have to guess the case the console used.
    pub(crate) headers: Vec<(String, String)>,
    pub(crate) body: Vec<u8>,
}

/// Headers whose values a log line may show; any other header is named only (RP-Nonce and the
/// like are key material).
const LOGGABLE_HEADERS: &[&str] = &[
    "rp-application-reason",
    "rp-version",
    "server",
    "content-length",
    "connection",
    "content-type",
];

/// A console reply for a detailed-logs line: the status, the reason, the header names, and the
/// values of [`LOGGABLE_HEADERS`] only.
pub(crate) fn reply_for_log(reply: &HttpReply) -> String {
    let headers: Vec<String> = reply
        .headers
        .iter()
        .map(|(k, v)| {
            if LOGGABLE_HEADERS.contains(&k.as_str()) {
                format!("{k}={v}")
            } else {
                k.clone()
            }
        })
        .collect();
    format!(
        "HTTP {} [{}] body {} bytes",
        reply.code,
        headers.join(", "),
        reply.body.len()
    )
}

/// What to say when the console's answer isn't an HTTP reply. Only its size: the rest is not ours
/// to put in a log.
fn unreadable_reply(len: usize) -> String {
    let what = if len == 0 {
        "The PS4 closed the connection without answering".to_string()
    } else {
        format!("The PS4 sent a reply the app can't read ({len} bytes)")
    };
    format!(
        "{what}, before saying anything about the PIN. Close Remote Play on any other device and \
         try again"
    )
}

/// Split a raw HTTP response into its status code, headers and body.
pub(crate) fn split_http(raw: &[u8]) -> Result<HttpReply> {
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or_else(|| anyhow!("{}", unreadable_reply(raw.len())))?;
    let head = String::from_utf8_lossy(&raw[..split]);
    let body = raw[split + 4..].to_vec();

    let mut lines = head.lines();
    let status_line = lines.next().unwrap_or_default();
    let code: u16 = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|c| c.parse().ok())
        .ok_or_else(|| anyhow!("not an HTTP reply: {status_line:?}"))?;

    let headers = lines
        .filter_map(|l| {
            l.split_once(':')
                .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_string()))
        })
        .collect();
    Ok(HttpReply {
        code,
        headers,
        body,
    })
}

/// Turn the console's refusal code into something a person can act on.
fn reason_text(code: &str) -> &'static str {
    match code.to_ascii_lowercase().as_str() {
        "80108b09" => "the PIN was wrong or has expired",
        // UNCONFIRMED: the meaning of 80108b03 on a PS4 is taken from what a PS5 says with it.
        "80108b03" => {
            "Remote Play isn't ready on the PS4. The user you play as must be signed in to PSN on \
             the PS4, and Enable Remote Play must be on (Settings › Remote Play Connection \
             Settings)"
        }
        "80108b02" => "the console rejected the PSN account",
        "80108b10" => "Remote Play is already in use",
        "80108b15" => "Remote Play crashed on the console",
        "80108b11" => "the console wants a different Remote Play version",
        _ => "the console refused the registration",
    }
}

/// Sends the request on a new connection and reads what comes back until the console hangs up (a
/// reply followed by a console that doesn't hang up is still a reply). `half_close`: end our
/// sending side once it's sent.
fn exchange(
    addr: std::net::SocketAddr,
    req: &[u8],
    half_close: bool,
    wait: Duration,
) -> Result<Vec<u8>> {
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(10)).map_err(|e| {
        // Refused: nothing takes pairings on 9295 now, and trying again will not change
        // that. Anything else (a timeout, a reset) may pass on the next try.
        if e.kind() == std::io::ErrorKind::ConnectionRefused {
            anyhow::Error::new(NotAnswering {
                detail: format!("{addr} refused the connection: {e}"),
            })
        } else {
            anyhow!("connecting to {addr}: {e}")
        }
    })?;
    stream.set_read_timeout(Some(wait))?;
    stream.set_write_timeout(Some(Duration::from_secs(10)))?;
    stream
        .write_all(req)
        .map_err(|e| anyhow!("sending the registration request: {e}"))?;
    stream.flush().ok();
    if half_close {
        let _ = stream.shutdown(Shutdown::Write);
    }
    let mut raw = Vec::new();
    // The answer is a short HTTP reply; one past the cap is refused, never taken cut short.
    if let Err(e) = crate::net::read_to_end_capped_into(&mut stream, REGIST_REPLY_MAX, &mut raw) {
        if raw.is_empty() && crate::net::is_read_timeout(&e) {
            // Not "os error 11": nothing came back in time.
            return Err(anyhow!(
                "reading the console's reply: no answer from {addr} within {} s",
                wait.as_secs().max(1)
            ));
        }
        if raw.is_empty() || e.kind() == std::io::ErrorKind::InvalidData {
            return Err(anyhow!("reading the console's reply: {e}"));
        }
    }
    Ok(raw)
}

/// The HTTP head of a registration request for a body of `body_len` bytes.
fn request_head(version: RpVersion, body_len: usize) -> String {
    // The oldest protocol names no version here (regist.c).
    let named = match version {
        RpVersion::V8 => String::new(),
        v => format!("RP-Version: {}\r\n", v.as_str()),
    };
    format!(
        "POST {} HTTP/1.1\r\n\
         HOST: 10.0.2.15\r\n\
         User-Agent: remoteplay Windows\r\n\
         Connection: close\r\n\
         Content-Length: {body_len}\r\n\
         {named}\r\n",
        version.regist_path()
    )
}

/// Fail here rather than let the console reject an 8-byte field that is the wrong size, which it
/// reports only as a generic refusal.
fn account_id_ok(account_id_b64: &str) -> Result<()> {
    let decoded = base64::engine::general_purpose::STANDARD
        .decode(account_id_b64.trim())
        .map_err(|e| anyhow!("account id is not base64: {e}"))?;
    if decoded.len() != 8 {
        bail!("account id should decode to 8 bytes, got {}", decoded.len());
    }
    Ok(())
}

/// An online ID as the PS4 has them: 3 to 16 letters, digits, `-` and `_`. Anything else would
/// also end or add a line of the request.
fn online_id_ok(id: &str) -> bool {
    (3..=16).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Pairing this PS4 needs the user's online ID, and none (or no valid one) was given.
#[derive(Debug)]
pub struct NeedsOnlineId;

impl std::fmt::Display for NeedsOnlineId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(
            "a PS4 on firmware below 7.00 pairs with the user's online ID, and this user has none",
        )
    }
}

impl std::error::Error for NeedsOnlineId {}

/// Register with a console and come back with its keys.
///
/// The console must be awake with its Add Device screen showing the PIN; PINs expire, so this is
/// not something to retry much later.
pub fn register(host: &str, version: RpVersion, who: Who, pin: u32) -> Result<Registration> {
    if let Who::Account(id) = who {
        account_id_ok(id)?;
    }

    crate::clog!(
        Debug,
        "pairing",
        "rp_regist: {host}: searching for the console (SRC2)"
    );
    regist_search(host, Duration::from_secs(5))?;
    crate::clog!(
        Debug,
        "pairing",
        "rp_regist: {host}: it answered; sending the registration"
    );

    let mut nonce = [0u8; NONCE_LEN];
    getrandom_bytes(&mut nonce)?;
    let req_built = build_request_body(version, who, pin, &nonce);

    let addr = regist_addr(host)?;
    let mut req = request_head(version, req_built.body.len()).into_bytes();
    req.extend_from_slice(&req_built.body);

    // Keeping our side open until the console answers, as real clients do. One that gives
    // nothing back this way gets a half-close too, on a new connection with the same PIN.
    let raw = match exchange(addr, &req, false, Duration::from_secs(10)) {
        Ok(raw) if !raw.is_empty() => raw,
        Err(e) if e.downcast_ref::<NotAnswering>().is_some() => return Err(e),
        _ => exchange(addr, &req, true, Duration::from_secs(30))?,
    };

    let reply = split_http(&raw)?;
    crate::clog!(
        Debug,
        "pairing",
        "rp_regist: {host}: the console answered HTTP {} ({} bytes)",
        reply.code,
        reply.body.len()
    );
    if reply.code >= 300 {
        // Sony's reason code says what actually went wrong; without it the status alone is
        // nearly useless for diagnosis, so fall back to echoing the header names rather than
        // inventing a cause.
        let reason = match reply
            .headers
            .iter()
            .find(|(k, _)| k == "rp-application-reason")
        {
            Some((_, v)) => format!("{} (reason {v})", reason_text(v)),
            None => format!(
                "the console refused the registration and gave no reason. It answered with: {}",
                reply_for_log(&reply)
            ),
        };
        crate::clog!(
            Info,
            "pairing",
            "rp_regist: {host}: registration refused (HTTP {}): {reason}",
            reply.code
        );
        bail!("registration failed (HTTP {}): {reason}", reply.code);
    }
    if reply.body.is_empty() {
        bail!("the console accepted the request but sent nothing back");
    }

    let mut plain = reply.body;
    Aes128CfbDec::new(&req_built.seed.into(), &req_built.iv.into()).decrypt(&mut plain);
    parse_registration(&plain)
}

/// Read the decrypted reply.
pub fn parse_registration(plain: &[u8]) -> Result<Registration> {
    let text = String::from_utf8_lossy(plain);
    let mut out = Registration::default();
    for line in text.split("\r\n") {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim().to_string();
        match key.trim() {
            "PS4-RegistKey" => out.regist_key = value,
            "RP-Key" => out.rp_key = value,
            "PS4-Mac" => out.mac = value,
            "PS4-Nickname" => out.nickname = value,
            _ => {}
        }
    }
    if out.regist_key.is_empty() {
        // Decryption produces plausible-looking garbage when the PIN is wrong, so say that
        // rather than "missing field".
        bail!(
            "no regist key in the console's reply: usually a wrong or expired PIN \
             (the reply did not decrypt to anything readable)"
        );
    }
    // Both reference clients refuse a reply without a 16-byte RP-Key: a session cannot start
    // without one.
    if parse_hex(&out.rp_key).is_none_or(|k| k.len() != 16) {
        bail!(
            "the console's reply has no usable RP-Key ({} chars)",
            out.rp_key.len()
        );
    }
    Ok(out)
}

/// Fill `buf` with randomness from the operating system.
fn getrandom_bytes(buf: &mut [u8]) -> Result<()> {
    getrandom::fill(buf).map_err(|e| anyhow!("reading OS randomness: {e}"))
}

/// What a successful pairing leaves us with: what the engine stores for this console.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Credentials {
    /// The 16-byte regist key as 32 hex characters (NUL-padded, see [`pad_session_key_hex`]).
    pub regist_key: String,
    /// The 16-byte RP-Key as 32 hex characters.
    pub rp_key: String,
    /// The console's MAC as it reported it (hex, no separators).
    pub mac: String,
    /// The console's name as it reported it.
    pub nickname: String,
}

impl Credentials {
    /// The `user-credential` a DDP WAKEUP carries (decimal), from the regist key.
    pub fn wake_credential(&self) -> Result<String> {
        credential_from_regist_key(&self.regist_key).map(|c| c.to_string())
    }
}

/// A PIN as the user typed it from the PS4's Add Device screen: eight digits, spaces and dashes
/// allowed between them.
pub fn parse_manual_pin(raw: &str) -> Result<u32> {
    let digits: String = raw
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .collect();
    if digits.len() != 8 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        bail!(
            "the PIN is the 8 digits the PS4 shows under Settings › Remote Play Connection \
             Settings › Add Device"
        );
    }
    digits
        .parse()
        .map_err(|_| anyhow!("the PIN is not a number"))
}

/// Tries at pairing with the PIN, and the wait between them. A console may reset the connection
/// on the first try and accept the same PIN on the next (seen on a PS5); the PIN stays valid
/// while the console shows it.
const PIN_TRIES: u32 = 3;
const PIN_RETRY_WAIT: Duration = Duration::from_secs(2);

/// The registration failed on the way, not because the console said no: worth another try. A
/// refusal (a wrong or expired PIN, "registration failed (HTTP …)") is never retried.
fn is_transport_failure(e: &anyhow::Error) -> bool {
    let m = e.to_string();
    !m.starts_with("registration failed")
        && (m.starts_with("connecting to")
            || m.starts_with("sending the registration request")
            || m.starts_with("reading the console's reply")
            || m.starts_with("The PS4 closed the connection"))
}

/// `attempt` up to `tries` times while it fails on the way, `wait` apart. The last failure is
/// said plainly: the same PIN still works, so pressing Pair again is the next step.
fn with_retries<T>(
    tries: u32,
    wait: Duration,
    mut attempt: impl FnMut() -> Result<T>,
) -> Result<T> {
    let mut n = 0;
    loop {
        n += 1;
        match attempt() {
            Ok(v) => return Ok(v),
            Err(e) if is_transport_failure(&e) && n < tries => {
                crate::clog!(
                    Info,
                    "pairing",
                    "rp_regist: pairing try {n} failed on the way ({e}); trying again"
                );
                std::thread::sleep(wait);
            }
            Err(e) if is_transport_failure(&e) => {
                bail!(
                    "the PS4 dropped the pairing connection {n} times ({e}). Press Pair again: the \
                     same PIN works while the PS4 still shows it"
                )
            }
            Err(e) => return Err(e),
        }
    }
}

/// Pair with the PIN the PS4 shows (Settings › Remote Play Connection Settings › Add Device).
/// `account_id_b64` is the PSN account id of the user the console pairs (the base64 of its 8
/// bytes); `online_id` the same user's, which only a PS4 below 7.00 is paired with.
pub fn pair_with_pin(
    host: &str,
    version: RpVersion,
    account_id_b64: &str,
    online_id: Option<&str>,
    pin: &str,
) -> Result<Credentials> {
    let pin = parse_manual_pin(pin)?;
    let who = if version.pairs_by_online_id() {
        match online_id.map(str::trim).filter(|id| online_id_ok(id)) {
            Some(id) => Who::OnlineId(id),
            None => return Err(NeedsOnlineId.into()),
        }
    } else if account_id_b64.trim().is_empty() {
        bail!("pairing with the PS4's PIN needs the account ID of the user on the console");
    } else {
        Who::Account(account_id_b64.trim())
    };
    crate::clog!(
        Debug,
        "pairing",
        "rp_regist: {host}: pairing with the PIN the PS4 shows (Remote Play {})",
        version.as_str()
    );
    let reg = with_retries(PIN_TRIES, PIN_RETRY_WAIT, || {
        register(host, version, who, pin)
    })
    .inspect_err(|e| {
        crate::clog!(
            Info,
            "pairing",
            "rp_regist: {host}: pairing with a PIN failed: {e:#}"
        )
    })?;
    // Checked here so a stored pairing can always wake the console.
    credential_from_regist_key(&reg.regist_key)?;
    Ok(Credentials {
        regist_key: pad_session_key_hex(&reg.regist_key),
        rp_key: pad_session_key_hex(&reg.rp_key),
        mac: reg.mac,
        nickname: reg.nickname,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    /// The PS4 regist seed. Expected bytes from the ISC source's test suite ("works for PS4",
    /// generateSeed) and the AGPL source's (test/rpcrypt.c `test_bright_regist_ps4`): the same vector.
    #[test]
    fn seed_matches_the_reference_implementations() {
        assert_eq!(
            generate_seed(78703893, 0x1e),
            [
                0xed, 0xfc, 0x1d, 0xc5, 0xa2, 0xfe, 0x2d, 0x7f, 0x09, 0x19, 0x85, 0x75, 0x33, 0x6c,
                0x13, 0x16,
            ]
        );
    }

    /// The PS4_10 IV. Expected bytes from the ISC source's test suite ("works for PS4", generateIv
    /// with RemotePlayVersion.PS4_10) and the AGPL source's (`test_iv_regist_ps4`): the reason the HMAC
    /// key is pinned.
    #[test]
    fn iv_matches_the_reference_implementations() {
        let nonce = [
            0x3e, 0x7e, 0x7a, 0x82, 0x59, 0x73, 0xad, 0xab, 0x2f, 0x69, 0x43, 0x46, 0xbd, 0x44,
            0xda, 0xb5,
        ];
        assert_eq!(
            generate_iv(RpVersion::V10, &nonce, 0),
            [
                0xac, 0x48, 0x99, 0x77, 0xf9, 0x2a, 0xc5, 0x5b, 0xb9, 0x09, 0x3c, 0x33, 0xb6, 0x11,
                0x3c, 0x46,
            ]
        );
    }

    /// A whole PS4_10 request body. Expected bytes from the AGPL source's own `rpcrypt.c`, compiled
    /// unchanged and driven the way `regist_request_payload_format` drives it for
    /// `TARGET_PS4_10` (the AGPL source's test nonce and PIN, the ISC source's test account id). No
    /// upstream test covers the PS4_10 body or the PS4 aeropause.
    #[test]
    fn the_request_body_matches_the_c_source() {
        let nonce = [
            0x13, 0x37, 0xde, 0xad, 0xbe, 0xef, 0xc0, 0xff, 0xee, 0x42, 0x63, 0x68, 0x69, 0x61,
            0x6b, 0x69,
        ];
        let built = build_request_body(
            RpVersion::V10,
            Who::Account("AAAAAAAAAEI="),
            13374201,
            &nonce,
        );
        let aeropause = [
            0x75, 0x06, 0x4b, 0x81, 0x5c, 0x8d, 0xb1, 0xe9, 0x79, 0x99, 0xfe, 0x46, 0x37, 0xe3,
            0x59, 0x69,
        ];
        assert_eq!(
            generate_aeropause(&nonce, &[b'A'; PADDING_BYTES]),
            aeropause
        );
        assert_eq!(
            built.seed,
            [
                0xce, 0xbc, 0xb6, 0x40, 0x08, 0x07, 0x76, 0x04, 0x7b, 0x85, 0xe8, 0x5b, 0xf3, 0x20,
                0x86, 0x9a,
            ]
        );
        assert_eq!(
            built.iv,
            [
                0xaa, 0xa8, 0xc0, 0x07, 0x0e, 0xa8, 0x97, 0xcc, 0xc6, 0x89, 0x67, 0x2e, 0xae, 0x04,
                0x34, 0x94,
            ]
        );
        let mut want = vec![b'A'; PADDING_BYTES];
        want[0xc7..0xc7 + 8].copy_from_slice(&aeropause[8..]);
        want[0x191..0x191 + 8].copy_from_slice(&aeropause[..8]);
        want.extend(hex(
            "8be2043148e1d6673cf159824db7ab8920d9eecf57b7ed6aa05f8b6d7c3197a6337cf30a185833e3\
             cbbb9d696aefe08d6b4cca0fe4a2fddc7ea9e2801eb5ad497b8a1aa325f436dde658253937e04145\
             cb3f680c508778131cefec384136e84d5b8488bb230e02128d3fd0",
        ));
        assert_eq!(built.body.len(), 587);
        assert_eq!(built.body, want);
    }

    fn hex(s: &str) -> Vec<u8> {
        let s: String = s.split_whitespace().collect();
        parse_hex(&s).unwrap()
    }

    #[test]
    fn the_request_names_the_ps4_path_and_version() {
        let h = request_head(RpVersion::V10, 587);
        assert!(
            h.starts_with("POST /sie/ps4/rp/sess/rgst HTTP/1.1\r\n"),
            "{h}"
        );
        assert!(h.contains("RP-Version: 10.0\r\n"), "{h}");
        assert!(h.contains("Content-Length: 587\r\n"), "{h}");
        assert!(h.ends_with("\r\n\r\n"));
    }

    /// Before 8.0: another path, and the oldest names no version.
    #[test]
    fn an_older_ps4_is_asked_on_its_own_path() {
        let nine = request_head(RpVersion::V9, 587);
        assert!(
            nine.starts_with("POST /sce/rp/regist HTTP/1.1\r\n"),
            "{nine}"
        );
        assert!(nine.ends_with("RP-Version: 9.0\r\n\r\n"), "{nine}");
        let eight = request_head(RpVersion::V8, 587);
        assert!(eight.starts_with("POST /sce/rp/regist HTTP/1.1\r\n"));
        assert!(eight.ends_with("Content-Length: 587\r\n\r\n"), "{eight}");
    }

    /// The console's side of a pre-8.0 body: it reads the nonce back out of the preface, and the
    /// record with the PIN it shows.
    #[test]
    fn an_older_ps4_can_read_its_request() {
        let nonce: [u8; 16] = std::array::from_fn(|i| (i * 13 + 5) as u8);
        for (version, who, want) in [
            (
                RpVersion::V9,
                Who::Account("iHdmVUQzIhE="),
                "Client-Type: Windows\r\nNp-AccountId: iHdmVUQzIhE=\r\n",
            ),
            (
                RpVersion::V8,
                Who::OnlineId("Player_1"),
                "Client-Type: Windows\r\nNp-Online-Id: Player_1\r\n",
            ),
        ] {
            let pin = 13_374_201;
            let body = build_request_body(version, who, pin, &nonce).body;
            let sent: [u8; 16] = std::array::from_fn(|i| {
                (body[AEROPAUSE_AT_PRE10 + i] ^ ECHO_B[i])
                    .wrapping_add(AEROPAUSE_ADD)
                    .wrapping_add(i as u8)
            });
            assert_eq!(sent, nonce);
            assert!(body[..AEROPAUSE_AT_PRE10].iter().all(|b| *b == b'A'));
            let mut key = REGIST_KEY_PRE10;
            for (k, p) in key.iter_mut().zip(pin.to_be_bytes()) {
                *k ^= p;
            }
            let iv = generate_iv(version, &sent, 0);
            let mut record = body[PADDING_BYTES..].to_vec();
            Aes128CfbDec::new(&key.into(), &iv.into()).decrypt(&mut record);
            assert_eq!(String::from_utf8(record).unwrap(), want);
        }
    }

    /// Below 7.00 the user is named by online ID: a missing or impossible one is said, not sent.
    #[test]
    fn the_oldest_ps4_needs_an_online_id() {
        for id in [
            None,
            Some(""),
            Some("ab"),
            Some("a\r\nX: y"),
            Some("name with space"),
        ] {
            let e = pair_with_pin(
                "no-such-host.invalid",
                RpVersion::V8,
                "AAAAAAAAAAE=",
                id,
                "12345678",
            )
            .unwrap_err();
            assert!(e.is::<NeedsOnlineId>(), "{id:?}: {e:#}");
        }
        assert!(online_id_ok("Player_1") && online_id_ok("a-b"));
    }

    #[test]
    fn a_search_nobody_answers_says_no_answer_not_os_error_11() {
        let quiet = UdpSocket::bind("127.0.0.1:0").unwrap();
        let addr = quiet.local_addr().unwrap();
        let e = search_at(addr, Duration::from_millis(300)).unwrap_err();
        let m = format!("{e:#}");
        assert!(e.downcast_ref::<NotAnswering>().is_some(), "{m}");
        assert!(m.contains("no answer to the search"), "{m}");
        assert!(!m.contains("os error"), "{m}");
        assert!(m.contains("Add Device"), "{m}");
    }

    /// One SRC2 (or its answer) lost: the search is sent again every second within its wait.
    #[test]
    fn a_lost_search_is_sent_again_within_the_wait() {
        let console = UdpSocket::bind("127.0.0.1:0").unwrap();
        let addr = console.local_addr().unwrap();
        let t = std::thread::spawn(move || {
            let mut b = [0u8; 64];
            // The first one is "lost": never answered.
            let (n, _) = console.recv_from(&mut b).unwrap();
            assert_eq!(&b[..n], b"SRC2");
            let (n, from) = console.recv_from(&mut b).unwrap();
            assert_eq!(&b[..n], b"SRC2");
            console.send_to(b"RES2", from).unwrap();
        });
        let t0 = std::time::Instant::now();
        search_at(addr, Duration::from_secs(5)).expect("the second search is answered");
        assert!(t0.elapsed() < Duration::from_secs(3), "{:?}", t0.elapsed());
        t.join().unwrap();
    }

    #[test]
    fn os_randomness_fills_the_buffer_on_this_platform() {
        let mut a = [0u8; 16];
        let mut b = [0u8; 16];
        getrandom_bytes(&mut a).expect("OS randomness must be available");
        getrandom_bytes(&mut b).expect("OS randomness must be available");
        assert_ne!(a, [0u8; 16], "a zero nonce means nothing was written");
        assert_ne!(a, b, "two nonces must differ");
    }

    #[test]
    fn session_keys_are_padded_to_sixteen_bytes() {
        assert_eq!(
            pad_session_key_hex("6131623263336434"),
            "61316232633364340000000000000000"
        );
        // An RP-Key is already 16 bytes and must pass through untouched.
        let rp = "00112233445566778899aabbccddeeff";
        assert_eq!(pad_session_key_hex(rp), rp);
        assert_eq!(pad_session_key_hex(""), "");
        assert_eq!(pad_session_key_hex("not hex"), "not hex");
        // The padded output is exactly what the session parser accepts.
        assert!(crate::rp_session::SessionCreds::from_hex(
            &pad_session_key_hex("6131623263336434"),
            rp
        )
        .is_ok());
    }

    #[test]
    fn the_pin_only_perturbs_the_last_four_bytes() {
        let a = generate_seed(0, 1);
        let b = generate_seed(12345678, 1);
        assert_eq!(a[..0xc], b[..0xc]);
        assert_ne!(a[0xc..], b[0xc..]);
    }

    #[test]
    fn credential_derivation_survives_the_round_trip() {
        // "1a2b3c4d" as ASCII, hex-encoded, is what the console sends.
        let hex: String = "1a2b3c4d".bytes().map(|b| format!("{b:02x}")).collect();
        assert_eq!(credential_from_regist_key(&hex).unwrap(), 0x1a2b3c4d);
        let c = Credentials {
            regist_key: pad_session_key_hex(&hex),
            ..Default::default()
        };
        assert_eq!(c.wake_credential().unwrap(), 0x1a2b3c4du64.to_string());
    }

    #[test]
    fn credential_derivation_refuses_rubbish_rather_than_guessing() {
        assert!(credential_from_regist_key("").is_err());
        assert!(credential_from_regist_key("zz").is_err());
        // Valid hex, but the bytes are not hex *text*.
        assert!(credential_from_regist_key("ffffffff").is_err());
        assert!(credential_from_regist_key("a€bc").is_err());
        assert!(credential_from_regist_key("+31+32").is_err());
        // Never the key itself in the message.
        let hex: String = "SECRETZZ".bytes().map(|b| format!("{b:02x}")).collect();
        let e = format!("{:#}", credential_from_regist_key(&hex).unwrap_err());
        assert!(!e.contains("SECRETZZ"), "{e}");
    }

    #[test]
    fn a_record_decrypts_back_to_itself() {
        // The console uses the same key and IV in both directions, so a round trip here is the
        // same operation the reply goes through.
        let mut nonce = [0u8; NONCE_LEN];
        getrandom_bytes(&mut nonce).unwrap();
        let built = build_request_body(
            RpVersion::V10,
            Who::Account("iHdmVUQzIhE="),
            99887766,
            &nonce,
        );
        let mut plain = built.body[PADDING_BYTES..].to_vec();
        Aes128CfbDec::new(&built.seed.into(), &built.iv.into()).decrypt(&mut plain);
        let text = String::from_utf8_lossy(&plain);
        assert!(text.contains("Np-AccountId: iHdmVUQzIhE="));
        assert!(text.contains(CLIENT_TYPE));
    }

    #[test]
    fn reads_a_ps4_registration_reply() {
        let reply = "AP-Ssid: x\r\nPS4-RegistKey: 3161326233633464\r\n\
                     RP-Key: 00112233445566778899aabbccddeeff\r\n\
                     PS4-Mac: 5C843CA8AE72\r\nPS4-Nickname: PS4-123\r\nRP-KeyType: 1\r\n";
        let r = parse_registration(reply.as_bytes()).unwrap();
        assert_eq!(r.regist_key, "3161326233633464");
        assert_eq!(r.rp_key, "00112233445566778899aabbccddeeff");
        assert_eq!(r.mac, "5C843CA8AE72");
        assert_eq!(r.nickname, "PS4-123");
        assert_eq!(
            credential_from_regist_key(&r.regist_key).unwrap(),
            0x1a2b3c4d
        );
        // A PS5's header names are not a PS4's.
        assert!(parse_registration(b"PS5-RegistKey: 3161326233633464\r\n").is_err());
    }

    #[test]
    fn a_reply_without_a_key_is_an_error_not_an_empty_registration() {
        assert!(parse_registration(b"PS4-Nickname: PS4\r\n").is_err());
        assert!(parse_registration(&[0xff; 64]).is_err());
        // A regist key but no usable RP-Key.
        assert!(parse_registration(b"PS4-RegistKey: 31\r\nRP-Key: 0011\r\n").is_err());
    }

    #[test]
    fn http_splitting_finds_the_status_and_body() {
        let raw = b"HTTP/1.1 200 OK\r\nRP-Version: 10.0\r\nContent-Length: 3\r\n\r\nabc";
        let r = split_http(raw).unwrap();
        assert_eq!(r.code, 200);
        assert_eq!(r.body, b"abc");
        assert!(r
            .headers
            .iter()
            .any(|(k, v)| k == "rp-version" && v == "10.0"));
    }

    #[test]
    fn a_reply_that_is_not_http_gets_a_plain_error_with_only_its_size() {
        let none = split_http(b"").err().unwrap().to_string();
        assert!(none.contains("without answering"), "{none}");
        let junk = split_http(b"secret-looking bytes")
            .err()
            .unwrap()
            .to_string();
        assert!(junk.contains("20 bytes"), "{junk}");
        assert!(!junk.contains("secret"), "{junk}");
    }

    #[test]
    fn refusal_codes_become_something_actionable() {
        assert!(reason_text("80108b09").contains("PIN"));
        assert!(reason_text("80108B09").contains("PIN"));
        assert!(reason_text("deadbeef").contains("refused"));
    }

    /// A console that waits for the sender to finish before it answers still gets an answer read,
    /// and a reply is read while our side stays open.
    #[test]
    fn a_reply_is_read_with_our_side_open_and_a_half_close_still_works() {
        use std::net::TcpListener;
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        let t = std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            let mut b = [0u8; 16];
            let _ = s.read(&mut b).unwrap();
            s.write_all(b"HTTP/1.1 403 x\r\n\r\n").unwrap();
            drop(s);
            let (mut s, _) = l.accept().unwrap();
            let mut all = Vec::new();
            s.read_to_end(&mut all).unwrap();
            s.write_all(b"HTTP/1.1 200 x\r\n\r\n").unwrap();
        });
        let quick = Duration::from_secs(5);
        let first = exchange(addr, b"hello", false, quick).unwrap();
        assert!(first.starts_with(b"HTTP/1.1 403"));
        let second = exchange(addr, b"hello", true, quick).unwrap();
        assert!(second.starts_with(b"HTTP/1.1 200"));
        t.join().unwrap();
    }

    #[test]
    fn a_dropped_connection_is_tried_again_and_a_refusal_is_not() {
        use std::cell::Cell;
        let quick = Duration::from_millis(0);
        let n = Cell::new(0);
        let r = with_retries(3, quick, || {
            n.set(n.get() + 1);
            if n.get() == 1 {
                bail!("reading the console's reply: connection reset by peer")
            }
            Ok(7)
        });
        assert_eq!((r.unwrap(), n.get()), (7, 2));
        let n = Cell::new(0);
        let r: Result<()> = with_retries(3, quick, || {
            n.set(n.get() + 1);
            bail!("registration failed (HTTP 403): the PIN is wrong (reason 80108b09)")
        });
        assert_eq!(n.get(), 1);
        assert!(r.is_err());
        let n = Cell::new(0);
        let r: Result<()> = with_retries(3, quick, || {
            n.set(n.get() + 1);
            bail!("connecting to 192.0.2.1:9295: connection timed out")
        });
        assert_eq!(n.get(), 3);
        let m = r.unwrap_err().to_string();
        assert!(
            m.contains("3 times") && m.contains("Press Pair again"),
            "{m}"
        );
    }

    #[test]
    fn the_pin_is_eight_digits_as_the_ps4_shows_them() {
        assert_eq!(parse_manual_pin("12345678").unwrap(), 12345678);
        assert_eq!(parse_manual_pin(" 1234 5678 ").unwrap(), 12345678);
        assert_eq!(parse_manual_pin("0123-4567").unwrap(), 1234567);
        for bad in ["1234567", "123456789", "1234abcd", ""] {
            let e = parse_manual_pin(bad).unwrap_err().to_string();
            assert!(e.contains("Add Device"), "{bad}: {e}");
        }
    }

    #[test]
    fn a_manual_pin_needs_an_account_and_is_checked_before_any_network() {
        // Both fail before a socket opens (the host would not resolve).
        let v10 = |account: &str, pin: &str| {
            pair_with_pin("no-such-host.invalid", RpVersion::V10, account, None, pin)
        };
        let e = v10("AAAAAAAAAAE=", "123").unwrap_err();
        assert!(e.to_string().contains("8 digits"), "{e}");
        let e = v10(" ", "12345678").unwrap_err();
        assert!(e.to_string().contains("account ID"), "{e}");
        let e = v10("AAAA", "12345678").unwrap_err();
        assert!(e.to_string().contains("8 bytes"), "{e}");
    }
}
