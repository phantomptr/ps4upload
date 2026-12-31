//! WebDAV (RFC 4918) over plain HTTP or HTTPS: PROPFIND for listings and stat, ranged GET
//! for reads, and for the organizer's few writes MKCOL, MOVE (`Overwrite: F`) and DELETE of an
//! empty collection. Basic auth, which is what NAS boxes, Nextcloud, Alist and rclone serve, or
//! Digest when the server offers it (see [`super::http_digest`]).
//!
//! Paths are absolute on the server (`/remote.php/dav/files/me/games`): the DAV root goes
//! in the connection's start folder, and the browser walks down from there. Nothing here
//! writes file contents.

use std::sync::Arc;
use std::time::Duration;

use super::http_digest::Auth;
use super::store::{Connection, Protocol, Secret};
use super::{Entry, Page, RemoteError, RemoteFile, RemoteFs};

/// One request that is not a file's bytes (a listing, a delete, a rename), and how long a
/// read may go without a byte.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(120);
/// How long a connection to the server may take.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);
/// A listing of a folder with thousands of entries is still well under this.
const PROPFIND_MAX: u64 = 64 * 1024 * 1024;

/// A WebDAV server as typed or pasted: `nas`, `nas:5006`, `[fe80::1]:5006`,
/// `https://nas:5006/remote.php/dav`.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct TypedHost {
    pub host: String,
    pub port: Option<u16>,
    /// What came after the address, with no trailing slash; empty for none.
    pub path: String,
    /// What a typed scheme said: `Some(true)` for https.
    pub https: Option<bool>,
}

pub(crate) fn parse_host(raw: &str) -> TypedHost {
    let raw = raw.trim();
    let mut https = None;
    let mut rest = raw;
    for (scheme, secure) in [
        ("https://", true),
        ("davs://", true),
        ("http://", false),
        ("dav://", false),
    ] {
        // By `get`: a name in Chinese has no letter boundary at a scheme's length (#663).
        if raw
            .get(..scheme.len())
            .is_some_and(|p| p.eq_ignore_ascii_case(scheme))
        {
            https = Some(secure);
            rest = &raw[scheme.len()..];
            break;
        }
    }
    let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
    let path = path.trim_end_matches('/');
    let path = if path.is_empty() {
        String::new()
    } else {
        format!("/{path}")
    };
    // user:password@ in a pasted address: the form has its own fields for those.
    let authority = authority.rsplit_once('@').map_or(authority, |(_, a)| a);
    let (host, port) = if let Some(end) = authority.strip_prefix('[').and_then(|a| a.find(']')) {
        let (h, after) = authority.split_at(end + 2);
        (h, after.strip_prefix(':').and_then(|p| p.parse().ok()))
    } else {
        match authority.split_once(':') {
            // Exactly one colon: host:port. More than one is a bare IPv6 address.
            Some((h, p)) if !p.contains(':') => match p.parse() {
                Ok(port) => (h, Some(port)),
                Err(_) => (authority, None),
            },
            _ => (authority, None),
        }
    };
    TypedHost {
        host: host.to_string(),
        port: port.filter(|p: &u16| *p != 0),
        path,
        https,
    }
}

/// A ranged read has no limit on the whole either: 8 MiB in 120 s is 70 kB/s, and on a link
/// slower than that (a NAS over the internet) every read was cut while its bytes were still
/// arriving, tried again from the same place, and the copy failed. What can hang is bounded
/// instead: the connection, the wait for the answer, and each read of the body.
fn read_limits(
    b: ureq::config::ConfigBuilder<ureq::typestate::AgentScope>,
) -> ureq::config::ConfigBuilder<ureq::typestate::AgentScope> {
    b.timeout_connect(Some(CONNECT_TIMEOUT))
        .timeout_recv_response(Some(REQUEST_TIMEOUT))
        .timeout_per_read(Some(REQUEST_TIMEOUT))
}

/// Whether a read that the server sent on to `ip` may go there. `origin`: the addresses the
/// connection's own server answered at; `near`: that server is on this computer or a private
/// network itself, in every one of them.
///
/// The server the person named is theirs to name. Where it sends a read on to is the server's
/// choice: never this computer, the unspecified or a link-local address (where clouds answer with
/// credentials), and from a server out on the internet no machine of the home network either. A
/// server at home that sends on to another name at home is normal.
fn redirect_allowed(ip: std::net::IpAddr, origin: &[std::net::IpAddr], near: bool) -> bool {
    use std::net::IpAddr;
    let ip = ip.to_canonical();
    // The same machine under another name: only of a server that is near. One on the internet
    // can put this computer's address beside its own in its name's answer.
    if near && origin.iter().any(|o| o.to_canonical() == ip) {
        return true;
    }
    match ip {
        IpAddr::V4(v4) => {
            let shared = v4.octets()[0] == 100 && (v4.octets()[1] & 0xc0) == 64;
            !(v4.is_loopback()
                || v4.is_unspecified()
                || v4.is_link_local()
                || v4.is_multicast()
                || v4.is_broadcast()
                || (!near && (v4.is_private() || shared)))
        }
        IpAddr::V6(v6) => {
            let first = v6.segments()[0];
            !(v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || (first & 0xffc0) == 0xfe80
                || (!near && (first & 0xfe00) == 0xfc00))
        }
    }
}

/// Whether `ip` is this computer or a private network.
fn is_near(ip: std::net::IpAddr) -> bool {
    !redirect_allowed(ip, &[], false)
}

/// Where the connection's own server was when its name was first looked up.
#[derive(Debug, Default)]
struct Origin {
    first: Vec<std::net::IpAddr>,
    looked: bool,
    /// Hosts a refusal was already written to the log for.
    said: Vec<String>,
}

impl Origin {
    /// On this computer or a private network, in every address it has.
    fn near(&self) -> bool {
        !self.first.is_empty() && self.first.iter().all(|ip| is_near(*ip))
    }

    /// Whether a connection may go to `ip`. `own`: it is for the saved server itself (its host and
    /// its port); anything else is a hop the server chose, also its own name on another port.
    /// `left_home`: this read already went through a server on the internet, so nothing on this
    /// computer or the home network may follow, whoever sent it there.
    fn allows(&self, ip: std::net::IpAddr, own: bool, left_home: bool) -> bool {
        if left_home && is_near(ip) {
            return false;
        }
        let near = self.near();
        if !own {
            return redirect_allowed(ip, &self.first, near);
        }
        // Its own name says where the server is, but only once. An address on this computer or
        // the home network that it did not have at first is its DNS saying so later, which anyone
        // who runs that name can do.
        let ip = ip.to_canonical();
        near || !is_near(ip) || self.first.iter().any(|o| o.to_canonical() == ip)
    }
}

thread_local! {
    /// The read this thread is making went through a server on the internet. ureq makes a call on
    /// the calling thread and asks the resolver for each, a kept connection too.
    static LEFT_HOME: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

const REFUSED_HOP: &str = "the server sent this read on to an address on this computer or the \
     home network, which is not followed";

/// Name resolution for the reads, which follow redirects ([`redirect_target`]): every hop is held
/// to [`Origin::allows`], also a name that resolves differently the second time. Asked for direct
/// connections only: a proxy looks names up itself.
#[derive(Debug)]
struct RedirectGuard {
    inner: ureq::unversioned::resolver::DefaultResolver,
    /// The connection's own host, lower case, without brackets, and its port.
    host: String,
    port: u16,
    /// Shared by the agents of one connection.
    origin: Arc<std::sync::Mutex<Origin>>,
}

impl RedirectGuard {
    fn new(host: &str, port: u16, origin: &Arc<std::sync::Mutex<Origin>>) -> Self {
        Self {
            inner: Default::default(),
            host: host.trim_matches(['[', ']']).to_ascii_lowercase(),
            port,
            origin: Arc::clone(origin),
        }
    }
}

impl ureq::unversioned::resolver::Resolver for RedirectGuard {
    fn resolve(
        &self,
        uri: &ureq::http::Uri,
        config: &ureq::config::Config,
        timeout: ureq::unversioned::transport::NextTimeout,
    ) -> Result<ureq::unversioned::resolver::ResolvedSocketAddrs, ureq::Error> {
        let found = self.inner.resolve(uri, config, timeout)?;
        let host = uri.host().unwrap_or_default().trim_matches(['[', ']']);
        let port = uri.port_u16().unwrap_or(match uri.scheme_str() {
            Some("https") => 443,
            _ => 80,
        });
        let own = host.eq_ignore_ascii_case(&self.host) && port == self.port;
        let mut origin = self.origin.lock().unwrap_or_else(|e| e.into_inner());
        if own && !origin.looked {
            origin.looked = true;
            origin.first = found.iter().map(|a| a.ip()).collect();
            LEFT_HOME.set(LEFT_HOME.get() || found.iter().any(|a| !is_near(a.ip())));
            return Ok(found);
        }
        let mut kept = self.empty();
        let left = LEFT_HOME.get();
        for addr in found.iter().filter(|a| origin.allows(a.ip(), own, left)) {
            kept.push(*addr);
        }
        LEFT_HOME.set(left || kept.iter().any(|a| !is_near(a.ip())));
        if kept.is_empty() {
            // Once for each host, and the host alone: the rest of the address can hold a sign-in.
            let to = host.to_ascii_lowercase();
            if origin.said.len() < 8 && !origin.said.contains(&to) {
                ps4upload_core::clog!(
                    Warn,
                    "sources",
                    "remote webdav: {} sent a read on to {to}, which is on this computer or the \
                     home network: not followed (the saved server is {} such an address)",
                    self.host,
                    if origin.near() { "itself at" } else { "not at" }
                );
                origin.said.push(to);
            }
            return Err(ureq::Error::Io(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                REFUSED_HOP,
            )));
        }
        Ok(kept)
    }
}

pub struct WebdavFs {
    agent: ureq::Agent,
    /// For a read sent on to another host: checks that one's certificate, whatever was accepted
    /// for the server itself.
    away: ureq::Agent,
    /// For PROPFIND: follows no redirect itself (see [`run_dav`]).
    dav: ureq::Agent,
    /// `https://nas:5006`, no trailing slash.
    base: String,
    host: String,
    /// How requests are signed, when the connection has a user.
    auth: Arc<Auth>,
    pages: super::Pages,
    /// Folders whose last listing had a file without its size.
    unsized_in: std::sync::Mutex<std::collections::HashSet<String>>,
}

