//! The network check: `GET /api/net/doctor`, and the speed test, `POST /api/net/speed-test`,
//! `GET /api/net/speed-test/{id}`, `POST /api/net/speed-test/{id}/cancel`.
//!
//! The check answers "why is it slow?" with facts the app judges (lib/netDoctor.ts): the link of
//! this computer that carries traffic to the PS4 (cable, Wi-Fi, a VPN or a virtual adapter; a
//! cable's speed and the MTU), and how long a connection to the PS4's helper takes to open. What
//! could not be read carries a `skip` code and the reason: never a guess. The PS4's own link is
//! not read (the helper does not report it).
//!
//! The speed test measures what a real copy gets, with the same upload and download the app
//! uses: a file of random bytes is written here, uploaded into `/data/ps4upload/speedtest` on the
//! PS4, read back, and removed from both sides whatever happens. It refuses while an upload or a
//! queue item runs on that PS4 (both would be slower and the figures wrong), and it ignores the
//! upload speed limit.

use std::collections::HashMap;
use std::net::{Ipv4Addr, SocketAddr, TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ava1::send::Progress;
use axum::extract::{Path as UrlPath, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::{api_err, AppState};

/// Where the test file goes on the PS4.
pub const PS4_DIR: &str = "/data/ps4upload/speedtest";
pub const FILE_NAME: &str = "ps4upload-speedtest.bin";
pub const MIN_MIB: u64 = 8;
pub const MAX_MIB: u64 = 1024;
pub const DEFAULT_MIB: u64 = 128;
/// A finished test is kept this long for the app to read.
const KEEP: Duration = Duration::from_secs(30 * 60);

// ── The check ──────────────────────────────────────────────────────────────────────────────

/// What kind of link carries the traffic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LinkKind {
    Wired,
    Wifi,
    /// A VPN or tunnel adapter: traffic to the PS4 is wrapped and sent elsewhere first.
    Vpn,
    /// A bridge, a container's virtual cable or a virtual-machine switch.
    Virtual,
    Unknown,
}

/// This computer's link toward the PS4, as far as it could be read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Link {
    pub iface: Option<String>,
    pub kind: LinkKind,
    /// A cable's negotiated speed in Mb/s, when the system says.
    pub link_mbps: Option<u64>,
    pub mtu: Option<u32>,
    /// Why it could not be read: `mobile`, `container`, `no_route`, `unreadable`.
    pub skip: Option<&'static str>,
    pub detail: Option<String>,
}

impl Link {
    fn skipped(code: &'static str, detail: impl Into<String>) -> Link {
        let detail = detail.into();
        Link {
            iface: None,
            kind: LinkKind::Unknown,
            link_mbps: None,
            mtu: None,
            skip: Some(code),
            detail: (!detail.is_empty()).then_some(detail),
        }
    }
}

pub(crate) fn in_container() -> bool {
    Path::new("/.dockerenv").exists() || Path::new("/run/.containerenv").exists()
}

fn resolve(host: &str, port: u16) -> Option<SocketAddr> {
    (host, port).to_socket_addrs().ok()?.find(|a| a.is_ipv4())
}

/// Times opening a connection to the helper's port a few times: the middle time in ms and how
/// many opened. A connection opens in the PS4's network stack, so this is the network's round
/// trip even while the helper is busy.
pub fn reply_time(host: &str, tries: usize) -> (Option<u64>, usize) {
    let Some(target) = resolve(host, ps4upload_core::HELPER_PORT) else {
        return (None, 0);
    };
    let mut samples = Vec::new();
    for _ in 0..tries {
        let t = Instant::now();
        match TcpStream::connect_timeout(&target, Duration::from_millis(1500)) {
            Ok(s) => {
                samples.push(t.elapsed().as_millis() as u64);
                drop(s);
            }
            Err(_) => break,
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    let n = samples.len();
    samples.sort_unstable();
    (samples.get(n / 2).copied(), n)
}

/// Everything the check reads. Blocking: it runs a command or two on this computer.
pub fn gather(addr: &str) -> serde_json::Value {
    let host = ps4upload_ava1::client::host_of(addr);
    let ip = resolve(&host, 1).and_then(|a| match a.ip() {
        std::net::IpAddr::V4(v4) => Some(v4),
        std::net::IpAddr::V6(_) => None,
    });
    let container = in_container();
    let link = match ip {
        None => Link::skipped("no_route", format!("{host} is not an IPv4 address")),
        Some(ip) => {
            let mut l = host_link_toward(ip);
            if container && matches!(l.kind, LinkKind::Virtual | LinkKind::Unknown) {
                l.skip = Some("container");
            }
            l
        }
    };
    let (reply_ms, samples) = reply_time(&host, 5);
    json!({
        "host": link,
        "in_container": container,
        "reply_ms": reply_ms,
        "reply_samples": samples,
    })
}

/// This computer's way to an address that does not answer: what the app says instead of "check
/// your network". What could not be read is null, never a guess.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WayFacts {
    /// The VPN or tunnel the connection would go through.
    pub vpn: Option<String>,
    /// Whether the address is on one of this computer's own networks. Null when that says nothing:
    /// a Tailscale or internet address, or an engine in a container (it sees only the container's).
    pub same_network: Option<bool>,
    /// This computer's own address on the way there.
    pub own: Option<String>,
}

fn way_to(addr: &str) -> WayFacts {
    let host = ps4upload_ava1::client::host_of(addr);
    let Some(std::net::IpAddr::V4(ip)) = resolve(&host, 1).map(|a| a.ip()) else {
        return WayFacts {
            vpn: None,
            same_network: None,
            own: None,
        };
    };
    let container = in_container();
    // Asks the system which address it would send from; nothing is sent.
    let own = std::net::UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))
        .and_then(|s| s.connect((ip, 9)).and_then(|()| s.local_addr()))
        .ok()
        .map(|a| a.ip().to_string())
        .filter(|_| !container);
    let nets: Vec<(Ipv4Addr, u8)> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|i| match i.addr {
            if_addrs::IfAddr::V4(a) => Some((a.ip, a.prefixlen)),
            if_addrs::IfAddr::V6(_) => None,
        })
        .collect();
    WayFacts {
        vpn: vpn_in_the_way(&host_link_toward(ip), ip),
        same_network: (!container).then(|| on_own_network(ip, &nets)).flatten(),
        own,
    }
}

