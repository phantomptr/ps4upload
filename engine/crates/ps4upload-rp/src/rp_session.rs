// Portions ported from playactor, Copyright (c) Daniel Leong, under the ISC license
// (LICENSES/playactor-ISC.txt); the rest of this file is part of ps4upload (GPL-3.0).
//! Remote Play session start: the pieces a stream's control connection is built from.
//!
//! Ported from the ISC-licensed code named in the header, by way of ps5upload-core's
//! `rp_session.rs`, with the PS4 ("PS4_10") formulas checked against the AGPL source's
//! `lib/src/rpcrypt.c` and `lib/src/session.c`. Two stages, both on TCP 9295:
//!
//! * **session-init**: a plain, unencrypted `GET /sie/ps4/rp/sess/init` carrying the
//!   registration key in hex. The console replies with an `RP-Nonce`. This reserves the
//!   console's one Remote Play slot (see `rp_stream::guard`).
//! * **ctrl** (`rp_stream`): `GET /sie/ps4/rp/sess/ctrl`, whose `RP-Auth` / `RP-Did` /
//!   `RP-OSType` / `RP-StartBitrate` headers are AES-128-CFB encrypted with a key derived from
//!   that nonce and the console's **RP-Key** ("morning").
//!
//! ps5upload's Wake & sign in (a ctrl session without a stream, to sign the user in after a
//! wake) is not ported: nothing here uses it yet.

use std::io::{Read, Write};
use std::net::{Shutdown, TcpStream};
use std::time::Duration;

use aes::cipher::KeyIvInit;
use anyhow::{anyhow, bail, Context, Result};
use base64::Engine as _;
use sha2::{Digest, Sha256};

use crate::rp_regist::{generate_iv, resolve, split_http};
use crate::rp_regist_keys::{PS4_AUTH_NONCE_KEY, PS4_AUTH_SEED_KEY};

type Aes128CfbEnc = cfb_mode::Encryptor<aes::Aes128>;
type Aes128CfbDec = cfb_mode::Decryptor<aes::Aes128>;

/// Session init closed with no reply: the console does this while its Remote Play is in use, by
/// another device or by a session that ended moments ago and is still being let go.
pub const SESSION_INIT_CLOSED: &str = "the PS4 closed the session start without answering: \
     its Remote Play is still in use, by another device or by a session that just ended";

/// Session and ctrl share the registration port.
pub(crate) const SESSION_PORT: u16 = 9295;
pub(crate) const KEY_SIZE: usize = 16;
use crate::rp_regist::ECHO_B;
use crate::rp_version::RpVersion;
/// `echo_a` in rpcrypt.c, `ECHO_A` in legacy.ts: the pre-8.0 ambassador.
const ECHO_A: [u8; KEY_SIZE] = [
    0x01, 0x49, 0x87, 0x9b, 0x65, 0x39, 0x8b, 0x39, 0x4b, 0x3a, 0x8d, 0x48, 0xc3, 0x0a, 0xef, 0x51,
];
/// The most of a session start reply that is read: it is a few hundred bytes of headers.
const RP_REPLY_MAX: usize = 64 * 1024;

/// The two secrets a pairing produces, both needed to open a session.
#[derive(Clone)]
pub struct SessionCreds {
    /// The 16-byte registration key (the wake credential derives from this).
    pub regist_key: [u8; KEY_SIZE],
    /// The 16-byte RP-Key: "morning" in the protocol.
    pub morning: [u8; KEY_SIZE],
}

// Never print the keys, not even in a debug dump.
impl std::fmt::Debug for SessionCreds {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SessionCreds(<redacted>)")
    }
}

impl SessionCreds {
    /// Build from hex strings, as the keys are stored ([`crate::Credentials`]).
    pub fn from_hex(regist_key_hex: &str, morning_hex: &str) -> Result<Self> {
        Ok(Self {
            regist_key: hex16(regist_key_hex).context("regist_key")?,
            morning: hex16(morning_hex).context("morning/rp_key")?,
        })
    }
}

fn hex16(s: &str) -> Result<[u8; KEY_SIZE]> {
    let s = s.trim();
    if s.len() != KEY_SIZE * 2 {
        bail!("expected {} hex chars, got {}", KEY_SIZE * 2, s.len());
    }
    // Before slicing: a non-ASCII character put a two-byte slice inside it, and the parse
    // panicked instead of refusing it.
    if !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        bail!("not hex");
    }
    let mut out = [0u8; KEY_SIZE];
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).map_err(|_| anyhow!("not hex"))?;
    }
    Ok(out)
}