impl WebdavFs {
    pub async fn connect(conn: &Connection, secret: &Secret) -> Result<Self, RemoteError> {
        let scheme = if conn.protocol == Protocol::Webdavs {
            "https"
        } else {
            "http"
        };
        // Connections saved before the form moved a typed port or path out of Server.
        let typed = parse_host(&conn.host);
        let host = typed.host.as_str();
        let port = typed.port.unwrap_or(conn.port);
        let hostport = if host.contains(':') && !host.starts_with('[') {
            format!("[{host}]:{port}")
        } else {
            format!("{host}:{port}")
        };
        let password = match secret {
            Secret::Password { password } => password.as_str(),
            _ => "",
        };
        let user = conn.user.trim().to_string();
        let auth = if user.is_empty() {
            Auth::None
        } else {
            Auth::basic(&user, password)
        };
        // A certificate the user accepted, as SFTP's host key and FTPS's certificate are. Checked
        // once per connection, then the requests don't verify: ureq has no place for a verifier
        // of our own. Weaker than checking on each request, and far stronger than the
        // verify-nothing switch a self-signed NAS needed before.
        let https = conn.protocol == Protocol::Webdavs;
        let pinned = https && !conn.insecure_tls && conn.host_key.is_some();
        if pinned {
            let shown = super::ftp_fs::certificate_fingerprint(&hostport).await?;
            super::host_key::check_host_key(conn.host_key.as_deref(), &shown)?;
        }
        let unverified = conn.insecure_tls || pinned;
        let builder = |unverified: bool| {
            ureq::Agent::config_builder()
                .tls_config(
                    ureq::tls::TlsConfig::builder()
                        .disable_verification(unverified)
                        .build(),
                )
                .http_status_as_error(false)
                // PROPFIND is not in ureq's method list.
                .allow_non_standard_methods(true)
                .max_idle_connections_per_host(8)
                // Followed here, one hop at a time ([`redirect_target`], [`run_dav`]).
                .max_redirects(0)
        };
        let origin = Arc::default();
        let reads = |unverified: bool| {
            ureq::Agent::with_parts(
                read_limits(builder(unverified)).build(),
                ureq::unversioned::transport::DefaultConnector::default(),
                RedirectGuard::new(host, port, &origin),
            )
        };
        let mut fs = Self {
            agent: reads(unverified),
            away: reads(false),
            dav: ureq::Agent::new_with_config(
                builder(unverified)
                    .timeout_global(Some(REQUEST_TIMEOUT))
                    .build(),
            ),
            base: format!("{scheme}://{hostport}"),
            host: hostport,
            auth: Arc::new(auth),
            pages: Default::default(),
            unsized_in: Default::default(),
        };
        // Signing in = one PROPFIND of the start folder (or the root).
        let start = if conn.start_path.trim().is_empty() {
            "/".to_string()
        } else {
            conn.start_path.trim().to_string()
        };
        if !user.is_empty() {
            if let Some(digest) = fs.digest_offered(&start, &user, password).await {
                fs.auth = Arc::new(digest);
            }
        }
        match fs.propfind(&start, 0).await {
            Ok(_) => {
                ps4upload_core::clog!(
                    Info,
                    "sources",
                    "remote webdav: signed in to {} ({scheme}, {})",
                    fs.host,
                    fs.auth.name()
                );
                Ok(fs)
            }
            // A certificate no authority vouches for, as a NAS's usually is: offer it for
            // acceptance. The usual trust is untouched when the server has a proper one.
            Err(RemoteError::Io(m)) if https && !unverified && is_certificate_error(&m) => {
                let shown = super::ftp_fs::certificate_fingerprint(&fs.host).await?;
                Err(RemoteError::HostKey {
                    fingerprint: shown,
                    changed: false,
                })
            }
            Err(e) => Err(e),
        }
    }

    fn file(&self, path: &str, size: u64, listed: Option<Self>) -> Arc<dyn RemoteFile> {
        Arc::new(WebdavFile {
            fs: Arc::new(WebdavInner {
                agent: self.agent.clone(),
                away: self.away.clone(),
                base: self.base.clone(),
                host: self.host.clone(),
                auth: Arc::clone(&self.auth),
            }),
            path: normal(path),
            size,
            listed,
        })
    }

    /// The size the server gives a file it was asked about by name.
    async fn size_of(&self, path: &str) -> Result<u64, RemoteError> {
        let item = self.item(path).await?;
        if item.is_dir {
            return Err(RemoteError::NotFound(format!("{path} is a folder")));
        }
        // Read as an empty file, it would be copied as one and count as done.
        item.size.ok_or_else(|| {
            RemoteError::Unsupported(format!(
                "the server does not say how big {path} is, so it can't be copied from here"
            ))
        })
    }

    fn url(&self, path: &str) -> String {
        format!("{}{}", self.base, encode_path(path))
    }

    /// PROPFIND `path` with `depth` 0 or 1, parsed.
    /// The connection's Digest form, when an unsigned request says the server offers it.
    async fn digest_offered(&self, path: &str, user: &str, password: &str) -> Option<Auth> {
        let agent = self.dav.clone();
        let url = self.url(path);
        let (user, password) = (user.to_string(), password.to_string());
        tokio::task::spawn_blocking(move || {
            let req = ureq::http::Request::builder()
                .method("PROPFIND")
                .uri(url.as_str())
                .header("Depth", "0")
                .header("User-Agent", "ps4upload")
                .body(())
                .ok()?;
            let resp = agent.run(req).ok()?;
            if resp.status().as_u16() != 401 {
                return None;
            }
            Auth::digest_from(&user, &password, challenges(&resp))
        })
        .await
        .ok()
        .flatten()
    }

    async fn propfind(&self, path: &str, depth: u8) -> Result<Vec<DavItem>, RemoteError> {
        let agent = self.dav.clone();
        let base = self.base.clone();
        let url = self.url(path);
        let auth = self.auth.clone();
        let host = self.host.clone();
        tokio::task::spawn_blocking(move || {
            let mut resp = run_dav(&agent, &base, &url, &host, &auth, |url| {
                let mut req = ureq::http::Request::builder()
                    .method("PROPFIND")
                    .uri(url)
                    .header("Depth", depth.to_string())
                    .header("Content-Type", "application/xml; charset=utf-8")
                    .header("User-Agent", "ps4upload");
                if let Some(a) = auth.header("PROPFIND", url) {
                    req = req.header("Authorization", a);
                }
                req.body(PROPFIND_BODY)
                    .map_err(|e| RemoteError::Io(format!("{host}: {e}")))
            })?;
            let status = resp.status().as_u16();
            match status {
                207 | 200 => {}
                401 | 403 => return Err(RemoteError::Auth(auth_reason(status))),
                404 => return Err(RemoteError::NotFound(format!("{url} not found"))),
                405 | 501 => {
                    return Err(RemoteError::Io(format!(
                        "{host} does not answer PROPFIND (HTTP {status}): not a WebDAV server, or the start folder is not its DAV root"
                    )))
                }
                _ => return Err(RemoteError::Io(format!("{host}: PROPFIND returned HTTP {status}"))),
            }
            let xml = resp
                .body_mut()
                .with_config()
                .limit(PROPFIND_MAX)
                .read_to_string()
                .map_err(|e| RemoteError::Io(format!("{host}: {e}")))?;
            // A listing cut off (an answer that doesn't say its length ends where the connection
            // does) or another page altogether read as a shorter folder, or an empty one.
            if element(&xml, "multistatus").is_none() {
                return Err(RemoteError::Io(format!(
                    "{host} did not send a whole WebDAV listing"
                )));
            }
            Ok(parse_multistatus(&xml))
        })
        .await
        .map_err(|e| RemoteError::Io(format!("{e}")))?
    }

