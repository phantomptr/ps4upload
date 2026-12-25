//! Who may reach the engine, and where.
//!
//! The engine has no password. It listens on every interface, because friends' and phones' pages
//! and PS4Upload Play on a console reach it over the home network, and the [`guard`] in front of
//! every route lets a device on the network reach those few paths ([`guest_path`]) and nothing
//! else: the API, the app's pages and `/mcp` are this computer's, by the address the connection
//! really comes from.
//!
//! - `PS4UPLOAD_BIND`: the address to listen on (`127.0.0.1` for this computer only). Unset: every
//!   interface.
//! - `PS4UPLOAD_ALLOW_IP`: the other computers that may use it, comma-separated addresses or
//!   ranges (`192.168.1.0/24`). Anyone else gets a 403 that names their address and this
//!   setting. Loopback is always allowed.
//! - `PS4UPLOAD_BASE_URL`: a path the engine answers under (`/ps4`), for a reverse proxy that
//!   hosts it below a path. Unset: the root.
//! - `PS4UPLOAD_ALLOW_HOST`: more names the engine answers to (`ps4.example.com`,
//!   `*.example.com`), for a reverse proxy on a public name. See below.
//!
//! Whatever the address, a request a web page on another site makes (its `Origin` is neither
//! this engine nor the app's own) is refused, so a page someone visits cannot drive the engine
//! from their browser.
//!
//! A page can also make a browser ask without saying `Origin` (a picture, a link). The browser then
//! says the request is another site's in `Sec-Fetch-Site`, and the API refuses that too, but for
//! the pictures and videos the app's own window shows ([`foreign_page`]).
//!
//! A page can get past that through DNS rebinding: `evil.example` re-points its own name at
//! 127.0.0.1, and its requests then carry a matching `Origin` and `Host`. They do carry that name,
//! so every request's `Host` is checked: loopback names (`localhost`, `*.localhost`), IP literals
//! (nothing can re-point an address; this covers the address in `PS4UPLOAD_BIND`), names public
//! DNS never answers (one label such as `nas`, or below `.local`, `.lan`, `.home.arpa`,
//! `.internal`, `ts.net` and the like), and the names in `PS4UPLOAD_ALLOW_HOST`. Any other name
//! gets a 403 that names it and the setting. `X-Forwarded-Host` (what a reverse proxy was reached
//! by) counts only from a peer listed in `PS4UPLOAD_ALLOW_IP`, and its name is checked the same
//! way.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::extract::{ConnectInfo, Request, State};
use axum::http::{header, HeaderMap, StatusCode, Uri};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

pub const BIND_ENV: &str = "PS4UPLOAD_BIND";
pub const ALLOW_IP_ENV: &str = "PS4UPLOAD_ALLOW_IP";
pub const BASE_URL_ENV: &str = "PS4UPLOAD_BASE_URL";
pub const ALLOW_HOST_ENV: &str = "PS4UPLOAD_ALLOW_HOST";
pub const TRUSTED_PROXY_ENV: &str = "PS4UPLOAD_TRUSTED_PROXY";

/// Routes only this computer may call, whatever `PS4UPLOAD_ALLOW_IP` says (their OpenAPI access
/// is `strict-local`): the raw helper call and the PS4's shell.
pub const STRICT_LOCAL: &[&str] = &["/api/mgmt/call", "/api/ps4/shell/run"];

/// The address a request really comes from: the peer, or, when the peer is a proxy listed in
/// `PS4UPLOAD_TRUSTED_PROXY`, the last address in `X-Forwarded-For` that is not one of those
/// proxies. Without the setting the header is never believed (a client could name anyone).
///
/// None: the header does not say. A part that is not an address ends the search there (what is
/// before it may be the client's own words), and no forwarded client is this computer (loopback)
/// or nobody (`0.0.0.0`).
pub fn client_ip(peer: IpAddr, headers: &HeaderMap, trusted: &[AllowRule]) -> Option<IpAddr> {
    let peer = peer.to_canonical();
    let is_proxy = |ip: IpAddr| trusted.iter().any(|r| r.contains(ip));
    if !is_proxy(peer) {
        return Some(peer);
    }
    let mut client = None;
    for value in headers.get_all("x-forwarded-for").iter().rev() {
        for hop in value.to_str().ok()?.rsplit(',') {
            let ip = hop.trim().parse::<IpAddr>().ok()?.to_canonical();
            client = Some(ip);
            if !is_proxy(ip) {
                return outside(ip);
            }
        }
    }
    match client {
        // Only proxies in the header: the one farthest out.
        Some(ip) => outside(ip),
        // No header: the proxy's own request (a health check, a script on its machine).
        None => Some(peer),
    }
}

/// `ip`, unless no client of a proxy can have it: loopback (it would count as this computer) or
/// no address at all.
fn outside(ip: IpAddr) -> Option<IpAddr> {
    (!ip.is_loopback() && !ip.is_unspecified()).then_some(ip)
}

/// Whether `path` (below the URL prefix) is a [`STRICT_LOCAL`] route.
pub fn is_strict_local(path: &str) -> bool {
    let p = path.trim_end_matches('/');
    STRICT_LOCAL.iter().any(|r| p.eq_ignore_ascii_case(r))
}

