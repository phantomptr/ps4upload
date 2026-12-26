//! What Play Together (join.rs and its modules) needs from the rest of the engine, in one place:
//! the hub and guest page defaults, this computer's name and engine id, who may use the host
//! routes, the hub's state types, and a few files and limits. Parts of PS5Upload's engine that
//! PS4Upload does not have answer here with what is true on a PS4.

use std::net::{IpAddr, Ipv4Addr};
use std::path::Path;
use std::sync::OnceLock;

use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use serde::Serialize;

use crate::join_net::{DEFAULT_HUB, DEFAULT_PAGE_BASE, DEFAULT_STUN};

// ------------------------------------------------------------------------- Hub and pages

pub(crate) const HUB_URL_ENV: &str = "PS4UPLOAD_HUB_URL";
pub(crate) const PAGE_BASE_ENV: &str = "PS4UPLOAD_PAGE_BASE";

/// The Play Together defaults of this engine run, and whether each came from the environment:
/// `PS4UPLOAD_HUB_URL` (the hub, `wss://…/ws`) and `PS4UPLOAD_PAGE_BASE` (where the guest pages
/// are, `<base>join/` and `<base>pad/`). A saved setting wins over these.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Defaults {
    pub hub_url: String,
    pub page_base: String,
    pub stun: Vec<String>,
    pub hub_url_env: bool,
    pub page_base_env: bool,
    pub stun_env: bool,
}

impl Defaults {
    /// The built-in defaults, overridden by what `get` finds. `warn` gets one line for each value
    /// that was ignored.
    pub(crate) fn from_lookup(
        get: impl Fn(&str) -> Option<String>,
        warn: &mut Vec<String>,
    ) -> Self {
        let mut d = Defaults {
            hub_url: DEFAULT_HUB.to_string(),
            page_base: DEFAULT_PAGE_BASE.to_string(),
            stun: DEFAULT_STUN.iter().map(|s| s.to_string()).collect(),
            hub_url_env: false,
            page_base_env: false,
            stun_env: false,
        };
        let set = |k: &str| get(k).filter(|v| !v.trim().is_empty());
        if let Some(v) = set(HUB_URL_ENV) {
            let v = v.trim();
            if crate::join_net::hub_url_ok(v) {
                d.hub_url = v.to_string();
                d.hub_url_env = true;
            } else {
                warn.push(format!(
                    "ignoring {HUB_URL_ENV}={v}: use a wss:// address (ws:// only to this \
                     computer). Using {} instead.",
                    d.hub_url
                ));
            }
        }
        if let Some(v) = set(PAGE_BASE_ENV) {
            match crate::join_net::page_base(&v) {
                Some(b) => {
                    d.page_base = b;
                    d.page_base_env = true;
                }
                None => warn.push(format!(
                    "ignoring {PAGE_BASE_ENV}={}: use an https:// address with no query or \
                     fragment, such as https://play.example.com/. Using {} instead.",
                    v.trim(),
                    d.page_base
                )),
            }
        }
        d
    }

    fn word(env: bool) -> &'static str {
        if env {
            "environment"
        } else {
            "default"
        }
    }

    /// Where each of the settings' `hub_url`, `page_base` and `stun` comes from: "custom",
    /// "environment" or "default".
    pub(crate) fn sources(
        &self,
        hub_url: &str,
        page_base: &str,
        stun: &[String],
    ) -> serde_json::Value {
        let pick = |same: bool, env: bool| if same { Self::word(env) } else { "custom" };
        serde_json::json!({
            "hub_url": pick(hub_url == self.hub_url, self.hub_url_env),
            "page_base": pick(page_base == self.page_base, self.page_base_env),
            "stun": pick(stun == self.stun.as_slice(), self.stun_env),
        })
    }
}

/// This run's defaults (read once from the environment; what was ignored is logged once).
pub(crate) fn defaults() -> &'static Defaults {
    static D: OnceLock<Defaults> = OnceLock::new();
    D.get_or_init(|| {
        let mut warn = Vec::new();
        let d = Defaults::from_lookup(|k| std::env::var(k).ok(), &mut warn);
        for w in warn {
            crate::log_warn!("{w}");
        }
        d
    })
}

