//! Sony's Device Discovery Protocol, PS4 flavour: finding PS4s and reading their status.
//!
//! A plain-text, HTTP-shaped protocol over UDP. A PS4 listens on **987** and takes protocol
//! version `00020020` (a PS5 uses 9302 and `00030010`, ps5upload-core's ddp.rs). A `SRCH` is
//! answered with `200` (awake) or `620` (standby) and the console's `host-id`, `host-name`,
//! `host-type`, `system-version` and running title. It needs "Enable Remote Play" on the
//! console; with it off nothing answers.
//!
//! Discovery asks two ways at once: a broadcast (the global one and each interface's subnet
//! broadcast), and a unicast sweep of every address of this device's private /24 networks. A
//! phone needs the sweep: iOS drops broadcast from an app without Apple's multicast entitlement,
//! and some routers drop broadcast on Wi-Fi too. A unicast SRCH to each address is one small
//! datagram; the sweep is paced ([`SWEEP_BURST`] at a time, [`SWEEP_PAUSE`] apart) and resent
//! less often than the broadcast, and it never leaves private networks.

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
    // Home first; a console away on Tailscale answers there too (route.rs), more slowly.
    let away_wait = timeout.max(TAILNET_WAIT);
    if let Some(away) = crate::route::dial(&bare, DDP_PORT, true) {
        return probe_at(away, "0.0.0.0:0", away_wait);
    }
    let addr = (bare.as_str(), DDP_PORT)
        .to_socket_addrs()
        .map_err(|e| anyhow!("resolving {bare}: {e}"))?
        .find(SocketAddr::is_ipv4)
        .ok_or_else(|| anyhow!("{bare} has no IPv4 address"))?;
    match probe_at(addr, "0.0.0.0:0", timeout) {
        Err(home) => {
            // No answer at home: the router looks again now (a phone that just left the home
            // Wi-Fi), and a console it now sends through Tailscale is asked there.
            let away = crate::route::home_failed(&bare, "discovery")
                .then(|| crate::route::dial(&bare, DDP_PORT, true))
                .flatten();
            match away {
                Some(away) => probe_at(away, "0.0.0.0:0", away_wait),
                None => Err(home),
            }
        }
        ok => ok,
    }
}

/// How long a console reached through Tailscale has to answer: a relay can take over a second
/// each way.
const TAILNET_WAIT: Duration = Duration::from_secs(8);

/// [`probe`] to one address, from a socket bound at `bind` (tests bind loopback).
pub fn probe_at(addr: SocketAddr, bind: &str, timeout: Duration) -> Result<DdpStatus> {
    let found = ask(&[addr], &[], bind, timeout, false, |f| {
        f.ip == addr.ip().to_string()
    })?;
    found.into_iter().next().map(|f| f.status).ok_or_else(|| {
        anyhow!(
            "no reply from {addr}. A PS4 only answers when Remote Play is enabled in its settings."
        )
    })
}

/// The helper's port and its "still running" port.
pub const HELPER_PORTS: [u16; 2] = [9130, 9131];
/// Remote Play's session port.
pub const REMOTE_PLAY_PORT: u16 = 9295;
/// How long a connection may take, at home and through Tailscale.
const LOOK_HOME: Duration = Duration::from_millis(1500);
const LOOK_AWAY: Duration = Duration::from_secs(5);

/// Which of a PS4's ports take a connection.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TcpLook {
    /// The helper's: the PS4 is awake.
    pub helper: bool,
    /// Remote Play's: it is on, though perhaps not awake (a resting console may answer there).
    pub remote_play: bool,
}

/// Whether the PS4 at `host` is there, by plain connections to the helper's and Remote Play's
/// ports (nothing is asked; a loader's port is never touched). For when discovery is silent: a
/// PS4 answers it from a random port (a PS5 from 9302), so anything that translates addresses on
/// the way (Docker, a VPN, some phones) drops the answer. Measured on a PS4 Pro, 9.00.
pub fn tcp_look(host: &str) -> TcpLook {
    tcp_look_at(host, &HELPER_PORTS, REMOTE_PLAY_PORT)
}