/// Names public DNS does not hand out, so an outside page cannot re-point one at this engine.
/// (`ts.net`: Tailscale's names, whose addresses Tailscale sets, not their owner.)
const LOCAL_SUFFIXES: &[&str] = &[
    "local",
    "lan",
    "home",
    "home.arpa",
    "internal",
    "intranet",
    "localdomain",
    "ts.net",
];

/// `PS4UPLOAD_ALLOW_HOST`: a comma-separated list of names (`ps4.example.com`), of
/// `*.example.com` for a name and everything below it, or `*` for any name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HostRules {
    any: bool,
    names: Vec<String>,
    suffixes: Vec<String>,
}

impl HostRules {
    pub fn parse(raw: &str) -> Self {
        let mut rules = Self::default();
        for entry in raw.split(',') {
            let entry = name_of(entry.trim());
            if entry.is_empty() {
                continue;
            }
            if entry == "*" {
                rules.any = true;
            } else if let Some(suffix) = entry.strip_prefix("*.") {
                rules.suffixes.push(suffix.to_string());
            } else {
                rules.names.push(entry);
            }
        }
        rules
    }

    /// The operator listed this name.
    fn names(&self, name: &str) -> bool {
        self.any
            || self.names.iter().any(|n| n == name)
            || self.suffixes.iter().any(|s| name == s || is_below(name, s))
    }
}

fn is_below(name: &str, suffix: &str) -> bool {
    name.strip_suffix(suffix)
        .is_some_and(|rest| rest.ends_with('.'))
}

/// The name in a `Host` value or a list entry: no port, no brackets, lower case, no final dot. A
/// bare IPv6 address (more than one colon, no brackets) has no port.
pub fn name_of(authority: &str) -> String {
    let authority = authority.trim();
    let name = if let Some(rest) = authority.strip_prefix('[') {
        rest.split_once(']').map_or(rest, |(name, _)| name)
    } else if authority.matches(':').count() > 1 {
        authority
    } else {
        authority
            .rsplit_once(':')
            .map_or(authority, |(name, _)| name)
    };
    name.trim_end_matches('.').to_ascii_lowercase()
}

/// A name public DNS never answers: one label (`nas`), or one under [`LOCAL_SUFFIXES`]
/// (`nas.local`, `box.tailnet.ts.net`). A web page cannot re-point one at this computer. Not an
/// IP literal.
fn is_private_name(name: &str) -> bool {
    !name.is_empty()
        && name.parse::<IpAddr>().is_err()
        && (!name.contains('.') || LOCAL_SUFFIXES.iter().any(|s| is_below(name, s)))
}

/// The engine answers to `host` (a `Host` value). See the module comment for why each kind of
/// name is safe.
pub fn host_allowed(host: &str, rules: &HostRules) -> bool {
    let name = name_of(host);
    if name.is_empty() {
        return false;
    }
    name == "localhost"
        || name.ends_with(".localhost")
        || name.parse::<IpAddr>().is_ok()
        || is_private_name(&name)
        || rules.names(&name)
}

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

/// The address to listen on: `PS4UPLOAD_BIND`'s address with `port`, else every interface. Err
/// names a value that is not an IP address.
pub fn bind_addr(raw: Option<&str>, port: u16) -> Result<SocketAddr, String> {
    match raw.map(str::trim).filter(|v| !v.is_empty()) {
        None => Ok(SocketAddr::from((Ipv4Addr::UNSPECIFIED, port))),
        Some(v) => v
            .parse::<IpAddr>()
            .map(|ip| SocketAddr::new(ip, port))
            .map_err(|_| format!("{BIND_ENV}={v} is not an IP address (e.g. 0.0.0.0)")),
    }
}

/// Listens on `addr`. For every interface, only when nothing answers on this computer's own
/// address at that port already: some systems let a listener on every interface open beside an
/// engine on 127.0.0.1 alone (one from before 0.0.9), and the app would then talk to that one.
pub async fn listen(addr: SocketAddr) -> std::io::Result<tokio::net::TcpListener> {
    if addr.ip().is_unspecified() && addr.port() != 0 {
        let here = SocketAddr::from((Ipv4Addr::LOCALHOST, addr.port()));
        let taken = tokio::time::timeout(
            std::time::Duration::from_millis(500),
            tokio::net::TcpStream::connect(here),
        )
        .await;
        if matches!(taken, Ok(Ok(_))) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::AddrInUse,
                format!("another program already answers on {here}"),
            ));
        }
    }
    tokio::net::TcpListener::bind(addr).await
}

/// `ip` stands for a whole container network, not for one computer: Docker Desktop's virtual
/// machine, or the bridge's `gateway`, which everyone who comes in through a published port looks
/// like. (With host networking the gateway is the home network's router, and no bridge's.)
fn stands_for_many(ip: IpAddr, gateway: Option<IpAddr>) -> bool {
    let ip = ip.to_canonical();
    crate::room_env::is_container_bridge_ip(ip)
        && (gateway == Some(ip) || matches!(ip, IpAddr::V4(v) if v.octets()[..2] == [192, 168]))
}

/// This engine's own container network's shared address, by [`stands_for_many`].
fn is_shared_address(ip: IpAddr) -> bool {
    crate::room_env::in_container() && stands_for_many(ip, crate::play_app::container_gateway())
}

/// The addresses everyone may look like in this container (none outside one).
fn shared_addresses() -> Vec<IpAddr> {
    [
        Some(IpAddr::from([192, 168, 65, 1])),
        crate::play_app::container_gateway(),
    ]
    .into_iter()
    .flatten()
    .filter(|ip| is_shared_address(*ip))
    .collect()
}

