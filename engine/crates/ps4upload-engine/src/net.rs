//! Who may reach the engine, and where.
//!
//! The engine has no password, so by default it listens on loopback (127.0.0.1) only. A self-
//! hosted engine (the Docker images, engine/README.md) listens on the network instead:
//!
//! - `PS4UPLOAD_BIND`: the address to listen on (`0.0.0.0` for every interface). Unset: loopback.
//! - `PS4UPLOAD_ALLOW_IP`: the other computers that may use it, comma-separated addresses or
//!   ranges (`192.168.1.0/24`). Anyone else gets a 403 that names their address and this
//!   setting. Loopback is always allowed.
//! - `PS4UPLOAD_BASE_URL`: a path the engine answers under (`/ps4`), for a reverse proxy that
//!   hosts it below a path. Unset: the root.
//!
//! Whatever the address, a request a web page on another site makes (its `Origin` is neither
//! this engine nor the app's own) is refused, so a page someone visits cannot drive the engine
//! from their browser.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;

use axum::extract::{ConnectInfo, Request, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

pub const BIND_ENV: &str = "PS4UPLOAD_BIND";
pub const ALLOW_IP_ENV: &str = "PS4UPLOAD_ALLOW_IP";
pub const BASE_URL_ENV: &str = "PS4UPLOAD_BASE_URL";

/// One `PS4UPLOAD_ALLOW_IP` entry: an address (`192.168.1.20`) or a range (`192.168.1.0/24`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AllowRule {
    addr: IpAddr,
    prefix: u8,
}

impl AllowRule {
    pub fn parse(raw: &str) -> Option<Self> {
        let raw = raw.trim();
        let (addr, prefix) = match raw.split_once('/') {
            Some((a, p)) => (
                a.trim().parse::<IpAddr>().ok()?,
                Some(p.trim().parse::<u8>().ok()?),
            ),
            None => (raw.parse::<IpAddr>().ok()?, None),
        };
        let max = if addr.is_ipv4() { 32 } else { 128 };
        let prefix = prefix.unwrap_or(max);
        (prefix <= max).then_some(Self { addr, prefix })
    }

    pub fn contains(&self, ip: IpAddr) -> bool {
        // An IPv4 peer on a dual-stack socket shows up as ::ffff:a.b.c.d.
        let ip = match ip {
            IpAddr::V6(v6) => v6.to_ipv4_mapped().map(IpAddr::V4).unwrap_or(ip),
            v4 => v4,
        };
        match (self.addr, ip) {
            (IpAddr::V4(net), IpAddr::V4(ip)) => {
                let mask = u32::MAX
                    .checked_shl(32 - u32::from(self.prefix))
                    .unwrap_or(0);
                u32::from(net) & mask == u32::from(ip) & mask
            }
            (IpAddr::V6(net), IpAddr::V6(ip)) => {
                let mask = u128::MAX
                    .checked_shl(128 - u32::from(self.prefix))
                    .unwrap_or(0);
                u128::from(net) & mask == u128::from(ip) & mask
            }
            _ => false,
        }
    }
}

impl std::fmt::Display for AllowRule {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let max = if self.addr.is_ipv4() { 32 } else { 128 };
        if self.prefix == max {
            write!(f, "{}", self.addr)
        } else {
            write!(f, "{}/{}", self.addr, self.prefix)
        }
    }
}

/// The rules in a comma-separated list; blank and unreadable entries are left out.
pub fn parse_allow_ips(raw: &str) -> Vec<AllowRule> {
    raw.split(',').filter_map(AllowRule::parse).collect()
}

/// The entries of a list that are not blank and not an address or a range, to warn about.
pub fn invalid_allow_ip_entries(raw: &str) -> Vec<String> {
    raw.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty() && AllowRule::parse(s).is_none())
        .map(str::to_string)
        .collect()
}

/// `PS4UPLOAD_BASE_URL` in one form: `""` for the root, else `/a/b` with no trailing slash.
/// None for something that is not a plain path (a full URL, `..`).
pub fn normalize_base(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_matches('/');
    if trimmed.is_empty() {
        return Some(String::new());
    }
    let ok = trimmed.split('/').all(|seg| {
        !seg.is_empty()
            && seg != "."
            && seg != ".."
            && seg
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-._~".contains(&b))
    });
    ok.then(|| format!("/{trimmed}"))
}

/// The address to listen on: `PS4UPLOAD_BIND`'s address with `port`, else loopback. Err names
/// a value that is not an IP address.
pub fn bind_addr(raw: Option<&str>, port: u16) -> Result<SocketAddr, String> {
    match raw.map(str::trim).filter(|v| !v.is_empty()) {
        None => Ok(SocketAddr::from((Ipv4Addr::LOCALHOST, port))),
        Some(v) => v
            .parse::<IpAddr>()
            .map(|ip| SocketAddr::new(ip, port))
            .map_err(|_| format!("{BIND_ENV}={v} is not an IP address (e.g. 0.0.0.0)")),
    }
}