/// A hub run inside this engine: PS4Upload has none, so a hub address is always dialled as it is.
pub(crate) fn dial(_url: &str) -> Option<String> {
    None
}

/// The built-in hub's view for the settings: none.
pub(crate) fn builtin_hub_view() -> serde_json::Value {
    serde_json::Value::Null
}

// ------------------------------------------------------------------------- The hub's state

/// `GET /api/join/hub-status`: whether the rooms hub answers and takes this engine.
#[derive(Clone, Debug, Serialize)]
pub(crate) struct HubStatus {
    /// Whose side an `unreachable` is on, when the engine could tell.
    pub cause: Option<HubCause>,
    /// When this was learnt (Unix ms).
    pub checked_at: u64,
    /// A few plain characters for a bug report: `update_app`, `http 503`, the connect error.
    pub detail: Option<String>,
    /// The round trip of the probe's last ask (only when `online` and probed).
    pub ms: Option<u32>,
    pub state: HubState,
    /// The hub's address (`wss://…/ws`).
    pub url: String,
    /// Learnt by the probe, or by a live connection to the hub.
    pub via: HubVia,
}

/// The rooms hub's state. Stable values.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum HubState {
    /// It answers and takes this engine.
    Online,
    /// No answer, or a broken one (DNS, refused, TLS, timeout, 5xx).
    Unreachable,
    /// It refuses this engine as too old or unknown: update PS4Upload.
    Update,
}

impl HubState {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            HubState::Online => "online",
            HubState::Unreachable => "unreachable",
            HubState::Update => "update",
        }
    }
}

/// Whose side an `unreachable` is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum HubCause {
    /// The website does not answer either: this computer is offline.
    Internet,
    /// The website answers and the hub does not, or the hub answered with an error.
    Server,
}

/// Where a [`HubStatus`] was learnt.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum HubVia {
    Probe,
    Live,
}

// ------------------------------------------------------------------------- This computer

/// This computer's name, as guests and the room card show the host's device.
pub(crate) fn device_name() -> String {
    static NAME: OnceLock<String> = OnceLock::new();
    NAME.get_or_init(|| {
        let from_env = ["COMPUTERNAME", "HOSTNAME"]
            .iter()
            .find_map(|k| std::env::var(k).ok())
            .filter(|s| !s.trim().is_empty());
        let name = from_env.or_else(|| {
            std::process::Command::new("hostname")
                .output()
                .ok()
                .and_then(|o| String::from_utf8(o.stdout).ok())
        });
        let name = name.unwrap_or_default();
        let name = name.trim().trim_end_matches(".local");
        let name: String = name.chars().take(32).collect();
        if name.is_empty() {
            "PS4Upload".to_string()
        } else {
            name
        }
    })
    .clone()
}

/// This engine's id for Play Together (64 hex digits): random once, kept in the data folder.
pub(crate) fn id_hex() -> Option<String> {
    static ID: OnceLock<Option<String>> = OnceLock::new();
    ID.get_or_init(|| {
        let path = crate::join_room::data_path("engine-id");
        if let Some(p) = &path {
            if let Ok(s) = std::fs::read_to_string(p) {
                let s = s.trim();
                if s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return Some(s.to_ascii_lowercase());
                }
            }
        }
        let mut b = [0u8; 32];
        getrandom::fill(&mut b).ok()?;
        let hex: String = b.iter().map(|x| format!("{x:02x}")).collect();
        if let Some(p) = &path {
            if let Some(dir) = p.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = write_private(p, hex.as_bytes());
        }
        Some(hex)
    })
    .clone()
}

/// Writes `bytes` to `path`, readable by this user only.
#[cfg(unix)]
pub(crate) fn write_private(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    Ok(())
}

#[cfg(not(unix))]
pub(crate) fn write_private(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    std::fs::write(path, bytes)?;
    Ok(())
}