/// The warning for an allow list with one of `shared` on it.
fn shared_allowed(allow: &[AllowRule], shared: &[IpAddr]) -> Option<String> {
    let ip = shared
        .iter()
        .find(|ip| allow.iter().any(|r| r.contains(**ip)))?;
    Some(format!(
        "{ALLOW_IP_ENV} lets {ip} in, which is Docker's own address: every device that reaches \
         the published port looks like it, so all of them can use this engine. Use host \
         networking (--network host, Linux), or publish the port on this computer only \
         (-p 127.0.0.1:19310:19310); if it already is, this is fine."
    ))
}

/// What a device that is not on the list is told.
fn refusal(ip: IpAddr, shared: bool) -> String {
    if shared {
        return format!(
            "this engine refused {ip}. That is Docker's own address: every device on your network \
             looks like it here, so do not allow it as it is. Run the container with host \
             networking (--network host, Linux) and allow your own computer. Or publish the port \
             on this computer only (-p 127.0.0.1:19310:19310): then nobody else can look like it, \
             and {ALLOW_IP_ENV}={ip} lets this computer in."
        );
    }
    format!(
        "this engine refused {ip}. To allow it, restart the engine with {ALLOW_IP_ENV}={ip} (or a \
         range such as 192.168.1.0/24). Only do this on a network you trust: the engine has no \
         password."
    )
}

/// The log category of refused requests: whoever is on the network chooses what they say, so the
/// text for an AI app leaves them out (ai_help.rs).
pub(crate) const REFUSED_LOG: &str = "refused";
/// One line per address in this long; the next one says how many there were meanwhile.
const REFUSED_EVERY: Duration = Duration::from_secs(60);
/// Addresses remembered at once.
const REFUSED_MAX: usize = 1024;

/// When each address had its last line, and its refusals since.
#[derive(Default)]
struct Refusals(HashMap<IpAddr, (Instant, u32)>);

impl Refusals {
    /// One more refusal of `ip`: None, no line for it now; else how many had none since the last.
    fn note(&mut self, ip: IpAddr, now: Instant) -> Option<u32> {
        let key = crate::join::limit_key(ip);
        let due = |at: &Instant| now.saturating_duration_since(*at) >= REFUSED_EVERY;
        if let Some((at, more)) = self.0.get_mut(&key) {
            if !due(at) {
                *more = more.saturating_add(1);
                return None;
            }
            *at = now;
            return Some(std::mem::take(more));
        }
        if self.0.len() >= REFUSED_MAX {
            self.0.retain(|_, (at, _)| !due(at));
            if self.0.len() >= REFUSED_MAX {
                return None;
            }
        }
        self.0.insert(key, (now, 0));
        Some(0)
    }
}

/// `path` as a log line shows it: at most 80 characters, none of them a control character.
fn shown_path(path: &str) -> String {
    let mut c = path.chars().filter(|c| !c.is_control());
    let mut out: String = c.by_ref().take(80).collect();
    if c.next().is_some() {
        out.push('…');
    }
    out
}

/// Notes in the log that a request for `path` from `ip` was refused, and `why`.
pub(crate) fn log_refused(ip: IpAddr, path: &str, why: &str) {
    static SEEN: Mutex<Option<Refusals>> = Mutex::new(None);
    let more = SEEN
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_with(Refusals::default)
        .note(ip, Instant::now());
    let more = match more {
        None => return,
        Some(0) => String::new(),
        Some(n) => format!(" ({n} more since its last line)"),
    };
    ps4upload_core::clog!(
        Warn,
        REFUSED_LOG,
        "refused {} from {ip}: {why}{more}",
        shown_path(path)
    );
}

