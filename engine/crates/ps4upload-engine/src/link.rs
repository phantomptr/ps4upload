//! Install from a link: a package at an http(s) URL.
//!
//! The PS4 downloads an http one straight from the link (the helper's URL install, the same
//! `start_url` Stream & install uses with the engine's own package server). The helper refuses
//! https, so the engine reads such a link itself and passes it on. It always looks first:
//! `HEAD` for its size (a one-byte ranged `GET` when the server does not answer `HEAD`), and the
//! header's few small ranged reads to say what the package is, for the checks before an install.
//! What the engine reads of a link itself, it reads over several connections at once ([`Fetch`]).

use std::sync::Arc;
use std::time::Duration;

use crate::sources::{RemoteError, RemoteFile};

/// An http(s) link.
pub fn is_link(s: &str) -> bool {
    let l = s.trim().to_ascii_lowercase();
    (l.starts_with("http://") || l.starts_with("https://")) && l.len() > "https://x".len()
}

/// A link the engine passes on: the PS4 side takes only `http://`.
pub fn is_https(s: &str) -> bool {
    s.trim().to_ascii_lowercase().starts_with("https://")
}

/// A link that names the device that opens it (`localhost`, `127.0.0.1`, `[::1]`, `0.0.0.0`).
/// The PS4 downloads an install's link itself, so such a link would be looked for on the PS4.
pub fn names_this_device(url: &str) -> bool {
    let Some((_, host)) = crate::sources::webdav_fs::scheme_and_host(url.trim()) else {
        return false;
    };
    let host = host.trim_end_matches('.');
    host == "localhost"
        || host.ends_with(".localhost")
        || host
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback() || ip.is_unspecified())
}

/// A PS4 address that is this computer itself (`127.0.0.1`, `localhost`, with or without a
/// port): a stand-in running here.
pub fn is_this_device(addr: &str) -> bool {
    names_this_device(&format!("http://{}/", addr.trim()))
}

/// What a link answers before anything is downloaded.
#[derive(Debug, Clone, PartialEq)]
pub struct Probe {
    pub size: u64,
    /// It answers byte ranges (the installer resumes and reads in pieces).
    pub ranges: bool,
    /// When the file was last changed (Unix seconds; 0: the server does not say).
    pub modified: u64,
    /// The server's own mark for the file as it is now (`ETag`), or "".
    pub etag: String,
    /// The file's name as the server gives it (`Content-Disposition`), or "".
    pub said_name: String,
    /// The last part of the address that answered, after every redirect.
    pub answered_name: String,
    /// The answer is a web page (a download site's own page, a sign-in), not a file.
    pub page: bool,
}

/// What an answer says of the file itself: [`Probe::said_name`], [`Probe::answered_name`] and
/// [`Probe::page`].
fn about_file(r: &ureq::http::Response<ureq::Body>) -> (String, String, bool) {
    use ureq::ResponseExt;
    let header = |name: &str| r.headers().get(name).map(|v| v.as_bytes().to_vec());
    let said = header("content-disposition")
        .map(|v| disposition_name(&String::from_utf8_lossy(&v)))
        .unwrap_or_default();
    let page = header("content-type").is_some_and(|v| {
        let kind = String::from_utf8_lossy(&v).trim().to_ascii_lowercase();
        kind.starts_with("text/html") || kind.starts_with("application/xhtml")
    });
    (said, file_name(r.get_uri().path()), page)
}

/// The file name in a `Content-Disposition`: `filename*=UTF-8''...` before `filename=`; "" when
/// there is none.
fn disposition_name(value: &str) -> String {
    // Cut at `;`, but not inside quotes.
    let mut parts = vec![String::new()];
    let (mut quoted, mut escaped) = (false, false);
    for c in value.chars() {
        if c == ';' && !quoted {
            parts.push(String::new());
            continue;
        }
        if c == '"' && !escaped {
            quoted = !quoted;
        }
        escaped = c == '\\' && !escaped;
        if let Some(last) = parts.last_mut() {
            last.push(c);
        }
    }
    let field = |want: &str| {
        parts.iter().find_map(|p| {
            let (name, v) = p.split_once('=')?;
            name.trim()
                .eq_ignore_ascii_case(want)
                .then(|| v.trim().trim_matches('"').to_string())
        })
    };
    let coded = field("filename*").and_then(|v| {
        let (charset, rest) = v.split_once('\'')?;
        let name = rest.split_once('\'')?.1;
        charset
            .eq_ignore_ascii_case("utf-8")
            .then(|| unescaped(name))
    });
    coded
        .filter(|n| !n.is_empty())
        .or_else(|| field("filename"))
        .unwrap_or_default()
}

fn last_modified(headers: &ureq::http::HeaderMap) -> u64 {
    headers
        .get("last-modified")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| crate::sources::webdav_fs::parse_http_date(v.trim()))
        .and_then(|t| u64::try_from(t).ok())
        .unwrap_or(0)
}

fn etag(headers: &ureq::http::HeaderMap) -> String {
    let tag = headers.get("etag").and_then(|v| v.to_str().ok());
    tag.unwrap_or_default().trim().to_string()
}

/// Whether links are kept away from this computer itself and its link-local neighbours: only when
/// other devices may make the engine open one (PS4UPLOAD_ALLOW_IP names some, or Minion is on).
/// It then fetches what they name and says what it found, which must not reach what only this
/// computer can see. Otherwise the one asking sits at this computer, and a link to a server on it
/// is a real use. A server at home (a NAS) stays allowed either way, and
/// PS4UPLOAD_ALLOW_LOCAL_LINKS=1 turns this off.
fn links_are_guarded() -> bool {
    let var = |name: &str| std::env::var(name).unwrap_or_default();
    // A test never reads the user's own settings.
    let dir = if cfg!(test) {
        None
    } else {
        ps4upload_core::state_dir::state_dir()
    };
    guarded(
        &var(crate::net::ALLOW_IP_ENV),
        dir.as_deref(),
        &var("PS4UPLOAD_ALLOW_LOCAL_LINKS"),
    )
}

/// [`links_are_guarded`] from its three settings.
fn guarded(allow_ip: &str, data_dir: Option<&std::path::Path>, local_links: &str) -> bool {
    let minion_on = || {
        data_dir
            .and_then(|d| std::fs::read(d.join("minion.json")).ok())
            .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
            .is_some_and(|v| v["enabled"].as_bool() == Some(true))
    };
    local_links.trim() != "1" && (!crate::net::parse_allow_ips(allow_ip).is_empty() || minion_on())
}

/// The addresses a guarded link does not lead to: this computer, the unspecified address,
/// link-local (169.254.169.254 is where clouds answer with credentials) and multicast.
fn link_target_refused(addr: std::net::SocketAddr) -> bool {
    use std::net::IpAddr;
    match addr.ip().to_canonical() {
        IpAddr::V4(ip) => {
            ip.is_loopback()
                || ip.is_unspecified()
                || ip.is_link_local()
                || ip.is_multicast()
                || ip.is_broadcast()
        }
        IpAddr::V6(ip) => {
            ip.is_loopback()
                || ip.is_unspecified()
                || ip.is_multicast()
                || (ip.segments()[0] & 0xffc0) == 0xfe80
        }
    }
}

/// The addresses a link of a list does not lead to: this computer and everything only its own
/// network can reach. A list goes on by itself for hours, with nobody there to see where a link
/// leads, so it is held to the internet whoever added it.
fn at_home(addr: std::net::SocketAddr) -> bool {
    use std::net::{IpAddr, Ipv4Addr, SocketAddr};
    let ip = addr.ip().to_canonical();
    if link_target_refused(addr) || !crate::sources::webdav_fs::public_host(&ip.to_string()) {
        return true;
    }
    match ip {
        // "This network" (0.0.0.0/8). 198.18.0.0/15 stays allowed: some VPN apps answer every name
        // with one of those and take the connection from there.
        IpAddr::V4(ip) => ip.octets()[0] == 0,
        IpAddr::V6(ip) => {
            let s = ip.segments();
            // An IPv4 address inside an IPv6 one (NAT64, 6to4, the old compatible form).
            let within = |a: u16, b: u16| {
                let ([a, b], [c, d]) = (a.to_be_bytes(), b.to_be_bytes());
                at_home(SocketAddr::new(Ipv4Addr::new(a, b, c, d).into(), 80))
            };
            (s[0] & 0xffc0) == 0xfec0
                || (s[..2] == [0x64, 0xff9b] && within(s[6], s[7]))
                || (s[0] == 0x2002 && within(s[1], s[2]))
                || (s[..6] == [0; 6] && within(s[6], s[7]))
                || is_neighbour(ip)
        }
    }
}

/// Whether `ip` is in the network this computer's own address towards it is in (its first 64
/// bits): devices at home have public-looking IPv6 addresses. Nothing is sent to find out.
fn is_neighbour(ip: std::net::Ipv6Addr) -> bool {
    let ours = std::net::UdpSocket::bind("[::]:0")
        .and_then(|s| s.connect((ip, 80)).and_then(|()| s.local_addr()));
    match ours.map(|a| a.ip()) {
        Ok(std::net::IpAddr::V6(ours)) => ours.segments()[..4] == ip.segments()[..4],
        _ => false,
    }
}

type Refused = fn(std::net::SocketAddr) -> bool;

/// Where links may lead.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Rule {
    refused: Option<Refused>,
    /// Said when a link leads to a refused address.
    why: &'static str,
    /// Never through a proxy: it looks names up itself, out of sight of `refused`.
    direct: bool,
}

impl Rule {
    /// Whether `e` is this rule's refusal: trying again does not help.
    pub(crate) fn refuses(&self, e: &RemoteError) -> bool {
        self.refused.is_some() && e.to_string().contains(self.why)
    }
}

/// Every link opens.
const ANYWHERE: Rule = Rule {
    refused: None,
    why: "",
    direct: false,
};

/// What the links of a list are held to: the internet only, at every hop of a redirect.
/// PS4UPLOAD_ALLOW_LOCAL_LINKS=1 turns it off, as it does for single links.
pub(crate) fn list_rule() -> Rule {
    let local = std::env::var("PS4UPLOAD_ALLOW_LOCAL_LINKS").unwrap_or_default();
    if local.trim() == "1" {
        return ANYWHERE;
    }
    Rule {
        refused: Some(at_home),
        why: "this link leads to a device in your own network, and a list opens only links to \
              the internet",
        direct: true,
    }
}