/// The "ambassador", with the protocol whose IV key goes with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ambassador {
    pub(crate) version: RpVersion,
    pub(crate) bytes: [u8; KEY_SIZE],
}

/// The "ambassador": the nonce transformed so it can key the IV.
///
/// PS4 form (rpcrypt.c `bright_ambassador`, the ISC source's `transformServerNonceForAuth`): each byte
/// has 0x36 and its index added, then is XORed with a table entry chosen by the nonce's first
/// byte. Before 8.0 (`bright_ambassador_ps4_pre10`): `(nonce[i] - i - 0x27) ^ echo_a[i]`.
pub(crate) fn ambassador(version: RpVersion, nonce: &[u8; KEY_SIZE]) -> Ambassador {
    let mut out = [0u8; KEY_SIZE];
    if version.pre10() {
        for (i, o) in out.iter_mut().enumerate() {
            *o = nonce[i].wrapping_sub(i as u8).wrapping_sub(0x27) ^ ECHO_A[i];
        }
        return Ambassador {
            version,
            bytes: out,
        };
    }
    let off = (nonce[0] >> 3) as usize * 0x70;
    for (i, o) in out.iter_mut().enumerate() {
        let v = nonce[i].wrapping_add(0x36).wrapping_add(i as u8);
        *o = v ^ PS4_AUTH_NONCE_KEY[off + i];
    }
    Ambassador {
        version,
        bytes: out,
    }
}

/// The "bright": the AES key for the ctrl cipher, mixed from the RP-Key, the nonce, and a second
/// table chosen by the nonce's byte 7.
///
/// PS4 form (rpcrypt.c `bright_ambassador`, the ISC source's `generateAuthSeed`):
/// `((key[i] ^ morning[i]) + 0x21 + i) ^ nonce[i]`. Before 8.0:
/// `(morning[i] - i + 0x34) ^ echo_b[i] ^ nonce[i]`.
pub(crate) fn bright(
    version: RpVersion,
    nonce: &[u8; KEY_SIZE],
    morning: &[u8; KEY_SIZE],
) -> [u8; KEY_SIZE] {
    let mut out = [0u8; KEY_SIZE];
    if version.pre10() {
        for (i, o) in out.iter_mut().enumerate() {
            let v = morning[i].wrapping_sub(i as u8).wrapping_add(0x34);
            *o = v ^ ECHO_B[i] ^ nonce[i];
        }
        return out;
    }
    let off = (nonce[7] >> 3) as usize * 0x70;
    for (i, o) in out.iter_mut().enumerate() {
        let v = (PS4_AUTH_SEED_KEY[off + i] ^ morning[i])
            .wrapping_add(0x21)
            .wrapping_add(i as u8);
        *o = v ^ nonce[i];
    }
    out
}

/// One field of the ctrl request: AES-128-CFB with the bright key and an IV derived from the
/// ambassador and this field's counter. Each field uses the next counter, so the console can
/// reproduce each IV in turn.
pub(crate) fn auth_encrypt(
    bright: &[u8; 16],
    ambassador: &Ambassador,
    counter: u64,
    data: &[u8],
) -> Vec<u8> {
    let iv = generate_iv(ambassador.version, &ambassador.bytes, counter);
    let mut buf = data.to_vec();
    Aes128CfbEnc::new(bright.into(), &iv.into()).encrypt(&mut buf);
    buf
}

/// Decrypt a received ctrl payload. The console encrypts with the same key and IV scheme as our
/// request fields, on its own counter.
pub(crate) fn auth_decrypt(
    bright: &[u8; 16],
    ambassador: &Ambassador,
    counter: u64,
    data: &[u8],
) -> Vec<u8> {
    let iv = generate_iv(ambassador.version, &ambassador.bytes, counter);
    let mut buf = data.to_vec();
    Aes128CfbDec::new(bright.into(), &iv.into()).decrypt(&mut buf);
    buf
}

pub(crate) fn b64(data: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(data)
}