/// What the network side of the engine is set to.
#[derive(Clone, Debug, Default)]
pub struct NetConfig {
    /// Other computers that may use the API (loopback always may).
    pub allow: Arc<[AllowRule]>,
    /// `""` or a prefix such as `/ps4`.
    pub base: String,
    /// More names the engine answers to (`PS4UPLOAD_ALLOW_HOST`).
    pub hosts: Arc<HostRules>,
    /// The reverse proxies whose `X-Forwarded-For` is believed (`PS4UPLOAD_TRUSTED_PROXY`).
    pub trusted: Arc<[AllowRule]>,
    /// The app's build, served to browsers (`PS4UPLOAD_WEBUI_DIR`, read by main.rs).
    pub webui: Option<Arc<crate::webui::WebUi>>,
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
        let allow = parse_allow_ips(&allow_raw);
        warnings.extend(shared_allowed(&allow, &shared_addresses()));
        let base_raw = std::env::var(BASE_URL_ENV).unwrap_or_default();
        let base = normalize_base(&base_raw).unwrap_or_else(|| {
            warnings.push(format!(
                "ignoring {BASE_URL_ENV}={base_raw}: it must be a path such as /ps4"
            ));
            String::new()
        });
        let trusted_raw = std::env::var(TRUSTED_PROXY_ENV).unwrap_or_default();
        let invalid = invalid_allow_ip_entries(&trusted_raw);
        if !invalid.is_empty() {
            warnings.push(format!(
                "ignoring {TRUSTED_PROXY_ENV} entries that are not an IP address or range: {}",
                invalid.join(", ")
            ));
        }
        let hosts = HostRules::parse(&std::env::var(ALLOW_HOST_ENV).unwrap_or_default());
        (
            NetConfig {
                allow: allow.into(),
                base,
                hosts: Arc::new(hosts),
                trusted: parse_allow_ips(&trusted_raw).into(),
                webui: None,
            },
            warnings,
        )
    }

    /// `peer` is listed in `PS4UPLOAD_ALLOW_IP` itself (loopback is not, unless listed): the only
    /// peers whose `X-Forwarded-Host` counts. A page that re-pointed its name at 127.0.0.1 can set
    /// that header on its own requests, so a loopback peer is not enough.
    pub fn listed(&self, peer: IpAddr) -> bool {
        let peer = match peer {
            IpAddr::V6(v6) => v6.to_ipv4_mapped().map(IpAddr::V4).unwrap_or(peer),
            v4 => v4,
        };
        self.allow.iter().any(|r| r.contains(peer))
    }

    /// The name this engine does not answer to, if the request carries one: its `Host` (or, with
    /// no `Host` header, the URI's authority), and `X-Forwarded-Host` from a listed proxy. A
    /// request with no name at all is no browser's, and passes.
    pub fn refused_host(&self, peer: IpAddr, uri: &Uri, headers: &HeaderMap) -> Option<String> {
        let host = headers
            .get(header::HOST)
            .map(|h| h.to_str().unwrap_or("(unreadable)").to_string())
            .or_else(|| uri.authority().map(|a| a.as_str().to_string()));
        if let Some(host) = host {
            if !host_allowed(&host, &self.hosts) {
                return Some(shown_name(&host));
            }
        }
        if let Some(fwd) = forwarded_host(headers).filter(|_| self.listed(peer)) {
            if !host_allowed(fwd, &self.hosts) {
                return Some(shown_name(fwd));
            }
        }
        None
    }

    /// Whether a browser request may go through ([`origin_allowed`]), with `X-Forwarded-Host`
    /// counted only from a listed peer.
    pub fn origin_ok(&self, peer: IpAddr, headers: &HeaderMap) -> bool {
        origin_allowed(headers, self.listed(peer))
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

/// A name as the refusal and the log show it: no port, no control characters, at most 100.
fn shown_name(host: &str) -> String {
    let name = name_of(host);
    let name = if name.is_empty() { host.trim() } else { &name };
    name.chars().filter(|c| !c.is_control()).take(100).collect()
}

/// The first `X-Forwarded-Host` value (`a, b`: `a` is what the client asked for).
fn forwarded_host(headers: &HeaderMap) -> Option<&str> {
    headers
        .get("x-forwarded-host")?
        .to_str()
        .ok()?
        .split(',')
        .next()
        .map(str::trim)
        .filter(|v| !v.is_empty())
}

/// The 403 for a name the engine does not answer to: the name, and the one setting that admits it.
pub fn host_refusal(name: &str) -> Response {
    crate::api_err(
        StatusCode::FORBIDDEN,
        "host_not_allowed",
        format!(
            "this engine does not answer to the name {name}. If {name} is your own server (a \
             reverse proxy), restart the engine with {ALLOW_HOST_ENV}={name}. Other names on the \
             internet are refused so that a web page cannot reach the engine by pointing its own \
             name at it. Addresses, localhost, .local names and one-word names work without it."
        ),
    )
}

/// Whether a browser request may go through: no `Origin` (not a cross-site fetch, or not a
/// browser), the app's own (`crate::ALLOWED_ORIGINS`), or the engine's own page (the `Origin`
/// names the `Host` the request was sent to, or the `X-Forwarded-Host` of a trusted proxy when
/// `trust_forwarded`). The `Host` itself is checked by [`NetConfig::refused_host`].
pub fn origin_allowed(headers: &HeaderMap, trust_forwarded: bool) -> bool {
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
    // `X-Forwarded-Host`: the name a reverse proxy was reached by, believed from a proxy listed
    // in `PS4UPLOAD_ALLOW_IP` only (a page on a re-pointed name can set it itself).
    let host = headers.get(header::HOST).and_then(|h| h.to_str().ok());
    let fwd = forwarded_host(headers).filter(|_| trust_forwarded);
    [host, fwd]
        .into_iter()
        .flatten()
        .any(|h| h.trim().eq_ignore_ascii_case(&o))
}

/// The answers the app's own window shows as pictures and videos. The desktop and phone apps' page
/// (`tauri://localhost`) is another site to the engine, and a browser sends no `Origin` for an
/// `<img>` or a `<video>`.
fn shown_in_the_app(below: &str) -> bool {
    matches!(
        below,
        "/api/ps4/games/icon"
            | "/api/ps4/captures/file"
            | "/api/ps4/captures/thumb"
            | "/api/ps4/saves/backups/picture"
            | "/api/library/package/icon"
    ) || (below.starts_with("/api/collection/games/") && below.ends_with("/cover"))
}

/// The browser says this request was made by a page of another site, and nothing says the page
/// is the app's: no `Origin` (checked by [`origin_allowed`]), and a `Referer`, when there is one,
/// that is not the app's. Only browsers send `Sec-Fetch-Site`, and a page cannot set it.
pub fn from_another_site(headers: &HeaderMap) -> bool {
    let text = |name: &str| headers.get(name).and_then(|v| v.to_str().ok());
    let apps = |r: &str| {
        crate::ALLOWED_ORIGINS
            .iter()
            .any(|o| r.strip_prefix(o).is_some_and(|rest| rest.starts_with('/')))
    };
    text("sec-fetch-site").is_some_and(|s| s.eq_ignore_ascii_case("cross-site"))
        && text("origin").is_none()
        && !text("referer").is_some_and(apps)
}

/// A request to the API's `below` (the path under the URL prefix) that only a page of another
/// site makes: refused.
fn foreign_page(below: &str, headers: &HeaderMap) -> bool {
    let shown = headers
        .get("sec-fetch-dest")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|d| matches!(d, "image" | "video" | "audio"));
    below.starts_with("/api/") && from_another_site(headers) && !(shown && shown_in_the_app(below))
}