    /// The entries directly under `path`, excluding `path` itself.
    async fn send(
        &self,
        method: &'static str,
        path: &str,
        headers: Vec<(&'static str, String)>,
    ) -> Result<u16, RemoteError> {
        let agent = self.dav.clone();
        let base = self.base.clone();
        let url = self.url(path);
        let auth = self.auth.clone();
        let host = self.host.clone();
        tokio::task::spawn_blocking(move || {
            let resp = run_dav(&agent, &base, &url, &host, &auth, |url| {
                let mut req = ureq::http::Request::builder()
                    .method(method)
                    .uri(url)
                    .header("User-Agent", "ps4upload");
                for (k, v) in &headers {
                    req = req.header(*k, v);
                }
                if let Some(a) = auth.header(method, url) {
                    req = req.header("Authorization", a);
                }
                req.body(())
                    .map_err(|e| RemoteError::Io(format!("{host}: {e}")))
            })?;
            match resp.status().as_u16() {
                s @ (401 | 403) => Err(RemoteError::Auth(auth_reason(s))),
                s => Ok(s),
            }
        })
        .await
        .map_err(|e| RemoteError::Io(format!("{e}")))?
    }

    /// What the server says of one path.
    async fn item(&self, path: &str) -> Result<DavItem, RemoteError> {
        let me = normal(path);
        self.propfind(path, 0)
            .await?
            .into_iter()
            .find(|i| normal(&i.path) == me)
            .ok_or_else(|| RemoteError::NotFound(format!("{path} not found")))
    }

    async fn entries(&self, path: &str) -> Result<Vec<Entry>, RemoteError> {
        let me = normal(path);
        let mut items = self.propfind(path, 1).await?;
        items.retain(|i| normal(&i.path) != me);
        {
            let mut folders = self.unsized_in.lock().unwrap_or_else(|e| e.into_inner());
            if items.iter().any(|i| !i.is_dir && i.size.is_none()) {
                folders.insert(me);
            } else {
                folders.remove(&me);
            }
        }
        let mut out: Vec<Entry> = items.iter().map(DavItem::entry).collect();
        out.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(out)
    }
}

/// A response's `WWW-Authenticate` values.
fn challenges<B>(resp: &ureq::http::Response<B>) -> impl Iterator<Item = &str> {
    resp.headers()
        .get_all("WWW-Authenticate")
        .iter()
        .filter_map(|v| v.to_str().ok())
}

/// Redirects one read follows at most.
const MAX_READ_REDIRECTS: usize = 5;

/// The scheme and host of an http(s) URL (the host in lower case, no port, no brackets). None
/// for anything else, and for one that names a user.
pub(crate) fn scheme_and_host(url: &str) -> Option<(&str, String)> {
    let (scheme, rest) = url.split_once("://")?;
    let scheme = match scheme {
        s if s.eq_ignore_ascii_case("http") => "http",
        s if s.eq_ignore_ascii_case("https") => "https",
        _ => return None,
    };
    let authority = &rest[..rest.find(['/', '?', '#']).unwrap_or(rest.len())];
    if authority.contains('@') {
        return None;
    }
    let host = match authority.strip_prefix('[') {
        Some(v6) => v6.split_once(']')?.0,
        None => authority.split(':').next().unwrap_or(""),
    };
    (!host.is_empty()).then(|| (scheme, host.to_ascii_lowercase()))
}

/// Whether `host` (lower case, no brackets) is a name on the internet: not this computer, not a
/// home-network name or address. A read may be sent to such a host by a server that keeps its
/// files elsewhere; it may never be sent to something only this computer's network can reach.
pub(crate) fn public_host(host: &str) -> bool {
    if let Ok(ip) = host.parse::<std::net::IpAddr>() {
        return match ip {
            std::net::IpAddr::V4(a) => {
                let o = a.octets();
                !(a.is_loopback()
                    || a.is_private()
                    || a.is_link_local()
                    || a.is_unspecified()
                    || a.is_broadcast()
                    || a.is_multicast()
                    || (o[0] == 100 && (64..128).contains(&o[1])))
            }
            std::net::IpAddr::V6(a) => {
                let first = a.segments()[0];
                !(a.is_loopback()
                    || a.is_unspecified()
                    || a.is_multicast()
                    || a.to_ipv4_mapped().is_some()
                    || first & 0xfe00 == 0xfc00
                    || first & 0xffc0 == 0xfe80)
            }
        };
    }
    const LOCAL: [&str; 6] = [
        ".local",
        ".lan",
        ".home",
        ".internal",
        ".localhost",
        ".arpa",
    ];
    host.contains('.') && !host.ends_with('.') && !LOCAL.iter().any(|end| host.ends_with(end))
}

/// Where a read's redirect to `to` leads, when it may be followed: a path on the server at
/// `base` (`https://nas:5006`), a full address with the same host name (its port may differ, as
/// a NAS that serves files from another port does), or another host on the internet (a server
/// that keeps its files elsewhere; the sign-in is never sent there). Never a step down from
/// https to http, and never an address only this computer's own network reaches. None otherwise.
fn redirect_target(base: &str, to: &str) -> Option<String> {
    let to = to.trim();
    if to.starts_with('/') && !to.starts_with("//") {
        return Some(format!("{base}{to}"));
    }
    let (ours, host) = scheme_and_host(base)?;
    let (theirs, their_host) = scheme_and_host(to)?;
    ((host == their_host || public_host(&their_host)) && !(ours == "https" && theirs == "http"))
        .then(|| to.to_string())
}

/// A redirect to `to` as an address on the server at `base`, when it stays there. A server leaves
/// its scheme's own port out of the addresses it writes (`http://nas/x` for `http://nas:80`).
fn on_same_server(base: &str, to: &str) -> Option<String> {
    if to.starts_with('/') && !to.starts_with("//") {
        return Some(format!("{base}{to}"));
    }
    let origin = |url: &str| {
        let (scheme, rest) = url.split_once("://")?;
        let end = rest.find('/').unwrap_or(rest.len());
        let (scheme, host) = (
            scheme.to_ascii_lowercase(),
            rest[..end].to_ascii_lowercase(),
        );
        let own_port = if scheme == "https" { ":443" } else { ":80" };
        let host = host.strip_suffix(own_port).unwrap_or(&host).to_string();
        Some(((scheme, host), rest[end..].to_string()))
    };
    let ((ours, _), (theirs, path)) = (origin(base)?, origin(to)?);
    (ours == theirs && path.starts_with('/')).then(|| format!("{base}{path}"))
}

/// The server a redirect's address names, for a text: the rest of it can hold a sign-in.
fn server_named(to: &str) -> String {
    scheme_and_host(to.trim()).map_or_else(
        || "an address that can't be read".to_string(),
        |(scheme, host)| format!("{scheme}://{host}"),
    )
}

/// Sends `make(url)`, and once more to where a redirect points when that is on the same
/// server. ureq's own redirects drop the Authorization header, and Apache (behind many NAS
/// WebDAV shares) redirects a folder's URL without its trailing slash to the one with it.
fn run_dav<B: ureq::AsSendBody>(
    agent: &ureq::Agent,
    base: &str,
    url: &str,
    host: &str,
    auth: &Auth,
    make: impl Fn(&str) -> Result<ureq::http::Request<B>, RemoteError>,
) -> Result<ureq::http::Response<ureq::Body>, RemoteError> {
    let mut resp = agent.run(make(url)?).map_err(|e| map_err(host, e))?;
    if resp.status().as_u16() == 401 && auth.renew(challenges(&resp)) {
        resp = agent.run(make(url)?).map_err(|e| map_err(host, e))?;
    }
    if resp.status().is_success() {
        auth.accepted();
    }
    if !matches!(resp.status().as_u16(), 301 | 302 | 307 | 308) {
        return Ok(resp);
    }
    let to = resp
        .headers()
        .get("Location")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let Some(next) = on_same_server(base, to) else {
        return Err(RemoteError::Io(format!(
            "{host} redirected to another server ({})",
            server_named(to)
        )));
    };
    agent.run(make(&next)?).map_err(|e| map_err(host, e))
}

const PROPFIND_BODY: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<D:propfind xmlns:D="DAV:"><D:prop><D:resourcetype/><D:getcontentlength/><D:getlastmodified/></D:prop></D:propfind>"#;

/// Whether a failed request's words say the server's certificate wasn't trusted.
fn is_certificate_error(message: &str) -> bool {
    let m = message.to_ascii_lowercase();
    m.contains("certificate") || m.contains("unknownissuer") || m.contains("unknown issuer")
}

/// Pieces queued between a WebDAV writer and its PUT.
fn auth_reason(status: u16) -> String {
    if status == 403 {
        "the server refused this user (HTTP 403)".into()
    } else {
        "the server rejected the user and password (HTTP 401). Basic and Digest authentication are supported".into()
    }
}

fn map_err(host: &str, e: ureq::Error) -> RemoteError {
    let s = e.to_string();
    let l = s.to_ascii_lowercase();
    if l.contains("certificate") || l.contains("tls") || l.contains("handshake") {
        RemoteError::Io(format!("{host}: {s}"))
    } else if l.contains("timed out") || l.contains("timeout") {
        RemoteError::Unreachable(format!("{host}: timed out"))
    } else if l.contains("connect")
        || l.contains("refused")
        || l.contains("resolve")
        || l.contains("dns")
        || l.contains("unreachable")
    {
        RemoteError::Unreachable(format!("{host}: {s}"))
    } else {
        RemoteError::Io(format!("{host}: {s}"))
    }
}

/// `/a b/c` → `/a%20b/c`: path characters that are not safe in a URL are percent-encoded.
pub(crate) fn encode_path(path: &str) -> String {
    let p = if path.starts_with('/') {
        path.to_string()
    } else {
        format!("/{path}")
    };
    let mut out = String::with_capacity(p.len() + 8);
    for b in p.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

pub(crate) fn decode_percent(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            // `get` rather than a slice: a literal `%` followed by a multibyte character
            // would otherwise cut inside the character and panic.
            if let Some(v) = s
                .get(i + 1..i + 3)
                .and_then(|h| u8::from_str_radix(h, 16).ok())
            {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A path with one leading slash and no trailing slash ("" for the root).
pub(crate) fn normal(p: &str) -> String {
    let t = p.trim().trim_end_matches('/');
    if t.is_empty() {
        String::new()
    } else if t.starts_with('/') {
        t.to_string()
    } else {
        format!("/{t}")
    }
}

/// One `<response>` of a multistatus body.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct DavItem {
    /// Decoded, normalised server path.
    pub path: String,
    pub is_dir: bool,
    /// `None` for a file whose size the server leaves out, or gives as no number.
    pub size: Option<u64>,
    pub mtime: Option<i64>,
}

impl DavItem {
    fn entry(&self) -> Entry {
        Entry {
            name: self.path.rsplit('/').next().unwrap_or("").to_string(),
            is_dir: self.is_dir,
            size: if self.is_dir {
                0
            } else {
                self.size.unwrap_or(0)
            },
            mtime: self.mtime,
        }
    }
}

/// The text between `<[prefix:]name ...>` and `</[prefix:]name>`, prefix-agnostic. An
/// empty element (`<D:collection/>`) yields `Some("")`.
fn element<'a>(xml: &'a str, name: &str) -> Option<(&'a str, &'a str)> {
    let (body, after) = element_at(&xml.to_ascii_lowercase(), &name.to_ascii_lowercase())?;
    Some((&xml[body], &xml[after..]))
}

/// [`element`] on text already in lower case (`name` too): where the body is, and where the text
/// after the element starts. ASCII lower-casing keeps every byte offset, so the offsets hold for
/// the original text. A caller that looks for one element after another lower-cases once.
fn element_at(lower: &str, name: &str) -> Option<(std::ops::Range<usize>, usize)> {
    let mut from = 0;
    while let Some(lt) = lower[from..].find('<') {
        let start = from + lt;
        let rest = &lower[start + 1..];
        // Skip closing tags, comments and processing instructions.
        if rest.starts_with('/') || rest.starts_with('!') || rest.starts_with('?') {
            from = start + 1;
            continue;
        }
        let tag_end = rest
            .find(|c: char| c == '>' || c.is_whitespace() || c == '/')
            .unwrap_or(rest.len());
        let tag = &rest[..tag_end];
        let local = tag.rsplit(':').next().unwrap_or(tag);
        if local == name {
            let gt = rest.find('>')?;
            let self_closing = rest[..gt].ends_with('/');
            let body_start = start + 1 + gt + 1;
            if self_closing {
                return Some((body_start..body_start, body_start));
            }
            // The matching close tag: the first `</…name>` after the body (no nesting of
            // same-named elements in a PROPFIND body).
            let close = find_close(&lower[body_start..], name)?;
            let body_end = body_start + close;
            let after = lower[body_end..].find('>').map(|g| body_end + g + 1)?;
            return Some((body_start..body_end, after));
        }
        from = start + 1;
    }
    None
}

fn find_close(lower: &str, name: &str) -> Option<usize> {
    let mut from = 0;
    while let Some(lt) = lower[from..].find("</") {
        let at = from + lt;
        let rest = &lower[at + 2..];
        let end = rest.find('>').unwrap_or(rest.len());
        let tag = rest[..end].trim();
        if tag.rsplit(':').next().unwrap_or(tag) == name {
            return Some(at);
        }
        from = at + 2;
    }
    None
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
}

/// Every `<response>` in a 207 body. Tolerant of any namespace prefix and of servers that
/// put an absolute URL in `href`.
pub(crate) fn parse_multistatus(xml: &str) -> Vec<DavItem> {
    let mut out = Vec::new();
    // Lower-cased once: doing it again for what was left after each response made a big
    // folder's listing take time with the square of its size (minutes for 50,000 files).
    let lower = xml.to_ascii_lowercase();
    let mut at = 0;
    while let Some((body, after)) = element_at(&lower[at..], "response") {
        let body = &xml[at + body.start..at + body.end];
        at += after;
        let Some((href, _)) = element(body, "href") else {
            continue;
        };
        let href = unescape(href.trim());
        // `http://host/a/b` → `/a/b`; `/a/b` stays.
        let path_part = match href.find("://") {
            Some(i) => href[i + 3..]
                .find('/')
                .map(|j| &href[i + 3 + j..])
                .unwrap_or("/"),
            None => href.as_str(),
        };
        let path = normal(&decode_percent(path_part));
        let is_dir = element(body, "resourcetype")
            .map(|(rt, _)| element(rt, "collection").is_some())
            .unwrap_or(false)
            || href.ends_with('/');
        let size =
            element(body, "getcontentlength").and_then(|(s, _)| s.trim().parse::<u64>().ok());
        let mtime = element(body, "getlastmodified").and_then(|(s, _)| parse_http_date(s.trim()));
        out.push(DavItem {
            path,
            is_dir,
            size,
            mtime,
        });
    }
    out
}

/// `Sat, 11 Oct 2026 09:00:00 GMT` → Unix seconds. Only the RFC 1123 form servers send.
pub(crate) fn parse_http_date(s: &str) -> Option<i64> {
    let parts: Vec<&str> = s.split_whitespace().collect();
    if parts.len() < 5 {
        return None;
    }
    let (day, mon, year, hms) = (parts[1], parts[2], parts[3], parts[4]);
    let day: i64 = day.parse().ok()?;
    let year: i64 = year.parse().ok()?;
    let month = [
        "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
    ]
    .iter()
    .position(|m| m.eq_ignore_ascii_case(mon))? as i64
        + 1;
    let mut t = hms.split(':');
    let h: i64 = t.next()?.parse().ok()?;
    let m: i64 = t.next()?.parse().ok()?;
    let sec: i64 = t.next()?.parse().ok()?;
    // Days from civil (Howard Hinnant), proleptic Gregorian.
    let (y, mo) = if month <= 2 {
        (year - 1, month + 9)
    } else {
        (year, month - 3)
    };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * mo + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 86_400 + h * 3600 + m * 60 + sec)
}

struct WebdavFile {
    fs: Arc<WebdavInner>,
    path: String,
    size: u64,
    /// Set when `size` is the folder listing's. The answer to a read says how long the file is; this
    /// asks, for a server whose answer does not.
    listed: Option<WebdavFs>,
}

/// What a file handle needs from the session (cloned out so handles outlive the listing).
struct WebdavInner {
    agent: ureq::Agent,
    away: ureq::Agent,
    base: String,
    host: String,
    auth: Arc<Auth>,
}

/// Whether a 206's `Content-Range` (when it has one) starts where the read asked. A server or a
/// proxy that answers another range sent bytes that were copied as if they came from `offset`:
/// a package or a copied file with the wrong bytes in it, reported done.
fn partial_answers(
    content_range: Option<&str>,
    offset: u64,
    host: &str,
) -> Result<(), RemoteError> {
    let Some(value) = content_range else {
        return Ok(());
    };
    match parse_content_range(value) {
        Some((start, _)) if start == offset => Ok(()),
        Some((start, _)) => Err(RemoteError::Io(format!(
            "{host}: asked for bytes from {offset}, the server answered from {start}"
        ))),
        None => Err(RemoteError::Io(format!(
            "{host}: a partial answer with an unreadable Content-Range ({value:?})"
        ))),
    }
}

#[async_trait::async_trait]
impl RemoteFile for WebdavFile {
    fn size(&self) -> u64 {
        self.size
    }

