//! Sony's Device Discovery Protocol, PS4 flavour: finding PS4s and reading their status.
//!
//! A plain-text, HTTP-shaped protocol over UDP. A PS4 listens on **987** and takes protocol
//! version `00020020` (a PS5 uses 9302 and `00030010`, ps5upload-core's ddp.rs). A `SRCH` is
//! answered with `200` (awake) or `620` (standby) and the console's `host-id`, `host-name`,
//! `host-type`, `system-version` and running title. It needs "Enable Remote Play" on the
//! console; with it off nothing answers.

use std::net::{Ipv4Addr, SocketAddr, ToSocketAddrs, UdpSocket};
use std::time::{Duration, Instant};

use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};

/// The port a PS4 answers DDP on.
pub const DDP_PORT: u16 = 987;
/// The protocol version a PS4 takes.
pub const DDP_VERSION: &str = "00020020";
/// Awake.
pub const CODE_AWAKE: u16 = 200;
/// In standby (rest mode).
pub const CODE_STANDBY: u16 = 620;

/// What a console said about itself.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DdpStatus {
    /// 200 = awake, 620 = standby. Kept raw so an unknown code is reported, not guessed at.
    pub code: u16,
    pub status_text: String,
    /// The console's MAC without separators.
    pub host_id: String,
    pub host_name: String,
    /// `PS4` on a PS4 (`PS5` on a PS5).
    pub host_type: String,
    /// e.g. `09008031` for FW 9.00.
    pub system_version: String,
    pub running_app_name: String,
    pub running_app_titleid: String,
}

impl DdpStatus {
    /// Whether the answer says it is a PS4. An empty host type (an odd firmware) counts as a PS4,
    /// since only a PS4 answers on port 987 with this protocol version.
    pub fn is_ps4(&self) -> bool {
        self.host_type.is_empty() || self.host_type.eq_ignore_ascii_case("PS4")
    }

    /// `awake`, `standby` or `unknown`.
    pub fn power(&self) -> &'static str {
        match self.code {
            CODE_AWAKE => "awake",
            CODE_STANDBY => "standby",
            _ => "unknown",
        }
    }
}

/// A console found by [`discover`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Found {
    pub ip: String,
    #[serde(flatten)]
    pub status: DdpStatus,
}

/// Parses a DDP reply. Unknown keys are ignored: Sony adds fields between firmware versions.
pub fn parse_reply(text: &str) -> Result<DdpStatus> {
    let mut lines = text.lines();
    let head = lines.next().unwrap_or_default().trim();
    // "HTTP/1.1 200 Ok"
    let mut parts = head.split_whitespace();
    let proto = parts.next().unwrap_or_default();
    if !proto.starts_with("HTTP/") {
        return Err(anyhow!("not a DDP reply: {head:?}"));
    }
    let code: u16 = parts
        .next()
        .and_then(|c| c.parse().ok())
        .ok_or_else(|| anyhow!("not a DDP reply: {head:?}"))?;
    let status_text = parts.collect::<Vec<_>>().join(" ");
    let mut out = DdpStatus {
        code,
        status_text,
        ..Default::default()
    };
    for line in lines {
        let line = line.trim_end_matches('\0').trim();
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim().to_string();
        match key.trim() {
            "host-id" => out.host_id = value,
            "host-name" => out.host_name = value,
            "host-type" => out.host_type = value,
            "system-version" => out.system_version = value,
            "running-app-name" => out.running_app_name = value,
            "running-app-titleid" => out.running_app_titleid = value,
            _ => {}
        }
    }
    Ok(out)
}

/// The `SRCH` datagram. The trailing NUL matches the PS5 probe ps5upload sends (descended from
/// ps4-wake), kept as it is.
pub fn srch_packet() -> Vec<u8> {
    format!("SRCH * HTTP/1.1\ndevice-discovery-protocol-version:{DDP_VERSION}\n\0").into_bytes()
}

/// A SRCH is one UDP datagram; on Wi-Fi it or its answer can be lost, so it is sent again this
/// often within the caller's wait.
const RESEND_EVERY: Duration = Duration::from_millis(500);

/// Asks the console at `host` (a name or IP; a `:port` suffix is ignored) for its status.
pub fn probe(host: &str, timeout: Duration) -> Result<DdpStatus> {
    let bare = bare_host(host);
    let addr = (bare.as_str(), DDP_PORT)
        .to_socket_addrs()
        .map_err(|e| anyhow!("resolving {bare}: {e}"))?
        .find(SocketAddr::is_ipv4)
        .ok_or_else(|| anyhow!("{bare} has no IPv4 address"))?;
    probe_at(addr, "0.0.0.0:0", timeout)
}