/// A 32-byte device id: a fixed prefix and suffix around 16 bytes (session.c's `did_prefix` and
/// `did_suffix`). The console does not check the middle; the shape is what matters.
pub(crate) fn make_did(regist_key: &[u8; KEY_SIZE]) -> [u8; 32] {
    let mut did = [0u8; 32];
    did[..10].copy_from_slice(&[0x00, 0x18, 0x00, 0x00, 0x00, 0x07, 0x00, 0x40, 0x00, 0x80]);
    // The middle 16 bytes identify THIS client to the console, and they are kept stable: a real
    // Remote Play client has one device id for the life of its registration (ps5upload measured
    // a PS5 refusing a "new" device as in use after it reserved its slot for the old one).
    // Deriving them from the registration key gives one id per console with nothing to keep.
    let digest = Sha256::digest(regist_key);
    did[10..26].copy_from_slice(&digest[..16]);
    // did[26..32] stays zero: the suffix.
    did
}

/// How long the console has to answer a session init.
const SESSION_INIT_WAIT: Duration = Duration::from_secs(10);
/// The same through Tailscale.
const SESSION_INIT_WAIT_TAILNET: Duration = Duration::from_secs(25);

/// A session init whose reply did not come: said in plain words, not "os error 11".
fn session_init_silence(e: &std::io::Error, wait: Duration) -> anyhow::Error {
    if !crate::net::is_read_timeout(e) {
        return anyhow!("reading session init reply: {e}");
    }
    anyhow!(
        "the PS4 did not answer the Remote Play request within {} s",
        wait.as_secs().max(1)
    )
}

/// A session init answered slower than this is logged at info: the console had work to do first.
const SESSION_INIT_SLOW: Duration = Duration::from_millis(500);

/// The session init request (session.c's `session_request_fmt` with the path of its protocol).
fn session_init_request(host: &str, version: RpVersion, regist_key: &[u8; KEY_SIZE]) -> String {
    // Registration keys are hex-encoded over their significant bytes: the field is NUL-padded
    // and the console wants only the text before the pad.
    let end = regist_key.iter().position(|b| *b == 0).unwrap_or(KEY_SIZE);
    let regist_key_hex: String = regist_key[..end]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    format!(
        "GET {} HTTP/1.1\r\n\
         Host: {host}:{SESSION_PORT}\r\n\
         User-Agent: remoteplay Windows\r\n\
         Connection: close\r\n\
         Content-Length: 0\r\n\
         RP-Registkey: {regist_key_hex}\r\n\
         Rp-Version: {}\r\n\r\n",
        version.init_path(),
        version.as_str()
    )
}

/// TCP 9295 on the console, or the engine's Tailscale way to it when away (core's route.rs).
pub(crate) fn session_addr(host: &str) -> Result<std::net::SocketAddr> {
    match ps4upload_core::route::dial(&crate::net::console_host(host), SESSION_PORT, false) {
        Some(a) => Ok(a),
        None => resolve(host, SESSION_PORT),
    }
}

/// What the console answered the session request with: its nonce, and the protocol it was asked in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Nonce {
    pub version: RpVersion,
    pub bytes: [u8; KEY_SIZE],
}

/// Stage 1: the unencrypted session request. Returns the 16-byte nonce.
pub(crate) fn session_init(host: &str, regist_key: &[u8; KEY_SIZE]) -> Result<Nonce> {
    let addr = session_addr(host)?;
    session_init_at(&crate::net::console_host(host), addr, regist_key)
}

/// The console speaks another protocol than it was asked in, and said which.
#[derive(Debug)]
struct OtherVersion(RpVersion);

impl std::fmt::Display for OtherVersion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "the PS4 speaks Remote Play {}", self.0.as_str())
    }
}

impl std::error::Error for OtherVersion {}

/// Reasons that go with a wrong `RP-Version`: the version itself, and "unknown" (session.c).
const VERSION_REASONS: [&str; 2] = ["80108b11", "80108bff"];

/// The PS4 is there and nothing listens on its Remote Play port: Remote Play is off, or is still
/// starting after a wake. Such a try takes no slot.
pub const NOT_LISTENING: &str = "the PS4 took no Remote Play connection";

/// [`session_init`] against `addr` (the console's 9295, or a test's fake console). Asked as 8.0
/// and later speak; an older PS4 refuses that and names its own, which is asked next. A refusal
/// takes no slot. Twice at most, as session.c does: a PS4 may name one more.
fn session_init_at(
    host: &str,
    addr: std::net::SocketAddr,
    regist_key: &[u8; KEY_SIZE],
) -> Result<Nonce> {
    let mut version = RpVersion::V10;
    for _ in 0..2 {
        match session_init_as(host, addr, version, regist_key) {
            Err(e) => match e.downcast_ref::<OtherVersion>() {
                Some(OtherVersion(v)) => {
                    crate::core_debug!("rp session init: {host}: {e}; asking in that");
                    version = *v;
                }
                None => return Err(e),
            },
            ok => return ok,
        }
    }
    session_init_as(host, addr, version, regist_key)
}