/// For tests, whose servers are on this computer.
#[cfg(test)]
pub(crate) fn any_rule() -> Rule {
    ANYWHERE
}

/// Name resolution that drops refused addresses: at this level it covers every hop of a redirect,
/// and a name that leads elsewhere the second time, which a look at the link up front cannot.
/// Asked for direct connections only: a proxy looks names up itself.
#[derive(Debug)]
struct GuardedResolver {
    inner: ureq::unversioned::resolver::DefaultResolver,
    rule: Rule,
}

impl ureq::unversioned::resolver::Resolver for GuardedResolver {
    fn resolve(
        &self,
        uri: &ureq::http::Uri,
        config: &ureq::config::Config,
        timeout: ureq::unversioned::transport::NextTimeout,
    ) -> Result<ureq::unversioned::resolver::ResolvedSocketAddrs, ureq::Error> {
        let found = self.inner.resolve(uri, config, timeout)?;
        let Some(refused) = self.rule.refused else {
            return Ok(found);
        };
        let mut kept = self.empty();
        for addr in found.iter().filter(|a| !refused(**a)) {
            kept.push(*addr);
        }
        if kept.is_empty() {
            return Err(ureq::Error::Io(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                self.rule.why,
            )));
        }
        Ok(kept)
    }
}

/// Reads links over up to `connections` at once, kept open between reads.
fn agent(connections: usize, rule: Rule) -> ureq::Agent {
    let mut config = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .timeout_per_read(Some(Duration::from_secs(60)))
        .max_idle_connections(connections.max(10))
        .max_idle_connections_per_host(connections)
        .http_status_as_error(false);
    if rule.direct {
        config = config.proxy(None);
    }
    ureq::Agent::with_parts(
        config.build(),
        ureq::unversioned::transport::DefaultConnector::default(),
        GuardedResolver {
            inner: Default::default(),
            rule,
        },
    )
}

/// What links are held to now ([`links_are_guarded`]).
fn rule_now() -> Rule {
    if links_are_guarded() {
        guard(link_target_refused)
    } else {
        ANYWHERE
    }
}

/// Links kept away from what `refused` names.
fn guard(refused: Refused) -> Rule {
    Rule {
        refused: Some(refused),
        why: "other devices may use this app, so it opens no link to its own computer. Use the \
              server's address on your network, or set PS4UPLOAD_ALLOW_LOCAL_LINKS=1",
        direct: false,
    }
}

/// A link as an error or the log may show it: its server, and its file's name when its last part
/// is one. The rest can each be a key that lets anybody download the file (what follows `?` or
/// `#`, a folder's name, a user and password in front of the server), and these texts go into the
/// log, the queue's items and bug reports.
pub(crate) fn shown(url: &str) -> String {
    let plain = url.trim().split(['?', '#']).next().unwrap_or_default();
    let Some((scheme, rest)) = plain.split_once("://") else {
        return plain.to_string();
    };
    let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
    let server = authority.rsplit_once('@').map_or(authority, |(_, s)| s);
    let mut parts = path.split('/').filter(|p| !p.is_empty());
    // A last part without an ending (`/d/0123abcd`) is a key as likely as a name.
    let name = parts.next_back().filter(|n| {
        n.rsplit_once('.').is_some_and(|(stem, ending)| {
            !stem.is_empty()
                && (1..=8).contains(&ending.len())
                && ending.bytes().all(|b| b.is_ascii_alphanumeric())
        })
    });
    match (name, parts.next().is_some()) {
        (Some(name), false) => format!("{scheme}://{server}/{name}"),
        (Some(name), true) => format!("{scheme}://{server}/.../{name}"),
        (None, _) if path.is_empty() => format!("{scheme}://{server}/"),
        (None, _) => format!("{scheme}://{server}/..."),
    }
}

/// The server a link names, for the log.
fn server_of(url: &str) -> String {
    crate::sources::webdav_fs::scheme_and_host(shown(url).as_str())
        .map_or_else(|| "(no server)".to_string(), |(_, host)| host)
}

fn io(url: &str, e: &ureq::Error) -> RemoteError {
    RemoteError::Unreachable(format!(
        "{}: {}",
        shown(url),
        crate::payload_catalog::request_error(e)
    ))
}

/// The link's size and whether it takes ranges.
pub fn probe(url: &str) -> Result<Probe, RemoteError> {
    probe_as(url, rule_now())
}

/// [`probe`], held to `rule`.
pub(crate) fn probe_as(url: &str, rule: Rule) -> Result<Probe, RemoteError> {
    let started = std::time::Instant::now();
    let found = look(&agent(3, rule), url);
    let took = started.elapsed().as_millis();
    match &found {
        Ok((p, from)) => ps4upload_core::clog!(
            Info,
            "link",
            "{}: {} bytes, {}, answered in {took} ms{}",
            shown(url),
            p.size,
            if p.ranges {
                "sent in pieces"
            } else {
                "sent only whole"
            },
            // Where its server sent the request on to: the server alone, never the address.
            match from {
                Some(server) if *server != server_of(url) => format!(" by {server}"),
                _ => String::new(),
            }
        ),
        Err(e) => ps4upload_core::clog!(Warn, "link", "{e} (after {took} ms)"),
    }
    found.map(|(p, _)| p)
}

/// The server that answered, after every redirect.
fn answered_by(r: &ureq::http::Response<ureq::Body>) -> Option<String> {
    use ureq::ResponseExt;
    r.get_uri().host().map(str::to_ascii_lowercase)
}

/// [`probe`], and the server that answered.
fn look(a: &ureq::Agent, url: &str) -> Result<(Probe, Option<String>), RemoteError> {
    if let Ok(r) = a.head(url).header("User-Agent", "ps4upload").call() {
        let s = r.status().as_u16();
        if s == 404 || s == 410 {
            return Err(RemoteError::NotFound(format!("{}: HTTP {s}", shown(url))));
        }
        if (200..300).contains(&s) {
            let len = r
                .headers()
                .get("content-length")
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.trim().parse::<u64>().ok());
            let ranges = r
                .headers()
                .get("accept-ranges")
                .and_then(|v| v.to_str().ok())
                .is_some_and(|v| v.to_ascii_lowercase().contains("bytes"));
            if let Some(size) = len.filter(|n| *n > 0) {
                let (said_name, answered_name, page) = about_file(&r);
                let said = (
                    Probe {
                        size,
                        ranges,
                        modified: last_modified(r.headers()),
                        etag: etag(r.headers()),
                        said_name,
                        answered_name,
                        page,
                    },
                    answered_by(&r),
                );
                // Many a server that sends pieces does not say so to a HEAD: one byte tells.
                if ranges {
                    return Ok(said);
                }
                return Ok(one_byte(a, url).unwrap_or(said));
            }
        }
    }
    // No HEAD (or no length).
    one_byte(a, url)
}

/// [`look`] by asking for one byte, whose Content-Range says the whole size.
fn one_byte(a: &ureq::Agent, url: &str) -> Result<(Probe, Option<String>), RemoteError> {
    let r = a
        .get(url)
        .header("User-Agent", "ps4upload")
        .header("Range", "bytes=0-0")
        .call()
        .map_err(|e| io(url, &e))?;
    let s = r.status().as_u16();
    let link = shown(url);
    if s == 404 || s == 410 {
        return Err(RemoteError::NotFound(format!("{link}: HTTP {s}")));
    }
    if s >= 400 {
        return Err(RemoteError::Io(format!(
            "{link}: HTTP {s}, the server does not give this file"
        )));
    }
    let (said_name, answered_name, page) = about_file(&r);
    if s != 206 && page {
        return Err(RemoteError::Io(format!("{link}: {WEB_PAGE}")));
    }
    if s != 206 {
        return Err(RemoteError::Io(format!(
            "{link}: HTTP {s}; the server does not say the file's size or answer byte ranges"
        )));
    }
    let total = r
        .headers()
        .get("content-range")
        .and_then(|v| v.to_str().ok())
        .and_then(crate::sources::webdav_fs::parse_content_range)
        .and_then(|(_, t)| t)
        .ok_or_else(|| RemoteError::Io(format!("{link}: no file size in the answer")))?;
    Ok((
        Probe {
            size: total,
            ranges: true,
            modified: last_modified(r.headers()),
            etag: etag(r.headers()),
            said_name,
            answered_name,
            page,
        },
        answered_by(&r),
    ))
}

/// The places of a file of `total` bytes that stand for it where nothing else tells two files of
/// one size apart: `len` bytes from each, the file's two ends among them.
pub(crate) fn sample_places(total: u64, len: u64) -> Vec<u64> {
    const PLACES: u64 = 16;
    let last = u128::from(total.saturating_sub(len));
    let at = |i: u64| (last * u128::from(i) / u128::from(PLACES - 1)) as u64;
    let mut places: Vec<u64> = (0..PLACES).map(at).collect();
    places.dedup();
    places
}

/// What a link that opens a page instead of a file is refused with.
pub(crate) const WEB_PAGE: &str =
    "this link opens a web page, not a file: copy the address of the download itself";

/// The whole file at `url` from its start, for a server that sends it only whole.
pub(crate) fn open_whole(url: &str, rule: Rule) -> Result<impl std::io::Read, RemoteError> {
    let r = agent(1, rule)
        .get(url)
        .header("User-Agent", "ps4upload")
        .call()
        .map_err(|e| io(url, &e))?;
    let s = r.status().as_u16();
    if s != 200 {
        return Err(RemoteError::Io(format!("{}: HTTP {s}", shown(url))));
    }
    // The reader's own limit is for answers kept in memory.
    Ok(r.into_body().into_with_config().limit(u64::MAX).reader())
}

/// A file at a link, read by byte range over several connections at once.
pub struct LinkFile {
    fetch: Arc<Fetch>,
}

impl LinkFile {
    pub fn open_at(url: &str, size: u64) -> Arc<dyn RemoteFile> {
        Arc::new(LinkFile {
            fetch: Fetch::new(url, size, Tune::from_env(), None),
        })
    }
}

impl Drop for LinkFile {
    /// Nobody reads it any more: what is still being read ahead stops.
    fn drop(&mut self) {
        self.fetch.stop();
    }
}

#[async_trait::async_trait]
impl RemoteFile for LinkFile {
    fn size(&self) -> u64 {
        self.fetch.size
    }