/// [`probe`] to one address, from a socket bound at `bind` (tests bind loopback).
pub fn probe_at(addr: SocketAddr, bind: &str, timeout: Duration) -> Result<DdpStatus> {
    let found = ask(&[addr], bind, timeout, false, |f| {
        f.ip == addr.ip().to_string()
    })?;
    found.into_iter().next().map(|f| f.status).ok_or_else(|| {
        anyhow!(
            "no reply from {addr}. A PS4 only answers when Remote Play is enabled in its settings."
        )
    })
}

/// Every PS4 that answers a broadcast SRCH within `timeout`: the global broadcast and each
/// local interface's subnet broadcast.
pub fn discover(timeout: Duration) -> Result<Vec<Found>> {
    let mut targets = vec![SocketAddr::from((Ipv4Addr::BROADCAST, DDP_PORT))];
    for b in subnet_broadcasts() {
        let t = SocketAddr::from((b, DDP_PORT));
        if !targets.contains(&t) {
            targets.push(t);
        }
    }
    discover_at(&targets, "0.0.0.0:0", timeout)
}

/// [`discover`] to explicit targets, from a socket bound at `bind` (tests bind loopback).
pub fn discover_at(targets: &[SocketAddr], bind: &str, timeout: Duration) -> Result<Vec<Found>> {
    let mut found = ask(targets, bind, timeout, true, |_| false)?;
    found.retain(|f| f.status.is_ps4());
    found.sort_by(|a, b| a.ip.cmp(&b.ip));
    Ok(found)
}

/// Sends SRCH to `targets` (again every [`RESEND_EVERY`]) and gathers the answers until
/// `timeout`, one per IP. Stops early when `done` says an answer is the one wanted.
fn ask(
    targets: &[SocketAddr],
    bind: &str,
    timeout: Duration,
    broadcast: bool,
    done: impl Fn(&Found) -> bool,
) -> Result<Vec<Found>> {
    let sock = UdpSocket::bind(bind).map_err(|e| anyhow!("bind {bind}: {e}"))?;
    if broadcast {
        let _ = sock.set_broadcast(true);
    }
    let pkt = srch_packet();
    let send_all = |s: &UdpSocket| {
        targets
            .iter()
            .filter(|t| s.send_to(&pkt, t).is_ok())
            .count()
    };
    if send_all(&sock) == 0 {
        return Err(anyhow!("could not send SRCH to any of {targets:?}"));
    }
    let end = Instant::now() + timeout;
    let mut next_send = Instant::now() + RESEND_EVERY;
    let mut out: Vec<Found> = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        let now = Instant::now();
        if now >= end {
            return Ok(out);
        }
        if now >= next_send {
            send_all(&sock);
            next_send = now + RESEND_EVERY;
        }
        let wait = end.min(next_send).saturating_duration_since(now);
        sock.set_read_timeout(Some(wait.max(Duration::from_millis(1))))?;
        match sock.recv_from(&mut buf) {
            Ok((n, from)) => {
                let Ok(status) = parse_reply(&String::from_utf8_lossy(&buf[..n])) else {
                    continue;
                };
                let f = Found {
                    ip: from.ip().to_string(),
                    status,
                };
                let stop = done(&f);
                if !out.iter().any(|o| o.ip == f.ip) {
                    out.push(f);
                }
                if stop {
                    return Ok(out);
                }
            }
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) => {}
            // An ICMP "port unreachable" from a unicast target surfaces as a reset on some OSes:
            // nothing to read, keep waiting for the others.
            Err(_) => std::thread::sleep(Duration::from_millis(10)),
        }
    }
}

/// `host` without a `:port` suffix or IPv6 brackets.
fn bare_host(host: &str) -> String {
    let h = host.trim();
    if let Some(rest) = h.strip_prefix('[') {
        return rest.split(']').next().unwrap_or_default().to_string();
    }
    match h.rsplit_once(':') {
        Some((a, p)) if !a.contains(':') && p.chars().all(|c| c.is_ascii_digit()) => a.to_string(),
        _ => h.to_string(),
    }
}