fn session_init_as(
    host: &str,
    addr: std::net::SocketAddr,
    version: RpVersion,
    regist_key: &[u8; KEY_SIZE],
) -> Result<Nonce> {
    let t0 = std::time::Instant::now();
    crate::core_debug!(
        "rp session init: {host} ({addr}) asking, Rp-Version {}",
        version.as_str()
    );
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(10)).map_err(|e| {
        crate::core_debug!(
            "rp session init: {host}: connect failed after {} ms: {e}",
            t0.elapsed().as_millis()
        );
        // By its kind: Windows says it in its own language, "(os error 10061)".
        if e.kind() == std::io::ErrorKind::ConnectionRefused {
            return anyhow!("{NOT_LISTENING} (connecting for session init: {e})");
        }
        anyhow!("connecting for session init: {e}")
    })?;
    stream.set_write_timeout(Some(Duration::from_secs(10)))?;
    stream
        .write_all(session_init_request(host, version, regist_key).as_bytes())
        .map_err(|e| anyhow!("sending session init: {e}"))?;
    stream.flush().ok();
    // Our side stays open until the answer: ps5upload saw a PS5 treat an early FIN as the client
    // leaving and close the start with no answer.

    let wait = ps4upload_core::route::wait_for(host, SESSION_INIT_WAIT, SESSION_INIT_WAIT_TAILNET);
    let raw = read_http_head(&mut stream, wait).map_err(|(e, n)| {
        crate::core_debug!(
            "rp session init: {host}: reading the reply failed after {} ms ({n} bytes in): {e}",
            t0.elapsed().as_millis()
        );
        session_init_silence(&e, wait)
    })?;
    let _ = stream.shutdown(Shutdown::Both);
    let took = t0.elapsed();
    if raw.is_empty() {
        crate::clog!(
            Info,
            "rp",
            "rp session init: {host}: closed with no reply after {} ms",
            took.as_millis()
        );
        bail!("{SESSION_INIT_CLOSED}");
    }
    let reply = split_http(&raw)?;
    if took >= SESSION_INIT_SLOW {
        crate::clog!(
            Info,
            "rp",
            "rp session init: {host}: answered HTTP {} after {} ms (slow: the PS4 had work to do first)",
            reply.code,
            took.as_millis()
        );
    }
    crate::core_debug!(
        "rp session init: {host}: {} in {} ms",
        crate::rp_regist::reply_for_log(&reply),
        took.as_millis()
    );
    if reply.code != 200 {
        let reason = reply
            .headers
            .iter()
            .find(|(k, _)| k == "rp-application-reason")
            .map(|(_, v)| v.as_str())
            .unwrap_or("no reason given");
        let theirs = reply
            .headers
            .iter()
            .find(|(k, _)| k == "rp-version")
            .and_then(|(_, v)| RpVersion::parse(v));
        if let Some(v) = theirs.filter(|v| *v != version) {
            if VERSION_REASONS.contains(&reason.to_ascii_lowercase().as_str()) {
                return Err(OtherVersion(v).into());
            }
        }
        bail!("session init refused (HTTP {}): {reason}", reply.code);
    }
    let nonce_b64 = reply
        .headers
        .iter()
        .find(|(k, _)| k == "rp-nonce")
        .map(|(_, v)| v.clone())
        .ok_or_else(|| anyhow!("session init reply had no RP-Nonce"))?;
    let nonce = base64::engine::general_purpose::STANDARD
        .decode(nonce_b64.trim())
        .map_err(|e| anyhow!("RP-Nonce not base64: {e}"))?;
    let bytes = <[u8; KEY_SIZE]>::try_from(nonce.as_slice())
        .map_err(|_| anyhow!("RP-Nonce was {} bytes, expected {KEY_SIZE}", nonce.len()))?;
    Ok(Nonce { version, bytes })
}