/// The 403 for a request a proxy passed on without saying, in a way that can be believed, who it
/// is from.
pub(crate) fn unknown_client(proxy: IpAddr, path: &str) -> Response {
    log_refused(
        proxy,
        path,
        "the proxy's X-Forwarded-For does not name a client",
    );
    crate::api_err(
        StatusCode::FORBIDDEN,
        "not_allowed",
        "the reverse proxy did not say which computer this request is from. Set the proxy to send \
         X-Forwarded-For with the client's address, and open the engine without the proxy on the \
         computer it runs on.",
    )
}

/// The layer in front of every route. See the module comment.
pub(crate) async fn guard(
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    State(cfg): State<NetConfig>,
    mut req: Request,
    next: Next,
) -> Response {
    let Some(client) = client_ip(peer.ip(), req.headers(), &cfg.trusted) else {
        return unknown_client(peer.ip(), req.uri().path());
    };
    if !cfg.peer_allowed(client) && !guest_path(req.uri().path(), &cfg.base) {
        log_refused(client, req.uri().path(), &format!("not in {ALLOW_IP_ENV}"));
        return crate::api_err(
            StatusCode::FORBIDDEN,
            "not_allowed",
            refusal(client, is_shared_address(client)),
        );
    }
    if let Some(name) = cfg.refused_host(peer.ip(), req.uri(), req.headers()) {
        log_refused(
            client,
            req.uri().path(),
            &format!("the name {name} is not in {ALLOW_HOST_ENV}"),
        );
        return host_refusal(&name);
    }
    let path = req.uri().path();
    let below = path.strip_prefix(cfg.base.as_str()).unwrap_or(path);
    if !cfg.origin_ok(peer.ip(), req.headers()) || foreign_page(below, req.headers()) {
        return crate::api_err(
            StatusCode::FORBIDDEN,
            "not_allowed",
            "a page on another site may not use this engine",
        );
    }
    if is_strict_local(below) && !client.is_loopback() {
        return crate::api_err(
            StatusCode::FORBIDDEN,
            "local_only",
            "only this computer may use this route, whatever PS4UPLOAD_ALLOW_IP allows",
        );
    }
    // From here on the peer is who asks, never the proxy: the routes' limits, the host's controls
    // and who a guest is all go by it. With no proxy listed it is the peer it was.
    req.extensions_mut()
        .insert(ConnectInfo(SocketAddr::new(client, peer.port())));
    next.run(req).await.into_response()
}