/// What the network side of the engine is set to.
#[derive(Clone, Debug, Default)]
pub struct NetConfig {
    /// Other computers that may use the API (loopback always may).
    pub allow: Arc<[AllowRule]>,
    /// `""` or a prefix such as `/ps4`.
    pub base: String,
}

impl NetConfig {
    /// From `PS4UPLOAD_ALLOW_IP` and `PS4UPLOAD_BASE_URL`, with a warning for each value that
    /// was left out.
    pub fn from_env() -> (NetConfig, Vec<String>) {
        let mut warnings = Vec::new();
        let allow_raw = std::env::var(ALLOW_IP_ENV).unwrap_or_default();
        let invalid = invalid_allow_ip_entries(&allow_raw);
        if !invalid.is_empty() {
            warnings.push(format!(
                "ignoring {ALLOW_IP_ENV} entries that are not an IP address or range: {}",
                invalid.join(", ")
            ));
        }
        let base_raw = std::env::var(BASE_URL_ENV).unwrap_or_default();
        let base = normalize_base(&base_raw).unwrap_or_else(|| {
            warnings.push(format!(
                "ignoring {BASE_URL_ENV}={base_raw}: it must be a path such as /ps4"
            ));
            String::new()
        });
        (
            NetConfig {
                allow: parse_allow_ips(&allow_raw).into(),
                base,
            },
            warnings,
        )
    }

    /// Whether `peer` may use the engine.
    pub fn peer_allowed(&self, peer: IpAddr) -> bool {
        let peer = match peer {
            IpAddr::V6(v6) => v6.to_ipv4_mapped().map(IpAddr::V4).unwrap_or(peer),
            v4 => v4,
        };
        peer.is_loopback() || self.allow.iter().any(|r| r.contains(peer))
    }
}

/// `host[:port]` of an `Origin` (`http://host:port`), lower-cased.
fn origin_authority(origin: &str) -> Option<String> {
    let (_, rest) = origin.split_once("://")?;
    Some(rest.split('/').next().unwrap_or("").to_ascii_lowercase())
}

/// Whether a browser request may go through: no `Origin` (not a cross-site fetch, or not a
/// browser), the app's own (`crate::ALLOWED_ORIGINS`), or the engine's own page (the `Origin`
/// names the `Host` the request was sent to).
pub fn origin_allowed(headers: &HeaderMap) -> bool {
    let Some(origin) = headers.get(header::ORIGIN) else {
        return true;
    };
    let Ok(origin) = origin.to_str() else {
        return false;
    };
    if crate::ALLOWED_ORIGINS.contains(&origin) {
        return true;
    }
    let Some(o) = origin_authority(origin).filter(|o| !o.is_empty()) else {
        return false;
    };
    // `X-Forwarded-Host`: the name a reverse proxy was reached by. A page cannot set it on a
    // request to another site (a custom header needs a CORS preflight, which fails).
    [header::HOST.as_str(), "x-forwarded-host"]
        .iter()
        .filter_map(|n| headers.get(*n).and_then(|h| h.to_str().ok()))
        .any(|h| {
            h.split(',')
                .next()
                .unwrap_or("")
                .trim()
                .eq_ignore_ascii_case(&o)
        })
}

/// The layer in front of every route. See the module comment.
pub(crate) async fn guard(
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    State(cfg): State<NetConfig>,
    req: Request,
    next: Next,
) -> Response {
    if !cfg.peer_allowed(peer.ip()) {
        let ip = peer.ip();
        ps4upload_core::clog!(
            Warn,
            "net",
            "refused {} from {ip}: not in {ALLOW_IP_ENV}",
            req.uri().path()
        );
        return crate::api_err(
            StatusCode::FORBIDDEN,
            "not_allowed",
            format!(
                "this engine refused {ip}. To allow it, restart the engine with \
                 {ALLOW_IP_ENV}={ip} (or a range such as 192.168.1.0/24). Only do this on a \
                 network you trust: the engine has no password."
            ),
        );
    }
    if !origin_allowed(req.headers()) {
        return crate::api_err(
            StatusCode::FORBIDDEN,
            "not_allowed",
            "a page on another site may not use this engine",
        );
    }
    next.run(req).await.into_response()
}