    async fn read_at(&self, offset: u64, len: u64) -> Result<Vec<u8>, RemoteError> {
        let f = self.fetch.clone();
        tokio::task::spawn_blocking(move || Fetch::read(&f, offset, len))
            .await
            .map_err(|e| RemoteError::Io(e.to_string()))?
    }
}

// ---------------------------------------------------------------- Reading a link in parallel
//
// One connection to a far or busy server can be slow however fast the line is, while the same
// server sends several at once at that speed each. So a link is read in windows (32 MiB), each
// cut into pieces (1 MiB) that several connections (8) take in turn, a fast connection simply
// taking more of them. A read that goes on in order also starts the next few windows, so the
// download runs ahead of the PS4 instead of waiting for each of its asks. A few small reads (a
// package's header) fetch only what they ask for.

/// Pieces asked for at once.
const CONNECTIONS: usize = 8;
const MAX_CONNECTIONS: usize = 32;
/// What a read in order fetches ahead as one span.
const WINDOW_MB: u64 = 32;
/// One request's piece of a window.
const PIECE: u64 = 1 << 20;
/// Windows fetched ahead of a read in order.
const READAHEAD: u64 = 3;
/// Tries of a piece in a row that bring nothing before the read fails.
const STALLS: u32 = 4;
/// Tries of a piece in all (a slow server that keeps dropping still finishes).
const MAX_TRIES: u32 = 512;
/// The wait a busy server (429, 503) gets when it does not say how long.
const BUSY_WAIT: Duration = Duration::from_secs(2);
const BUSY_MAX_WAIT: Duration = Duration::from_secs(30);
/// How often a wait looks whether the read was stopped.
const STOP_POLL: Duration = Duration::from_millis(100);
/// What a read that was stopped fails with.
const STOPPED: &str = "the download was stopped";
/// One line of the log at most this often about one link's waits and tries: its connections all
/// wait, or all ask again, at the same moment.
const SAID_EVERY: Duration = Duration::from_secs(10);

/// How a link is read.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Tune {
    connections: usize,
    window: u64,
    piece: u64,
    readahead: u64,
    /// Bytes kept in memory for reads that come back.
    keep: u64,
}

fn env_u64(key: &str, default: u64, min: u64, max: u64) -> u64 {
    std::env::var(key)
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .map_or(default, |v| v.clamp(min, max))
}

impl Tune {
    /// The defaults, or `PS4UPLOAD_LINK_CONNECTIONS` (1-32) and `PS4UPLOAD_LINK_WINDOW_MB`
    /// (1-256).
    fn from_env() -> Self {
        let connections = env_u64(
            "PS4UPLOAD_LINK_CONNECTIONS",
            CONNECTIONS as u64,
            1,
            MAX_CONNECTIONS as u64,
        ) as usize;
        let window = env_u64("PS4UPLOAD_LINK_WINDOW_MB", WINDOW_MB, 1, 256) << 20;
        Tune {
            connections,
            window,
            piece: PIECE.min(window),
            readahead: READAHEAD,
            keep: window * (READAHEAD + 1),
        }
    }
}

/// A link read in parallel ranged requests, with what was read kept for a while.
pub(crate) struct Fetch {
    url: String,
    size: u64,
    tune: Tune,
    agent: ureq::Agent,
    state: std::sync::Mutex<State>,
    /// A span finished (or failed).
    done: std::sync::Condvar,
    slots: std::sync::Mutex<Slots>,
    /// A request ended: its connection is free.
    freed: std::sync::Condvar,
    stopped: std::sync::atomic::AtomicBool,
    /// The job's own stop, when it has one.
    cancel: Option<Arc<std::sync::atomic::AtomicBool>>,
    said: std::sync::Mutex<Said>,
}

/// When the log last had a line about a link's waits and tries, and how many it left out since.
#[derive(Default)]
struct Said {
    at: Option<std::time::Instant>,
    left_out: u32,
}

#[derive(Default)]
struct State {
    /// Spans read: where each starts, and its bytes; the most recently used last.
    held: std::collections::VecDeque<(u64, Arc<Vec<u8>>)>,
    /// Spans being read.
    loading: Vec<Loading>,
    /// The reads that go on in order.
    streams: std::collections::VecDeque<Stream>,
}

/// Reads that follow each other.
struct Stream {
    /// Where its last read starts and ends.
    start: u64,
    end: u64,
    /// How much it had read in order by then.
    run: u64,
}

struct Loading {
    start: u64,
    end: u64,
    /// A read waits for it: its pieces go before those read ahead.
    wanted: bool,
}

#[derive(Default)]
struct Slots {
    busy: usize,
    /// Pieces a read waits for that wait for a connection.
    wanted_waiting: usize,
}

impl State {
    fn held_at(&mut self, at: u64) -> Option<(u64, Arc<Vec<u8>>)> {
        let i = self
            .held
            .iter()
            .position(|(s, b)| *s <= at && at < s + b.len() as u64)?;
        let e = self.held.remove(i)?;
        self.held.push_back(e.clone());
        Some(e)
    }

    /// Whether a read in order still has some of the held span `i` ahead of it.
    fn ahead(&self, i: usize, tune: &Tune) -> bool {
        let Some((s, b)) = self.held.get(i) else {
            return false;
        };
        let (s, e) = (*s, *s + b.len() as u64);
        let reach = (tune.readahead + 1) * tune.window;
        self.streams
            .iter()
            .any(|r| r.run > tune.piece && e > r.start && s < r.end + reach)
    }

    fn covers(&self, at: u64) -> bool {
        self.held
            .iter()
            .any(|(s, b)| *s <= at && at < s + b.len() as u64)
            || self.loading.iter().any(|l| l.start <= at && at < l.end)
    }

    /// `end`, or the start of the first span held or being read after `at` before it: a span
    /// asked for never reads bytes another already has.
    fn clip(&self, at: u64, end: u64) -> u64 {
        let held = self.held.iter().map(|(s, _)| *s);
        let loading = self.loading.iter().map(|l| l.start);
        held.chain(loading)
            .filter(|s| *s > at && *s < end)
            .min()
            .unwrap_or(end)
    }
}

/// What one request came to.
enum Got {
    Bytes(usize),
    /// Ask again (dropped, timed out, a server error).
    Again(String),
    /// The server is busy: ask again after this long.
    Wait(Duration),
    /// Asking again will not help.
    Fail(RemoteError),
}

impl Fetch {
    pub(crate) fn new(
        url: &str,
        size: u64,
        tune: Tune,
        cancel: Option<Arc<std::sync::atomic::AtomicBool>>,
    ) -> Arc<Self> {
        Self::held_to(rule_now(), url, size, tune, cancel)
    }

    /// The link of a list, read to its end by whoever asks for it in order.
    pub(crate) fn for_a_list(
        rule: Rule,
        url: &str,
        size: u64,
        cancel: Arc<std::sync::atomic::AtomicBool>,
    ) -> Arc<Self> {
        Self::held_to(rule, url, size, Tune::from_env(), Some(cancel))
    }

    fn held_to(
        rule: Rule,
        url: &str,
        size: u64,
        tune: Tune,
        cancel: Option<Arc<std::sync::atomic::AtomicBool>>,
    ) -> Arc<Self> {
        Arc::new(Fetch {
            url: url.to_string(),
            size,
            agent: agent(tune.connections, rule),
            tune,
            state: std::sync::Mutex::default(),
            done: std::sync::Condvar::new(),
            slots: std::sync::Mutex::default(),
            freed: std::sync::Condvar::new(),
            stopped: std::sync::atomic::AtomicBool::new(false),
            cancel,
            said: std::sync::Mutex::default(),
        })
    }

    /// A line of the log about a wait or another try, [`SAID_EVERY`] at most.
    fn say(&self, what: std::fmt::Arguments<'_>) {
        let left_out = {
            let mut said = self.said.lock().unwrap_or_else(|e| e.into_inner());
            if said.at.is_some_and(|at| at.elapsed() < SAID_EVERY) {
                said.left_out += 1;
                return;
            }
            said.at = Some(std::time::Instant::now());
            std::mem::take(&mut said.left_out)
        };
        let more = match left_out {
            0 => String::new(),
            n => format!(" ({n} more like it since the last line)"),
        };
        ps4upload_core::clog!(Info, "link", "{}: {what}{more}", shown(&self.url));
    }

    /// Stops every read of it, now and later.
    pub(crate) fn stop(&self) {
        self.stopped
            .store(true, std::sync::atomic::Ordering::Relaxed);
        self.done.notify_all();
        self.freed.notify_all();
    }