/// The broadcast address of each up, non-loopback IPv4 interface on a LAN-sized subnet.
fn subnet_broadcasts() -> Vec<Ipv4Addr> {
    let Ok(ifs) = if_addrs::get_if_addrs() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for i in ifs {
        if i.is_loopback() {
            continue;
        }
        if let if_addrs::IfAddr::V4(v4) = i.addr {
            if let Some(b) = broadcast_of(v4.ip, v4.netmask) {
                if !out.contains(&b) {
                    out.push(b);
                }
            }
        }
    }
    out
}

/// The broadcast address of `ip`/`mask`; `None` for a mask too wide or too narrow to be a LAN
/// (/0 to /7, /31, /32).
fn broadcast_of(ip: Ipv4Addr, mask: Ipv4Addr) -> Option<Ipv4Addr> {
    let m = u32::from(mask);
    let prefix = m.count_ones();
    if !(8..=30).contains(&prefix) || m.leading_ones() != prefix {
        return None;
    }
    Some(Ipv4Addr::from(u32::from(ip) | !m))
}

/// The WAKEUP datagram for `credential` (the `user-credential` made from a Remote Play
/// registration). Byte for byte the one PS5Upload verified to wake consoles: `model:w`, and the
/// trailing NUL (without it a console's standby responder stops answering discovery).
pub fn wakeup_packet(credential: &str) -> Vec<u8> {
    format!(
        "WAKEUP * HTTP/1.1\nclient-type:vr\nauth-type:R\nmodel:w\napp-type:r\n\
         user-credential:{}\ndevice-discovery-protocol-version:{DDP_VERSION}\n\0",
        credential.trim()
    )
    .into_bytes()
}