/// [`tcp_look`] at other ports (tests).
pub fn tcp_look_at(host: &str, helper: &[u16], remote_play: u16) -> TcpLook {
    let bare = bare_host(host);
    let open = |port: u16| {
        let bare = bare.clone();
        std::thread::spawn(move || {
            let (addr, wait) = match crate::route::dial(&bare, port, false) {
                Some(a) => (Some(a), LOOK_AWAY),
                None => (
                    (bare.as_str(), port)
                        .to_socket_addrs()
                        .ok()
                        // An IPv4 one when there is any: where the PS4 is asked (probe).
                        .and_then(|a| a.min_by_key(|a| !a.is_ipv4())),
                    LOOK_HOME,
                ),
            };
            addr.is_some_and(|a| std::net::TcpStream::connect_timeout(&a, wait).is_ok())
        })
    };
    let helper: Vec<_> = helper.iter().map(|p| open(*p)).collect();
    let remote_play = open(remote_play);
    TcpLook {
        helper: helper.into_iter().any(|t| t.join().unwrap_or(false)),
        remote_play: remote_play.join().unwrap_or(false),
    }
}

/// The sweep sends this many datagrams, then waits [`SWEEP_PAUSE`].
pub const SWEEP_BURST: usize = 32;
/// The pause between two bursts of the sweep: one /24 takes about 30 ms, so at most about
/// 8000 small datagrams a second for that moment, and a few hundred a second on average.
pub const SWEEP_PAUSE: Duration = Duration::from_millis(4);
/// The sweep is sent again this often within the wait (the broadcast every [`RESEND_EVERY`]).
const SWEEP_RESEND_EVERY: Duration = Duration::from_millis(1000);
/// At most this many /24 networks are swept (this device's and the ones asked for).
pub const MAX_SWEEP_NETS: usize = 4;

/// Every PS4 that answers within `timeout`: a broadcast SRCH (the global broadcast and each
/// local interface's subnet broadcast) and a unicast SRCH to every host of `nets` (from
/// [`sweep_nets`]).
pub fn discover(timeout: Duration, nets: &[[u8; 3]]) -> Result<Vec<Found>> {
    let mut targets = vec![SocketAddr::from((Ipv4Addr::BROADCAST, DDP_PORT))];
    for b in subnet_broadcasts() {
        let t = SocketAddr::from((b, DDP_PORT));
        if !targets.contains(&t) {
            targets.push(t);
        }
    }
    let sweep = sweep_targets(nets, &local_private_ipv4s(), DDP_PORT);
    discover_at(&targets, &sweep, "0.0.0.0:0", timeout)
}

/// [`discover`] to explicit broadcast `targets` and unicast `sweep` targets, from a socket bound
/// at `bind` (tests bind loopback).
pub fn discover_at(
    targets: &[SocketAddr],
    sweep: &[SocketAddr],
    bind: &str,
    timeout: Duration,
) -> Result<Vec<Found>> {
    let mut found = ask(targets, sweep, bind, timeout, true, |_| false)?;
    found.retain(|f| f.status.is_ps4());
    found.sort_by(|a, b| a.ip.cmp(&b.ip));
    Ok(found)
}

/// The /24 networks discovery sweeps: this device's private ones (from its interfaces), then the
/// ones asked for, without repeats, at most [`MAX_SWEEP_NETS`].
pub fn sweep_nets(extra: &[[u8; 3]]) -> Vec<[u8; 3]> {
    nets_to_sweep(&local_private_ipv4s(), extra)
}

/// [`sweep_nets`] from given local addresses: only private ones count (a public address would
/// mean sweeping strangers' hosts; link-local and carrier-grade NAT are left out too).
pub fn nets_to_sweep(locals: &[Ipv4Addr], extra: &[[u8; 3]]) -> Vec<[u8; 3]> {
    let mut out: Vec<[u8; 3]> = Vec::new();
    let own = locals.iter().filter(|ip| ip.is_private()).map(|ip| {
        let o = ip.octets();
        [o[0], o[1], o[2]]
    });
    for n in own.chain(extra.iter().copied()) {
        if out.len() == MAX_SWEEP_NETS {
            break;
        }
        if !out.contains(&n) {
            out.push(n);
        }
    }
    out
}

/// Every host address of `nets` (.1 to .254) on `port`, leaving out this device's own.
pub fn sweep_targets(nets: &[[u8; 3]], own: &[Ipv4Addr], port: u16) -> Vec<SocketAddr> {
    nets.iter()
        .flat_map(|n| (1u8..=254).map(move |h| Ipv4Addr::new(n[0], n[1], n[2], h)))
        .filter(|ip| !own.contains(ip))
        .map(|ip| SocketAddr::from((ip, port)))
        .collect()
}