    async fn read_at(&self, offset: u64, len: u64) -> Result<Vec<u8>, RemoteError> {
        if offset >= self.size || len == 0 {
            return Ok(Vec::new());
        }
        let len = len.min(self.size - offset);
        let end = offset + len - 1;
        let inner = Arc::clone(&self.fs);
        let url = format!("{}{}", inner.base, encode_path(&self.path));
        let (bytes, whole) = tokio::task::spawn_blocking(move || {
            LEFT_HOME.set(false);
            let own = scheme_and_host(&inner.base).map(|(_, host)| host);
            let send = |url: &str, signed: bool| {
                let same = scheme_and_host(url).map(|(_, host)| host) == own;
                let mut req = if same { &inner.agent } else { &inner.away }
                    .get(url)
                    .header("User-Agent", "ps4upload")
                    .header("Range", format!("bytes={offset}-{end}"));
                if let Some(a) = signed.then(|| inner.auth.header("GET", url)).flatten() {
                    req = req.header("Authorization", a);
                }
                req.call().map_err(|e| map_err(&inner.host, e))
            };
            let mut resp = send(&url, true)?;
            if resp.status().as_u16() == 401 && inner.auth.renew(challenges(&resp)) {
                resp = send(&url, true)?;
            }
            // A redirect is followed here, not by the HTTP library: on this server, or to a
            // host on the internet without the sign-in. A server could otherwise send the read
            // to any address this computer's own network reaches, and what that answered would
            // be copied as the file. Where a name really leads is held to [`RedirectGuard`].
            let mut hops = 0;
            while matches!(resp.status().as_u16(), 301 | 302 | 303 | 307 | 308) {
                let to = resp
                    .headers()
                    .get("Location")
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("")
                    .to_string();
                hops += 1;
                let next = (hops <= MAX_READ_REDIRECTS)
                    .then(|| redirect_target(&inner.base, &to))
                    .flatten()
                    .ok_or_else(|| {
                        RemoteError::Io(format!(
                            "{} sent this read to an address that is not followed ({}): one on \
                             this computer or its own network, a step down from https, or too \
                             many in a row. Use the address the files are really served from \
                             for this source",
                            inner.host,
                            server_named(&to)
                        ))
                    })?;
                // The sign-in goes only to the address the user saved (same scheme and port).
                let same_origin = next.starts_with(&format!("{}/", inner.base));
                resp = send(&next, same_origin)?;
            }
            // Of a packed answer they would be the packed file's.
            let plain = !resp.headers().contains_key("content-encoding");
            let whole = match resp.status().as_u16() {
                206 => {
                    let range = resp
                        .headers()
                        .get("content-range")
                        .and_then(|v| v.to_str().ok());
                    partial_answers(range, offset, &inner.host)?;
                    range
                        .and_then(parse_content_range)
                        .and_then(|(_, total)| total)
                }
                // The server ignored the range: usable only from the start, and only up to len.
                200 if offset == 0 => resp.body().content_length(),
                200 => {
                    return Err(RemoteError::Io(format!(
                        "{} does not support ranged reads (HTTP 200 for a Range request)",
                        inner.host
                    )))
                }
                401 | 403 => return Err(RemoteError::Auth(auth_reason(resp.status().as_u16()))),
                404 => return Err(RemoteError::NotFound(format!("{url} not found"))),
                s => {
                    return Err(RemoteError::Io(format!(
                        "{}: GET returned HTTP {s}",
                        inner.host
                    )))
                }
            };
            // Read exactly the bytes asked for; a 200 body (whole file) is cut at `len`.
            use std::io::Read;
            let mut buf = Vec::with_capacity(len as usize);
            resp.body_mut()
                .as_reader()
                .take(len)
                .read_to_end(&mut buf)
                .map_err(|e| RemoteError::Io(format!("{}: {e}", inner.host)))?;
            Ok((buf, whole.filter(|_| plain)))
        })
        .await
        .map_err(|e| RemoteError::Io(format!("{e}")))??;
        if let Some(fs) = &self.listed {
            let now = match whole {
                Some(n) => n,
                None => fs.size_of(&self.path).await?,
            };
            if now != self.size {
                return Err(super::not_as_listed(&self.path, now, self.size));
            }
        }
        Ok(bytes)
    }
}

#[async_trait::async_trait]
impl RemoteFs for WebdavFs {
    async fn list(&self, path: &str, cursor: Option<String>) -> Result<Page, RemoteError> {
        self.pages.page(path, cursor, || self.entries(path)).await
    }

    fn unread_in(&self, path: &str, below: bool) -> Option<String> {
        let top = normal(path);
        let folders = self.unsized_in.lock().unwrap_or_else(|e| e.into_inner());
        let found = folders.iter().find(|f| {
            f.strip_prefix(top.as_str())
                .is_some_and(|rest| rest.is_empty() || (below && rest.starts_with('/')))
        });
        found.map(|f| if f.is_empty() { "/".into() } else { f.clone() })
    }