/// The paths a friend's or a phone's device on the network reaches with no `PS4UPLOAD_ALLOW_IP`
/// entry (Play Together, join.rs; a phone as a controller, pad_link.rs): the guest page and its
/// socket, which check the invite or resume token themselves; the phone's page and socket, which
/// check the link's key or wait for the computer to allow it; the signalling and the checks
/// socket; a room's preview (rate-limited, never an address). Everything else of `/api/join` is
/// the host's. This list is all a device on the network reaches (tests/access.rs walks the rest).
pub(crate) fn guest_path(path: &str, base: &str) -> bool {
    let path = path.strip_prefix(base).unwrap_or(path);
    matches!(
        path,
        "/join"
            | "/pad"
            | "/api/join/ws"
            | "/api/pad/ws"
            | "/api/join/signal"
            | "/api/join/probe"
            | "/api/join/preview"
            // PS4Upload Play on a console: its socket (play_app.rs: a token or a code typed on
            // this computer before it sees more than a minimal status), an internet room joined
            // through this engine (join_net/bridge.rs: only the hub in the settings and the
            // engine answering there, a few at once per address) and the public supporters list.
            | "/api/play/app"
            | "/api/join/bridge"
            | "/api/support"
            // Sharing with a friend (share/mod.rs): the page and the socket, which serves only
            // what the owner allowed.
            | "/share"
            | "/api/share/ws"
    ) || crate::join_lang::is_lang_path(path)
        // The Home Screen icons those pages link (app_icon.rs): fixed public files.
        || path.starts_with("/app-icon/")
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
    fn forwarded_for_is_believed_only_from_a_trusted_proxy() {
        let trusted = parse_allow_ips("127.0.0.1, 172.18.0.0/16");
        let mut h = HeaderMap::new();
        h.insert(
            "x-forwarded-for",
            HeaderValue::from_static("203.0.113.9, 192.168.1.20, 172.18.0.5"),
        );
        let ip = |s: &str| s.parse::<IpAddr>().unwrap();
        // From the proxy: the last address that is not a proxy.
        assert_eq!(
            client_ip(ip("127.0.0.1"), &h, &trusted),
            Some(ip("192.168.1.20"))
        );
        // From anyone else, or with no proxy listed: the peer itself.
        assert_eq!(
            client_ip(ip("192.168.1.30"), &h, &trusted),
            Some(ip("192.168.1.30"))
        );
        assert_eq!(client_ip(ip("127.0.0.1"), &h, &[]), Some(ip("127.0.0.1")));
        // No header: the peer.
        assert_eq!(
            client_ip(ip("127.0.0.1"), &HeaderMap::new(), &trusted),
            Some(ip("127.0.0.1"))
        );
    }

    #[test]
    fn a_forwarded_client_is_never_this_computer_or_a_guess() {
        let trusted = parse_allow_ips("127.0.0.1, 172.18.0.0/16");
        let from = |values: &[&'static str]| {
            let mut h = HeaderMap::new();
            for v in values {
                h.append("x-forwarded-for", HeaderValue::from_static(v));
            }
            client_ip("172.18.0.1".parse().unwrap(), &h, &trusted)
        };
        for said in [
            "127.0.0.1",
            "127.9.9.9",
            "::1",
            "::ffff:127.0.0.1",
            "0.0.0.0",
            "::",
            "192.168.1.20, 127.0.0.1, 172.18.0.5, unknown",
            "127.0.0.1, 172.18.0.5",
            // A hop with a port is not read past: what is before it is the client's own.
            "192.168.1.20, 203.0.113.9:4711",
            "",
        ] {
            assert_eq!(from(&[said]), None, "{said}");
        }
        assert_eq!(from(&["192.168.1.20", "bad"]), None);
        // What follows the client's address is the proxies', whatever the client wrote before.
        assert_eq!(
            from(&["127.0.0.1, 203.0.113.9"]),
            Some("203.0.113.9".parse().unwrap())
        );
        assert_eq!(
            from(&["127.0.0.1", "::ffff:203.0.113.9"]),
            Some("203.0.113.9".parse().unwrap())
        );
    }

    #[tokio::test]
    async fn behind_a_proxy_the_routes_see_the_client_and_not_the_proxy() {
        use tower::ServiceExt as _;
        let cfg = NetConfig {
            trusted: parse_allow_ips("127.0.0.1").into(),
            ..Default::default()
        };
        let app = axum::Router::new()
            .route(
                "/api/join/ws",
                axum::routing::get(|ConnectInfo(p): ConnectInfo<SocketAddr>| async move {
                    p.ip().to_string()
                }),
            )
            .layer(axum::middleware::from_fn_with_state(cfg, guard));
        let ask = |peer: &str, forwarded: Option<&str>| {
            let mut req = Request::builder().uri("/api/join/ws");
            if let Some(f) = forwarded {
                req = req.header("x-forwarded-for", f);
            }
            let mut req = req.body(axum::body::Body::empty()).unwrap();
            req.extensions_mut()
                .insert(ConnectInfo::<SocketAddr>(peer.parse().unwrap()));
            let app = app.clone();
            async move {
                let body = app.oneshot(req).await.unwrap().into_body();
                let b = axum::body::to_bytes(body, 1 << 16).await.unwrap();
                String::from_utf8_lossy(&b).into_owned()
            }
        };
        // A guest through the proxy on this computer: the limits count the guest.
        assert_eq!(ask("127.0.0.1:9", Some("203.0.113.9")).await, "203.0.113.9");
        // No proxy in between: the peer, whatever the header says.
        assert_eq!(
            ask("192.168.1.30:9", Some("203.0.113.9")).await,
            "192.168.1.30"
        );
        assert_eq!(ask("127.0.0.1:9", None).await, "127.0.0.1");
    }

    #[test]
    fn strict_local_routes_are_known_however_written() {
        assert!(is_strict_local("/api/mgmt/call"));
        assert!(is_strict_local("/API/mgmt/call/"));
        assert!(is_strict_local("/api/ps4/shell/run"));
        assert!(!is_strict_local("/api/mgmt"));
        assert!(!is_strict_local("/api/version"));
    }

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
    fn a_container_networks_own_address_is_never_offered_for_the_list() {
        let ip = |s: &str| s.parse::<IpAddr>().unwrap();
        let bridge = Some(ip("172.17.0.1"));
        for many in ["172.17.0.1", "::ffff:172.17.0.1", "192.168.65.1"] {
            assert!(stands_for_many(ip(many), bridge), "{many}");
        }
        // Another container, a computer at home, and with host networking the router.
        for one in ["172.17.0.5", "192.168.1.20", "10.0.0.7"] {
            assert!(!stands_for_many(ip(one), bridge), "{one}");
        }
        assert!(!stands_for_many(ip("192.168.1.1"), Some(ip("192.168.1.1"))));

        let said = refusal(ip("172.17.0.1"), true);
        assert!(said.contains("--network host"), "{said}");
        // Only once the port is published on this computer alone.
        let (alone, allow) = (said.find("-p 127.0.0.1:"), said.find(ALLOW_IP_ENV));
        assert!(alone.is_some() && alone < allow, "{said}");
        let said = refusal(ip("192.168.1.20"), false);
        assert!(said.contains("PS4UPLOAD_ALLOW_IP=192.168.1.20"), "{said}");

        let shared = [ip("192.168.65.1"), ip("172.17.0.1")];
        for wide in ["172.17.0.1", "192.168.1.0/24, 172.16.0.0/12", "0.0.0.0/0"] {
            let w = shared_allowed(&parse_allow_ips(wide), &shared);
            assert!(w.is_some_and(|w| w.contains("every device")), "{wide}");
        }
        assert_eq!(
            shared_allowed(&parse_allow_ips("192.168.1.0/24"), &shared),
            None
        );
        assert_eq!(shared_allowed(&parse_allow_ips("0.0.0.0/0"), &[]), None);
    }

    #[test]
    fn refused_requests_get_a_line_a_minute_for_each_address() {
        let ip = |s: &str| s.parse::<IpAddr>().unwrap();
        let mut seen = Refusals::default();
        let t = Instant::now();
        assert_eq!(seen.note(ip("192.168.1.20"), t), Some(0));
        for s in 0..41 {
            assert_eq!(
                seen.note(ip("192.168.1.20"), t + Duration::from_secs(s)),
                None
            );
        }
        // Another address has its own line; the first says how many it had meanwhile.
        assert_eq!(seen.note(ip("192.168.1.21"), t), Some(0));
        assert_eq!(seen.note(ip("192.168.1.20"), t + REFUSED_EVERY), Some(41));
        assert_eq!(seen.note(ip("192.168.1.20"), t + REFUSED_EVERY), None);
        // Never more addresses than it remembers, and the old ones make room.
        for i in 0..5000u32 {
            seen.note(IpAddr::from(Ipv4Addr::from(0x0a00_0000 + i)), t);
        }
        assert_eq!(seen.0.len(), REFUSED_MAX);
        assert_eq!(
            seen.note(ip("192.168.1.22"), t + REFUSED_EVERY * 2),
            Some(0)
        );
        assert!(seen.0.len() < REFUSED_MAX);

        assert_eq!(shown_path("/api/a\u{1b}[31m\n"), "/api/a[31m");
        let long = shown_path(&format!("/{}", "a".repeat(500)));
        assert_eq!(long.chars().count(), 81);
        assert!(long.ends_with('…'));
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
            ..Default::default()
        };
        assert!(lan.peer_allowed("192.168.1.20".parse().unwrap()));
        assert!(!lan.peer_allowed("10.0.0.2".parse().unwrap()));
    }

    #[test]
    fn bind_is_every_interface_unless_set() {
        assert_eq!(bind_addr(None, 19310).unwrap().to_string(), "0.0.0.0:19310");
        assert_eq!(
            bind_addr(Some("  "), 19310).unwrap().to_string(),
            "0.0.0.0:19310"
        );
        assert_eq!(
            bind_addr(Some("127.0.0.1"), 1).unwrap().to_string(),
            "127.0.0.1:1"
        );
        assert_eq!(bind_addr(Some("::"), 2).unwrap().to_string(), "[::]:2");
        assert!(bind_addr(Some("everywhere"), 3).is_err());
    }

    /// An engine on 127.0.0.1 alone holds the port: the one for every interface does not open
    /// beside it.
    #[tokio::test]
    async fn an_engine_already_here_keeps_the_port() {
        let old = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = old.local_addr().unwrap().port();
        let e = listen(SocketAddr::from((Ipv4Addr::UNSPECIFIED, port)))
            .await
            .unwrap_err();
        assert_eq!(e.kind(), std::io::ErrorKind::AddrInUse);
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
        let ok = |o: Option<&str>, h: &str| origin_allowed(&headers(o, h), false);
        assert!(ok(None, "127.0.0.1:19310"));
        assert!(ok(Some("tauri://localhost"), "127.0.0.1:19310"));
        assert!(ok(Some("http://tauri.localhost"), "127.0.0.1:19310"));
        assert!(ok(Some("http://nas.local:19310"), "NAS.local:19310"));
        assert!(!ok(Some("https://evil.example"), "127.0.0.1:19310"));
        assert!(!ok(Some("null"), "127.0.0.1:19310"));
        assert!(!ok(Some("http://nas.local:8080"), "nas.local:19310"));
        let mut proxied = headers(Some("https://ps4.example"), "127.0.0.1:19310");
        proxied.insert("x-forwarded-host", HeaderValue::from_static("ps4.example"));
        assert!(origin_allowed(&proxied, true));
        // From a peer that is not a listed proxy the header counts for nothing.
        assert!(!origin_allowed(&proxied, false));
    }

    #[test]
    fn a_page_of_another_site_cannot_ask_without_saying_so() {
        let sent = |pairs: &[(&'static str, &'static str)]| {
            let mut h = headers(None, "127.0.0.1:19310");
            for (k, v) in pairs {
                h.insert(*k, HeaderValue::from_static(v));
            }
            h
        };
        let cross = ("sec-fetch-site", "cross-site");
        let picture = ("sec-fetch-dest", "image");
        // A picture or a link on any website.
        for h in [
            sent(&[cross, picture]),
            sent(&[cross, ("sec-fetch-dest", "document")]),
            sent(&[cross, ("referer", "https://evil.example/")]),
            sent(&[cross, ("referer", "http://localhost:1430.evil.example/")]),
        ] {
            assert!(foreign_page("/api/local/list", &h), "{h:?}");
            assert!(foreign_page("/api/library/package", &h), "{h:?}");
        }
        assert!(foreign_page("/api/ps4/games/icon", &sent(&[cross])));
        // Scripts, curl, the console app and older browsers send no such header.
        assert!(!foreign_page("/api/local/list", &sent(&[])));
        // The web UI, the guests' and phones' pages, an address typed or saved.
        for site in ["same-origin", "same-site", "none"] {
            assert!(!foreign_page(
                "/api/local/list",
                &sent(&[("sec-fetch-site", site)])
            ));
        }
        // The app's window: its calls say Origin (checked apart), its pictures and videos
        // do not.
        assert!(!foreign_page(
            "/api/local/list",
            &sent(&[cross, ("origin", "tauri://localhost")])
        ));
        for path in [
            "/api/ps4/games/icon",
            "/api/ps4/captures/thumb",
            "/api/ps4/saves/backups/picture",
            "/api/library/package/icon",
            "/api/collection/games/CUSA00001/cover",
        ] {
            assert!(!foreign_page(path, &sent(&[cross, picture])), "{path}");
        }
        assert!(!foreign_page(
            "/api/ps4/captures/file",
            &sent(&[cross, ("sec-fetch-dest", "video")])
        ));
        // The dev server by its other name: a download link.
        assert!(!foreign_page(
            "/api/ps4/fs/download",
            &sent(&[cross, ("referer", "http://localhost:1430/")])
        ));
        // Friends and consoles open pages from a link anywhere.
        for path in ["/join", "/pad", "/", "/app-icon/icon-192.png"] {
            assert!(!foreign_page(path, &sent(&[cross])), "{path}");
        }
    }

    fn cfg(allow: &str, hosts: &str) -> NetConfig {
        NetConfig {
            allow: parse_allow_ips(allow).into(),
            base: String::new(),
            hosts: Arc::new(HostRules::parse(hosts)),
            ..Default::default()
        }
    }

    fn refused(c: &NetConfig, peer: &str, h: &HeaderMap) -> Option<String> {
        c.refused_host(peer.parse().unwrap(), &Uri::from_static("/api/version"), h)
    }

    #[test]
    fn names_a_page_cannot_re_point_are_answered() {
        let rules = HostRules::default();
        for host in [
            // The desktop app and phone builds (the engine by address), the dev server.
            "127.0.0.1:19310",
            "localhost:19310",
            "app.localhost",
            "[::1]:19310",
            // The web UI or Minion by the computer's LAN address, PS4UPLOAD_BIND's address.
            "192.168.1.10:19310",
            "[fe80::1]:19310",
            "0.0.0.0:19310",
            // Names public DNS never answers.
            "nas",
            "NAS.local.",
            "nas.lan:19310",
            "box.home.arpa",
            "pc.tailnet.ts.net",
        ] {
            assert!(host_allowed(host, &rules), "{host}");
        }
        for host in [
            "evil.example",
            "evil.example:19310",
            "127.0.0.1.evil.example",
            "localhost.evil.example",
            "ts.net",
            "",
            ":19310",
        ] {
            assert!(!host_allowed(host, &rules), "{host}");
        }
        let rules = HostRules::parse(" ps4.example.com , *.home.example ,");
        assert!(host_allowed("PS4.example.com:443", &rules));
        assert!(host_allowed("home.example", &rules));
        assert!(host_allowed("a.b.home.example", &rules));
        assert!(!host_allowed("xhome.example", &rules));
        assert!(!host_allowed("example.com", &rules));
        assert!(host_allowed("anything.example", &HostRules::parse("*")));
    }

    #[test]
    fn a_page_that_re_pointed_its_name_at_this_computer_is_refused() {
        let c = NetConfig::default();
        // Same origin to the browser: only the name gives it away.
        let rebound = headers(Some("http://evil.example:19310"), "evil.example:19310");
        assert!(origin_allowed(&rebound, false));
        assert_eq!(
            refused(&c, "127.0.0.1", &rebound).as_deref(),
            Some("evil.example")
        );
        // Without an Origin as well (a form post, an image).
        assert!(refused(&c, "127.0.0.1", &headers(None, "evil.example")).is_some());
        // The app's own window and a script with no Host header pass.
        let app = headers(Some("tauri://localhost"), "127.0.0.1:19310");
        assert_eq!(refused(&c, "127.0.0.1", &app), None);
        assert_eq!(refused(&c, "127.0.0.1", &HeaderMap::new()), None);
        // Listed, the name is the owner's.
        let own = cfg("", "evil.example");
        assert_eq!(refused(&own, "127.0.0.1", &rebound), None);
    }

    #[test]
    fn forwarded_host_counts_only_from_a_listed_proxy() {
        let mut h = headers(Some("https://ps4.example.com"), "127.0.0.1:19310");
        h.insert(
            "x-forwarded-host",
            HeaderValue::from_static("ps4.example.com"),
        );
        // The proxy on 10.0.0.2, listed; its public name listed too.
        let c = cfg("10.0.0.2", "ps4.example.com");
        assert_eq!(refused(&c, "10.0.0.2", &h), None);
        assert!(c.origin_ok("10.0.0.2".parse().unwrap(), &h));
        // A page on this computer that set the header itself: ignored, so its Origin no longer
        // matches anything.
        assert!(!c.origin_ok("127.0.0.1".parse().unwrap(), &h));
        // A listed proxy reached by a name nobody listed (rebinding through the proxy).
        let mut evil = headers(Some("http://evil.example"), "127.0.0.1:19310");
        evil.insert("x-forwarded-host", HeaderValue::from_static("evil.example"));
        assert_eq!(
            refused(&c, "10.0.0.2", &evil).as_deref(),
            Some("evil.example")
        );
        assert_eq!(refused(&c, "127.0.0.1", &evil), None);
        assert!(!c.origin_ok("127.0.0.1".parse().unwrap(), &evil));
    }
}