/// A network to sweep as typed: `192.168.1.0/24`, `192.168.1.5` or `192.168.1`. Only private
/// networks: this must never sweep someone else's.
pub fn parse_subnet(raw: &str) -> std::result::Result<[u8; 3], String> {
    let s = raw.trim();
    let s = s.strip_suffix("/24").unwrap_or(s);
    let bad = || {
        format!(
            "\"{}\" is not a /24 network like 192.168.1.0/24",
            raw.trim()
        )
    };
    let parts: Vec<&str> = s.split('.').collect();
    if !(parts.len() == 3 || parts.len() == 4) {
        return Err(bad());
    }
    let mut o = [0u8; 4];
    for (i, p) in parts.iter().enumerate() {
        o[i] = p.parse().map_err(|_| bad())?;
    }
    if !Ipv4Addr::new(o[0], o[1], o[2], o[3]).is_private() {
        return Err(format!("{} is not a private network", raw.trim()));
    }
    Ok([o[0], o[1], o[2]])
}

/// This device's private IPv4 addresses, all interfaces.
pub fn local_private_ipv4s() -> Vec<Ipv4Addr> {
    let Ok(ifs) = if_addrs::get_if_addrs() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for i in ifs {
        if i.is_loopback() {
            continue;
        }
        if let if_addrs::IfAddr::V4(v4) = i.addr {
            if v4.ip.is_private() && !out.contains(&v4.ip) {
                out.push(v4.ip);
            }
        }
    }
    out
}

/// Sends `pkt` to each of `to`, [`SWEEP_BURST`] at a time with [`SWEEP_PAUSE`] between bursts.
/// Returns how many went out.
fn send_paced(sock: &UdpSocket, pkt: &[u8], to: &[SocketAddr]) -> usize {
    let mut sent = 0;
    for (i, burst) in to.chunks(SWEEP_BURST).enumerate() {
        if i > 0 {
            std::thread::sleep(SWEEP_PAUSE);
        }
        sent += burst
            .iter()
            .filter(|t| sock.send_to(pkt, t).is_ok())
            .count();
    }
    sent
}