    fn is_stopped(&self) -> bool {
        use std::sync::atomic::Ordering::Relaxed;
        self.stopped.load(Relaxed) || self.cancel.as_ref().is_some_and(|c| c.load(Relaxed))
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// `len` bytes from `offset` (fewer only at the end of the file). Blocking.
    pub(crate) fn read(this: &Arc<Self>, offset: u64, len: u64) -> Result<Vec<u8>, RemoteError> {
        if this.is_stopped() {
            return Err(RemoteError::Io(STOPPED.to_string()));
        }
        if offset >= this.size || len == 0 {
            return Ok(Vec::new());
        }
        let end = offset + len.min(this.size - offset);
        let in_order = {
            let mut st = this.lock();
            let before = st
                .streams
                .iter()
                .position(|s| s.end == offset)
                .and_then(|i| st.streams.remove(i))
                .map_or(0, |s| s.run);
            if st.streams.len() >= 8 {
                st.streams.pop_front();
            }
            st.streams.push_back(Stream {
                start: offset,
                end,
                run: before + (end - offset),
            });
            before >= this.tune.piece
        };
        if in_order {
            Self::read_ahead(this, end);
        }
        let mut out = Vec::with_capacity((end - offset) as usize);
        let mut at = offset;
        while at < end {
            let (s, bytes) = this.span_at(at, end, in_order)?;
            let from = (at - s) as usize;
            let n = (bytes.len() - from).min((end - at) as usize);
            out.extend_from_slice(&bytes[from..from + n]);
            at += n as u64;
        }
        Ok(out)
    }

    /// The span that holds `at`: kept, being read (waited for), or read now. Read now, it is
    /// `at..end` for a read out of order and the rest of `at`'s window for one in order.
    fn span_at(
        &self,
        at: u64,
        end: u64,
        in_order: bool,
    ) -> Result<(u64, Arc<Vec<u8>>), RemoteError> {
        let w = self.tune.window;
        let (s, e) = loop {
            let mut st = self.lock();
            if let Some(hit) = st.held_at(at) {
                return Ok(hit);
            }
            if let Some(l) = st.loading.iter_mut().find(|l| l.start <= at && at < l.end) {
                l.wanted = true;
                self.freed.notify_all();
                let _ = self.done.wait_timeout(st, STOP_POLL);
                if self.is_stopped() {
                    return Err(RemoteError::Io(STOPPED.to_string()));
                }
                continue;
            }
            let mut e = if in_order {
                let w_end = (at / w + 1) * w;
                // Not a sliver of a window on its own.
                if w_end - at < self.tune.piece {
                    w_end + w
                } else {
                    w_end
                }
            } else {
                end
            };
            e = st.clip(at, e.min(self.size));
            st.loading.push(Loading {
                start: at,
                end: e,
                wanted: true,
            });
            break (at, e);
        };
        let r = self.fetch_span(s, e);
        self.finish(s, r.as_ref().ok().cloned());
        r.map(|b| (s, b))
    }

    /// The `readahead` windows after the one `end` is in, unless they are kept or being read.
    fn read_ahead(this: &Arc<Self>, end: u64) {
        let w = this.tune.window;
        let here = (end - 1) / w;
        for step in 1..=this.tune.readahead {
            let start = (here + step) * w;
            if start >= this.size {
                return;
            }
            let span_end = {
                let mut st = this.lock();
                if st.covers(start) {
                    continue;
                }
                let e = st.clip(start, (start + w).min(this.size));
                st.loading.push(Loading {
                    start,
                    end: e,
                    wanted: false,
                });
                e
            };
            let me = Arc::clone(this);
            std::thread::spawn(move || {
                // A failure here costs nothing: the read that needs it asks again and says why.
                let r = me.fetch_span(start, span_end);
                me.finish(start, r.ok());
            });
        }
    }

    fn finish(&self, start: u64, bytes: Option<Arc<Vec<u8>>>) {
        let mut st = self.lock();
        st.loading.retain(|l| l.start != start);
        if let Some(b) = bytes {
            st.held.push_back((start, b));
            let mut total: u64 = st.held.iter().map(|(_, b)| b.len() as u64).sum();
            // What a read in order still has ahead of it goes last: dropped, it was downloaded
            // again a moment later. So for that much, a little more than `keep` is held.
            let most = self.tune.keep + 2 * self.tune.window;
            while total > self.tune.keep && st.held.len() > 1 {
                let older = st.held.len() - 1;
                let passed = (0..older).find(|i| !st.ahead(*i, &self.tune));
                let Some(i) = passed.or((total > most).then_some(0)) else {
                    break;
                };
                if let Some((_, b)) = st.held.remove(i) {
                    total -= b.len() as u64;
                }
            }
        }
        drop(st);
        self.done.notify_all();
    }

    fn wanted(&self, start: u64) -> bool {
        self.lock()
            .loading
            .iter()
            .any(|l| l.start == start && l.wanted)
    }

    /// Bytes `start..end`, its pieces asked for over the free connections.
    fn fetch_span(&self, start: u64, end: u64) -> Result<Arc<Vec<u8>>, RemoteError> {
        let len = (end - start) as usize;
        let mut buf = vec![0u8; len];
        let piece = self.tune.piece.max(1) as usize;
        let mut queue: Vec<(u64, &mut [u8])> = Vec::new();
        {
            let mut rest = buf.as_mut_slice();
            let mut at = start;
            while !rest.is_empty() {
                // A short last piece goes with the one before it.
                let n = if rest.len() <= piece + piece / 2 {
                    rest.len()
                } else {
                    piece
                };
                let (head, tail) = rest.split_at_mut(n);
                queue.push((at, head));
                at += n as u64;
                rest = tail;
            }
        }
        // Taken from the back: in file order.
        queue.reverse();
        let workers = self.tune.connections.max(1).min(queue.len().max(1));
        let queue = std::sync::Mutex::new(queue);
        let failed: std::sync::Mutex<Option<RemoteError>> = std::sync::Mutex::default();
        std::thread::scope(|scope| {
            for _ in 0..workers {
                scope.spawn(|| loop {
                    if self.is_stopped() || failed.lock().is_ok_and(|f| f.is_some()) {
                        return;
                    }
                    let Some((at, dst)) = queue.lock().ok().and_then(|mut q| q.pop()) else {
                        return;
                    };
                    if !self.take_slot(start) {
                        return;
                    }
                    let r = self.fetch_piece(at, dst);
                    self.free_slot();
                    if let Err(e) = r {
                        if let Ok(mut f) = failed.lock() {
                            f.get_or_insert(e);
                        }
                        return;
                    }
                });
            }
        });
        if let Some(e) = failed.into_inner().unwrap_or_else(|e| e.into_inner()) {
            return Err(e);
        }
        if self.is_stopped() {
            return Err(RemoteError::Io(STOPPED.to_string()));
        }
        Ok(Arc::new(buf))
    }

    /// A connection for a piece of the span at `span`: a read's pieces go first. False once
    /// stopped.
    fn take_slot(&self, span: u64) -> bool {
        let mut counted = false;
        let mut s = self.slots.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if self.is_stopped() {
                if counted {
                    s.wanted_waiting -= 1;
                }
                return false;
            }
            let wanted = self.wanted(span);
            if wanted != counted {
                if wanted {
                    s.wanted_waiting += 1;
                } else {
                    s.wanted_waiting -= 1;
                }
                counted = wanted;
            }
            if s.busy < self.tune.connections && (wanted || s.wanted_waiting == 0) {
                s.busy += 1;
                if counted {
                    s.wanted_waiting -= 1;
                }
                return true;
            }
            s = self
                .freed
                .wait_timeout(s, STOP_POLL)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
    }

    fn free_slot(&self) {
        let mut s = self.slots.lock().unwrap_or_else(|e| e.into_inner());
        s.busy = s.busy.saturating_sub(1);
        drop(s);
        self.freed.notify_all();
    }

    /// Sleeps `d`, or less when stopped. False when stopped.
    fn wait(&self, d: Duration) -> bool {
        let until = std::time::Instant::now() + d;
        loop {
            if self.is_stopped() {
                return false;
            }
            let now = std::time::Instant::now();
            if now >= until {
                return true;
            }
            std::thread::sleep(STOP_POLL.min(until - now));
        }
    }

    /// All of `dst` from `start`, asking again for what is left when a connection drops.
    fn fetch_piece(&self, start: u64, dst: &mut [u8]) -> Result<(), RemoteError> {
        let (mut filled, mut stalls, mut tries) = (0usize, 0u32, 0u32);
        let mut last = String::new();
        while filled < dst.len() {
            if self.is_stopped() {
                return Err(RemoteError::Io(STOPPED.to_string()));
            }
            let at = start + filled as u64;
            if stalls >= STALLS || tries >= MAX_TRIES {
                return Err(RemoteError::Unreachable(format!(
                    "{}: no more of the file at byte {at} after {tries} tries ({last})",
                    shown(&self.url)
                )));
            }
            if stalls > 0 {
                self.say(format_args!(
                    "asking again for the bytes from {at} (try {}): {last}",
                    tries + 1
                ));
                if !self.wait(Duration::from_millis(500) * stalls) {
                    return Err(RemoteError::Io(STOPPED.to_string()));
                }
            }
            tries += 1;
            match self.get_into(at, &mut dst[filled..]) {
                Got::Bytes(0) => {
                    stalls += 1;
                    last = "no bytes came".to_string();
                }
                Got::Bytes(n) => {
                    filled += n;
                    stalls = 0;
                    last = "the connection dropped".to_string();
                }
                Got::Again(m) => {
                    stalls += 1;
                    last = m;
                }
                Got::Wait(d) => {
                    last = "the server was busy".to_string();
                    self.say(format_args!(
                        "the server is busy: asking again for the bytes from {at} in {} s",
                        d.as_secs()
                    ));
                    if !self.wait(d) {
                        return Err(RemoteError::Io(STOPPED.to_string()));
                    }
                }
                Got::Fail(e) => return Err(e),
            }
        }
        Ok(())
    }

    /// One ranged request for `dst.len()` bytes from `from`: how many came.
    fn get_into(&self, from: u64, dst: &mut [u8]) -> Got {
        use std::io::Read;
        let to = from + dst.len() as u64 - 1;
        let r = match self
            .agent
            .get(&self.url)
            .header("User-Agent", "ps4upload")
            .header("Range", &format!("bytes={from}-{to}"))
            .call()
        {
            Ok(r) => r,
            Err(e) => return Got::Again(crate::payload_catalog::request_error(&e)),
        };
        // In every text below: the link as it may be shown.
        let url = shown(&self.url);
        let s = r.status().as_u16();
        match s {
            206 => {
                let range = r
                    .headers()
                    .get("content-range")
                    .and_then(|v| v.to_str().ok())
                    .and_then(crate::sources::webdav_fs::parse_content_range);
                match range {
                    Some((_, Some(total))) if total != self.size => {
                        return Got::Fail(RemoteError::Io(format!(
                            "{url}: the file at the link changed (it is {total} bytes now, \
                             not {})",
                            self.size
                        )))
                    }
                    Some((at, _)) if at != from => {
                        return Got::Again(format!("bytes from {at} came for bytes from {from}"))
                    }
                    _ => {}
                }
            }
            // The whole file, from its start: what was asked is at its head.
            200 if from == 0 => {}
            200 => {
                return Got::Fail(RemoteError::Unsupported(format!(
                    "{url}: the server sends the file only whole, not in pieces"
                )))
            }
            429 | 503 => {
                let after = r
                    .headers()
                    .get("retry-after")
                    .and_then(|v| v.to_str().ok())
                    .and_then(|v| v.trim().parse::<u64>().ok())
                    .map(Duration::from_secs);
                return Got::Wait(after.unwrap_or(BUSY_WAIT).min(BUSY_MAX_WAIT));
            }
            404 | 410 => return Got::Fail(RemoteError::NotFound(format!("{url}: HTTP {s}"))),
            400..=499 if s != 408 => {
                return Got::Fail(RemoteError::Io(format!(
                    "{url}: HTTP {s} to a request for bytes {from}-{to}"
                )))
            }
            _ => return Got::Again(format!("HTTP {s}")),
        }
        let mut body = r.into_body().into_reader();
        let mut n = 0;
        while n < dst.len() {
            match body.read(&mut dst[n..]) {
                Ok(0) => break,
                Ok(k) => n += k,
                Err(e) if n == 0 => return Got::Again(e.to_string()),
                // What came counts: the rest is asked for again.
                Err(_) => break,
            }
        }
        if n == dst.len() && s == 206 {
            // To its end, so the connection goes back to be used again.
            let _ = body.read(&mut [0u8; 1]);
        }
        Got::Bytes(n)
    }
}

/// The link probed and opened for reading.
pub async fn open(url: &str) -> Result<(Arc<dyn RemoteFile>, Probe), RemoteError> {
    let u = url.to_string();
    let p = tokio::task::spawn_blocking(move || probe(&u))
        .await
        .map_err(|e| RemoteError::Io(e.to_string()))??;
    Ok((LinkFile::open_at(url, p.size), p))
}

/// A link's failure as the API answers it: `not_found`, `link_refused` for a server that answered
/// without giving the file (a link that ran out, one that needs a sign-in), else
/// `link_unreachable`.
pub fn link_err(e: &RemoteError) -> axum::response::Response {
    let (code, reason) = match e {
        RemoteError::NotFound(_) => (axum::http::StatusCode::NOT_FOUND, "not_found"),
        e => (axum::http::StatusCode::BAD_GATEWAY, refusal(e)),
    };
    crate::api_err(code, reason, e.to_string())
}

fn refusal(e: &RemoteError) -> &'static str {
    match e {
        RemoteError::Unreachable(_) => LINK_SERVER,
        // It sends the file whole or not at all.
        RemoteError::Unsupported(_) => "source_refused",
        _ => "link_refused",
    }
}