/// A tunnel on the way to a home address. On the way to a Tailscale address it is the way.
fn vpn_in_the_way(link: &Link, ip: Ipv4Addr) -> Option<String> {
    (link.kind == LinkKind::Vpn && ip.is_private())
        .then(|| link.iface.clone())
        .flatten()
}

fn on_own_network(ip: Ipv4Addr, own: &[(Ipv4Addr, u8)]) -> Option<bool> {
    if !ip.is_private() {
        return None;
    }
    // A /32 is a tunnel's end, not a network.
    let mut nets = own
        .iter()
        .filter(|(a, prefix)| !a.is_loopback() && !a.is_link_local() && (1..32).contains(prefix))
        .peekable();
    // No address at all (the list could not be read, or no network): nothing to compare with.
    nets.peek()?;
    Some(nets.any(|(a, prefix)| {
        let mask = u32::MAX << (32 - u32::from(*prefix));
        u32::from(*a) & mask == u32::from(ip) & mask
    }))
}

#[cfg(any(target_os = "android", target_os = "ios"))]
fn host_link_toward(_ip: Ipv4Addr) -> Link {
    Link::skipped("mobile", "")
}

#[cfg(target_os = "linux")]
fn host_link_toward(ip: Ipv4Addr) -> Link {
    let routes = match std::fs::read_to_string("/proc/net/route") {
        Ok(t) => t,
        Err(e) => return Link::skipped("unreadable", format!("/proc/net/route: {e}")),
    };
    let Some(iface) = linux_route_iface(&routes, ip) else {
        return Link::skipped("no_route", "");
    };
    let dir = |i: &str| Path::new("/sys/class/net").join(i);
    let read = |i: &str, f: &str| {
        std::fs::read_to_string(dir(i).join(f))
            .ok()
            .map(|s| s.trim().to_string())
    };
    let facts = |i: &str| LinuxIf {
        name: i.to_string(),
        wireless: dir(i).join("wireless").exists() || dir(i).join("phy80211").exists(),
        physical: dir(i).join("device").exists(),
        speed: read(i, "speed"),
        mtu: read(i, "mtu"),
    };
    let mut f = facts(&iface);
    // A bridge with one physical member is judged by that member.
    if dir(&iface).join("bridge").exists() {
        let members: Vec<LinuxIf> = std::fs::read_dir(dir(&iface).join("brif"))
            .map(|rd| {
                rd.filter_map(|e| e.ok())
                    .map(|e| facts(&e.file_name().to_string_lossy()))
                    .filter(|m| m.physical)
                    .collect()
            })
            .unwrap_or_default();
        if let [one] = members.as_slice() {
            f = LinuxIf {
                mtu: f.mtu.clone(),
                ..one.clone()
            };
        }
    }
    linux_classify(&f)
}

#[cfg(target_os = "macos")]
fn host_link_toward(ip: Ipv4Addr) -> Link {
    let Some(route) = run("/sbin/route", &["-n", "get", &ip.to_string()]) else {
        return Link::skipped("unreadable", "route did not answer");
    };
    let Some(iface) = mac_route_iface(&route) else {
        return Link::skipped("no_route", "");
    };
    let ports = run("/usr/sbin/networksetup", &["-listallhardwareports"]).unwrap_or_default();
    let ifconfig = run("/sbin/ifconfig", &[&iface]).unwrap_or_default();
    mac_classify(&iface, &ports, &ifconfig)
}

#[cfg(windows)]
fn host_link_toward(ip: Ipv4Addr) -> Link {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let child = std::process::Command::new("powershell")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            &windows_script(ip),
        ])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
    let Ok(mut child) = child else {
        return Link::skipped("unreadable", "PowerShell did not start");
    };
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if started.elapsed() < Duration::from_secs(12) => {
                std::thread::sleep(Duration::from_millis(100))
            }
            _ => {
                let _ = child.kill();
                return Link::skipped("unreadable", "PowerShell did not answer");
            }
        }
    }
    match child.wait_with_output() {
        Ok(out) if out.status.success() => windows_classify(&String::from_utf8_lossy(&out.stdout)),
        Ok(out) => Link::skipped(
            "unreadable",
            format!("PowerShell exited with {}", out.status),
        ),
        Err(e) => Link::skipped("unreadable", e.to_string()),
    }
}