/// A fresh path below the system's temporary folder (tests).
#[cfg(test)]
pub(crate) fn temp_path(name: impl AsRef<Path>) -> std::path::PathBuf {
    crate::test_tmp::temp_path(name)
}

/// A file error in plain words, with the path.
pub(crate) fn describe(what: &str, path: &Path, err: &std::io::Error) -> String {
    format!("{what}: {} ({err})", path.display())
}

/// Whether the engine runs in a container (Docker): its LAN address is then the host's.
pub(crate) fn in_container() -> bool {
    Path::new("/.dockerenv").exists()
}

/// The /24 networks to look for PS4s on from a container: the home network, as the settings name
/// it (the address PS4s are given, and who may use the engine), then this container's own
/// addresses, Docker's bridges left out. There is no PS4 on those, and under Docker Desktop
/// nothing else is on the list.
pub(crate) fn container_nets(
    own: &[Ipv4Addr],
    asked: &[[u8; 3]],
    env: impl Fn(&str) -> Option<String>,
) -> Vec<[u8; 3]> {
    let mut named = asked.to_vec();
    for name in ["PS4UPLOAD_PKG_HOST_IP", "PS4UPLOAD_ALLOW_IP"] {
        named.extend(
            env(name)
                .unwrap_or_default()
                .split(',')
                .filter_map(|one| ps4upload_core::ddp::parse_subnet(one).ok()),
        );
    }
    let own: Vec<Ipv4Addr> = own
        .iter()
        .copied()
        .filter(|ip| !is_container_bridge_ip(IpAddr::V4(*ip)))
        .collect();
    ps4upload_core::ddp::nets_to_sweep(&own, &named)
}

/// An address only the container (or Docker Desktop's virtual machine) has: Docker's bridges
/// (172.16.0.0/12), Podman's (10.88.0.0/16), Docker Desktop's VM (192.168.65.0/24).
pub(crate) fn is_container_bridge_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let o = v4.octets();
            (o[0] == 172 && (16..=31).contains(&o[1]))
                || (o[0] == 10 && o[1] == 88)
                || (o[0] == 192 && o[1] == 168 && o[2] == 65)
        }
        IpAddr::V6(_) => false,
    }
}

/// In a bridged container whose only address is the bridge's (nothing outside reaches it).
pub(crate) fn bridged_container() -> bool {
    if !in_container() {
        return false;
    }
    let s = std::net::UdpSocket::bind("0.0.0.0:0").ok();
    s.and_then(|s| {
        s.connect(("192.168.0.1", 9)).ok()?;
        Some(s.local_addr().ok()?.ip())
    })
    .is_some_and(is_container_bridge_ip)
}

// ------------------------------------------------------------------------- The console

/// The users signed in on the PS4 as the room code would name them: not read on a PS4 (None).
pub(crate) fn local_users(console: &str) -> Option<Vec<(u32, String)>> {
    crate::vpad::local_users(console)
}

/// The game running on the PS4 and its name there (for the room card). None: nothing, or the
/// PS4 did not say.
pub(crate) async fn running_title(st: &crate::AppState, console: &str) -> Option<(String, String)> {
    let c = st.client.clone()?;
    let running = crate::console_tools::running_titles(st, &c, console)
        .await
        .ok()?;
    let id = running.into_iter().next()?;
    let games = crate::games::installed(st, &c, console).await.ok()?;
    let name = games.into_iter().find(|g| g.title_id == id)?.name;
    let name = name.trim();
    (!name.is_empty()).then(|| (id, name.to_string()))
}

/// A game's cover (for the room card's blur). Waits: call it off the async threads.
#[cfg(not(test))]
pub(crate) fn cover_blocking(console: &str, title_id: &str) -> Option<Vec<u8>> {
    let st = crate::play_app::state()?;
    let c = st.client.clone()?;
    if !crate::games::title_id_ok(title_id) {
        return None;
    }
    tokio::runtime::Handle::try_current()
        .ok()?
        .block_on(crate::games::icon_png(st, &c, console, title_id))
        .ok()
}