    fn forget_unread(&self, path: &str) {
        let top = normal(path);
        let mut folders = self.unsized_in.lock().unwrap_or_else(|e| e.into_inner());
        folders.retain(|f| {
            !f.strip_prefix(top.as_str())
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        });
    }

    async fn stat(&self, path: &str) -> Result<Entry, RemoteError> {
        let me = normal(path);
        let item = self.item(path).await?;
        Ok(Entry {
            name: if me.is_empty() {
                String::new()
            } else {
                item.entry().name
            },
            ..item.entry()
        })
    }

    async fn open(&self, path: &str) -> Result<Arc<dyn RemoteFile>, RemoteError> {
        Ok(self.file(path, self.size_of(path).await?, None))
    }

    async fn open_listed(&self, path: &str, size: u64) -> Result<Arc<dyn RemoteFile>, RemoteError> {
        let ask = Self {
            agent: self.agent.clone(),
            away: self.away.clone(),
            dav: self.dav.clone(),
            base: self.base.clone(),
            host: self.host.clone(),
            auth: Arc::clone(&self.auth),
            pages: Default::default(),
            unsized_in: Default::default(),
        };
        Ok(self.file(path, size, Some(ask)))
    }

    async fn walk_until(
        &self,
        path: &str,
        limit: usize,
        cancel: &std::sync::atomic::AtomicBool,
    ) -> Result<Vec<(String, Entry)>, RemoteError> {
        let mut out = Vec::new();
        let mut stack = vec![String::new()];
        let mut bounds = super::WalkBounds::default();
        while let Some(rel) = stack.pop() {
            if cancel.load(std::sync::atomic::Ordering::Relaxed) {
                return Err(super::walk_cancelled());
            }
            bounds.enter(&rel)?;
            let dir = if rel.is_empty() {
                path.to_string()
            } else {
                format!("{}/{rel}", path.trim_end_matches('/'))
            };
            for e in self.entries(&dir).await? {
                let child = if rel.is_empty() {
                    e.name.clone()
                } else {
                    format!("{rel}/{}", e.name)
                };
                if e.is_dir {
                    stack.push(child);
                } else {
                    out.push((child, e));
                    if out.len() >= limit {
                        return Ok(out);
                    }
                }
            }
        }
        Ok(out)
    }

    /// MOVE with `Overwrite: F`: the server itself refuses to replace (412).
    async fn rename(&self, from: &str, to: &str) -> Result<(), RemoteError> {
        let dest = self.url(&normal(to));
        let headers = vec![("Destination", dest), ("Overwrite", "F".to_string())];
        match self.send("MOVE", &normal(from), headers).await? {
            200 | 201 | 204 => Ok(()),
            412 => Err(RemoteError::Exists(format!("{to} already exists"))),
            404 => Err(RemoteError::NotFound(format!("{from} not found"))),
            409 => Err(RemoteError::NotFound(format!("no folder for {to}"))),
            s => Err(RemoteError::Io(format!(
                "{}: MOVE {from} returned HTTP {s}",
                self.host
            ))),
        }
    }

    /// MKCOL; 405 (something is there already) is fine when it is a folder.
    async fn create_dir(&self, path: &str) -> Result<(), RemoteError> {
        let dir = format!("{}/", normal(path).trim_end_matches('/'));
        match self.send("MKCOL", &dir, Vec::new()).await? {
            200 | 201 | 204 => Ok(()),
            405 | 301 => match self.stat(path).await {
                Ok(st) if st.is_dir => Ok(()),
                _ => Err(RemoteError::Exists(format!("{path} is a file"))),
            },
            409 => Err(RemoteError::NotFound(format!("no folder for {path}"))),
            s => Err(RemoteError::Io(format!(
                "{}: MKCOL {path} returned HTTP {s}",
                self.host
            ))),
        }
    }

    async fn put_bytes(&self, path: &str, data: &[u8]) -> Result<(), RemoteError> {
        let agent = self.dav.clone();
        let base = self.base.clone();
        let url = self.url(&normal(path));
        let auth = self.auth.clone();
        let host = self.host.clone();
        let data = data.to_vec();
        let shown = path.to_string();
        tokio::task::spawn_blocking(move || {
            let resp = run_dav(&agent, &base, &url, &host, &auth, |url| {
                let mut req = ureq::http::Request::builder()
                    .method("PUT")
                    .uri(url)
                    .header("Content-Type", "application/octet-stream")
                    .header("User-Agent", "ps4upload");
                if let Some(a) = auth.header("PUT", url) {
                    req = req.header("Authorization", a);
                }
                req.body(data.clone())
                    .map_err(|e| RemoteError::Io(format!("{host}: {e}")))
            })?;
            match resp.status().as_u16() {
                200 | 201 | 204 => Ok(()),
                s @ (401 | 403) => Err(RemoteError::Auth(auth_reason(s))),
                409 => Err(RemoteError::NotFound(format!("no folder for {shown}"))),
                507 => Err(RemoteError::Io(format!("{host}: the server is full"))),
                s => Err(RemoteError::Io(format!(
                    "{host}: PUT {shown} returned HTTP {s}"
                ))),
            }
        })
        .await
        .map_err(|e| RemoteError::Io(format!("{e}")))?
    }

    async fn put_file(&self, path: &str, local: &std::path::Path) -> Result<u64, RemoteError> {
        let agent = self.dav.clone();
        let base = self.base.clone();
        let url = self.url(&normal(path));
        let auth = self.auth.clone();
        let host = self.host.clone();
        let local = local.to_path_buf();
        let shown = path.to_string();
        tokio::task::spawn_blocking(move || {
            let len = std::cell::Cell::new(0u64);
            let resp = run_dav(&agent, &base, &url, &host, &auth, |url| {
                // Opened for each try (a sign-in asked for again, a redirect): the body is read
                // from the disk as it goes out, with its length said first.
                let file =
                    std::fs::File::open(&local).map_err(|e| super::local_read_error(&local, &e))?;
                let size = file
                    .metadata()
                    .map_err(|e| super::local_read_error(&local, &e))?
                    .len();
                len.set(size);
                let mut req = ureq::http::Request::builder()
                    .method("PUT")
                    .uri(url)
                    .header("Content-Type", "application/octet-stream")
                    .header("Content-Length", size)
                    .header("User-Agent", "ps4upload");
                if let Some(a) = auth.header("PUT", url) {
                    req = req.header("Authorization", a);
                }
                let req = req
                    .body(file)
                    .map_err(|e| RemoteError::Io(format!("{host}: {e}")))?;
                // The agent's limit is for one short request (120 s for all of it): a save image
                // of a gigabyte takes longer than that on Wi-Fi, and was cut off every time.
                // Here the file's size sets the limit, as for FTP and SFTP, and what can hang
                // is bounded on its own: the connection, each write, the wait for the answer.
                Ok(agent
                    .configure_request(req)
                    .timeout_global(None)
                    .timeout_connect(Some(CONNECT_TIMEOUT))
                    .timeout_per_write(Some(REQUEST_TIMEOUT))
                    .timeout_send_body(Some(super::write_limit(size)))
                    .timeout_recv_response(Some(REQUEST_TIMEOUT))
                    .build())
            })?;
            match resp.status().as_u16() {
                200 | 201 | 204 => Ok(len.get()),
                s @ (401 | 403) => Err(RemoteError::Auth(auth_reason(s))),
                409 => Err(RemoteError::NotFound(format!("no folder for {shown}"))),
                507 => Err(RemoteError::Io(format!("{host}: the server is full"))),
                s => Err(RemoteError::Io(format!(
                    "{host}: PUT {shown} returned HTTP {s}"
                ))),
            }
        })
        .await
        .map_err(|e| RemoteError::Io(format!("{e}")))?
    }

    async fn remove_file(&self, path: &str) -> Result<(), RemoteError> {
        match self.send("DELETE", &normal(path), Vec::new()).await? {
            200 | 202 | 204 => Ok(()),
            404 => Err(RemoteError::NotFound(format!("{path} not found"))),
            s => Err(RemoteError::Io(format!(
                "{}: DELETE {path} returned HTTP {s}",
                self.host
            ))),
        }
    }
}

#[cfg(test)]
mod typed_host_tests {
    use super::*;

    fn typed(host: &str, port: Option<u16>, path: &str, https: Option<bool>) -> TypedHost {
        TypedHost {
            host: host.into(),
            port,
            path: path.into(),
            https,
        }
    }

    #[test]
    fn a_typed_port_scheme_and_path_come_out_of_the_server_field() {
        assert_eq!(parse_host(" nas "), typed("nas", None, "", None));
        assert_eq!(parse_host("nas:5006"), typed("nas", Some(5006), "", None));
        assert_eq!(
            parse_host("https://nas:5006/remote.php/dav/"),
            typed("nas", Some(5006), "/remote.php/dav", Some(true))
        );
        assert_eq!(
            parse_host("HTTP://me:pw@nas/dav"),
            typed("nas", None, "/dav", Some(false))
        );
        assert_eq!(
            parse_host("192.168.1.10:8080"),
            typed("192.168.1.10", Some(8080), "", None)
        );
    }

    #[test]
    fn ipv6_addresses_keep_their_colons() {
        assert_eq!(parse_host("fe80::1"), typed("fe80::1", None, "", None));
        assert_eq!(parse_host("[fe80::1]"), typed("[fe80::1]", None, "", None));
        assert_eq!(
            parse_host("https://[fe80::1]:5006/dav"),
            typed("[fe80::1]", Some(5006), "/dav", Some(true))
        );
    }

    #[test]
    fn a_name_in_chinese_does_not_panic() {
        assert_eq!(parse_host("群晖:5006"), typed("群晖", Some(5006), "", None));
    }