#[cfg(not(any(
    target_os = "android",
    target_os = "ios",
    target_os = "linux",
    target_os = "macos",
    windows
)))]
fn host_link_toward(_ip: Ipv4Addr) -> Link {
    Link::skipped("unreadable", "not read on this system")
}

/// Runs a system tool and returns what it printed, or `None` when it failed.
#[cfg(target_os = "macos")]
fn run(prog: &str, args: &[&str]) -> Option<String> {
    let out = std::process::Command::new(prog)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Names that are tunnels whatever the system: VPN clients, WireGuard, PPP.
#[cfg_attr(not(test), allow(dead_code))] // this platform's reader may not use it; tested everywhere
fn is_tunnel_name(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    [
        "tun",
        "tap",
        "utun",
        "wg",
        "ppp",
        "ipsec",
        "tailscale",
        "zt",
    ]
    .iter()
    .any(|p| n.starts_with(p))
}

/// The interface Linux routes `ip` through: the longest matching prefix in /proc/net/route
/// (lowest metric on a tie). The table's addresses are the kernel's in-memory words in hex.
#[cfg_attr(not(test), allow(dead_code))]
pub fn linux_route_iface(table: &str, ip: Ipv4Addr) -> Option<String> {
    let target = u32::from_ne_bytes(ip.octets());
    let mut best: Option<(u32, u32, String)> = None;
    for line in table.lines().skip(1) {
        let f: Vec<&str> = line.split_whitespace().collect();
        if f.len() < 8 {
            continue;
        }
        let (Ok(dest), Ok(flags), Ok(metric), Ok(mask)) = (
            u32::from_str_radix(f[1], 16),
            u32::from_str_radix(f[3], 16),
            f[6].parse::<u32>(),
            u32::from_str_radix(f[7], 16),
        ) else {
            continue;
        };
        const RTF_UP: u32 = 0x1;
        if flags & RTF_UP == 0 || target & mask != dest & mask {
            continue;
        }
        let len = mask.count_ones();
        let better = match &best {
            None => true,
            Some((l, m, _)) => len > *l || (len == *l && metric < *m),
        };
        if better {
            best = Some((len, metric, f[0].to_string()));
        }
    }
    best.map(|(_, _, i)| i)
}

/// What /sys/class/net says about one interface.
#[derive(Debug, Clone, Default)]
#[cfg_attr(not(test), allow(dead_code))]
pub struct LinuxIf {
    pub name: String,
    pub wireless: bool,
    /// Backed by a device (a real network card), not a bridge, veth or tunnel.
    pub physical: bool,
    /// The `speed` file's text (Mb/s; `-1` or absent when unknown).
    pub speed: Option<String>,
    pub mtu: Option<String>,
}

#[cfg_attr(not(test), allow(dead_code))]
pub fn linux_classify(f: &LinuxIf) -> Link {
    let kind = if f.wireless {
        LinkKind::Wifi
    } else if is_tunnel_name(&f.name) {
        LinkKind::Vpn
    } else if f.physical {
        LinkKind::Wired
    } else {
        LinkKind::Virtual
    };
    let speed = f
        .speed
        .as_deref()
        .and_then(|s| s.parse::<i64>().ok())
        .filter(|&s| s > 0 && s < 1_000_000)
        .map(|s| s as u64);
    Link {
        iface: Some(f.name.clone()),
        kind,
        // A Wi-Fi card's figure is a radio rate, not comparable with a cable's.
        link_mbps: if kind == LinkKind::Wired { speed } else { None },
        mtu: f.mtu.as_deref().and_then(|m| m.parse().ok()),
        skip: None,
        detail: None,
    }
}

/// `route -n get` on macOS: the `interface:` line.
#[cfg_attr(not(test), allow(dead_code))]
pub fn mac_route_iface(text: &str) -> Option<String> {
    text.lines().find_map(|l| {
        l.trim()
            .strip_prefix("interface:")
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    })
}

/// The hardware port `networksetup -listallhardwareports` names for `device`.
#[cfg_attr(not(test), allow(dead_code))]
pub fn mac_hardware_port(text: &str, device: &str) -> Option<String> {
    let mut port: Option<String> = None;
    for l in text.lines() {
        let l = l.trim();
        if let Some(p) = l.strip_prefix("Hardware Port:") {
            port = Some(p.trim().to_string());
        } else if let Some(d) = l.strip_prefix("Device:") {
            if d.trim() == device {
                return port;
            }
        }
    }
    None
}

/// From `ifconfig <iface>` on macOS: the MTU, and the negotiated speed from the media line.
#[cfg_attr(not(test), allow(dead_code))]
pub fn mac_ifconfig(text: &str) -> (Option<u32>, Option<u64>) {
    let mtu = text
        .split_whitespace()
        .skip_while(|w| *w != "mtu")
        .nth(1)
        .and_then(|m| m.parse().ok());
    let media = text.lines().find_map(|l| {
        let l = l.trim();
        let rest = l.strip_prefix("media:")?;
        let inside = rest.split_once('(').map(|(_, r)| r).unwrap_or(rest);
        inside.split_whitespace().find_map(media_mbps)
    });
    (mtu, media)
}

/// "1000baseT" -> 1000, "10Gbase-T" -> 10000, "2500Base-T" -> 2500; anything else is none.
#[cfg_attr(not(test), allow(dead_code))]
fn media_mbps(word: &str) -> Option<u64> {
    let w = word.trim_start_matches('(').to_ascii_lowercase();
    let digits: String = w.chars().take_while(|c| c.is_ascii_digit()).collect();
    let n: u64 = digits.parse().ok()?;
    let rest = &w[digits.len()..];
    if rest.starts_with("gbase") {
        Some(n * 1000)
    } else if rest.starts_with("base") {
        Some(n)
    } else {
        None
    }
}

#[cfg_attr(not(test), allow(dead_code))]
pub fn mac_classify(iface: &str, ports: &str, ifconfig: &str) -> Link {
    let (mtu, mbps) = mac_ifconfig(ifconfig);
    let port = mac_hardware_port(ports, iface);
    let kind = match port.as_deref().map(str::to_ascii_lowercase) {
        Some(p) if p.contains("wi-fi") || p.contains("airport") => LinkKind::Wifi,
        Some(p) if p.contains("bridge") => LinkKind::Virtual,
        Some(p) if p.contains("ethernet") || p.contains("lan") => LinkKind::Wired,
        _ if is_tunnel_name(iface) => LinkKind::Vpn,
        _ if iface.starts_with("bridge") || iface.starts_with("vmenet") => LinkKind::Virtual,
        // A port macOS does not list: a speed on the media line still says it is a cable.
        _ if mbps.is_some() => LinkKind::Wired,
        _ => LinkKind::Unknown,
    };
    Link {
        iface: Some(iface.to_string()),
        kind,
        link_mbps: if kind == LinkKind::Wired { mbps } else { None },
        mtu,
        skip: (kind == LinkKind::Unknown).then_some("unreadable"),
        detail: (kind == LinkKind::Unknown).then(|| format!("interface {iface}")),
    }
}

/// The PowerShell that finds the adapter Windows routes `ip` through and reads it.
#[cfg_attr(not(test), allow(dead_code))]
pub fn windows_script(ip: Ipv4Addr) -> String {
    format!(
        "$ErrorActionPreference='Stop'\n\
         $r = Find-NetRoute -RemoteIPAddress '{ip}' | Where-Object {{ $_.InterfaceIndex }} | Select-Object -First 1\n\
         $a = Get-NetAdapter -InterfaceIndex $r.InterfaceIndex -ErrorAction SilentlyContinue\n\
         $i = Get-NetIPInterface -InterfaceIndex $r.InterfaceIndex -AddressFamily IPv4 -ErrorAction SilentlyContinue\n\
         [pscustomobject]@{{ alias = $r.InterfaceAlias; desc = $a.InterfaceDescription; \
         media = $a.PhysicalMediaType; speed = $a.ReceiveLinkSpeed; hw = $a.HardwareInterface; \
         mtu = $i.NlMtu }} | ConvertTo-Json -Compress\n"
    )
}

/// Reads the script's JSON. `speed` is in bits per second; `media` is the physical medium.
#[cfg_attr(not(test), allow(dead_code))]
pub fn windows_classify(text: &str) -> Link {
    let v: serde_json::Value =
        match serde_json::from_str(text.trim_start_matches('\u{feff}').trim()) {
            Ok(v) => v,
            Err(e) => return Link::skipped("unreadable", e.to_string()),
        };
    let s = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
    let alias = s("alias");
    let desc = s("desc").to_ascii_lowercase();
    let media = s("media").to_ascii_lowercase();
    let hw = v.get("hw").and_then(|x| x.as_bool());
    let speed_mbps = v
        .get("speed")
        .and_then(|x| x.as_u64())
        .filter(|&b| b > 0)
        .map(|b| b / 1_000_000);
    let mtu = v
        .get("mtu")
        .and_then(|x| x.as_u64())
        .and_then(|m| u32::try_from(m).ok());
    let tunnel = [
        "vpn",
        "wireguard",
        "tap-",
        "tunnel",
        "openvpn",
        "tailscale",
        "zerotier",
    ]
    .iter()
    .any(|w| desc.contains(w));
    let kind = if media.contains("802.11") || media.contains("wireless") {
        LinkKind::Wifi
    } else if tunnel {
        LinkKind::Vpn
    } else if desc.contains("hyper-v") || desc.contains("virtual") || hw == Some(false) {
        LinkKind::Virtual
    } else if media.contains("802.3") {
        LinkKind::Wired
    } else {
        LinkKind::Unknown
    };
    Link {
        iface: (!alias.is_empty()).then_some(alias.clone()),
        kind,
        link_mbps: if kind == LinkKind::Wired {
            speed_mbps
        } else {
            None
        },
        mtu,
        skip: (kind == LinkKind::Unknown).then_some("unreadable"),
        detail: (kind == LinkKind::Unknown).then(|| format!("adapter {alias}")),
    }
}

#[derive(Deserialize)]
pub struct DoctorQuery {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
}

/// `GET /api/net/doctor?addr=` → `{host:{iface, kind: wired|wifi|vpn|virtual|unknown, link_mbps,
/// mtu, skip, detail}, in_container, reply_ms, reply_samples}`: this computer's link toward the
/// PS4 and how long a connection to the PS4's helper takes to open. Nothing is sent to the PS4.
pub async fn doctor(Query(q): Query<DoctorQuery>) -> Response {
    let Some(addr) = crate::need_addr(q.addr) else {
        return crate::missing_addr();
    };
    match tokio::task::spawn_blocking(move || gather(&addr)).await {
        Ok(v) => Json(v).into_response(),
        Err(e) => api_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", e.to_string()),
    }
}

/// `GET /api/net/way?addr=` → `{vpn, same_network, own}`: this computer's way to a PS4 that does not
/// answer: a VPN the connection would go through, whether the address is on one of this computer's
/// networks, and this computer's own address there. Null: not known. Nothing is sent to the PS4.
pub async fn way(Query(q): Query<DoctorQuery>) -> Response {
    let Some(addr) = crate::need_addr(q.addr) else {
        return crate::missing_addr();
    };
    match tokio::task::spawn_blocking(move || way_to(&addr)).await {
        Ok(v) => Json(v).into_response(),
        Err(e) => api_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", e.to_string()),
    }
}

// ── The speed test ─────────────────────────────────────────────────────────────────────────

#[derive(Clone, Debug, Serialize)]
pub struct TestView {
    pub id: String,
    pub addr: String,
    /// `running`, `done`, `failed` or `cancelled`.
    pub state: &'static str,
    /// `preparing`, `upload`, `download`, `cleanup`, `done`.
    pub phase: &'static str,
    pub bytes: u64,
    /// Bytes moved in the phase running now.
    pub moved: u64,
    pub up_bps: Option<u64>,
    pub down_bps: Option<u64>,
    pub error: Option<String>,
    pub reason: Option<&'static str>,
    /// Whether the files were removed from the PS4 at the end.
    pub cleaned: Option<bool>,
}

struct Test {
    view: Mutex<TestView>,
    cancel: Arc<AtomicBool>,
    ended: Mutex<Option<Instant>>,
}

#[derive(Default)]
pub struct SpeedTests {
    tests: Mutex<HashMap<String, Arc<Test>>>,
    next: AtomicU64,
}

fn host_key(addr: &str) -> String {
    ps4upload_ava1::client::host_of(addr).to_ascii_lowercase()
}

impl SpeedTests {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, Arc<Test>>> {
        self.tests.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Forgets tests that ended long ago.
    fn tidy(&self) {
        self.lock().retain(|_, t| {
            t.ended
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .is_none_or(|at| at.elapsed() < KEEP)
        });
    }

    pub(crate) fn running_on(&self, addr: &str) -> bool {
        let key = host_key(addr);
        self.lock().values().any(|t| {
            let v = t.view.lock().unwrap_or_else(|e| e.into_inner());
            v.state == "running" && host_key(&v.addr) == key
        })
    }
}

impl Test {
    fn set(&self, f: impl FnOnce(&mut TestView)) {
        f(&mut self.view.lock().unwrap_or_else(|e| e.into_inner()));
    }

    fn view(&self) -> TestView {
        self.view.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

/// Writes `mib` MiB that do not compress (a transfer of zeros would measure nothing).
fn write_random_file(path: &Path, mib: u64) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut f = std::io::BufWriter::new(std::fs::File::create(path)?);
    let mut x: u64 = 0x9E37_79B9_7F4A_7C15
        ^ std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(1);
    let mut block = vec![0u8; 1 << 20];
    for _ in 0..mib {
        for chunk in block.as_chunks_mut::<8>().0 {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            *chunk = x.to_le_bytes();
        }
        f.write_all(&block)?;
    }
    f.flush()
}

/// Bytes per second over `secs` (none for a time too short to tell).
fn rate(bytes: u64, secs: f64) -> Option<u64> {
    (secs > 0.0005).then(|| (bytes as f64 / secs) as u64)
}

async fn run_test(st: AppState, t: Arc<Test>, addr: String, mib: u64, local: PathBuf) {
    let Some(c) = st.client.clone() else {
        return;
    };
    let bytes = mib << 20;
    t.set(|v| v.bytes = bytes);
    // 1. The file here.
    let path = local.join(FILE_NAME);
    let p = path.clone();
    let made = tokio::task::spawn_blocking(move || write_random_file(&p, mib)).await;
    let outcome: Result<(), (String, &'static str)> = async {
        match made {
            Ok(Ok(())) => {}
            Ok(Err(e)) => {
                return Err((
                    format!("could not write the test file here: {e}"),
                    "internal",
                ))
            }
            Err(e) => return Err((e.to_string(), "internal")),
        }
        if t.cancel.load(Ordering::Relaxed) {
            return Err(("cancelled".into(), "cancelled"));
        }
        // 2. Up, the way an upload goes (a fresh job each time: nothing to resume).
        t.set(|v| v.phase = "upload");
        let job: [u8; 16] = ava1::keys::random_bytes().map_err(|e| (e.to_string(), "internal"))?;
        let progress = Arc::new(Progress::default());
        // No speed limit: the test measures the network.
        let tuning = ps4upload_ava1::Tuning::default();
        let fut = ps4upload_ava1::upload(
            &c,
            &addr,
            job,
            &path,
            PS4_DIR,
            progress.clone(),
            t.cancel.clone(),
            &tuning,
        );
        tokio::pin!(fut);
        // From its first byte, without the time it takes to begin. Looked for often: on a fast
        // network all of a small test is sent in a tenth of a second.
        let began = Instant::now();
        let mut first_byte: Option<Instant> = None;
        let mut tick = tokio::time::interval(Duration::from_millis(2));
        let up = loop {
            tokio::select! {
                r = &mut fut => break r,
                _ = tick.tick() => {
                    let sent = progress.bytes_sent.load(Ordering::Relaxed);
                    if sent > 0 && first_byte.is_none() {
                        first_byte = Some(Instant::now());
                    }
                    t.set(|v| v.moved = sent.min(bytes));
                }
            }
        };
        let up_secs = first_byte.unwrap_or(began).elapsed().as_secs_f64();
        if let Err(e) = up {
            return Err((e.message, e.reason));
        }
        t.set(|v| {
            v.up_bps = rate(bytes, up_secs);
            v.phase = "download";
            v.moved = 0;
        });
        // 3. Down, the way a download goes.
        let remote = format!("{PS4_DIR}/{FILE_NAME}");
        let started = Instant::now();
        let mut off = 0u64;
        loop {
            if t.cancel.load(Ordering::Relaxed) {
                return Err(("cancelled".into(), "cancelled"));
            }
            let r = c
                .fs_read_flags(&addr, &remote, off, ps4upload_ava1::gen::FS_READ_MAX, 0)
                .await
                .map_err(|e| {
                    let f = ps4upload_ava1::classify(&e);
                    (f.message, f.reason)
                })?;
            off += r.data.len() as u64;
            t.set(|v| v.moved = off);
            if r.eof != 0 || r.data.is_empty() {
                break;
            }
        }
        t.set(|v| v.down_bps = rate(off, started.elapsed().as_secs_f64()));
        Ok(())
    }
    .await;
    // 4. Removed from both sides, whatever happened.
    t.set(|v| v.phase = "cleanup");
    let _ = tokio::fs::remove_dir_all(&local).await;
    let cleaned = remove_on_ps4(&c, &addr).await;
    t.set(|v| {
        v.cleaned = Some(cleaned);
        v.phase = "done";
        v.moved = 0;
        match &outcome {
            Ok(()) => v.state = "done",
            Err((_, "cancelled")) => v.state = "cancelled",
            Err((msg, reason)) => {
                v.state = "failed";
                v.error = Some(msg.clone());
                v.reason = Some(reason);
            }
        }
    });
    *t.ended.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
    let v = t.view();
    ps4upload_core::clog!(
        Info,
        "net",
        "speed test {}: {} (up {:?} B/s, down {:?} B/s, cleaned {cleaned})",
        v.id,
        v.state,
        v.up_bps,
        v.down_bps
    );
}

/// Deletes the test folder on the PS4 and waits for the delete to end. Whether it is gone.
async fn remove_on_ps4(c: &ps4upload_ava1::Client, addr: &str) -> bool {
    if let Err(e) = c.fs_stat(addr, PS4_DIR).await {
        // Not there: nothing to remove.
        if e.to_string().ends_with("_errno_2") {
            return true;
        }
    }
    let args = json!({ "path": PS4_DIR }).to_string();
    let Ok(job) = c
        .job_run(addr, ps4upload_ava1::gen::JOB_OP_DELETE, args.as_bytes())
        .await
    else {
        return false;
    };
    // The job list says how it ends: 0 running, 1 done, 2 failed.
    for _ in 0..300 {
        match c.job_list(addr).await {
            Ok(list) => match list.iter().find(|j| j.job_id == job).map(|j| j.state) {
                Some(0) => {}
                Some(1) => return true,
                Some(_) => return false,
                // Gone from the list: done, if the folder is gone too.
                None => return c.fs_stat(addr, PS4_DIR).await.is_err(),
            },
            Err(_) => return false,
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    false
}

#[derive(Deserialize)]
pub struct SpeedBody {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    /// MiB to send and read back: 8 to 1024 (default 128).
    size_mib: Option<u64>,
}

/// `POST /api/net/speed-test {addr, size_mib?}` → 202 with the test (`GET
/// /api/net/speed-test/{id}` follows it). Refused with 409 `busy` while an upload, a queue item
/// or another speed test runs on that PS4.
pub async fn speed_start(State(st): State<AppState>, Json(b): Json<SpeedBody>) -> Response {
    let Some(addr) = crate::need_addr(b.addr) else {
        return crate::missing_addr();
    };
    if st.client.is_none() {
        return crate::no_client();
    }
    let mib = b.size_mib.unwrap_or(DEFAULT_MIB);
    if !(MIN_MIB..=MAX_MIB).contains(&mib) {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            format!("size_mib is {MIN_MIB} to {MAX_MIB}"),
        );
    }
    st.speed_tests.tidy();
    if st.transfers.busy_on(&addr) || st.queue.running_on(&addr) || st.speed_tests.running_on(&addr)
    {
        return api_err(
            StatusCode::CONFLICT,
            "busy",
            "something is uploading or installing on this PS4: the figures would be wrong. Try \
             again once it has finished",
        );
    }
    let n = st.speed_tests.next.fetch_add(1, Ordering::Relaxed) + 1;
    let id = format!("n{}-{n}", crate::logs::now_ms());
    let local = st
        .data_dir
        .clone()
        .unwrap_or_else(std::env::temp_dir)
        .join("speedtest")
        .join(&id);
    let t = Arc::new(Test {
        view: Mutex::new(TestView {
            id: id.clone(),
            addr: addr.clone(),
            state: "running",
            phase: "preparing",
            bytes: mib << 20,
            moved: 0,
            up_bps: None,
            down_bps: None,
            error: None,
            reason: None,
            cleaned: None,
        }),
        cancel: Arc::new(AtomicBool::new(false)),
        ended: Mutex::new(None),
    });
    st.speed_tests.lock().insert(id.clone(), t.clone());
    ps4upload_core::clog!(Info, "net", "speed test {id} to {addr}: {mib} MiB");
    let view = t.view();
    tokio::spawn(run_test(st.clone(), t, addr, mib, local));
    (StatusCode::ACCEPTED, Json(view)).into_response()
}

/// `GET /api/net/speed-test/{id}` → `{id, addr, state: running|done|failed|cancelled, phase:
/// preparing|upload|download|cleanup|done, bytes, moved, up_bps, down_bps, error, reason,
/// cleaned}`.
pub async fn speed_status(State(st): State<AppState>, UrlPath(id): UrlPath<String>) -> Response {
    match st.speed_tests.lock().get(&id) {
        Some(t) => Json(t.view()).into_response(),
        None => api_err(StatusCode::NOT_FOUND, "not_found", "no such speed test"),
    }
}

/// `POST /api/net/speed-test/{id}/cancel` → the test; it stops and removes its files.
pub async fn speed_cancel(State(st): State<AppState>, UrlPath(id): UrlPath<String>) -> Response {
    match st.speed_tests.lock().get(&id) {
        Some(t) => {
            t.cancel.store(true, Ordering::Relaxed);
            Json(t.view()).into_response()
        }
        None => api_err(StatusCode::NOT_FOUND, "not_found", "no such speed test"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROUTES: &str =
        "Iface\tDestination\tGateway \tFlags\tRefCnt\tUse\tMetric\tMask\t\tMTU\tWindow\tIRTT\n\
        wlan0\t00000000\t0101A8C0\t0003\t0\t0\t600\t00000000\t0\t0\t0\n\
        eth0\t00000000\t0101A8C0\t0003\t0\t0\t100\t00000000\t0\t0\t0\n\
        eth0\t0001A8C0\t00000000\t0001\t0\t0\t100\t00FFFFFF\t0\t0\t0\n\
        docker0\t000011AC\t00000000\t0001\t0\t0\t0\t0000FFFF\t0\t0\t0\n\
        tun0\t0000000A\t00000000\t0000\t0\t0\t0\t000000FF\t0\t0\t0\n";

    #[test]
    fn linux_routes_by_the_longest_prefix_then_the_lowest_metric() {
        if cfg!(target_endian = "big") {
            return; // the fixture is a little-endian kernel's table
        }
        let on_lan = linux_route_iface(ROUTES, Ipv4Addr::new(192, 168, 1, 50));
        assert_eq!(on_lan.as_deref(), Some("eth0"));
        let docker = linux_route_iface(ROUTES, Ipv4Addr::new(172, 17, 0, 2));
        assert_eq!(docker.as_deref(), Some("docker0"));
        let away = linux_route_iface(ROUTES, Ipv4Addr::new(8, 8, 8, 8));
        assert_eq!(away.as_deref(), Some("eth0"));
        let down = linux_route_iface(ROUTES, Ipv4Addr::new(10, 0, 0, 5));
        assert_eq!(down.as_deref(), Some("eth0"));
        assert_eq!(
            linux_route_iface("Iface\n", Ipv4Addr::new(1, 2, 3, 4)),
            None
        );
    }

    #[test]
    fn linux_interfaces_are_judged_by_what_sysfs_shows() {
        let cable = linux_classify(&LinuxIf {
            name: "enp3s0".into(),
            physical: true,
            speed: Some("100".into()),
            mtu: Some("1500".into()),
            ..Default::default()
        });
        assert_eq!(
            (cable.kind, cable.link_mbps, cable.mtu),
            (LinkKind::Wired, Some(100), Some(1500))
        );
        let wifi = linux_classify(&LinuxIf {
            name: "wlp2s0".into(),
            physical: true,
            wireless: true,
            speed: Some("866".into()),
            ..Default::default()
        });
        assert_eq!((wifi.kind, wifi.link_mbps), (LinkKind::Wifi, None));
        let veth = linux_classify(&LinuxIf {
            name: "eth0".into(),
            speed: Some("10000".into()),
            ..Default::default()
        });
        assert_eq!(veth.kind, LinkKind::Virtual);
        let vpn = linux_classify(&LinuxIf {
            name: "wg0".into(),
            ..Default::default()
        });
        assert_eq!(vpn.kind, LinkKind::Vpn);
    }

    const PORTS: &str = "\nHardware Port: Ethernet\nDevice: en0\nEthernet Address: aa\n\n\
        Hardware Port: Wi-Fi\nDevice: en1\nEthernet Address: bb\n\n\
        Hardware Port: Thunderbolt Bridge\nDevice: bridge0\nEthernet Address: cc\n\n\
        Hardware Port: USB 10/100/1000 LAN\nDevice: en7\nEthernet Address: dd\n";

    #[test]
    fn macos_names_the_port_and_reads_the_media_line() {
        let route = "   route to: 192.168.1.50\ndestination: 192.168.1.0\n  interface: en7\n";
        assert_eq!(mac_route_iface(route).as_deref(), Some("en7"));
        let ifc = "en7: flags=8863<UP> mtu 1500\n\tmedia: autoselect (100baseTX <full-duplex>)\n";
        let l = mac_classify("en7", PORTS, ifc);
        assert_eq!(
            (l.kind, l.link_mbps, l.mtu),
            (LinkKind::Wired, Some(100), Some(1500))
        );
        let wifi = "en1: flags=8863<UP> mtu 1500\n\tmedia: autoselect\n";
        assert_eq!(mac_classify("en1", PORTS, wifi).kind, LinkKind::Wifi);
        assert_eq!(
            mac_ifconfig("x: mtu 9000\n\tmedia: autoselect (10Gbase-T <full-duplex>)\n"),
            (Some(9000), Some(10_000))
        );
        assert_eq!(
            mac_classify("utun3", PORTS, "utun3: mtu 1380\n").kind,
            LinkKind::Vpn
        );
        assert_eq!(mac_classify("bridge0", PORTS, "").kind, LinkKind::Virtual);
        assert_eq!(
            mac_classify("en9", PORTS, "en9: mtu 1500\n\tmedia: autoselect\n").skip,
            Some("unreadable")
        );
    }

    #[test]
    fn windows_reads_the_adapter_the_route_uses() {
        let cable = r#"{"alias":"Ethernet 3","desc":"Realtek PCIe GbE","media":"802.3","speed":100000000,"hw":true,"mtu":1500}"#;
        let l = windows_classify(cable);
        assert_eq!((l.kind, l.link_mbps), (LinkKind::Wired, Some(100)));
        let wifi = "\u{feff}{\"alias\":\"Wi-Fi\",\"desc\":\"Intel Wi-Fi 6\",\"media\":\"Native 802.11\",\"speed\":1201000000,\"hw\":true,\"mtu\":1500}";
        assert_eq!(windows_classify(wifi).kind, LinkKind::Wifi);
        let vpn = r#"{"alias":"Corp","desc":"WireGuard Tunnel","media":"Unspecified","speed":1,"hw":false,"mtu":1420}"#;
        assert_eq!(windows_classify(vpn).kind, LinkKind::Vpn);
        assert_eq!(windows_classify("not json").skip, Some("unreadable"));
        assert!(windows_script(Ipv4Addr::new(192, 168, 1, 50)).contains("'192.168.1.50'"));
    }

    #[test]
    fn a_tunnel_is_in_the_way_of_a_home_address_only() {
        let l = Link {
            iface: Some("wg0".into()),
            kind: LinkKind::Vpn,
            link_mbps: None,
            mtu: None,
            skip: None,
            detail: None,
        };
        let home = Ipv4Addr::new(192, 168, 1, 50);
        assert_eq!(vpn_in_the_way(&l, home).as_deref(), Some("wg0"));
        assert_eq!(vpn_in_the_way(&l, Ipv4Addr::new(100, 101, 1, 2)), None);
        let cable = Link {
            kind: LinkKind::Wired,
            ..l
        };
        assert_eq!(vpn_in_the_way(&cable, home), None);
    }

    #[test]
    fn another_network_is_said_only_when_it_is_known() {
        let ip = Ipv4Addr::new;
        let mine = [(ip(127, 0, 0, 1), 8), (ip(192, 168, 1, 7), 24)];
        assert_eq!(on_own_network(ip(192, 168, 1, 50), &mine), Some(true));
        assert_eq!(on_own_network(ip(192, 168, 0, 50), &mine), Some(false));
        // Not a home address, or no network of our own to compare with.
        assert_eq!(on_own_network(ip(100, 101, 1, 2), &mine), None);
        assert_eq!(on_own_network(ip(192, 168, 1, 50), &mine[..1]), None);
        assert_eq!(
            on_own_network(ip(10, 0, 0, 2), &[(ip(10, 0, 0, 1), 32)]),
            None
        );
    }

    #[test]
    fn a_rate_needs_some_time() {
        assert_eq!(rate(1000, 0.5), Some(2000));
        assert_eq!(rate(1000, 0.0), None);
    }

    #[test]
    fn the_test_file_does_not_compress() {
        let dir = crate::test_tmp::temp_path(format!("ps4u-st-{}", std::process::id()));
        let f = dir.join("x.bin");
        write_random_file(&f, 1).unwrap();
        let b = std::fs::read(&f).unwrap();
        assert_eq!(b.len(), 1 << 20);
        assert!(b.windows(8).take(1000).any(|w| w != [0u8; 8]));
        assert_ne!(&b[..8], &b[8..16]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