/// Whether a peer is a console that this engine knows (a console joining a room itself): one
/// whose PS4Upload Play is paired here.
pub(crate) fn is_known_console(ip: IpAddr) -> bool {
    crate::play_app::is_paired(&crate::play_app::console_of(ip))
}

/// The UDP firewall's state on this computer, when it can be told (Windows only).
#[cfg(windows)]
pub(crate) fn udp_firewall_state() -> Option<&'static str> {
    None
}

// ------------------------------------------------------------------------- Who may ask

/// The engine's network rules (`PS4UPLOAD_ALLOW_IP`, `PS4UPLOAD_BASE_URL`), read once.
fn net() -> &'static crate::net::NetConfig {
    static N: OnceLock<crate::net::NetConfig> = OnceLock::new();
    N.get_or_init(|| crate::net::NetConfig::from_env().0)
}

/// The host routes answer this computer and the peers `PS4UPLOAD_ALLOW_IP` admits.
pub(crate) fn host_admitted(peer: IpAddr) -> bool {
    peer.to_canonical().is_loopback() || net().listed(peer)
}

/// The refusal of the host routes.
pub(crate) fn not_admitted() -> Response {
    crate::api_err(
        StatusCode::FORBIDDEN,
        "not_allowed",
        "Play Together's host controls answer only the computer the engine runs on (or an \
         address PS4UPLOAD_ALLOW_IP lists)",
    )
}

/// Where this engine is hosted: `""`, or a prefix such as `/ps4`.
pub(crate) fn base_path() -> &'static str {
    &net().base
}

/// The first value of a forwarded header (`x-forwarded-host: a, b` → `a`).
pub(crate) fn first_forwarded<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers
        .get(name)?
        .to_str()
        .ok()?
        .split(',')
        .next()
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

/// `host[:port]` split (`[v6]:port` too).
pub(crate) fn split_authority(authority: &str) -> (String, Option<u16>) {
    let a = authority.trim();
    if let Some(rest) = a.strip_prefix('[') {
        if let Some((h, tail)) = rest.split_once(']') {
            let port = tail.strip_prefix(':').and_then(|p| p.parse().ok());
            return (h.to_ascii_lowercase(), port);
        }
    }
    match a.rsplit_once(':') {
        Some((h, p)) if !h.contains(':') => (h.to_ascii_lowercase(), p.parse().ok()),
        _ => (a.to_ascii_lowercase(), None),
    }
}

/// A `Host` this computer only answers by: `localhost` or a loopback address.
pub(crate) fn host_is_local(headers: &HeaderMap) -> bool {
    let Some(host) = headers
        .get(axum::http::header::HOST)
        .and_then(|v| v.to_str().ok())
    else {
        return false;
    };
    let (name, _) = split_authority(host);
    name == "localhost"
        || name
            .parse::<IpAddr>()
            .is_ok_and(|ip| ip.to_canonical().is_loopback())
}

/// The refusal for a request to a this-computer-only route by another name.
pub(crate) fn host_not_local() -> Response {
    crate::api_err(
        StatusCode::FORBIDDEN,
        "not_allowed",
        "This works only from the computer the engine runs on, addressed as localhost or \
         127.0.0.1",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_container_looks_on_the_home_network() {
        let env = |name: &str| match name {
            "PS4UPLOAD_PKG_HOST_IP" => Some("192.168.1.10".to_string()),
            "PS4UPLOAD_ALLOW_IP" => {
                Some("192.168.0.0/24, 192.168.1.0/24,100.64.0.0/10,10.0.0.0/8".to_string())
            }
            _ => None,
        };
        let docker = [[192, 168, 65, 3], [172, 17, 0, 1], [172, 20, 0, 1]].map(Ipv4Addr::from);
        assert_eq!(
            container_nets(&docker, &[], env),
            [[192, 168, 1], [192, 168, 0]]
        );
        // On a Linux server, its own address on the home network is enough.
        let server = [[172, 17, 0, 1], [192, 168, 1, 5]].map(Ipv4Addr::from);
        assert_eq!(container_nets(&server, &[], |_| None), [[192, 168, 1]]);
    }
}