    #[test]
    fn a_read_has_no_limit_on_the_whole_request() {
        let config = read_limits(ureq::Agent::config_builder()).build();
        assert_eq!(config.timeouts().global, None);
        assert_eq!(config.timeouts().recv_body, None);
        assert_eq!(config.timeout_per_read(), Some(REQUEST_TIMEOUT));
        assert_eq!(config.timeouts().recv_response, Some(REQUEST_TIMEOUT));
        assert_eq!(config.timeouts().connect, Some(CONNECT_TIMEOUT));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 206 for another range than the one asked is refused, not copied as if it were it.
    /// Apache on port 80 sends a folder without its last slash to itself, without the port: taken for
    /// another server.
    #[test]
    fn a_redirect_that_only_leaves_the_port_out_stays_here() {
        let at = |base, to| on_same_server(base, to);
        let ok = Some("http://nas:80/a/".to_string());
        assert_eq!(at("http://nas:80", "http://nas/a/"), ok);
        assert_eq!(at("http://nas:80", "http://NAS:80/a/"), ok);
        assert_eq!(at("http://nas:80", "/a/"), ok);
        assert_eq!(
            at("https://nas:443", "https://nas/a/?b=1").as_deref(),
            Some("https://nas:443/a/?b=1")
        );
        for (base, to) in [
            ("http://nas:8080", "http://nas/a/"),
            ("http://nas:80", "http://nas:8080/a/"),
            ("https://nas:443", "http://nas/a/"),
            ("http://nas:80", "https://nas/a/"),
            ("http://nas:80", "http://nas.example/a/"),
            ("http://nas:80", "http://nas@evil.example/a/"),
            ("http://nas:80", "//evil.example/a/"),
            ("http://nas:80", "http://nas"),
            ("http://nas:80", ""),
        ] {
            assert_eq!(at(base, to), None, "{base} {to}");
        }
    }

    #[test]
    fn a_partial_answer_from_another_offset_is_refused() {
        assert!(partial_answers(Some("bytes 100-199/1000"), 100, "nas").is_ok());
        assert!(partial_answers(Some("bytes 100-199/*"), 100, "nas").is_ok());
        // No Content-Range: taken as asked, as the package fetcher does.
        assert!(partial_answers(None, 100, "nas").is_ok());
        let e = partial_answers(Some("bytes 0-99/1000"), 100, "nas").unwrap_err();
        assert!(e.to_string().contains("answered from 0"), "{e}");
        assert!(partial_answers(Some("pages 1-2"), 100, "nas").is_err());
    }

    /// A NAS locks out whoever sends a wrong password too often. One that gives a new nonce with
    /// every answer got it twice.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_wrong_password_is_sent_once() {
        use std::io::{Read, Write};
        for scheme in ["Basic realm=\"r\"", "Digest realm=\"r\", qop=\"auth\""] {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let port = listener.local_addr().unwrap().port();
            let signed = Arc::new(std::sync::atomic::AtomicUsize::new(0));
            let count = Arc::clone(&signed);
            std::thread::spawn(move || {
                for (n, s) in listener.incoming().enumerate() {
                    let mut s = s.unwrap();
                    let mut got = Vec::new();
                    let mut piece = [0u8; 4096];
                    while !got.windows(4).any(|w| w == b"\r\n\r\n") {
                        match s.read(&mut piece) {
                            Ok(read) if read > 0 => got.extend_from_slice(&piece[..read]),
                            _ => break,
                        }
                    }
                    let head = String::from_utf8_lossy(&got).to_ascii_lowercase();
                    if head.contains("authorization:") {
                        count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    }
                    let _ = write!(
                        s,
                        "HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: {scheme}, nonce=\"n{n}\"\r\n\
                         Content-Length: 0\r\nConnection: close\r\n\r\n"
                    );
                    // Closed with the request's body unread, the connection is reset, and the answer
                    // can be lost with it.
                    let _ = s.shutdown(std::net::Shutdown::Write);
                    while matches!(s.read(&mut piece), Ok(n) if n > 0) {}
                }
            });
            let mut conn = crate::sources::store::conn("t", Protocol::Webdav);
            (conn.host, conn.port) = ("127.0.0.1".into(), port);
            let wrong = Secret::Password {
                password: "wrong".into(),
            };
            let e = WebdavFs::connect(&conn, &wrong).await.err();
            assert!(matches!(e, Some(RemoteError::Auth(_))), "{scheme}: {e:?}");
            let sent = signed.load(std::sync::atomic::Ordering::SeqCst);
            assert_eq!(sent, 1, "{scheme}");
        }
    }

    #[test]
    fn an_untrusted_certificate_is_told_from_other_failures() {
        assert!(is_certificate_error(
            "nas:5006: invalid peer certificate: UnknownIssuer"
        ));
        assert!(is_certificate_error("nas: certificate expired"));
        assert!(!is_certificate_error("nas: connection refused"));
    }

    const NEXTCLOUD: &str = r#"<?xml version="1.0"?>
<d:multistatus xmlns:d="DAV:" xmlns:s="http://sabredav.org/ns" xmlns:oc="http://owncloud.org/ns">
 <d:response>
  <d:href>/remote.php/dav/files/me/games/</d:href>
  <d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype><d:getlastmodified>Sat, 11 Oct 2026 09:00:00 GMT</d:getlastmodified></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat>
  <d:propstat><d:prop><d:getcontentlength/></d:prop><d:status>HTTP/1.1 404 Not Found</d:status></d:propstat>
 </d:response>
 <d:response>
  <d:href>/remote.php/dav/files/me/games/Jak%20X/</d:href>
  <d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat>
 </d:response>
 <d:response>
  <d:href>http://nas/remote.php/dav/files/me/games/game%20&amp;%20more.pkg</d:href>
  <d:propstat><d:prop><d:resourcetype/><d:getcontentlength>12345</d:getcontentlength><d:getlastmodified>Thu, 01 Jan 1970 00:00:10 GMT</d:getlastmodified></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat>
 </d:response>
</d:multistatus>"#;

    /// 20,000 files in one folder: the text left after each response was lower-cased again,
    /// about 40 GB of copying for this 4 MB answer.
    #[test]
    fn a_big_listing_is_read_in_time_with_its_size_not_its_square() {
        let mut xml = String::from("<D:multistatus xmlns:D=\"DAV:\">");
        for i in 0..20_000 {
            xml.push_str(&format!(
                "<D:response><D:href>/dav/Folder/File%20{i:05}.BIN</D:href><D:propstat><D:prop>\
                 <D:getcontentlength>{i}</D:getcontentlength><D:resourcetype/>\
                 <D:getlastmodified>Sat, 11 Oct 2026 09:00:00 GMT</D:getlastmodified>\
                 </D:prop><D:status>HTTP/1.1 200 OK</D:status></D:propstat></D:response>"
            ));
        }
        xml.push_str("</D:multistatus>");
        let started = std::time::Instant::now();
        let items = parse_multistatus(&xml);
        let took = started.elapsed();
        assert_eq!(items.len(), 20_000);
        // Case and bytes are the original's, not the lower-cased copy's.
        assert_eq!(items[7].path, "/dav/Folder/File 00007.BIN");
        assert_eq!(items[19_999].size, Some(19_999));
        assert!(!items[0].is_dir && items[0].mtime.is_some());
        assert!(took < std::time::Duration::from_secs(10), "took {took:?}");
    }

    #[test]
    fn parses_a_nextcloud_listing_with_any_prefix_and_absolute_hrefs() {
        let items = parse_multistatus(NEXTCLOUD);
        assert_eq!(items.len(), 3);
        assert_eq!(items[0].path, "/remote.php/dav/files/me/games");
        assert!(items[0].is_dir);
        assert_eq!(
            items[0].mtime,
            parse_http_date("Sat, 11 Oct 2026 09:00:00 GMT")
        );
        assert_eq!(items[1].path, "/remote.php/dav/files/me/games/Jak X");
        assert!(items[1].is_dir);
        assert_eq!(
            items[2].path,
            "/remote.php/dav/files/me/games/game & more.pkg"
        );
        assert!(!items[2].is_dir);
        assert_eq!(items[2].size, Some(12345));
        assert_eq!(items[2].mtime, Some(10));
        // No prefix at all, uppercase tags, and a self-closing resourcetype.
        let plain = r#"<multistatus xmlns="DAV:"><RESPONSE><HREF>/x/y.bin</HREF><propstat><prop><RESOURCETYPE/><getcontentlength>7</getcontentlength></prop></propstat></RESPONSE></multistatus>"#;
        let p = parse_multistatus(plain);
        assert_eq!(p[0].path, "/x/y.bin");
        assert!(!p[0].is_dir);
        assert_eq!(p[0].size, Some(7));
        // No size, or one that is no number, is not a size of 0.
        let none = r#"<multistatus><response><href>/x/a</href></response><response><href>/x/b</href><getcontentlength>-1</getcontentlength></response></multistatus>"#;
        assert!(parse_multistatus(none).iter().all(|i| i.size.is_none()));
    }

    #[test]
    fn http_dates_become_unix_seconds() {
        assert_eq!(parse_http_date("Thu, 01 Jan 1970 00:00:00 GMT"), Some(0));
        assert_eq!(
            parse_http_date("Sat, 11 Oct 2026 09:00:00 GMT"),
            Some(1_791_709_200)
        );
        assert_eq!(parse_http_date("nonsense"), None);
    }

    #[test]
    fn paths_round_trip_through_the_url() {
        assert_eq!(
            encode_path("/games/Jak X/a&b.pkg"),
            "/games/Jak%20X/a%26b.pkg"
        );
        assert_eq!(
            decode_percent("/games/Jak%20X/a%26b.pkg"),
            "/games/Jak X/a&b.pkg"
        );
        assert_eq!(decode_percent("100%"), "100%");
        assert_eq!(normal("games/"), "/games");
        assert_eq!(normal("/"), "");
    }