/// A link's file name: the last part of its path, without the query.
pub fn file_name(url: &str) -> String {
    let path = url.split(['?', '#']).next().unwrap_or(url);
    unescaped(path.trim_end_matches('/').rsplit('/').next().unwrap_or(""))
}

/// `text` with its percent-escapes undone.
fn unescaped(text: &str) -> String {
    let mut out = Vec::new();
    let b = text.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            // `get`: a `%` in front of a letter of two or more bytes has no boundary two bytes
            // on, and slicing there panicked.
            if let Some(v) = text
                .get(i + 1..i + 3)
                .and_then(|h| u8::from_str_radix(h, 16).ok())
            {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

// ---------------------------------------------------------------- A link into a PS4 folder

/// What one read of the link takes at a time (over several connections: [`Fetch`]).
const SEND_READ: u64 = 8 << 20;
/// Tries of one ranged read before the upload ends (the upload itself resumes from what the PS4
/// holds on a retry).
const SEND_TRIES: u32 = 4;

/// Once a link's server has sent nothing for this long, the upload is not sent again. The PS4 gives
/// up after three minutes, and after fifteen when it holds a part already: with a server that stays
/// silent it took 20 minutes in all.
const SEND_QUIET: Duration = Duration::from_secs(12 * 60);

/// The upload's reason when the link's server stopped answering.
pub const LINK_SERVER: &str = "link_unreachable";

/// The name a link's file is saved under on the PS4, or why there is none.
pub fn save_name(url: &str) -> Result<String, &'static str> {
    let name = file_name(url);
    let name = name.trim();
    let path = url.trim().split(['?', '#']).next().unwrap_or(url);
    let host_only = path.ends_with('/')
        || path
            .split("://")
            .nth(1)
            .is_none_or(|rest| !rest.trim_end_matches('/').contains('/'));
    if host_only
        || name.is_empty()
        || name == "."
        || name == ".."
        || name.contains(['/', '\\', '\0'])
        || name.len() > 255
    {
        return Err("the link does not end in a file name");
    }
    Ok(name.to_string())
}

/// One file at a link, as an upload's source.
struct LinkSource {
    name: String,
    size: u64,
    /// When the link's file was last changed, or what stands for that ([`time_of`]): an upload
    /// resumed after another file of the same size was put there starts over instead of joining
    /// the two.
    modified: u64,
    cancel: Arc<std::sync::atomic::AtomicBool>,
    fault: std::sync::Mutex<Option<String>>,
    fetch: Arc<Fetch>,
}

impl LinkSource {
    fn meta(&self) -> ava1::source::SourceMeta {
        ava1::source::SourceMeta {
            size: self.size,
            mtime: self.modified,
            mode: 0o644,
            is_dir: false,
        }
    }

    fn note(&self, m: String) -> std::io::Error {
        self.fault
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_or_insert_with(|| m.clone());
        std::io::Error::other(m)
    }
}

/// The trait object the sender holds.
struct Shared(Arc<LinkSource>);

impl ava1::source::Source for Shared {
    fn open(&self, rel: &str) -> std::io::Result<Box<dyn ava1::source::ReadAt>> {
        if rel != self.0.name {
            return Err(std::io::Error::from(std::io::ErrorKind::NotFound));
        }
        Ok(Box::new(LinkReader {
            src: self.0.clone(),
            held: (0, Vec::new()),
        }))
    }

    fn list(&self, _rel: &str) -> std::io::Result<Vec<(String, ava1::source::SourceMeta)>> {
        Ok(vec![(self.0.name.clone(), self.0.meta())])
    }

    fn stat(&self, rel: &str) -> std::io::Result<ava1::source::SourceMeta> {
        if rel == self.0.name {
            Ok(self.0.meta())
        } else {
            Ok(ava1::source::SourceMeta {
                is_dir: true,
                mode: 0o755,
                ..Default::default()
            })
        }
    }
}

struct LinkReader {
    src: Arc<LinkSource>,
    /// What the last read brought: where it starts, and the bytes.
    held: (u64, Vec<u8>),
}

impl ava1::source::ReadAt for LinkReader {
    fn read_at(&mut self, off: u64, buf: &mut [u8]) -> std::io::Result<usize> {
        let size = self.src.size;
        if buf.is_empty() || off >= size {
            return Ok(0);
        }
        let (start, bytes) = &self.held;
        if off < *start || off >= *start + bytes.len() as u64 {
            let want = SEND_READ.max(buf.len() as u64).min(size - off);
            let mut tries = 0;
            let got = loop {
                if self.src.cancel.load(std::sync::atomic::Ordering::Relaxed) {
                    return Err(std::io::Error::other("stopped"));
                }
                match Fetch::read(&self.src.fetch, off, want) {
                    Ok(b) if !b.is_empty() => break b,
                    Ok(_) => {
                        let m = format!("the link's file ended at {off} of {size} bytes");
                        return Err(self.src.note(m));
                    }
                    Err(e) if tries + 1 >= SEND_TRIES => return Err(self.src.note(e.to_string())),
                    Err(e) => {
                        tries += 1;
                        ps4upload_core::clog!(
                            Info,
                            "link",
                            "reading from byte {off} again in {} s (try {} of {SEND_TRIES}): {e}",
                            2 * tries,
                            tries + 1
                        );
                        std::thread::sleep(Duration::from_secs(2 * u64::from(tries)));
                    }
                }
            };
            self.held = (off, got);
        }
        let (start, bytes) = &self.held;
        let from = &bytes[(off - start) as usize..];
        let n = from.len().min(buf.len());
        buf[..n].copy_from_slice(&from[..n]);
        Ok(n)
    }
}

/// What is compared at each of a file's places, for [`time_of`].
const SAMPLE: u64 = 64 << 10;

/// The time the link's file is sent with. The PS4 goes on with an upload when the file's name, size
/// and time are still the same, so a server that gives no time would have another file of that size
/// joined to the first part of the old one. There the time says which file it is: some second of
/// 1970 (no file's real one), made of the server's ETag, or without one of its bytes at a few
/// places.
fn time_of(probe: &Probe, fetch: &Arc<Fetch>) -> Result<u64, RemoteError> {
    const YEAR_S: u64 = 365 * 24 * 3600;
    if probe.modified != 0 {
        return Ok(probe.modified);
    }
    let mut of = blake3::Hasher::new();
    // A weak tag does not promise the same bytes.
    if probe.etag.is_empty() || probe.etag.starts_with("W/") {
        for from in sample_places(probe.size, SAMPLE) {
            of.update(&Fetch::read(fetch, from, SAMPLE.min(probe.size - from))?);
        }
    } else {
        of.update(probe.etag.as_bytes());
    }
    let mut n = [0u8; 8];
    n.copy_from_slice(&of.finalize().as_bytes()[..8]);
    Ok(1 + u64::from_le_bytes(n) % (YEAR_S - 1))
}

/// Downloads `url` on this computer and sends it into the PS4 folder `dest_dir` as upload job
/// `job_id`, read from the link piece by piece as it goes out (nothing is kept on this computer).
/// The link must say its size and answer byte ranges. Reuse `job_id` to resume.
#[allow(clippy::too_many_arguments)]
pub async fn send(
    client: &ps4upload_ava1::Client,
    console: &str,
    job_id: [u8; 16],
    url: &str,
    dest_dir: &str,
    progress: Arc<ava1::send::Progress>,
    cancel: Arc<std::sync::atomic::AtomicBool>,
    tuning: &ps4upload_ava1::upload::Tuning,
) -> Result<ps4upload_ava1::upload::Uploaded, ps4upload_ava1::upload::UploadError> {
    use ps4upload_ava1::upload::UploadError;
    let fail = |reason: &'static str, message: String| UploadError {
        reason,
        message,
        source: None,
    };
    let name = save_name(url).map_err(|m| fail(LINK_SERVER, m.to_string()))?;
    let u = url.to_string();
    let probe = tokio::task::spawn_blocking(move || probe(&u))
        .await
        .map_err(|e| fail(LINK_SERVER, e.to_string()))?
        .map_err(|e| fail(refusal(&e), e.to_string()))?;
    if !probe.ranges {
        return Err(fail(
            "source_refused",
            "the link's server cannot send the file in pieces".to_string(),
        ));
    }
    let fetch = Fetch::new(url, probe.size, Tune::from_env(), Some(cancel.clone()));
    let f = fetch.clone();
    let (size, modified) = tokio::task::spawn_blocking(move || {
        time_of(&probe, &f).map(|modified| (probe.size, modified))
    })
    .await
    .map_err(|e| fail(LINK_SERVER, e.to_string()))?
    .map_err(|e| {
        fetch.stop();
        match cancel.load(std::sync::atomic::Ordering::Relaxed) {
            true => fail("cancelled", "cancelled".to_string()),
            false => fail(refusal(&e), e.to_string()),
        }
    })?;
    let src = Arc::new(LinkSource {
        name: name.clone(),
        size,
        modified,
        cancel: cancel.clone(),
        fault: std::sync::Mutex::default(),
        fetch,
    });
    let source: Arc<dyn ava1::source::Source> = Arc::new(Shared(src.clone()));
    let tuning = ps4upload_ava1::upload::Tuning {
        quiet_limit: Some(SEND_QUIET),
        ..tuning.clone()
    };
    let r = ps4upload_ava1::upload::upload_from(
        client,
        console,
        job_id,
        source,
        (&name, false),
        dest_dir,
        progress,
        cancel.clone(),
        &tuning,
    )
    .await;
    // What is still being read ahead is not needed any more.
    src.fetch.stop();
    r.map_err(|e| {
        let fault = src.fault.lock().unwrap_or_else(|e| e.into_inner());
        match &*fault {
            _ if cancel.load(std::sync::atomic::Ordering::Relaxed) => {
                fail("cancelled", "cancelled".to_string())
            }
            Some(m) if e.reason == "source" => fail(LINK_SERVER, format!("reading the link: {m}")),
            _ if e.reason == ps4upload_ava1::upload::QUIET => fail(
                LINK_SERVER,
                "the link's server sent nothing for a long time; retry to go on from where it \
                 stopped"
                    .to_string(),
            ),
            _ => e,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_is_saved_under_its_file_name() {
        assert_eq!(
            save_name("https://h/dir/My%20Game.pkg?x=1").as_deref(),
            Ok("My Game.pkg")
        );
        assert_eq!(save_name("http://h:8080/a.zip").as_deref(), Ok("a.zip"));
        for no in [
            "https://h/",
            "https://h",
            "https://h/dir/",
            "https://h/%2e%2e",
            "https://h/a%2Fb",
        ] {
            assert!(save_name(no).is_err(), "{no}");
        }
    }

    /// How the test server answers.
    #[derive(Clone, Default)]
    struct Serve {
        /// Range is not read: every answer is the whole file.
        whole: bool,
        /// Each answer waits this long first.
        delay_ms: u64,
        /// The first this many answers stop halfway and drop the connection.
        cut: usize,
        /// The first this many answers are 429, `Retry-After: busy_s`.
        busy: usize,
        busy_s: u64,
    }

    struct Origin {
        url: String,
        /// The bytes sent, each answer's first and last.
        sent: Arc<std::sync::Mutex<Vec<(u64, u64)>>>,
        asked: Arc<std::sync::atomic::AtomicUsize>,
        /// The most answers at once.
        peak: Arc<std::sync::atomic::AtomicUsize>,
    }

    fn test_body(n: usize) -> Vec<u8> {
        (0..n).map(|i| (i * 7 % 253) as u8).collect()
    }

    async fn origin(body: Vec<u8>, how: Serve) -> Origin {
        use axum::http::{header, HeaderMap, StatusCode};
        use axum::response::IntoResponse;
        use std::sync::atomic::{AtomicUsize, Ordering};
        let body = Arc::new(body);
        let sent: Arc<std::sync::Mutex<Vec<(u64, u64)>>> = Arc::default();
        let asked = Arc::new(AtomicUsize::new(0));
        let peak = Arc::new(AtomicUsize::new(0));
        let now = Arc::new(AtomicUsize::new(0));
        let (s2, a2, p2) = (sent.clone(), asked.clone(), peak.clone());
        let app = axum::Router::new().route(
            "/g.pkg",
            axum::routing::get(move |headers: HeaderMap| {
                let (b, sent, asked, peak, now, how) = (
                    body.clone(),
                    s2.clone(),
                    a2.clone(),
                    p2.clone(),
                    now.clone(),
                    how.clone(),
                );
                async move {
                    let n = asked.fetch_add(1, Ordering::SeqCst);
                    let size = b.len() as u64;
                    if n < how.busy {
                        return (
                            StatusCode::TOO_MANY_REQUESTS,
                            [(header::RETRY_AFTER, how.busy_s.to_string())],
                        )
                            .into_response();
                    }
                    let at_once = now.fetch_add(1, Ordering::SeqCst) + 1;
                    peak.fetch_max(at_once, Ordering::SeqCst);
                    tokio::time::sleep(Duration::from_millis(how.delay_ms)).await;
                    now.fetch_sub(1, Ordering::SeqCst);
                    let r = headers.get(header::RANGE).and_then(|v| v.to_str().ok());
                    let range = match crate::pkg_host::parse_range(r, size) {
                        Ok(Some(r)) if !how.whole => r,
                        _ => {
                            sent.lock().unwrap().push((0, size - 1));
                            return (StatusCode::OK, b.to_vec()).into_response();
                        }
                    };
                    let (s, e) = range;
                    let part = b[s as usize..=e as usize].to_vec();
                    let cut = n < how.busy + how.cut;
                    let head = [
                        (header::CONTENT_RANGE, format!("bytes {s}-{e}/{size}")),
                        (header::CONTENT_LENGTH, part.len().to_string()),
                    ];
                    if cut {
                        let half = part[..part.len() / 2].to_vec();
                        sent.lock().unwrap().push((s, s + half.len() as u64 - 1));
                        // The half goes out before the connection drops.
                        let stream = futures_util::stream::unfold(Some(half), |h| async move {
                            match h {
                                Some(h) => Some((Ok(axum::body::Bytes::from(h)), None)),
                                None => {
                                    tokio::time::sleep(Duration::from_millis(100)).await;
                                    Some((Err(std::io::Error::other("dropped")), None))
                                }
                            }
                        });
                        return (
                            StatusCode::PARTIAL_CONTENT,
                            head,
                            axum::body::Body::from_stream(stream),
                        )
                            .into_response();
                    }
                    sent.lock().unwrap().push((s, e));
                    (StatusCode::PARTIAL_CONTENT, head, part).into_response()
                }
            }),
        );
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        tokio::spawn(async move {
            let _ = axum::serve(l, app).await;
        });
        Origin {
            url: format!("http://127.0.0.1:{port}/g.pkg"),
            sent,
            asked,
            peak,
        }
    }

    /// Small windows, so a test file has several.
    fn small() -> Tune {
        Tune {
            connections: 4,
            window: 256 << 10,
            piece: 32 << 10,
            readahead: 2,
            keep: 4 * (256 << 10),
        }
    }

    async fn read(f: &Arc<Fetch>, off: u64, len: u64) -> Result<Vec<u8>, RemoteError> {
        let f = f.clone();
        tokio::task::spawn_blocking(move || Fetch::read(&f, off, len))
            .await
            .unwrap()
    }

    /// The ranges sent, in order, never overlap.
    fn no_byte_twice(sent: &[(u64, u64)]) -> Vec<(u64, u64)> {
        let mut s = sent.to_vec();
        s.sort();
        for w in s.windows(2) {
            assert!(w[0].1 < w[1].0, "bytes sent twice: {w:?}");
        }
        s
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn reading_a_link_in_order_asks_in_parallel_for_each_byte_once() {
        let body = test_body((1 << 20) + 5);
        let o = origin(
            body.clone(),
            Serve {
                delay_ms: 30,
                ..Serve::default()
            },
        )
        .await;
        let size = body.len() as u64;
        let f = LinkFile {
            fetch: Fetch::new(&o.url, size, small(), None),
        };
        let piece = 300_000u64;
        let mut got = Vec::new();
        while (got.len() as u64) < size {
            let b = f.read_at(got.len() as u64, piece).await.unwrap();
            assert!(!b.is_empty());
            got.extend_from_slice(&b);
        }
        assert_eq!(got, body, "the bytes, in order");
        let sent = no_byte_twice(&o.sent.lock().unwrap());
        let total: u64 = sent.iter().map(|(s, e)| e - s + 1).sum();
        assert_eq!(total, size, "the whole file, once");
        assert_eq!(sent.first().map(|r| r.0), Some(0));
        assert_eq!(sent.last().map(|r| r.1), Some(size - 1));
        assert!(
            o.peak.load(std::sync::atomic::Ordering::SeqCst) > 1,
            "several requests at once"
        );
        // A jump back reads the right bytes (kept, or asked again).
        assert_eq!(f.read_at(10, 20).await.unwrap(), body[10..30].to_vec());
        assert_eq!(f.read_at(30, 5).await.unwrap(), body[30..35].to_vec());
    }

    /// With the windows a real read uses (3 ahead, 4 kept), a server faster than the reader sends
    /// each byte once: what was read ahead is not dropped before it is used.
    #[tokio::test(flavor = "multi_thread")]
    async fn what_is_read_ahead_is_kept_until_it_is_read() {
        let body = test_body((4 << 20) + 77);
        let o = origin(body.clone(), Serve::default()).await;
        let size = body.len() as u64;
        let tune = Tune {
            readahead: READAHEAD,
            keep: (READAHEAD + 1) * (256 << 10),
            ..small()
        };
        let f = Fetch::new(&o.url, size, tune, None);
        let mut got = Vec::new();
        while (got.len() as u64) < size {
            let b = read(&f, got.len() as u64, 100_000).await.unwrap();
            got.extend_from_slice(&b);
            // The PS4 takes its time.
            tokio::time::sleep(Duration::from_millis(3)).await;
        }
        assert_eq!(got, body);
        let sent = no_byte_twice(&o.sent.lock().unwrap());
        let total: u64 = sent.iter().map(|(s, e)| e - s + 1).sum();
        assert_eq!(total, size, "the whole file, once");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_jump_reads_from_there_on() {
        let body = test_body(1 << 20);
        let o = origin(body.clone(), Serve::default()).await;
        let f = Fetch::new(&o.url, body.len() as u64, small(), None);
        let at = 600_001u64;
        let mut got = Vec::new();
        while at + (got.len() as u64) < body.len() as u64 {
            let b = read(&f, at + got.len() as u64, 100_000).await.unwrap();
            got.extend_from_slice(&b);
        }
        assert_eq!(got, body[at as usize..].to_vec());
        let sent = no_byte_twice(&o.sent.lock().unwrap());
        assert_eq!(sent[0].0, at, "nothing before the jump is read");
        // A small read far off reads only what it asks for.
        let before = o.asked.load(std::sync::atomic::Ordering::SeqCst);
        assert_eq!(read(&f, 1000, 64).await.unwrap(), body[1000..1064].to_vec());
        assert_eq!(
            o.asked.load(std::sync::atomic::Ordering::SeqCst),
            before + 1
        );
        assert!(o.sent.lock().unwrap().contains(&(1000, 1063)));
        // Past the end: nothing.
        assert!(read(&f, body.len() as u64, 10).await.unwrap().is_empty());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_dropped_connection_is_asked_again_for_the_rest() {
        let body = test_body((1 << 20) + 333);
        let o = origin(
            body.clone(),
            Serve {
                cut: 5,
                ..Serve::default()
            },
        )
        .await;
        let f = Fetch::new(&o.url, body.len() as u64, small(), None);
        let mut got = Vec::new();
        while got.len() < body.len() {
            got.extend_from_slice(&read(&f, got.len() as u64, 200_000).await.unwrap());
        }
        assert_eq!(got, body);
        // What came before a drop was kept: no byte came twice.
        no_byte_twice(&o.sent.lock().unwrap());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_busy_server_is_waited_for() {
        let body = test_body(100_000);
        let o = origin(
            body.clone(),
            Serve {
                busy: 2,
                busy_s: 1,
                ..Serve::default()
            },
        )
        .await;
        let f = Fetch::new(&o.url, body.len() as u64, small(), None);
        assert_eq!(read(&f, 0, 50_000).await.unwrap(), body[..50_000].to_vec());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_server_without_ranges_says_so() {
        let body = test_body(500_000);
        let o = origin(
            body.clone(),
            Serve {
                whole: true,
                ..Serve::default()
            },
        )
        .await;
        let u = o.url.clone();
        let p = tokio::task::spawn_blocking(move || probe(&u))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            p,
            Probe {
                size: 500_000,
                ranges: false,
                modified: 0,
                etag: String::new(),
                said_name: String::new(),
                answered_name: p.answered_name.clone(),
                page: false,
            }
        );
        let f = Fetch::new(&o.url, body.len() as u64, small(), None);
        // Its start comes at the head of the whole file.
        assert_eq!(read(&f, 0, 1000).await.unwrap(), body[..1000].to_vec());
        let e = read(&f, 300_000, 1000).await.unwrap_err();
        assert!(matches!(e, RemoteError::Unsupported(_)), "{e}");
        assert!(e.to_string().contains("not in pieces"), "{e}");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_stop_ends_a_read_that_waits() {
        let body = test_body(100_000);
        // Busy for a long time: the read would wait 30 s a try.
        let o = origin(
            body.clone(),
            Serve {
                busy: 1000,
                busy_s: 30,
                ..Serve::default()
            },
        )
        .await;
        let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let f = Fetch::new(&o.url, body.len() as u64, small(), Some(cancel.clone()));
        let t = std::time::Instant::now();
        let r = tokio::spawn({
            let f = f.clone();
            async move { read(&f, 0, 50_000).await }
        });
        tokio::time::sleep(Duration::from_millis(300)).await;
        cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        let e = r.await.unwrap().unwrap_err();
        assert!(e.to_string().contains("stopped"), "{e}");
        assert!(t.elapsed() < Duration::from_secs(5), "{:?}", t.elapsed());
        // And reads after it fail at once.
        assert!(read(&f, 0, 10).await.is_err());
        // A dropped file stops the same way.
        let g = Fetch::new(&o.url, body.len() as u64, small(), None);
        drop(LinkFile { fetch: g.clone() });
        assert!(read(&g, 0, 10).await.is_err());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_link_goes_into_a_ps4_folder() {
        use axum::http::{header, HeaderMap, StatusCode};
        use axum::response::IntoResponse;
        let body: Vec<u8> = (0..(3usize << 20) + 17)
            .map(|i| (i * 13 % 251) as u8)
            .collect();
        let served = Arc::new(body.clone());
        let app = axum::Router::new().route(
            "/files/{name}",
            axum::routing::get(move |headers: HeaderMap| {
                let b = served.clone();
                async move {
                    let size = b.len() as u64;
                    match crate::pkg_host::parse_range(
                        headers.get(header::RANGE).and_then(|v| v.to_str().ok()),
                        size,
                    ) {
                        Ok(Some((s, e))) => (
                            StatusCode::PARTIAL_CONTENT,
                            [
                                (header::CONTENT_RANGE, format!("bytes {s}-{e}/{size}")),
                                (header::ACCEPT_RANGES, "bytes".to_string()),
                            ],
                            b[s as usize..=e as usize].to_vec(),
                        )
                            .into_response(),
                        _ => (
                            StatusCode::OK,
                            [(header::ACCEPT_RANGES, "bytes".to_string())],
                            b.to_vec(),
                        )
                            .into_response(),
                    }
                }
            }),
        );
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        tokio::spawn(async move {
            let _ = axum::serve(l, app).await;
        });
        let node = ps4upload_ava1::test_node::TestNode::start().await;
        let url = format!("http://127.0.0.1:{port}/files/Some%20Game.pkg");
        let up = send(
            &node.client,
            &node.console(),
            [7u8; 16],
            &url,
            "/data",
            Arc::default(),
            Arc::default(),
            &ps4upload_ava1::upload::Tuning::default(),
        )
        .await
        .unwrap();
        assert_eq!(up.bytes, body.len() as u64);
        let got = std::fs::read(node.local_path("/data/Some Game.pkg")).unwrap();
        assert_eq!(got, body);
    }

    /// The file behind a link is replaced by another one of the same size while its upload waits:
    /// the PS4 never gets the start of the one and the end of the other. The same file goes on.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_resumed_link_never_mixes_two_files() {
        use axum::http::{header, HeaderMap, StatusCode};
        use std::sync::atomic::Ordering;
        type Served = (Vec<u8>, Option<&'static str>);
        let old = test_body(10 << 20);
        let new: Vec<u8> = old.iter().map(|b| b ^ 0x5A).collect();
        for (case, (tag, then, changed)) in [
            (None, None, true),
            (Some("\"one\""), Some("\"two\""), true),
            (Some("W/\"one\""), Some("W/\"one\""), true),
            (None, None, false),
            (Some("\"one\""), Some("\"one\""), false),
        ]
        .into_iter()
        .enumerate()
        {
            let file: Arc<std::sync::Mutex<Served>> =
                Arc::new(std::sync::Mutex::new((old.clone(), tag)));
            let served = file.clone();
            let app = axum::Router::new().fallback(move |headers: HeaderMap| {
                let served = served.clone();
                async move {
                    let (b, tag) = &*served.lock().unwrap();
                    let size = b.len() as u64;
                    let asked = headers.get(header::RANGE).and_then(|v| v.to_str().ok());
                    let range = crate::pkg_host::parse_range(asked, size);
                    let (s, e) = range.ok().flatten().unwrap_or((0, size - 1));
                    let mut r = axum::response::Response::builder()
                        .status(StatusCode::PARTIAL_CONTENT)
                        .header(header::CONTENT_RANGE, format!("bytes {s}-{e}/{size}"))
                        .header(header::ACCEPT_RANGES, "bytes");
                    if let Some(tag) = tag {
                        r = r.header(header::ETAG, *tag);
                    }
                    let part = b[s as usize..=e as usize].to_vec();
                    r.body(axum::body::Body::from(part)).unwrap()
                }
            });
            let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let url = format!("http://{}/g.pkg", l.local_addr().unwrap());
            tokio::spawn(async move { axum::serve(l, app).await });
            let node = ps4upload_ava1::test_node::TestNode::start().await;
            let (console, client) = (node.console(), node.client.clone());
            let run = |cap: u64, progress: Arc<ava1::send::Progress>, cancel| {
                let (console, client, url) = (console.clone(), client.clone(), url.clone());
                async move {
                    let tuning = ps4upload_ava1::upload::Tuning {
                        bandwidth_cap: Some(cap),
                        backoff: Some(Duration::from_millis(20)),
                        ..Default::default()
                    };
                    let job = [3u8; 16];
                    send(
                        &client, &console, job, &url, "/data", progress, cancel, &tuning,
                    )
                    .await
                }
            };
            let progress: Arc<ava1::send::Progress> = Arc::default();
            let cancel: Arc<std::sync::atomic::AtomicBool> = Arc::default();
            let first = tokio::spawn(run(2 << 20, progress.clone(), cancel.clone()));
            let began = std::time::Instant::now();
            while progress.bytes_durable.load(Ordering::Relaxed) < 2 << 20 {
                assert!(began.elapsed() < Duration::from_secs(60) && !first.is_finished());
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            cancel.store(true, Ordering::Relaxed);
            assert_eq!(first.await.unwrap().unwrap_err().reason, "cancelled");
            if changed {
                *file.lock().unwrap() = (new.clone(), then);
            }
            let up = run(256 << 20, Arc::default(), Arc::default()).await;
            let up = up.unwrap();
            let got = std::fs::read(node.local_path("/data/g.pkg")).unwrap();
            let want = if changed { &new } else { &old };
            assert!(got == *want, "case {case}: another file arrived");
            let all = old.len() as u64;
            assert_eq!(up.sent < all, !changed, "case {case}: sent {}", up.sent);
        }
    }

    /// A server that sends pieces and does not say so to a HEAD is asked for one byte; one that
    /// sends the whole file then really cannot.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_server_that_does_not_say_it_sends_pieces_is_tried() {
        for whole in [false, true] {
            let how = Serve {
                whole,
                ..Serve::default()
            };
            let o = origin(test_body(5000), how).await;
            let url = o.url.clone();
            let p = tokio::task::spawn_blocking(move || probe(&url)).await;
            let p = p.unwrap().unwrap();
            assert_eq!((p.size, p.ranges), (5000, !whole));
        }
    }

    /// Answers every connection with `reply`; where it listens.
    fn scripted(reply: &'static str) -> std::net::SocketAddr {
        use std::io::{Read, Write};
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let at = l.local_addr().unwrap();
        std::thread::spawn(move || {
            for mut c in l.incoming().flatten() {
                let _ = c.read(&mut [0; 4096]);
                let _ = c.write_all(reply.as_bytes());
            }
        });
        at
    }

    /// What a link holds besides its server and its file's name (a key after `?`, a folder that
    /// is one, a user and password) is in no error and in no line of the log: both go into the
    /// queue's item and into bug reports.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_links_key_is_in_no_error_and_no_line_of_the_log() {
        const REFUSED: &str =
            "HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        const GONE: &str =
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        // Sent on to an address that cannot be one: the library quotes it in its error.
        const SENT_ON: &str = "HTTP/1.1 302 Found\r\nLocation: //[::bad/x?sig=QUERYKEY7\r\n\
                               Content-Length: 0\r\nConnection: close\r\n\r\n";
        crate::logs::init(None);
        let link = |at: std::net::SocketAddr, name: &str| {
            format!("http://me:PASSKEY7@{at}/dl/FOLDERKEY7/{name}?hm=QUERYKEY7&x=1#frag")
        };
        let mut said = Vec::new();
        // Looked at, and refused.
        let url = link(scripted(REFUSED), "fx7-probe.pkg");
        for u in [url.clone(), link(scripted(SENT_ON), "fx7-on.pkg")] {
            let looked = tokio::task::spawn_blocking(move || probe(&u)).await;
            said.push(looked.unwrap().unwrap_err().to_string());
        }
        // Read, and gone since it was looked at.
        let gone = link(scripted(GONE), "fx7-read.pkg");
        let f = Fetch::new(&gone, 1000, small(), None);
        said.push(read(&f, 0, 100).await.unwrap_err().to_string());
        // Sent to a PS4: what the transfer keeps as its error.
        let node = ps4upload_ava1::test_node::TestNode::start().await;
        let sent = send(
            &node.client,
            &node.console(),
            [9u8; 16],
            &url,
            "/data",
            Arc::default(),
            Arc::default(),
            &ps4upload_ava1::upload::Tuning::default(),
        )
        .await;
        let sent = sent.unwrap_err();
        assert_eq!(sent.reason, "link_refused", "it answered: HTTP 403");
        assert_eq!(refusal(&RemoteError::Unreachable("h".into())), LINK_SERVER);
        said.push(sent.message);
        let errors = said.len();
        said.extend(
            crate::logs::recent(crate::logs::RING_MAX)
                .into_iter()
                .map(|l| l.message)
                .filter(|m| m.contains("fx7-")),
        );
        for text in &said {
            assert!(text.contains("fx7-"), "which link: {text}");
            for key in ["QUERYKEY7", "FOLDERKEY7", "PASSKEY7"] {
                assert!(!text.contains(key), "{text}");
            }
        }
        assert!(said.len() > errors, "the log says what a link answered");
    }

    #[test]
    fn links_are_guarded_only_when_others_can_have_one_opened() {
        let dir = crate::sources::test_dir("link-guard");
        let on = |allow: &str, local: &str| guarded(allow, Some(&dir), local);
        assert!(!on("", ""), "only this computer asks");
        assert!(on("192.168.1.0/24", ""));
        assert!(!on("192.168.1.0/24", "1"), "opted out");
        std::fs::write(dir.join("minion.json"), br#"{"enabled":false}"#).unwrap();
        assert!(!on("", ""));
        std::fs::write(dir.join("minion.json"), br#"{"enabled":true}"#).unwrap();
        assert!(on("", ""));
        assert!(!on("", "1"));

        let refused =
            |ip: &str| link_target_refused((ip.parse::<std::net::IpAddr>().unwrap(), 80).into());
        for ip in [
            "127.0.0.1",
            "127.8.8.8",
            "0.0.0.0",
            "169.254.169.254",
            "::1",
            "::",
            "fe80::1",
            "::ffff:127.0.0.1",
        ] {
            assert!(refused(ip), "{ip}");
        }
        // A NAS at home, or through a home VPN, and the internet.
        for ip in [
            "192.168.1.20",
            "10.0.0.2",
            "100.64.0.7",
            "fd00::2",
            "93.184.216.34",
        ] {
            assert!(!refused(ip), "{ip}");
        }
    }

    /// A link, and where its server sends it on to, never reaches this computer while guarded:
    /// the listener there sees no connection.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_guarded_link_never_connects_to_this_computer() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let l = std::net::TcpListener::bind("127.0.0.2:0").unwrap();
        let there = format!("http://{}/x.pkg", l.local_addr().unwrap());
        let hits = Arc::new(AtomicUsize::new(0));
        let count = hits.clone();
        std::thread::spawn(move || {
            for c in l.incoming().flatten() {
                count.fetch_add(1, Ordering::SeqCst);
                drop(c);
            }
        });
        let e = look(&agent(1, guard(link_target_refused)), &there).unwrap_err();
        assert!(e.to_string().contains("its own computer"), "{e}");
        // Sent on: the server itself may be asked (here it stands in for one elsewhere).
        let only_second: Refused = |a| a.ip().to_string() == "127.0.0.2";
        let reply: &'static str = format!(
            "HTTP/1.1 302 Found\r\nLocation: {there}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        )
        .leak();
        let url = format!("http://{}/x.pkg", scripted(reply));
        let e = look(&agent(1, guard(only_second)), &url).unwrap_err();
        assert!(e.to_string().contains("its own computer"), "{e}");
        // A list's link the same, and it says so of the home network.
        let e = probe_as(&there, list_rule()).unwrap_err().to_string();
        assert!(e.contains("your own network"), "{e}");
        assert_eq!(hits.load(Ordering::SeqCst), 0);
        // Not guarded, it gets there.
        assert!(look(&agent(1, ANYWHERE), &there).is_err());
        assert!(hits.load(Ordering::SeqCst) > 0);
    }

    #[test]
    fn the_links_of_a_list_lead_only_to_the_internet() {
        let home = |ip: &str| at_home((ip.parse::<std::net::IpAddr>().unwrap(), 80).into());
        for ip in [
            "127.0.0.1",
            "0.0.0.0",
            "0.1.2.3",
            "10.0.0.2",
            "172.16.0.1",
            "192.168.1.20",
            "100.64.0.7",
            "169.254.169.254",
            "224.0.0.1",
            "255.255.255.255",
            "::1",
            "::",
            "fe80::1",
            "fec0::1",
            "fd00::2",
            "ff02::1",
            "::ffff:192.168.1.20",
            "::192.168.1.20",
            "64:ff9b::c0a8:114",
            "2002:c0a8:114::1",
        ] {
            assert!(home(ip), "{ip}");
        }
        for ip in [
            "93.184.216.34",
            "100.128.0.1",
            "172.32.0.1",
            "198.18.0.9",
            "2606:2800:220:1::1",
            "64:ff9b::5db8:d822",
        ] {
            assert!(!home(ip), "{ip}");
        }
    }

    #[test]
    fn a_files_name_is_read_from_the_answer() {
        for (said, name) in [
            (
                "attachment; filename=\"My Game.part1.rar\"",
                "My Game.part1.rar",
            ),
            ("attachment; filename=a.zip; size=1", "a.zip"),
            (
                "attachment; filename=\"x.rar\"; filename*=UTF-8''%E6%B8%B8%E6%88%8F.rar",
                "游戏.rar",
            ),
            ("attachment; filename=\"a;b.zip\"", "a;b.zip"),
            ("attachment", ""),
            ("", ""),
            ("attachment; filename*=latin1''a; filename=b.7z", "b.7z"),
        ] {
            assert_eq!(disposition_name(said), name, "{said}");
        }
    }

    #[test]
    fn a_link_to_the_device_itself_is_told_apart() {
        for url in [
            "http://localhost/a.pkg",
            "http://LOCALHOST:8080/a.pkg",
            "https://127.0.0.1/a.pkg",
            "http://127.9.9.9:80/a.pkg",
            "http://[::1]:8000/a.pkg",
            "http://0.0.0.0/a.pkg",
            "http://pc.localhost/a.pkg",
            "http://localhost./a.pkg",
        ] {
            assert!(names_this_device(url), "{url}");
        }
        for url in [
            "http://192.168.1.10/a.pkg",
            "https://example.com/localhost/a.pkg",
            "http://notlocalhost/a.pkg",
            "http://[fd00::1]/a.pkg",
        ] {
            assert!(!names_this_device(url), "{url}");
        }
        assert!(is_this_device("127.0.0.1") && is_this_device("127.0.0.1:9130"));
        assert!(is_this_device("localhost") && is_this_device("[::1]:9130"));
        assert!(!is_this_device("192.168.1.50") && !is_this_device("192.168.1.50:9130"));
    }

    #[test]
    fn a_link_is_shown_as_its_server_and_its_files_name() {
        for (link, as_shown) in [
            (
                "https://h.example/a/b/My%20Game.pkg?token=1#x",
                "https://h.example/.../My%20Game.pkg",
            ),
            ("http://h:8080/a.zip", "http://h:8080/a.zip"),
            (
                " https://me:pw@h.example/a.tar.gz ",
                "https://h.example/a.tar.gz",
            ),
            (
                "https://[fd00::1]:8443/d/x.pkg",
                "https://[fd00::1]:8443/.../x.pkg",
            ),
            // A last part that is no file name is a key as likely as a name.
            (
                "https://h.example/d/0123456789abcdef",
                "https://h.example/...",
            ),
            ("https://h.example/download?id=7", "https://h.example/..."),
            ("https://h.example/.hidden", "https://h.example/..."),
            ("https://h.example/", "https://h.example/"),
            ("https://h.example?sig=1", "https://h.example/"),
            ("not a link?x=1", "not a link"),
        ] {
            assert_eq!(shown(link), as_shown, "{link}");
        }
        assert_eq!(
            server_of("https://me:pw@H.example:8443/a/b.pkg?x=1"),
            "h.example"
        );
        assert_eq!(server_of("nothing"), "(no server)");
    }

    #[test]
    fn links_and_names() {
        assert!(is_link("https://example.org/a.pkg"));
        assert!(is_link(" HTTP://192.0.2.1:8080/x.pkg"));
        assert!(!is_link("ftp://x/a.pkg"));
        assert!(is_https(" HTTPS://example.org/a.pkg"));
        assert!(!is_https("http://example.org/https://a.pkg"));
        assert!(!is_link("/Users/me/a.pkg"));
        assert!(!is_link("remote://nas/a.pkg"));
        assert_eq!(
            file_name("https://h/dir/My%20Game.pkg?token=1#x"),
            "My Game.pkg"
        );
        assert_eq!(file_name("https://h/"), "h");
    }

    #[test]
    fn a_percent_in_front_of_a_letter_of_several_bytes_is_kept() {
        // Sliced two bytes on, inside the letter: the request that named the link panicked.
        assert_eq!(file_name("https://h/50%aé.pkg"), "50%aé.pkg");
        assert_eq!(file_name("https://h/100%游戏.pkg"), "100%游戏.pkg");
    }
}