/// Sends SRCH to `targets` (again every [`RESEND_EVERY`]) and to `sweep` (paced, again every
/// [`SWEEP_RESEND_EVERY`]) and gathers the answers until `timeout`, one per IP. Stops early when
/// `done` says an answer is the one wanted.
fn ask(
    targets: &[SocketAddr],
    sweep: &[SocketAddr],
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
    // A phone may refuse every broadcast: then the sweep alone has to get out.
    let first = send_all(&sock) + send_paced(&sock, &pkt, sweep);
    if first == 0 {
        return Err(anyhow!("could not send SRCH to any of {targets:?}"));
    }
    let end = Instant::now() + timeout;
    let mut next_send = Instant::now() + RESEND_EVERY;
    let mut next_sweep = Instant::now() + SWEEP_RESEND_EVERY;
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
        if !sweep.is_empty() && now >= next_sweep {
            send_paced(&sock, &pkt, sweep);
            next_sweep = now + SWEEP_RESEND_EVERY;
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
pub fn bare_host(host: &str) -> String {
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

/// How often a WAKEUP is sent, and how far apart.
pub const WAKE_SENDS: u32 = 4;
const WAKE_GAP: Duration = Duration::from_millis(600);

/// Wakes a PS4 in rest mode: a WAKEUP to UDP 987, never broadcast (the credential stays off the
/// rest of the network). A console never acknowledges it: success means that the system took the
/// datagram, and whether the PS4 woke shows in its next status (200 instead of 620).
///
/// It is sent [`WAKE_SENDS`] times, the first before this returns and the others from a thread of
/// their own: one datagram can get lost, on Wi-Fi above all, and nobody would notice. A PS4 that
/// is awake ignores the repeats. A computer with several networks sends it from its usual one and
/// from each other one the PS4 is in ([`other_ways`]). The credential is never logged.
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
    send_wake(wakeup_packet(credential), addr, WAKE_GAP)
}

/// This computer's addresses in the network `to` is in, without the one the system sends from by
/// itself: with a cable, Wi-Fi and virtual adapters its choice can be one that doesn't reach it.
fn other_ways(to: SocketAddr) -> Vec<Ipv4Addr> {
    let SocketAddr::V4(dst) = to else {
        return Vec::new();
    };
    let usual = usual_way(to);
    let mut out: Vec<Ipv4Addr> = Vec::new();
    for i in if_addrs::get_if_addrs().unwrap_or_default() {
        if let if_addrs::IfAddr::V4(v4) = &i.addr {
            if !i.is_loopback()
                && Some(std::net::IpAddr::V4(v4.ip)) != usual
                && !out.contains(&v4.ip)
                && same_lan(v4.ip, v4.netmask, *dst.ip())
            {
                out.push(v4.ip);
            }
        }
    }
    out
}

/// The address the system sends to `to` from.
fn usual_way(to: SocketAddr) -> Option<std::net::IpAddr> {
    UdpSocket::bind("0.0.0.0:0")
        .and_then(|s| s.connect(to).and_then(|()| s.local_addr()))
        .map(|a| a.ip())
        .ok()
}

/// `dst` is another device in the network of `ip`/`mask`.
fn same_lan(ip: Ipv4Addr, mask: Ipv4Addr, dst: Ipv4Addr) -> bool {
    ip != dst && broadcast_of(ip, mask).is_some_and(|b| broadcast_of(dst, mask) == Some(b))
}

fn send_wake(packet: Vec<u8>, addr: SocketAddr, gap: Duration) -> Result<()> {
    let mut ways = vec![UdpSocket::bind("0.0.0.0:0").map_err(|e| anyhow!("bind: {e}"))?];
    // An adapter that is down is listed too on Windows: binding to its address fails.
    ways.extend(
        other_ways(addr)
            .into_iter()
            .filter_map(|ip| UdpSocket::bind((ip, 0)).ok()),
    );
    let round = move |ways: &[UdpSocket], n: u32| {
        let mut sent = Err(anyhow!("no way"));
        for s in ways {
            match s.send_to(&packet, addr) {
                Ok(_) => {
                    // Once per way, in every log: a PS4 that stays asleep is often one this
                    // computer sends to from the wrong network.
                    if n == 1 {
                        let from = s
                            .local_addr()
                            .ok()
                            .map(|a| a.ip())
                            .filter(|ip| !ip.is_unspecified())
                            .or_else(|| usual_way(addr))
                            .map_or_else(|| "?".into(), |ip| ip.to_string());
                        crate::clog!(Info, "wake", "ddp: WAKEUP sent to {addr} from {from}");
                    }
                    sent = Ok(());
                }
                Err(e) => {
                    let from = s.local_addr().map(|a| a.to_string()).unwrap_or_default();
                    crate::clog!(Debug, "wake", "ddp: {addr}: WAKEUP {n} from {from}: {e}");
                    if sent.is_err() {
                        sent = Err(anyhow!("could not send WAKEUP to {addr}: {e}"));
                    }
                }
            }
        }
        sent
    };
    round(&ways, 1)?;
    let again = move || {
        for n in 2..=WAKE_SENDS {
            std::thread::sleep(gap);
            let _ = round(&ways, n);
        }
        // Open a little longer: closing the socket can drop what it still has to send.
        std::thread::sleep(gap);
    };
    if let Err(e) = std::thread::Builder::new()
        .name("ddp-wake".into())
        .spawn(again)
    {
        crate::clog!(Warn, "wake", "ddp: {addr}: WAKEUP sent once only: {e}");
    }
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
        let found = discover_at(&[ps4], &[], "127.0.0.1:0", Duration::from_millis(1200)).unwrap();
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].ip, "127.0.0.1");
        assert_eq!(found[0].status.system_version, "09008031");
    }

    #[test]
    fn discover_leaves_out_a_ps5() {
        let ps5 = fake_console("HTTP/1.1 200 Ok\nhost-type:PS5\n", 4);
        let found = discover_at(&[ps5], &[], "127.0.0.1:0", Duration::from_millis(400)).unwrap();
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn the_sweep_covers_the_private_slash_24s_once() {
        let ip = Ipv4Addr::new;
        let locals = [
            ip(192, 168, 1, 20),
            ip(8, 8, 8, 8),
            ip(169, 254, 3, 4),
            ip(100, 64, 0, 9),
            ip(192, 168, 1, 21),
        ];
        let nets = nets_to_sweep(&locals, &[[10, 0, 0], [192, 168, 1]]);
        assert_eq!(nets, vec![[192, 168, 1], [10, 0, 0]]);
        let many: Vec<[u8; 3]> = (0..10).map(|i| [10, 0, i]).collect();
        assert_eq!(nets_to_sweep(&[], &many).len(), MAX_SWEEP_NETS);

        let t = sweep_targets(&[[192, 168, 1]], &[ip(192, 168, 1, 20)], DDP_PORT);
        let has = |d: u8| t.contains(&SocketAddr::from((ip(192, 168, 1, d), DDP_PORT)));
        assert_eq!(t.len(), 253);
        assert!(t.iter().all(|a| a.port() == DDP_PORT));
        assert!(!has(20) && !has(0) && !has(255));
        assert!(has(1) && has(254));
    }

    #[test]
    fn a_network_to_sweep_is_a_private_slash_24() {
        assert_eq!(parse_subnet("192.168.1.0/24"), Ok([192, 168, 1]));
        assert_eq!(parse_subnet(" 10.0.5.77 "), Ok([10, 0, 5]));
        assert_eq!(parse_subnet("172.16.3"), Ok([172, 16, 3]));
        assert!(parse_subnet("8.8.8.0/24")
            .unwrap_err()
            .contains("not a private"));
        assert!(parse_subnet("192.168.1.0/16").is_err());
        assert!(parse_subnet("192.168").is_err());
        assert!(parse_subnet("192.168.1.300").is_err());
        assert!(parse_subnet("").is_err());
    }

    #[test]
    fn the_sweep_is_paced_in_bursts() {
        let sock = UdpSocket::bind("127.0.0.1:0").unwrap();
        let sink = UdpSocket::bind("127.0.0.1:0").unwrap();
        let to = vec![sink.local_addr().unwrap(); SWEEP_BURST * 3];
        let t0 = Instant::now();
        assert_eq!(send_paced(&sock, b"x", &to), SWEEP_BURST * 3);
        // Three bursts: two pauses between them.
        assert!(t0.elapsed() >= SWEEP_PAUSE * 2, "{:?}", t0.elapsed());
    }

    #[test]
    fn the_sweep_alone_finds_a_ps4_among_silent_hosts() {
        let ps4 = fake_console(PS4_REPLY, 8);
        let mut silent = Vec::new();
        let mut sweep = Vec::new();
        for _ in 0..40 {
            let s = UdpSocket::bind("127.0.0.1:0").unwrap();
            sweep.push(s.local_addr().unwrap());
            silent.push(s);
        }
        sweep.insert(17, ps4);
        // No broadcast target at all, as on a phone that refuses broadcast.
        let found = discover_at(&[], &sweep, "127.0.0.1:0", Duration::from_millis(1200)).unwrap();
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].status.host_name, "PS4-Pro");
    }

    #[test]
    fn a_wake_also_leaves_from_the_network_the_ps4_is_in() {
        let ip = |s: &str| s.parse::<Ipv4Addr>().unwrap();
        let (ps4, home) = (ip("192.168.1.50"), ip("255.255.255.0"));
        assert!(same_lan(ip("192.168.1.9"), home, ps4));
        assert!(!same_lan(ip("192.168.2.9"), home, ps4));
        assert!(same_lan(ip("192.168.2.9"), ip("255.255.0.0"), ps4));
        assert!(!same_lan(ps4, home, ps4), "the PS4 itself");
        assert!(!same_lan(ip("10.0.0.2"), ip("0.0.0.0"), ps4), "a tunnel");
        assert!(!same_lan(ip("192.168.1.49"), ip("255.255.255.255"), ps4));
        assert!(other_ways("127.0.0.1:987".parse().unwrap()).is_empty());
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

    /// One lost datagram does not leave the PS4 asleep: the same one comes again, a few times.
    #[test]
    fn a_wakeup_is_sent_several_times() {
        let console = UdpSocket::bind("127.0.0.1:0").unwrap();
        console
            .set_read_timeout(Some(Duration::from_secs(20)))
            .unwrap();
        let packet = super::wakeup_packet("1234abcd");
        let to = console.local_addr().unwrap();
        super::send_wake(packet.clone(), to, Duration::from_millis(20)).unwrap();
        let mut b = [0u8; 512];
        for _ in 0..super::WAKE_SENDS {
            let n = console.recv(&mut b).unwrap();
            assert_eq!(b[..n], packet[..]);
        }
        console
            .set_read_timeout(Some(Duration::from_millis(300)))
            .unwrap();
        assert!(console.recv(&mut b).is_err(), "and no more than that");
    }

    /// A console that does not answer at home is asked where the router then sends it.
    #[test]
    fn a_console_away_on_tailscale_is_asked_there() {
        let console = UdpSocket::bind("127.0.0.1:0").unwrap();
        let away = console.local_addr().unwrap();
        let t = std::thread::spawn(move || {
            let mut b = [0u8; 256];
            let (_, from) = console.recv_from(&mut b).unwrap();
            console
                .send_to(b"HTTP/1.1 200 Ok\nhost-type:PS4\n", from)
                .unwrap();
        });
        // TEST-NET: nothing answers at "home".
        crate::route::tests::away_after_home_fails("192.0.2.248", away);
        let st = probe("192.0.2.248", Duration::from_millis(300)).expect("answered away");
        assert_eq!(st.code, 200);
        t.join().unwrap();
        assert!(probe("192.0.2.247", Duration::from_millis(200)).is_err());
    }
}