/// Wakes a PS4 in rest mode: one WAKEUP to UDP 987. Fire and forget (a console never
/// acknowledges): success means the datagram left this computer. The credential is never logged.
pub fn wake(host: &str, credential: &str) -> Result<()> {
    if credential.trim().is_empty() {
        return Err(anyhow!(
            "waking a PS4 needs its Remote Play registration first"
        ));
    }
    let bare = bare_host(host);
    let addr = (bare.as_str(), DDP_PORT)
        .to_socket_addrs()
        .map_err(|e| anyhow!("resolving {bare}: {e}"))?
        .find(SocketAddr::is_ipv4)
        .ok_or_else(|| anyhow!("{bare} has no IPv4 address"))?;
    let sock = UdpSocket::bind("0.0.0.0:0").map_err(|e| anyhow!("bind: {e}"))?;
    sock.send_to(&wakeup_packet(credential), addr)
        .map_err(|e| anyhow!("could not send WAKEUP to {addr}: {e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const PS4_REPLY: &str = "HTTP/1.1 200 Ok\n\
        host-id:A1B2C3D4E5F6\n\
        host-type:PS4\n\
        host-name:PS4-Pro\n\
        host-request-port:997\n\
        device-discovery-protocol-version:00020020\n\
        system-version:09008031\n\
        running-app-name:Some Game\n\
        running-app-titleid:CUSA00001\n\0";

    #[test]
    fn parses_a_ps4_reply() {
        let s = parse_reply(PS4_REPLY).unwrap();
        assert_eq!(s.code, 200);
        assert_eq!(s.status_text, "Ok");
        assert_eq!(s.host_id, "A1B2C3D4E5F6");
        assert_eq!(s.host_type, "PS4");
        assert_eq!(s.host_name, "PS4-Pro");
        assert_eq!(s.system_version, "09008031");
        assert_eq!(s.running_app_titleid, "CUSA00001");
        assert_eq!(s.running_app_name, "Some Game");
        assert!(s.is_ps4());
        assert_eq!(s.power(), "awake");
    }

    #[test]
    fn parses_standby_and_ignores_unknown_keys() {
        let s = parse_reply(
            "HTTP/1.1 620 Server Standby\r\nhost-type:PS4\r\nnew-key:x\r\nno colon here\r\n",
        )
        .unwrap();
        assert_eq!(s.code, 620);
        assert_eq!(s.status_text, "Server Standby");
        assert_eq!(s.power(), "standby");
        assert!(s.running_app_titleid.is_empty());
    }

    #[test]
    fn a_ps5_answer_is_not_a_ps4() {
        let s = parse_reply("HTTP/1.1 200 Ok\nhost-type:PS5\n").unwrap();
        assert!(!s.is_ps4());
    }

    #[test]
    fn rejects_what_is_not_a_reply() {
        assert!(parse_reply("").is_err());
        assert!(parse_reply("SRCH * HTTP/1.1\n").is_err());
        assert!(parse_reply("HTTP/1.1 abc\n").is_err());
    }

    #[test]
    fn the_probe_uses_the_ps4_version() {
        let p = String::from_utf8(srch_packet()).unwrap();
        assert!(p.starts_with("SRCH * HTTP/1.1\n"));
        assert!(p.contains("device-discovery-protocol-version:00020020\n"));
        assert!(p.ends_with('\0'));
    }

    #[test]
    fn bare_hosts() {
        assert_eq!(bare_host("10.0.0.5"), "10.0.0.5");
        assert_eq!(bare_host(" 10.0.0.5:9130 "), "10.0.0.5");
        assert_eq!(bare_host("[fe80::1]:9130"), "fe80::1");
        assert_eq!(bare_host("fe80::1"), "fe80::1");
        assert_eq!(bare_host("ps4.local"), "ps4.local");
    }

    #[test]
    fn broadcasts() {
        let ip = Ipv4Addr::new(10, 1, 2, 3);
        assert_eq!(
            broadcast_of(ip, Ipv4Addr::new(255, 255, 255, 0)),
            Some(Ipv4Addr::new(10, 1, 2, 255))
        );
        assert_eq!(
            broadcast_of(ip, Ipv4Addr::new(255, 255, 0, 0)),
            Some(Ipv4Addr::new(10, 1, 255, 255))
        );
        assert_eq!(broadcast_of(ip, Ipv4Addr::new(255, 255, 255, 255)), None);
        assert_eq!(broadcast_of(ip, Ipv4Addr::new(0, 0, 0, 0)), None);
        assert_eq!(broadcast_of(ip, Ipv4Addr::new(255, 0, 255, 0)), None);
    }

    /// A stand-in PS4 on 127.0.0.1: answers every SRCH with `reply`, `answers` times at most.
    fn fake_console(reply: &'static str, answers: usize) -> SocketAddr {
        let s = UdpSocket::bind("127.0.0.1:0").unwrap();
        let addr = s.local_addr().unwrap();
        std::thread::spawn(move || {
            let mut buf = [0u8; 512];
            s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            for _ in 0..answers {
                let Ok((n, from)) = s.recv_from(&mut buf) else {
                    return;
                };
                let text = String::from_utf8_lossy(&buf[..n]);
                if text.starts_with("SRCH") && text.contains(DDP_VERSION) {
                    let _ = s.send_to(reply.as_bytes(), from);
                }
            }
        });
        addr
    }

    #[test]
    fn probe_reads_a_local_stand_in() {
        let addr = fake_console(PS4_REPLY, 4);
        let s = probe_at(addr, "127.0.0.1:0", Duration::from_secs(3)).unwrap();
        assert_eq!(s.host_name, "PS4-Pro");
    }

    #[test]
    fn probe_with_no_answer_says_why() {
        // A bound socket that never answers.
        let silent = UdpSocket::bind("127.0.0.1:0").unwrap();
        let addr = silent.local_addr().unwrap();
        let e = probe_at(addr, "127.0.0.1:0", Duration::from_millis(300)).unwrap_err();
        assert!(e.to_string().contains("Remote Play"), "{e}");
    }

    #[test]
    fn discover_finds_a_ps4_once() {
        let ps4 = fake_console(PS4_REPLY, 4);
        let found = discover_at(&[ps4], "127.0.0.1:0", Duration::from_millis(1200)).unwrap();
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].ip, "127.0.0.1");
        assert_eq!(found[0].status.system_version, "09008031");
    }

    #[test]
    fn discover_leaves_out_a_ps5() {
        let ps5 = fake_console("HTTP/1.1 200 Ok\nhost-type:PS5\n", 4);
        let found = discover_at(&[ps5], "127.0.0.1:0", Duration::from_millis(400)).unwrap();
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn wakeup_is_the_verified_datagram() {
        let p = super::wakeup_packet(" 1234abcd ");
        let t = String::from_utf8(p.clone()).unwrap();
        assert!(
            t.starts_with("WAKEUP * HTTP/1.1\nclient-type:vr\nauth-type:R\nmodel:w\napp-type:r\n")
        );
        assert!(t.contains("user-credential:1234abcd\n"));
        assert!(t.contains("device-discovery-protocol-version:00020020\n"));
        assert_eq!(*p.last().unwrap(), 0u8);
        assert!(super::wake("127.0.0.1", "  ").is_err());
    }
}