/// `ps4upload-engine --healthcheck`: 0 when the engine on this computer answers
/// `GET /api/version` with 200, else 1. The container images have no shell or HTTP client, so
/// the engine probes itself. Plain std TCP, no async runtime.
pub fn healthcheck(port: u16, base: &str) -> i32 {
    use std::io::{Read, Write};
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let timeout = std::time::Duration::from_secs(3);
    let ok = (|| -> std::io::Result<bool> {
        let mut s = std::net::TcpStream::connect_timeout(&addr, timeout)?;
        s.set_read_timeout(Some(timeout))?;
        s.set_write_timeout(Some(timeout))?;
        s.write_all(
            format!(
                "GET {base}/api/version HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"
            )
            .as_bytes(),
        )?;
        let mut head = [0u8; 16];
        let n = s.read(&mut head)?;
        Ok(head[..n].starts_with(b"HTTP/1.1 200"))
    })()
    .unwrap_or(false);
    if ok {
        0
    } else {
        eprintln!("[ps4upload-engine] healthcheck: the engine on {addr} did not answer 200");
        1
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    #[test]
    fn rules_parse_addresses_and_ranges() {
        let r = parse_allow_ips(" 192.168.1.0/24 , 10.0.0.5,, junk , ::1 , 10.0.0.0/33");
        assert_eq!(r.len(), 3);
        assert_eq!(r[0].to_string(), "192.168.1.0/24");
        assert_eq!(r[1].to_string(), "10.0.0.5");
        assert!(r[0].contains("192.168.1.77".parse().unwrap()));
        assert!(!r[0].contains("192.168.2.1".parse().unwrap()));
        assert!(r[0].contains("::ffff:192.168.1.9".parse().unwrap()));
        assert_eq!(
            invalid_allow_ip_entries(" 192.168.1.50 , ::1 ,, not-an-ip , 10.0.0.0/33"),
            vec!["not-an-ip".to_string(), "10.0.0.0/33".to_string()]
        );
        assert!(AllowRule::parse("0.0.0.0/0")
            .unwrap()
            .contains("8.8.8.8".parse().unwrap()));
    }

    #[test]
    fn loopback_always_and_others_only_when_listed() {
        let none = NetConfig::default();
        assert!(none.peer_allowed("127.0.0.1".parse().unwrap()));
        assert!(none.peer_allowed("::1".parse().unwrap()));
        assert!(none.peer_allowed("::ffff:127.0.0.1".parse().unwrap()));
        assert!(!none.peer_allowed("192.168.1.20".parse().unwrap()));
        let lan = NetConfig {
            allow: parse_allow_ips("192.168.1.0/24").into(),
            base: String::new(),
        };
        assert!(lan.peer_allowed("192.168.1.20".parse().unwrap()));
        assert!(!lan.peer_allowed("10.0.0.2".parse().unwrap()));
    }

    #[test]
    fn bind_is_loopback_unless_set() {
        assert_eq!(
            bind_addr(None, 19123).unwrap().to_string(),
            "127.0.0.1:19123"
        );
        assert_eq!(
            bind_addr(Some("  "), 19123).unwrap().to_string(),
            "127.0.0.1:19123"
        );
        assert_eq!(
            bind_addr(Some("0.0.0.0"), 1).unwrap().to_string(),
            "0.0.0.0:1"
        );
        assert_eq!(bind_addr(Some("::"), 2).unwrap().to_string(), "[::]:2");
        assert!(bind_addr(Some("everywhere"), 3).is_err());
    }

    #[test]
    fn base_is_a_plain_path_or_nothing() {
        assert_eq!(normalize_base("").as_deref(), Some(""));
        assert_eq!(normalize_base("/").as_deref(), Some(""));
        assert_eq!(normalize_base("ps4/").as_deref(), Some("/ps4"));
        assert_eq!(normalize_base("/a/b/").as_deref(), Some("/a/b"));
        assert_eq!(normalize_base("https://x.example/ps4"), None);
        assert_eq!(normalize_base("/a/../b"), None);
    }

    fn headers(origin: Option<&str>, host: &str) -> HeaderMap {
        let mut h = HeaderMap::new();
        h.insert(header::HOST, HeaderValue::from_str(host).unwrap());
        if let Some(o) = origin {
            h.insert(header::ORIGIN, HeaderValue::from_str(o).unwrap());
        }
        h
    }

    #[test]
    fn only_the_engines_own_page_and_the_app_may_call_from_a_browser() {
        assert!(origin_allowed(&headers(None, "127.0.0.1:19123")));
        assert!(origin_allowed(&headers(
            Some("tauri://localhost"),
            "127.0.0.1:19123"
        )));
        assert!(origin_allowed(&headers(
            Some("http://nas.local:19123"),
            "NAS.local:19123"
        )));
        assert!(!origin_allowed(&headers(
            Some("https://evil.example"),
            "127.0.0.1:19123"
        )));
        assert!(!origin_allowed(&headers(Some("null"), "127.0.0.1:19123")));
        assert!(!origin_allowed(&headers(
            Some("http://nas.local:8080"),
            "nas.local:19123"
        )));
        let mut proxied = headers(Some("https://ps4.example"), "127.0.0.1:19123");
        proxied.insert("x-forwarded-host", HeaderValue::from_static("ps4.example"));
        assert!(origin_allowed(&proxied));
    }
}