    /// A loopback server that speaks just enough WebDAV: PROPFIND of `/d/` lists two files,
    /// GET honours Range. Proves the request shape and the read path end to end.
    #[tokio::test]
    async fn lists_and_reads_from_a_loopback_server() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let data: Vec<u8> = (0..1000u32).map(|i| (i % 251) as u8).collect();
        let served = data.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut s = stream.unwrap();
                let mut buf = vec![0u8; 8192];
                let mut got = 0;
                let (head_len, body_len) = loop {
                    let n = s.read(&mut buf[got..]).unwrap();
                    if n == 0 {
                        break (got, 0);
                    }
                    got += n;
                    let text = String::from_utf8_lossy(&buf[..got]).to_ascii_lowercase();
                    if let Some(i) = text.find("\r\n\r\n") {
                        let cl = text
                            .lines()
                            .find_map(|l| l.strip_prefix("content-length: "))
                            .and_then(|v| v.trim().parse::<usize>().ok())
                            .unwrap_or(0);
                        break (i + 4, cl);
                    }
                };
                while got < head_len + body_len {
                    let n = s.read(&mut buf[got..]).unwrap();
                    if n == 0 {
                        break;
                    }
                    got += n;
                }
                // Header names arrive lowercased from the http crate; match case-insensitively.
                let text = String::from_utf8_lossy(&buf[..head_len]).to_ascii_lowercase();
                let line = text.lines().next().unwrap_or("").to_string();
                let authed =
                    text.contains("authorization: basic dTpw".to_ascii_lowercase().as_str()); // u:p
                let resp: Vec<u8> = if !authed {
                    b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                        .to_vec()
                } else if line.starts_with("propfind /d") {
                    let body = r#"<?xml version="1.0"?><D:multistatus xmlns:D="DAV:"><D:response><D:href>/d/</D:href><D:propstat><D:prop><D:resourcetype><D:collection/></D:resourcetype></D:prop></D:propstat></D:response><D:response><D:href>/d/a%20b.bin</D:href><D:propstat><D:prop><D:resourcetype/><D:getcontentlength>1000</D:getcontentlength></D:prop></D:propstat></D:response><D:response><D:href>/d/sub/</D:href><D:propstat><D:prop><D:resourcetype><D:collection/></D:resourcetype></D:prop></D:propstat></D:response></D:multistatus>"#;
                    format!("HTTP/1.1 207 Multi-Status\r\nContent-Type: application/xml\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).into_bytes()
                } else if line.starts_with("put /d/up.bin") {
                    // A file sent from the disk says its length first (no chunked body, which
                    // some servers refuse) and arrives whole.
                    let whole = body_len == 3000
                        && !text.contains("transfer-encoding")
                        && buf[head_len..got]
                            == served[..]
                                .iter()
                                .cycle()
                                .take(3000)
                                .copied()
                                .collect::<Vec<u8>>()[..];
                    if whole {
                        b"HTTP/1.1 201 Created\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                            .to_vec()
                    } else {
                        b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec()
                    }
                } else if line.starts_with("move /d/a%20b.bin") {
                    // Never replaces: the client must say so, and a taken name is refused.
                    let dest = text
                        .lines()
                        .find_map(|l| l.strip_prefix("destination: "))
                        .unwrap_or("")
                        .to_string();
                    if !text.contains("overwrite: f") {
                        b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec()
                    } else if dest.trim_end_matches('/').ends_with("/d/sub") {
                        b"HTTP/1.1 412 Precondition Failed\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec()
                    } else {
                        b"HTTP/1.1 201 Created\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                            .to_vec()
                    }
                } else if line.starts_with("get /d/a%20b.bin") {
                    let range = text
                        .lines()
                        .find_map(|l| l.strip_prefix("range: bytes="))
                        .map(|r| {
                            let (a, b) = r.trim().split_once('-').unwrap();
                            (a.parse::<usize>().unwrap(), b.parse::<usize>().unwrap())
                        });
                    match range {
                        Some((a, b)) => {
                            let slice = &served[a..=b.min(served.len() - 1)];
                            let mut r = format!("HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {a}-{}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", a + slice.len() - 1, served.len(), slice.len()).into_bytes();
                            r.extend_from_slice(slice);
                            r
                        }
                        None => b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec(),
                    }
                } else {
                    b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                        .to_vec()
                };
                s.write_all(&resp).unwrap();
            }
        });
        let conn = Connection {
            id: "t".into(),
            name: "t".into(),
            protocol: Protocol::Webdav,
            host: "127.0.0.1".into(),
            port,
            share: String::new(),
            user: "u".into(),
            start_path: "/d".into(),
            from_root: false,
            host_key: None,
            insecure_tls: false,
            allow_rename: false,
        };
        // Wrong password: a clear sign-in error, not a listing.
        let bad = WebdavFs::connect(
            &conn,
            &Secret::Password {
                password: "x".into(),
            },
        )
        .await
        .err();
        assert!(matches!(bad, Some(RemoteError::Auth(_))), "{bad:?}");
        let fs = WebdavFs::connect(
            &conn,
            &Secret::Password {
                password: "p".into(),
            },
        )
        .await
        .unwrap();
        let page = fs.list("/d", None).await.unwrap();
        let names: Vec<_> = page
            .entries
            .iter()
            .map(|e| (e.name.as_str(), e.is_dir))
            .collect();
        assert_eq!(names, vec![("a b.bin", false), ("sub", true)]);
        let f = fs.open("/d/a b.bin").await.unwrap();
        assert_eq!(f.size(), 1000);
        assert_eq!(f.read_at(10, 5).await.unwrap(), data[10..15]);
        assert_eq!(f.read_at(995, 50).await.unwrap(), data[995..]);
        assert!(f.read_at(1000, 5).await.unwrap().is_empty());
        // By the size its folder listed: what the answer to the read says decides.
        let f = fs.open_listed("/d/a b.bin", 1000).await.unwrap();
        assert_eq!(f.read_at(0, 1000).await.unwrap(), data);
        for wrong in [999, 1001] {
            let f = fs.open_listed("/d/a b.bin", wrong).await.unwrap();
            let e = f.read_at(0, wrong).await.unwrap_err();
            let says = format!("is 1000 bytes, but the server listed it as {wrong}");
            assert!(e.to_string().contains(&says), "{e}");
        }
        let walked = fs.walk("/d", 10).await.unwrap();
        assert!(walked.iter().any(|(p, _)| p == "a b.bin"));
        // A file goes up from the disk, a piece at a time, with its length said first.
        let local = crate::test_tmp::temp_path(format!("ps4u-dav-put-{}", std::process::id()));
        let up: Vec<u8> = data.iter().cycle().take(3000).copied().collect();
        std::fs::write(&local, &up).unwrap();
        assert_eq!(fs.put_file("/d/up.bin", &local).await.unwrap(), 3000);
        let _ = std::fs::remove_file(&local);
        assert!(fs.put_file("/d/up.bin", &local).await.is_err());
        // A rename asks the server never to replace, and a taken name comes back as such.
        assert!(matches!(
            fs.rename("/d/a b.bin", "/d/sub").await,
            Err(RemoteError::Exists(_))
        ));
        fs.rename("/d/a b.bin", "/d/c.bin").await.unwrap();
    }

    #[test]
    fn a_read_is_redirected_only_within_its_server() {
        let base = "https://nas.example:5006";
        let ok = |to: &str| redirect_target(base, to);
        assert_eq!(
            ok("/d/a.bin").as_deref(),
            Some("https://nas.example:5006/d/a.bin")
        );
        assert_eq!(
            ok("https://NAS.example:5006/x").as_deref(),
            Some("https://NAS.example:5006/x")
        );
        // The same machine on another port (a NAS's file port).
        assert!(ok("https://nas.example:8443/x").is_some());
        for to in [
            "",
            "//evil.example/x",
            "https://nas.example@evil.example/x",
            "http://nas.example:5006/x",
            "http://cdn.example/x",
            "https://127.0.0.1:19310/api/x",
            "https://localhost/x",
            "https://router/x",
            "https://nas.local/x",
            "https://192.168.1.1/x",
            "https://10.0.0.2/x",
            "https://100.100.1.1/x",
            "https://169.254.169.254/latest",
            "https://[::1]/x",
            "https://[fd00::2]/x",
            "https://[fe80::1]/x",
            "https://[::ffff:10.0.0.1]/x",
            "ftp://nas.example/x",
            "file:///etc/passwd",
            "x/y",
        ] {
            assert_eq!(ok(to), None, "{to}");
        }
        // A server that keeps its files on another host on the internet.
        assert!(ok("https://files.cdn-example.com/x?sig=1").is_some());
        assert!(ok("https://203.0.113.7/x").is_some());
        // Plain http may go up to https on the same host; IPv6 hosts compare without brackets.
        assert!(redirect_target("http://nas:80", "https://nas/x").is_some());
        assert!(redirect_target("http://[fd00::1]:80", "http://[FD00::1]:81/x").is_some());
        assert!(redirect_target("http://[fd00::1]:80", "http://[fd00::2]/x").is_none());
    }

    /// A server that answers a read with a redirect: followed on the same server, refused (and
    /// never asked) on another name, even one that is this same computer.
    #[tokio::test]
    async fn a_read_sent_to_another_server_is_refused_not_followed() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let asked = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let seen = Arc::clone(&asked);
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut s = stream.unwrap();
                let mut buf = vec![0u8; 4096];
                let mut got = 0;
                while !buf[..got].windows(4).any(|w| w == b"\r\n\r\n") {
                    let n = s.read(&mut buf[got..]).unwrap();
                    if n == 0 {
                        break;
                    }
                    got += n;
                }
                let text = String::from_utf8_lossy(&buf[..got]).to_ascii_lowercase();
                let line = text.lines().next().unwrap_or("").to_string();
                let host = text
                    .lines()
                    .find_map(|l| l.strip_prefix("host: "))
                    .unwrap_or("")
                    .to_string();
                seen.lock().unwrap().push(format!("{host} {line}"));
                let resp = if line.starts_with("get /d/same") {
                    "HTTP/1.1 302 Found\r\nLocation: /d/data\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string()
                } else if line.starts_with("get /d/other") {
                    format!("HTTP/1.1 302 Found\r\nLocation: http://localhost:{port}/d/data?sig=REDIRKEY7\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                } else if line.starts_with("get /d/loop") {
                    "HTTP/1.1 302 Found\r\nLocation: /d/loop\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string()
                } else if line.starts_with("get /d/data") && text.contains("authorization: basic") {
                    "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-3/4\r\nContent-Length: 4\r\nConnection: close\r\n\r\nDATA".to_string()
                } else {
                    "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                        .to_string()
                };
                s.write_all(resp.as_bytes()).unwrap();
            }
        });
        let agent = ureq::Agent::new_with_config(
            ureq::Agent::config_builder()
                .http_status_as_error(false)
                .max_redirects(0)
                .build(),
        );
        let inner = Arc::new(WebdavInner {
            agent: agent.clone(),
            away: agent,
            base: format!("http://127.0.0.1:{port}"),
            host: format!("127.0.0.1:{port}"),
            auth: Arc::new(Auth::basic("u", "p")),
        });
        let file = |path: &str| WebdavFile {
            fs: Arc::clone(&inner),
            path: path.to_string(),
            size: 4,
            listed: None,
        };
        // On the same server: followed, and signed.
        assert_eq!(file("/d/same").read_at(0, 4).await.unwrap(), b"DATA");
        // To another name: refused with the address, and that address is never asked.
        let before = asked.lock().unwrap().len();
        let refused = file("/d/other").read_at(0, 4).await.unwrap_err();
        let said = refused.to_string();
        assert!(
            said.contains("localhost") && said.contains("not followed"),
            "{said}"
        );
        assert!(!said.contains("REDIRKEY7"), "a key in the address: {said}");
        let after = asked.lock().unwrap().clone();
        assert_eq!(after.len(), before + 1, "{after:?}");
        assert!(
            !after.iter().any(|l| l.starts_with("localhost")),
            "{after:?}"
        );
        // One that never ends: ends.
        assert!(file("/d/loop").read_at(0, 4).await.is_err());
    }

    /// A 206 for another range than the one asked is refused, not copied as if it were it.
    /// Where a server may send a read on to: never this computer or a link-local address, and
    /// from the internet no machine at home; at home, another machine at home is normal.
    #[test]
    fn a_read_is_not_sent_on_to_this_computer_or_from_outside_into_the_home_network() {
        let ip = |s: &str| s.parse::<std::net::IpAddr>().unwrap();
        let public = [ip("203.0.113.9")];
        let home = [ip("192.168.1.5")];
        for refused in [
            "127.0.0.1",
            "127.8.8.8",
            "::1",
            "0.0.0.0",
            "::",
            "169.254.169.254",
            "fe80::1",
            "224.0.0.1",
            "255.255.255.255",
            "::ffff:127.0.0.1",
            "::ffff:169.254.169.254",
        ] {
            assert!(!redirect_allowed(ip(refused), &public, false), "{refused}");
            assert!(
                !redirect_allowed(ip(refused), &home, true),
                "{refused} at home"
            );
        }
        for inside in [
            "10.0.0.1",
            "172.16.5.5",
            "192.168.86.100",
            "100.64.0.7",
            "fd00::5",
            "::ffff:192.168.1.9",
        ] {
            assert!(
                !redirect_allowed(ip(inside), &public, false),
                "{inside} from outside"
            );
            assert!(
                redirect_allowed(ip(inside), &home, true),
                "{inside} at home"
            );
        }
        for outside in [
            "203.0.113.10",
            "8.8.8.8",
            "2001:db8::1",
            "172.32.0.1",
            "100.128.0.1",
        ] {
            assert!(redirect_allowed(ip(outside), &public, false), "{outside}");
            assert!(redirect_allowed(ip(outside), &home, true), "{outside}");
        }
        // The same machine under another name is the server itself, when it is a near one.
        assert!(redirect_allowed(ip("127.0.0.1"), &[ip("127.0.0.1")], true));
        assert!(redirect_allowed(ip("::ffff:192.168.1.5"), &home, true));
        assert!(is_near(ip("127.0.0.1")) && is_near(ip("192.168.1.5")) && !is_near(ip("8.8.8.8")));
    }

    /// A server on the internet runs its own name's DNS: it can put this computer's address
    /// beside its own, or answer it later. Neither opens the way to this computer or the home.
    #[test]
    fn a_servers_own_name_cannot_point_the_read_at_this_computer() {
        let ip = |s: &str| s.parse::<std::net::IpAddr>().unwrap();
        let at = |first: &[&str]| Origin {
            first: first.iter().map(|s| ip(s)).collect(),
            looked: true,
            said: Vec::new(),
        };
        // Both addresses in the first answer: not a near server, and no way in through the list.
        let both = at(&["203.0.113.9", "127.0.0.1"]);
        assert!(!both.near());
        for hop in ["127.0.0.1", "192.168.1.9", "10.0.0.1", "169.254.169.254"] {
            assert!(!both.allows(ip(hop), false, false), "{hop} as another hop");
        }
        // Its own name, later: what it had at first and anything out there, nothing near that is new.
        assert!(
            both.allows(ip("203.0.113.9"), true, false)
                && both.allows(ip("203.0.113.77"), true, false)
        );
        assert!(
            both.allows(ip("127.0.0.1"), true, false),
            "it had that one at first"
        );
        let public = at(&["203.0.113.9"]);
        for later in ["127.0.0.1", "192.168.1.1", "::1", "fd00::1"] {
            assert!(
                !public.allows(ip(later), true, false),
                "{later} for its own name later"
            );
            assert!(
                !public.allows(ip(later), false, false),
                "{later} as another hop"
            );
        }
        // A server at home stays free to move at home, and to send on to its own machine.
        let home = at(&["192.168.1.5"]);
        assert!(home.near());
        for near in ["192.168.1.6", "10.0.0.2", "192.168.1.5"] {
            assert!(
                home.allows(ip(near), true, false) && home.allows(ip(near), false, false),
                "{near}"
            );
        }
        assert!(
            !home.allows(ip("127.0.0.1"), false, false),
            "this computer is not the NAS"
        );
        let here = at(&["127.0.0.1", "::1"]);
        assert!(here.allows(ip("127.0.0.1"), false, false) && here.allows(ip("::1"), false, false));
        assert!(
            !here.allows(ip("127.0.0.2"), false, false),
            "another service on this computer"
        );
        // Nothing known yet: nothing near is let through.
        assert!(!Origin::default().allows(ip("127.0.0.1"), false, false));
        // At home, out to the internet, and back: the last step is that server's, not the NAS's.
        for back in [
            "192.168.1.9",
            "192.168.1.5",
            "10.0.0.1",
            "127.0.0.1",
            "fd00::1",
        ] {
            assert!(
                !home.allows(ip(back), false, true),
                "{back} after the internet"
            );
            assert!(!home.allows(ip(back), true, true), "{back} by its own name");
        }
        assert!(home.allows(ip("203.0.113.9"), false, true));
    }

    /// The whole way: a server on this computer sends a read on to another loopback address,
    /// where something else listens. Nothing connects there, and the read says why. The address
    /// is written so that it reads as a name on the internet (`127.2`), and only the system
    /// takes it for 127.0.0.2.
    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn a_redirect_to_another_service_on_this_computer_is_not_followed() {
        use std::io::{Read, Write};
        use std::sync::atomic::{AtomicUsize, Ordering};
        let other = std::net::TcpListener::bind("127.0.0.2:0").unwrap();
        let other_port = other.local_addr().unwrap().port();
        let hits = Arc::new(AtomicUsize::new(0));
        let count = hits.clone();
        std::thread::spawn(move || {
            for c in other.incoming().flatten() {
                count.fetch_add(1, Ordering::SeqCst);
                drop(c);
            }
        });
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = server.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for mut c in server.incoming().flatten() {
                let mut buf = [0u8; 4096];
                let n = c.read(&mut buf).unwrap_or(0);
                let head = String::from_utf8_lossy(&buf[..n]).to_string();
                let answer = if head.starts_with("PROPFIND") {
                    let b = r#"<D:multistatus xmlns:D="DAV:"><D:response><D:href>/dav/g.pkg</D:href><D:propstat><D:prop><D:resourcetype/><D:getcontentlength>8</D:getcontentlength></D:prop><D:status>HTTP/1.1 200 OK</D:status></D:propstat></D:response></D:multistatus>"#;
                    format!("HTTP/1.1 207 Multi-Status\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{b}", b.len())
                } else {
                    format!("HTTP/1.1 302 Found\r\nLocation: http://127.2:{other_port}/install\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                };
                let _ = c.write_all(answer.as_bytes());
            }
        });
        assert!(redirect_target("http://127.0.0.1", "http://127.2/x").is_some());
        let mut conn = crate::sources::store::conn("t", Protocol::Webdav);
        conn.host = "127.0.0.1".into();
        conn.port = port;
        conn.user = String::new();
        conn.start_path = "/dav".into();
        let fs = WebdavFs::connect(&conn, &Secret::None).await.unwrap();
        let file = fs.open("/dav/g.pkg").await.unwrap();
        let e = file.read_at(0, 8).await.unwrap_err().to_string();
        std::thread::sleep(Duration::from_millis(150));
        assert_eq!(hits.load(Ordering::SeqCst), 0, "something connected there");
        assert!(e.contains("not followed"), "{e}");
    }

    /// A real server: `docker run -d -p 8088:80 -e AUTH_TYPE=Basic -e USERNAME=t -e PASSWORD=t
    /// bytemark/webdav` with files `w/a` and `w/b` of different sizes in its /var/lib/dav/data,
    /// then `PS4UPLOAD_WEBDAV_TEST=127.0.0.1:8088`.
    #[tokio::test]
    #[ignore = "needs a WebDAV server; see the doc comment"]
    async fn webdav_meets_the_remote_contract() {
        let Ok(addr) = std::env::var("PS4UPLOAD_WEBDAV_TEST") else {
            return;
        };
        let (host, port) = addr.split_once(':').unwrap();
        let mut conn = crate::sources::store::conn("t", Protocol::Webdav);
        conn.host = host.into();
        conn.port = port.parse().unwrap();
        conn.user = "t".into();
        let fs = WebdavFs::connect(
            &conn,
            &Secret::Password {
                password: "t".into(),
            },
        )
        .await
        .unwrap();
        crate::sources::contract::check(&fs, "/").await;
    }
}

/// `bytes <start>-<end>/<total>` → (start, total); `*` for an unknown total is `None`.
pub(crate) fn parse_content_range(value: &str) -> Option<(u64, Option<u64>)> {
    let spec = value.trim().strip_prefix("bytes")?.trim_start();
    let (range, total) = spec.split_once('/')?;
    let start = range.split_once('-')?.0.trim().parse().ok()?;
    let total = match total.trim() {
        "*" => None,
        t => Some(t.parse().ok()?),
    };
    Some((start, total))
}