/// Read one HTTP answer: up to the end of its head and the `Content-Length` body after it, or
/// until the peer closes. Never waits for a close the way `read_to_end` does, so the asking side
/// can stay open. Empty when the peer closed without a byte. On an error, the error and the
/// bytes in so far; an error once the head is complete just ends the read.
fn read_http_head(
    stream: &mut TcpStream,
    wait: Duration,
) -> std::result::Result<Vec<u8>, (std::io::Error, usize)> {
    let deadline = std::time::Instant::now() + wait;
    let mut raw = Vec::new();
    let mut buf = [0u8; 2048];
    // Where the body starts and how long it is, once the head is in.
    let mut body: Option<(usize, usize)> = None;
    loop {
        if let Some((start, len)) = body {
            if raw.len() >= start + len {
                return Ok(raw);
            }
        }
        if raw.len() > RP_REPLY_MAX {
            return Err((
                std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    format!("the reply is larger than {RP_REPLY_MAX} bytes"),
                ),
                raw.len(),
            ));
        }
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        if left.is_zero() {
            return match body {
                Some(_) => Ok(raw),
                None => Err((std::io::ErrorKind::TimedOut.into(), raw.len())),
            };
        }
        if let Err(e) = stream.set_read_timeout(Some(left)) {
            return Err((e, raw.len()));
        }
        match stream.read(&mut buf) {
            Ok(0) => return Ok(raw),
            Ok(n) => raw.extend_from_slice(&buf[..n]),
            Err(_) if body.is_some() => return Ok(raw),
            Err(e) => return Err((e, raw.len())),
        }
        if body.is_none() {
            if let Some(i) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                let head = String::from_utf8_lossy(&raw[..i]);
                let len = head
                    .lines()
                    .filter_map(|l| l.split_once(':'))
                    .find(|(k, _)| k.trim().eq_ignore_ascii_case("content-length"))
                    .and_then(|(_, v)| v.trim().parse::<usize>().ok())
                    .unwrap_or(0);
                body = Some((i + 4, len.min(64 * 1024)));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_closed_remote_play_port_is_named_as_such() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        drop(l);
        let e = session_init_at("ps4.test", addr, &[1; KEY_SIZE]).unwrap_err();
        assert!(format!("{e:#}").contains(NOT_LISTENING), "{e:#}");
    }

    /// Upstream PS4_10 vectors: the AGPL source's test/rpcrypt.c `test_bright_ambassador`
    /// (`TARGET_PS4_10`) and the ISC source's modern-test.ts ("works for PS4",
    /// transformServerNonceForAuth and generateAuthSeed): the same inputs and outputs.
    const NONCE: [u8; 16] = [
        0xae, 0x92, 0xe7, 0x64, 0x88, 0x26, 0x51, 0xef, 0x89, 0x01, 0x8c, 0xfa, 0x69, 0x6c, 0x69,
        0x38,
    ];
    const MORNING: [u8; 16] = [
        0x74, 0xa5, 0x9c, 0x96, 0x93, 0xc2, 0x08, 0x3b, 0xa6, 0xa8, 0x4b, 0xa0, 0x50, 0xfa, 0x8e,
        0x5a,
    ];

    #[test]
    fn ambassador_and_bright_match_the_reference_implementations() {
        assert_eq!(
            ambassador(RpVersion::V10, &NONCE).bytes,
            [
                0x92, 0xbe, 0xe2, 0x19, 0xb9, 0xd5, 0xb1, 0xab, 0xc6, 0x49, 0x45, 0x77, 0xa4, 0x21,
                0xe9, 0xbd,
            ]
        );
        assert_eq!(
            bright(RpVersion::V10, &NONCE, &MORNING),
            [
                0x67, 0x40, 0x8c, 0x5e, 0x65, 0x66, 0x5a, 0xd2, 0x91, 0xa8, 0x32, 0xeb, 0xe2, 0xd9,
                0x0a, 0xbb,
            ]
        );
    }

    /// The ctrl request fields on their counters. Expected bytes from the AGPL source's own rpcrypt.c,
    /// compiled unchanged (`rpcrypt_init_auth(TARGET_PS4_10, …)` then
    /// `rpcrypt_encrypt` at counters 0, 2 and 3, as ctrl.c sends RP-Auth, RP-OSType and
    /// RP-StartBitrate). No upstream test covers PS4_10 field encryption.
    #[test]
    fn each_field_encrypts_on_its_counter_as_the_c_source_does() {
        let amb = ambassador(RpVersion::V10, &NONCE);
        let brt = bright(RpVersion::V10, &NONCE, &MORNING);
        let mut regist_key = [0u8; 16];
        regist_key[..8].copy_from_slice(b"31613262");
        assert_eq!(
            auth_encrypt(&brt, &amb, 0, &regist_key),
            [
                0x63, 0x2e, 0x89, 0x79, 0x69, 0x48, 0x94, 0xc0, 0x14, 0x86, 0x2e, 0xd8, 0x83, 0x9a,
                0x11, 0x91,
            ]
        );
        assert_eq!(
            auth_encrypt(&brt, &amb, 2, b"Win10.0.0\0"),
            [0xf9, 0x92, 0x96, 0x80, 0x88, 0xa4, 0x02, 0x82, 0xed, 0x00]
        );
        assert_eq!(
            auth_encrypt(&brt, &amb, 3, &[0u8; 4]),
            [0x54, 0xb8, 0x0a, 0x9a]
        );
        // And back.
        let enc = auth_encrypt(&brt, &amb, 7, b"hello");
        assert_eq!(auth_decrypt(&brt, &amb, 7, &enc), b"hello");
    }

    #[test]
    fn the_table_offset_tracks_the_nonce() {
        let mut n2 = NONCE;
        n2[0] ^= 0x80;
        assert_ne!(
            ambassador(RpVersion::V10, &NONCE),
            ambassador(RpVersion::V10, &n2)
        );
        let mut n3 = NONCE;
        n3[7] ^= 0x80;
        assert_ne!(
            bright(RpVersion::V10, &NONCE, &MORNING),
            bright(RpVersion::V10, &n3, &MORNING)
        );
    }

    /// A fake console's 9295 for one session init: reads the request, then `answer` decides.
    /// Returns its address and the thread (which hands back the request it read).
    fn fake_session_port(
        answer: impl FnOnce(&mut TcpStream) + Send + 'static,
    ) -> (std::net::SocketAddr, std::thread::JoinHandle<String>) {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        let t = std::thread::spawn(move || {
            let (mut c, _) = l.accept().unwrap();
            c.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let mut req = Vec::new();
            let mut b = [0u8; 512];
            while !req.windows(4).any(|w| w == b"\r\n\r\n") {
                let n = c.read(&mut b).unwrap();
                assert!(n > 0, "the client closed before its request was in");
                req.extend_from_slice(&b[..n]);
            }
            answer(&mut c);
            String::from_utf8_lossy(&req).into_owned()
        });
        (addr, t)
    }

    const TEST_NONCE: [u8; KEY_SIZE] = [7u8; KEY_SIZE];

    fn nonce_reply() -> String {
        format!(
            "HTTP/1.1 200 OK\r\nRP-Nonce: {}\r\nContent-Length: 0\r\n\r\n",
            b64(&TEST_NONCE)
        )
    }

    /// The console keeps its side open until the client closes (or `most` passes).
    fn hold_until_client_leaves(c: &mut TcpStream, most: Duration) {
        let until = std::time::Instant::now() + most;
        let mut b = [0u8; 64];
        while let Some(left) = until.checked_duration_since(std::time::Instant::now()) {
            if left.is_zero() {
                break;
            }
            c.set_read_timeout(Some(left)).unwrap();
            match c.read(&mut b) {
                Ok(0) | Err(_) => break,
                Ok(_) => {}
            }
        }
    }

    #[test]
    fn a_session_init_gets_its_nonce_with_our_side_open() {
        let (addr, t) = fake_session_port(|c| {
            std::thread::sleep(Duration::from_millis(100));
            c.write_all(nonce_reply().as_bytes()).unwrap();
            hold_until_client_leaves(c, Duration::from_secs(3));
        });
        let t0 = std::time::Instant::now();
        let mut key = [0u8; KEY_SIZE];
        key[..8].copy_from_slice(&[0x5a; 8]);
        let nonce = session_init_at("ps4.test", addr, &key).unwrap();
        assert_eq!((nonce.version, nonce.bytes), (RpVersion::V10, TEST_NONCE));
        assert!(t0.elapsed() < Duration::from_secs(2), "{:?}", t0.elapsed());
        let req = t.join().unwrap();
        assert!(
            req.starts_with("GET /sie/ps4/rp/sess/init HTTP/1.1\r\n"),
            "{req}"
        );
        assert!(req.contains("Host: ps4.test:9295\r\n"), "{req}");
        assert!(req.contains("Connection: close\r\n"), "{req}");
        assert!(req.contains("Rp-Version: 10.0\r\n"), "{req}");
        // Only the bytes before the NUL padding.
        assert!(
            req.contains(&format!("RP-Registkey: {}\r\n", "5a".repeat(8))),
            "{req}"
        );
    }

    #[test]
    fn a_session_init_closed_with_no_answer_says_so() {
        let (addr, t) = fake_session_port(|_| {});
        let e = session_init_at("ps4.test", addr, &[1; KEY_SIZE]).unwrap_err();
        assert!(format!("{e:#}").contains(SESSION_INIT_CLOSED), "{e:#}");
        t.join().unwrap();
    }

    #[test]
    fn a_session_init_with_no_reply_says_so_in_plain_words() {
        let eagain = std::io::Error::from(std::io::ErrorKind::WouldBlock);
        let m = format!("{:#}", session_init_silence(&eagain, SESSION_INIT_WAIT));
        assert_eq!(
            m,
            "the PS4 did not answer the Remote Play request within 10 s"
        );
        let reset = std::io::Error::from(std::io::ErrorKind::ConnectionReset);
        let m = format!("{:#}", session_init_silence(&reset, SESSION_INIT_WAIT));
        assert!(m.starts_with("reading session init reply: "), "{m}");
    }

    #[test]
    fn a_session_init_refused_in_use_keeps_the_reason() {
        let (addr, t) = fake_session_port(|c| {
            c.write_all(
                b"HTTP/1.1 403 Forbidden\r\nRP-Application-Reason: 80108b10\r\nContent-Length: 0\r\n\r\n",
            )
            .unwrap();
        });
        let e = session_init_at("ps4.test", addr, &[1; KEY_SIZE]).unwrap_err();
        let text = format!("{e:#}");
        assert!(
            text.contains("HTTP 403") && text.contains("80108b10"),
            "{text}"
        );
        t.join().unwrap();
    }

    #[test]
    fn an_answer_in_pieces_with_a_body_is_read_whole() {
        let (addr, t) = fake_session_port(|c| {
            let r = format!(
                "HTTP/1.1 200 OK\r\nRP-Nonce: {}\r\nContent-Length: 4\r\n",
                b64(&TEST_NONCE)
            );
            c.write_all(r.as_bytes()).unwrap();
            std::thread::sleep(Duration::from_millis(50));
            c.write_all(b"\r\nab").unwrap();
            std::thread::sleep(Duration::from_millis(50));
            c.write_all(b"cd").unwrap();
            hold_until_client_leaves(c, Duration::from_secs(2));
        });
        let t0 = std::time::Instant::now();
        assert_eq!(
            session_init_at("ps4.test", addr, &[1; KEY_SIZE])
                .unwrap()
                .bytes,
            TEST_NONCE
        );
        assert!(t0.elapsed() < Duration::from_millis(1500));
        t.join().unwrap();
    }

    /// Upstream's own vectors for a PS4 before 8.0: test/rpcrypt.c `test_bright_ambassador_ps4_pre10`,
    /// `test_iv_ps4_pre10`, `test_encrypt_ps4_pre10` and `test_decrypt_ps4_pre10`.
    #[test]
    fn the_older_keys_match_the_reference_implementation() {
        let nonce = [
            0x43, 0x09, 0x67, 0xae, 0x36, 0x4b, 0x1c, 0x45, 0x26, 0x62, 0x37, 0x7a, 0xbf, 0x3f,
            0xe9, 0x39,
        ];
        let morning = [
            0xd2, 0x78, 0x9f, 0x51, 0x85, 0xa7, 0x99, 0xa2, 0x44, 0x52, 0x77, 0x9c, 0x2b, 0x83,
            0xcf, 0x07,
        ];
        for v in [RpVersion::V8, RpVersion::V9] {
            let brt = bright(v, &nonce, &morning);
            let amb = ambassador(v, &nonce);
            assert_eq!(
                brt,
                [
                    0xa4, 0x4e, 0x2a, 0x16, 0x5e, 0x20, 0xd3, 0x0f, 0xaa, 0x11, 0x8b, 0xc7, 0x7c,
                    0xa7, 0xdc, 0x11
                ]
            );
            assert_eq!(
                amb.bytes,
                [
                    0x1d, 0xa8, 0xb9, 0x1f, 0x6e, 0x26, 0x64, 0x2e, 0xbc, 0x08, 0x8b, 0x00, 0x4f,
                    0x01, 0x5b, 0x52
                ]
            );
            assert_eq!(
                generate_iv(v, &amb.bytes, 0),
                [
                    0x06, 0x29, 0xbe, 0x04, 0xe9, 0x91, 0x1c, 0x48, 0xb4, 0x5c, 0x02, 0x6d, 0xb7,
                    0xb7, 0x88, 0x46
                ]
            );
            let at = 0x0102_0304_0506_0708;
            assert_eq!(
                generate_iv(v, &amb.bytes, at),
                [
                    0x3f, 0xd0, 0x83, 0x0a, 0xc7, 0x30, 0xfc, 0x56, 0x75, 0x2d, 0xbe, 0xb8, 0x2c,
                    0x68, 0xa7, 0x04
                ]
            );
            assert_eq!(
                auth_encrypt(&brt, &amb, at, &[0x13, 0x37, 0xc0, 0xff, 0xee]),
                [0x40, 0x48, 0x63, 0xeb, 0xb4]
            );
            assert_eq!(
                auth_decrypt(&brt, &amb, at, &[0x8d, 0xd2, 0x1d, 0xfb]),
                [0xde, 0xad, 0xbe, 0xef]
            );
        }
    }

    /// A PS4 before 8.0 refuses the first request and names its version: asked again in that, on
    /// its own path. "5.0" means 9.0.
    #[test]
    fn an_older_ps4_is_asked_again_in_its_own_version() {
        for (says, reason, want) in [
            ("8.0", "80108bff", RpVersion::V8),
            ("5.0", "80108b11", RpVersion::V9),
        ] {
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let addr = l.local_addr().unwrap();
            let t = std::thread::spawn(move || {
                let mut asked = Vec::new();
                for turn in 0..2 {
                    let (mut c, _) = l.accept().unwrap();
                    c.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                    let mut req = Vec::new();
                    let mut b = [0u8; 512];
                    while !req.windows(4).any(|w| w == b"\r\n\r\n") {
                        let n = c.read(&mut b).unwrap();
                        assert!(n > 0);
                        req.extend_from_slice(&b[..n]);
                    }
                    let answer = if turn == 0 {
                        format!(
                            "HTTP/1.1 403 Forbidden\r\nRP-Version: {says}\r\n\
                             RP-Application-Reason: {reason}\r\nContent-Length: 0\r\n\r\n"
                        )
                    } else {
                        nonce_reply()
                    };
                    c.write_all(answer.as_bytes()).unwrap();
                    asked.push(String::from_utf8(req).unwrap());
                }
                asked
            });
            let n = session_init_at("ps4.test", addr, &[1; KEY_SIZE]).unwrap();
            assert_eq!((n.version, n.bytes), (want, TEST_NONCE));
            let asked = t.join().unwrap();
            assert!(asked[0].contains("Rp-Version: 10.0\r\n"), "{}", asked[0]);
            assert!(
                asked[1].starts_with("GET /sce/rp/session HTTP/1.1\r\n"),
                "{}",
                asked[1]
            );
            assert!(asked[1].contains(&format!("Rp-Version: {}\r\n", want.as_str())));
        }
    }

    #[test]
    fn the_device_id_is_stable_per_console() {
        let a = [0x11u8; KEY_SIZE];
        let b = [0x22u8; KEY_SIZE];
        assert_eq!(make_did(&a), make_did(&a), "same console, same id");
        assert_ne!(make_did(&a), make_did(&b), "different consoles differ");
        let did = make_did(&a);
        assert_eq!(
            &did[..10],
            &[0x00, 0x18, 0x00, 0x00, 0x00, 0x07, 0x00, 0x40, 0x00, 0x80]
        );
        assert_eq!(&did[26..], &[0u8; 6]);
    }

    #[test]
    fn creds_reject_mis_sized_or_non_hex_keys() {
        assert!(SessionCreds::from_hex("00", "00").is_err());
        assert!(SessionCreds::from_hex(&"a".repeat(32), &"b".repeat(32)).is_ok());
        let odd = format!("a€{}", "0".repeat(28));
        assert_eq!(odd.len(), 32);
        assert!(SessionCreds::from_hex(&odd, &"b".repeat(32)).is_err());
        assert!(SessionCreds::from_hex(&format!("+{}", "a".repeat(31)), &"b".repeat(32)).is_err());
        let c = SessionCreds::from_hex(&"a".repeat(32), &"b".repeat(32)).unwrap();
        assert!(!format!("{c:?}").contains("aaaa"));
    }
}
