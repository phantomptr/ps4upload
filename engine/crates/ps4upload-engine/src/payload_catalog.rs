//! Payload catalog, sources, updates and rollback, all feeding the existing send
//! (`POST /api/ps4/payloads/send`, which takes a file on this computer).
//!
//! - The **catalog** (`GET /api/payloads/catalog`) is a short, curated list of known PS4 payloads
//!   with their project and release pages. It is a list of links: nothing in it is downloaded by
//!   itself, and no payload ships with the app.
//! - A **source** is a GitHub or Gitea/Forgejo repository the user adds (a catalog entry can be
//!   added as one in a click, and is one once it is downloaded). Its releases are read when asked,
//!   and its .elf/.bin is downloaded only when asked (`POST /api/payloads/sources/{id}/download`),
//!   into `<data>/payloads/<id>/<tag>/<file>`. A file named for the PS5 is never offered.
//! - **Updates**: `POST /api/payloads/updates/check` reads each downloaded source's newest release
//!   and says whether it is newer than the copy here; `GET /api/payloads/updates` is the last check.
//! - **Rollback**: the last [`KEEP_VERSIONS`] downloads of each source are kept;
//!   `POST /api/payloads/sources/{id}/rollback` makes the one before the current one current again.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use axum::extract::{Path as UrlPath, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::{api_err, AppState};

/// Downloads kept per source (the current one and the ones before it).
pub const KEEP_VERSIONS: usize = 3;
/// The biggest payload file a download takes (the send's own cap).
const MAX_BYTES: u64 = ps4upload_core::payload::PAYLOAD_MAX_BYTES;

/// One known PS4 payload: where its project and releases are.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct CatalogEntry {
    pub id: &'static str,
    pub name: &'static str,
    /// What it does, in a few words (the app shows its own translated line by `id`).
    pub role: &'static str,
    pub host: &'static str,
    pub owner: &'static str,
    pub repo: &'static str,
    /// Part of the PS4 build's file name among a release's files ("" = none to send: a page
    /// only).
    pub asset_hint: &'static str,
    pub homepage: &'static str,
}

/// The curated PS4 list, PS4 builds only. Each was checked to publish a PS4 build in its releases
/// (the asset hint names it, and never matches the project's PS5 build), except GoldHEN, whose
/// releases are an archive to set up by hand: its entry is a link only. Checked 2026-12-09:
/// nexHEN v1.00 (nexHEN-PS4.elf), elfldr v0.7, ftpsrv v0.22, klogsrv v0.9, nanoDNS 0.4,
/// np-fake-signin v1.4.
pub const CATALOG: &[CatalogEntry] = &[
    CatalogEntry {
        id: "nexhen",
        name: "nexHEN",
        role: "Homebrew enabler: ELF loader on 9021, BIN loader on 9090, FTP, cheats, plugins, payloads at startup",
        host: "github.com",
        owner: "ItsJokerZz",
        repo: "nexHEN",
        // Its releases carry nexHEN-PS4.elf, nexHEN-PS4.bin and nexHEN-PS5.elf: the PS4 ELF.
        asset_hint: "nexhen-ps4.elf",
        homepage: "https://github.com/ItsJokerZz/nexHEN",
    },
    CatalogEntry {
        id: "goldhen",
        name: "GoldHEN",
        role: "Homebrew enabler: cheats, patches, its own ELF loader",
        host: "github.com",
        owner: "GoldHEN",
        repo: "GoldHEN",
        asset_hint: "",
        homepage: "https://github.com/GoldHEN/GoldHEN",
    },
    CatalogEntry {
        id: "elfldr",
        name: "elfldr",
        role: "ELF loader on port 9021",
        host: "github.com",
        owner: "ps4-payload-dev",
        repo: "elfldr",
        asset_hint: "elfldr.elf",
        homepage: "https://github.com/ps4-payload-dev/elfldr",
    },
    CatalogEntry {
        id: "ftpsrv",
        name: "ftpsrv",
        role: "FTP server on port 2121",
        host: "github.com",
        owner: "ps5-payload-dev",
        repo: "ftpsrv",
        asset_hint: "ftpsrv-ps4.elf",
        homepage: "https://github.com/ps5-payload-dev/ftpsrv",
    },
    CatalogEntry {
        id: "klogsrv",
        name: "klogsrv",
        role: "Kernel log over the network",
        host: "github.com",
        owner: "ps5-payload-dev",
        repo: "klogsrv",
        asset_hint: "klogsrv-ps4.elf",
        homepage: "https://github.com/ps5-payload-dev/klogsrv",
    },
    CatalogEntry {
        id: "nanodns",
        name: "nanoDNS",
        role: "DNS server on the console",
        host: "github.com",
        owner: "drakmor",
        repo: "nanoDNS",
        asset_hint: "nanodns-ps4.elf",
        homepage: "https://github.com/drakmor/nanoDNS",
    },
    CatalogEntry {
        id: "np-fake-signin",
        name: "np-fake-signin",
        role: "Offline PlayStation Network sign-in (Users › Sign in offline)",
        host: "git.etawen.dev",
        owner: "earthonion",
        repo: "np-fake-signin",
        // Its releases carry np-fake-signin-ps4.elf and -ps5.elf: the hint picks the PS4 build.
        asset_hint: "np-fake-signin-ps4",
        // The author's page for people; the app itself downloads from `host`.
        homepage: "https://github.com/earthonion/np-fake-signin",
    },
];

/// `GET /api/payloads/catalog` → `{"payloads":[{id, name, role, host, owner, repo, asset_hint,
/// homepage, releases_url}]}`.
pub async fn catalog() -> Response {
    let list: Vec<_> = CATALOG
        .iter()
        .map(|c| {
            let mut v = serde_json::to_value(c).unwrap_or_default();
            v["releases_url"] = json!(format!("{}/releases", c.homepage));
            v
        })
        .collect();
    Json(json!({ "payloads": list })).into_response()
}

fn web_base(host: &str) -> String {
    if host.starts_with("http://") || host.starts_with("https://") {
        host.trim_end_matches('/').to_string()
    } else {
        format!("https://{host}")
    }
}

fn releases_page(host: &str, owner: &str, repo: &str) -> String {
    format!("{}/{owner}/{repo}/releases", web_base(host))
}

/// The releases API: GitHub's for github.com, Gitea's (also Forgejo's) for any other host. A
/// host written with `http://` is a Gitea on the local network without TLS.
fn releases_api(host: &str, owner: &str, repo: &str) -> String {
    if host == "github.com" {
        format!("https://api.github.com/repos/{owner}/{repo}/releases?per_page=20")
    } else {
        format!(
            "{}/api/v1/repos/{owner}/{repo}/releases?limit=20",
            web_base(host)
        )
    }
}

/// A repository the user added.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Source {
    pub id: String,
    pub name: String,
    pub host: String,
    pub owner: String,
    pub repo: String,
    /// Part of the file name to pick among a release's files; "" = the first .elf (else .bin).
    #[serde(default)]
    pub asset_hint: String,
}

/// One kept download.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Version {
    pub tag: String,
    pub file: String,
    pub path: String,
    pub size: u64,
    pub downloaded_at: u64,
    /// The file's SHA-256 (hex), shown before it is sent ("" for a copy kept by an older engine).
    #[serde(default)]
    pub sha256: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Kept {
    /// The tag of the copy in use ("" = none yet).
    #[serde(default)]
    current: String,
    /// Newest download first.
    #[serde(default)]
    versions: Vec<Version>,
}

/// One payload file of a release.
#[derive(Debug, Clone, Serialize)]
pub struct ReleaseFile {
    pub name: String,
    pub size: u64,
    #[serde(skip)]
    url: String,
    /// The number its host's list has for it, by which GitHub also hands it out ([`other_address`]).
    #[serde(skip)]
    id: u64,
    /// The SHA-256 the release lists for it ("" = none; GitHub lists one).
    #[serde(skip)]
    sha256: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Release {
    pub tag: String,
    pub name: String,
    pub prerelease: bool,
    pub published_at: String,
    /// The file a download would take ("" = none that fits).
    pub asset: String,
    pub asset_url: String,
    pub size: u64,
    /// Every payload file a download may take, the usual one first.
    pub files: Vec<ReleaseFile>,
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn root(st: &AppState) -> Result<PathBuf, Box<Response>> {
    st.data_dir
        .as_ref()
        .map(|d| d.join("payloads"))
        .ok_or_else(|| {
            Box::new(api_err(
                StatusCode::SERVICE_UNAVAILABLE,
                "internal",
                "no data folder to keep payloads in (set PS4UPLOAD_DATA_DIR)",
            ))
        })
}

/// One change to the saved files at a time.
static LOCK: Mutex<()> = Mutex::new(());

/// A saved list; empty when there is none yet. One that is there and can't be read right now is
/// an error: taken for empty, the next save would write over it.
fn read_json<T: for<'a> Deserialize<'a> + Default>(p: &Path) -> Result<T, String> {
    crate::settings_store::read_kept(p)
        .map(Option::unwrap_or_default)
        .map_err(|e| format!("{}: {e}", p.display()))
}

fn write_json<T: Serialize>(p: &Path, v: &T) -> Result<(), String> {
    crate::settings_store::write_atomic(p, &serde_json::to_vec_pretty(v).unwrap_or_default())
        .map_err(|e| format!("{}: {e}", p.display()))
}

fn sources_of(root: &Path) -> Result<Vec<Source>, String> {
    read_json(&root.join("sources.json"))
}

fn kept_of(root: &Path, id: &str) -> Result<Kept, String> {
    read_json(&root.join(id).join("versions.json"))
}

/// Where the kept copies of source `id` are, on this computer (`data`: the engine's data folder).
pub(crate) fn kept_paths(data: &Path, id: &str) -> Vec<String> {
    kept_of(&data.join("payloads"), id)
        .unwrap_or_default()
        .versions
        .into_iter()
        .map(|v| v.path)
        .collect()
}

fn internal(e: impl Into<String>) -> Response {
    api_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", e)
}

fn not_found(what: &str) -> Response {
    api_err(
        StatusCode::NOT_FOUND,
        "not_found",
        format!("no payload source {what}"),
    )
}

/// A source as listed: with its kept versions and the one in use.
fn source_view(root: &Path, s: &Source) -> serde_json::Value {
    let k = kept_of(root, &s.id).unwrap_or_default();
    let current = k.versions.iter().find(|v| v.tag == k.current).cloned();
    json!({
        "id": s.id,
        "name": s.name,
        "host": s.host,
        "owner": s.owner,
        "repo": s.repo,
        "asset_hint": s.asset_hint,
        "releases_url": releases_page(&s.host, &s.owner, &s.repo),
        "current": current,
        "versions": k.versions,
    })
}

/// `GET /api/payloads/sources` → `{"sources":[{id, name, host, owner, repo, asset_hint,
/// releases_url, current, versions:[{tag, file, path, size, downloaded_at}]}]}`.
pub async fn list_sources(State(st): State<AppState>) -> Response {
    let root = match root(&st) {
        Ok(r) => r,
        Err(r) => return *r,
    };
    let sources = match sources_of(&root) {
        Ok(s) => s,
        Err(e) => return internal(e),
    };
    let list: Vec<_> = sources.iter().map(|s| source_view(&root, s)).collect();
    Json(json!({ "sources": list })).into_response()
}

/// The source for a repository's link. A catalog entry's repository is that entry, with its PS4
/// file (unless the hint names another PS4 one): some of them publish a PS5 build under a plain
/// name. Any other never takes a catalog entry's id.
fn source_from_link(
    host: String,
    owner: String,
    repo: String,
    name: String,
    asset_hint: String,
) -> Source {
    let known = CATALOG.iter().find(|c| {
        !c.asset_hint.is_empty()
            && c.host == host
            && c.owner.eq_ignore_ascii_case(&owner)
            && c.repo.eq_ignore_ascii_case(&repo)
    });
    if let Some(c) = known {
        let mut s = catalog_source(c);
        if asset_hint.to_ascii_lowercase().contains("ps4") {
            s.asset_hint = asset_hint;
        }
        return s;
    }
    let mut id = slug(&format!("{owner}-{repo}"));
    if CATALOG.iter().any(|c| c.id == id) {
        id = format!("source-{id}");
    }
    Source {
        id,
        name,
        host,
        owner,
        repo,
        asset_hint,
    }
}

#[derive(Deserialize)]
pub struct AddBody {
    /// A catalog entry's id: its repository and file, as the catalog has them.
    #[serde(default)]
    catalog_id: Option<String>,
    /// Or a repository's page, `https://github.com/<owner>/<repo>` (or a Gitea one).
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    asset_hint: Option<String>,
}

/// `https://host/owner/repo[/...]` → (host, owner, repo). `http://` keeps its scheme in the host.
pub fn parse_repo_url(url: &str) -> Option<(String, String, String)> {
    let u = url.trim().trim_end_matches('/');
    let (scheme, rest) = u.split_once("://").unwrap_or(("https", u));
    let mut parts = rest.split('/').filter(|p| !p.is_empty());
    let host = parts.next()?.to_ascii_lowercase();
    let owner = parts.next()?;
    let repo = parts.next()?.trim_end_matches(".git");
    let ok = |s: &str| {
        !s.is_empty()
            && s.len() <= 100
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
            && s != "."
            && s != ".."
    };
    if !ok(owner) || !ok(repo) || host.contains(['@', ' ']) {
        return None;
    }
    let host = match scheme {
        "http" => format!("http://{host}"),
        "https" => host,
        _ => return None,
    };
    Some((host, owner.to_string(), repo.to_string()))
}

fn slug(s: &str) -> String {
    let out: String = s
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let out = out
        .split('-')
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    if out.is_empty() {
        "payload".into()
    } else {
        out.chars().take(40).collect()
    }
}

/// A catalog entry as a source.
fn catalog_source(c: &CatalogEntry) -> Source {
    Source {
        id: c.id.into(),
        name: c.name.into(),
        host: c.host.into(),
        owner: c.owner.into(),
        repo: c.repo.into(),
        asset_hint: c.asset_hint.into(),
    }
}

/// `POST /api/payloads/sources {catalog_id}` or `{url, name?, asset_hint?}` → the source (as
/// listed). The same repository twice: 409 `exists`.
pub async fn add_source(State(st): State<AppState>, Json(b): Json<AddBody>) -> Response {
    let root = match root(&st) {
        Ok(r) => r,
        Err(r) => return *r,
    };
    let s = if let Some(cid) = b.catalog_id.as_deref().filter(|c| !c.is_empty()) {
        let Some(c) = CATALOG.iter().find(|c| c.id == cid) else {
            return api_err(StatusCode::NOT_FOUND, "not_found", "no such catalog entry");
        };
        if c.asset_hint.is_empty() {
            return api_err(
                StatusCode::BAD_REQUEST,
                "bad_request",
                format!(
                    "{} has no file to send: get it from its project page",
                    c.name
                ),
            );
        }
        catalog_source(c)
    } else {
        let Some((host, owner, repo)) = b.url.as_deref().and_then(parse_repo_url) else {
            return api_err(
                StatusCode::BAD_REQUEST,
                "bad_request",
                "url is a repository page, like https://github.com/owner/repo",
            );
        };
        let name = b
            .name
            .map(|n| n.trim().to_string())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| repo.clone());
        source_from_link(
            host,
            owner,
            repo,
            name,
            b.asset_hint.unwrap_or_default().trim().to_string(),
        )
    };
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut all = match sources_of(&root) {
        Ok(all) => all,
        Err(e) => return internal(e),
    };
    if all.iter().any(|x| {
        x.id == s.id
            || (x.host == s.host
                && x.owner.eq_ignore_ascii_case(&s.owner)
                && x.repo.eq_ignore_ascii_case(&s.repo))
    }) {
        return api_err(
            StatusCode::CONFLICT,
            "exists",
            "this repository is already a source",
        );
    }
    all.push(s.clone());
    if let Err(e) = write_json(&root.join("sources.json"), &all) {
        return internal(e);
    }
    ps4upload_core::clog!(Info, "payloads", "source {} added", s.id);
    Json(source_view(&root, &s)).into_response()
}

/// `DELETE /api/payloads/sources/{id}`: forgets the source and its downloaded copies.
pub async fn remove_source(State(st): State<AppState>, UrlPath(id): UrlPath<String>) -> Response {
    let root = match root(&st) {
        Ok(r) => r,
        Err(r) => return *r,
    };
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut all = match sources_of(&root) {
        Ok(all) => all,
        Err(e) => return internal(e),
    };
    let before = all.len();
    all.retain(|s| s.id != id);
    if all.len() == before {
        return not_found(&id);
    }
    if let Err(e) = write_json(&root.join("sources.json"), &all) {
        return internal(e);
    }
    let _ = std::fs::remove_dir_all(root.join(&id));
    Json(json!({ "ok": true })).into_response()
}

/// What is asked for, which decides how long it may take.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// A list of releases: small, so there is a limit on the whole of it.
    List,
    /// A payload's file: as long as bytes keep coming. A minute in all cut off every bigger file
    /// on a slow line.
    File,
}

fn agent(kind: Kind) -> ureq::Agent {
    let b = ureq::Agent::config_builder()
        .http_status_as_error(false)
        // Followed by [`fetch`], which looks at each address first.
        .max_redirects(0);
    let b = match kind {
        Kind::List => b.timeout_global(Some(Duration::from_secs(60))),
        Kind::File => b
            .timeout_connect(Some(Duration::from_secs(15)))
            .timeout_recv_response(Some(Duration::from_secs(60)))
            .timeout_per_read(Some(Duration::from_secs(60))),
    };
    ureq::Agent::new_with_config(b.build())
}

/// When an answer is a server's limit on how often it is asked: how many seconds are left of it,
/// 0 when it does not say. GitHub allows 60 questions an hour from one address, so a shared
/// network meets it, and "can't be reached" told nobody to simply wait.
fn limited_for(status: u16, headers: &ureq::http::HeaderMap, now: u64) -> Option<u64> {
    if status != 403 && status != 429 {
        return None;
    }
    let number =
        |name: &str| -> Option<u64> { headers.get(name)?.to_str().ok()?.trim().parse().ok() };
    let after = number("retry-after");
    if number("x-ratelimit-remaining") != Some(0) && after.is_none() {
        return None;
    }
    let reset = number("x-ratelimit-reset").map(|at| at.saturating_sub(now));
    Some(after.or(reset).unwrap_or(0))
}

/// Where GitHub serves release files from: `github.com/.../releases/download/...` answers 302 to
/// one of these.
const GITHUB_FILE_HOSTS: &[&str] = &[
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
    "github-releases.githubusercontent.com",
];
const MAX_REDIRECTS: usize = 5;

/// The scheme, host (lower case, no brackets) and port of a whole address. None for one with a
/// user in it.
fn origin_of(url: &str) -> Option<(String, String, u16)> {
    let uri: ureq::http::Uri = url.parse().ok()?;
    if uri.authority()?.as_str().contains('@') {
        return None;
    }
    let scheme = uri.scheme_str()?.to_ascii_lowercase();
    let port = uri.port_u16().unwrap_or(match scheme.as_str() {
        "https" => 443,
        "http" => 80,
        _ => return None,
    });
    let host = uri.host()?.trim_matches(['[', ']']).to_ascii_lowercase();
    Some((scheme, host, port))
}

/// Whether a request of source `s` may go to `url`. The address the source was added with, always:
/// the person typed it, and it may well be a server at home without TLS. Everything else is that
/// server's choice, not theirs (the file's address in its list, a redirect), so only https to a
/// name on the internet: for a GitHub project GitHub's own hosts, for another server any (it may
/// keep its files elsewhere). Without this a list could make the app fetch from this computer or
/// the home network, and keep what answered as the payload to send.
fn hop_allowed(s: &Source, url: &str) -> bool {
    let (Some(own), Some(to)) = (origin_of(&web_base(&s.host)), origin_of(url)) else {
        return false;
    };
    if to == own {
        return true;
    }
    let ((_, own_host, _), (scheme, host, port)) = (own, to);
    if scheme != "https" || port != 443 {
        return false;
    }
    if host == own_host {
        return true;
    }
    // A last part that is a number makes it an address, however few parts it has (127.1).
    let last = host.rsplit('.').next().unwrap_or_default();
    let short_address = host.parse::<std::net::IpAddr>().is_err()
        && (last.bytes().all(|b| b.is_ascii_digit()) || last.starts_with("0x"));
    if short_address || !crate::sources::webdav_fs::public_host(&host) {
        return false;
    }
    if s.host == "github.com" {
        return host.ends_with(".github.com") || GITHUB_FILE_HOSTS.contains(&host.as_str());
    }
    true
}

/// Where a redirect points, as a whole address. None for a form that is not followed.
fn redirected(current: &str, location: &str) -> Option<String> {
    let location = location.trim();
    if location.starts_with("https://") || location.starts_with("http://") {
        return Some(location.to_string());
    }
    let (scheme, rest) = current.split_once("://")?;
    let server = rest.split(['/', '?', '#']).next()?;
    if let Some(net_path) = location.strip_prefix("//") {
        return Some(format!("{scheme}://{net_path}"));
    }
    location
        .starts_with('/')
        .then(|| format!("{scheme}://{server}{location}"))
}

/// Why [`fetch`] has no answer to give.
#[derive(Debug)]
enum FetchError {
    /// Its last answer, which is none of 200 to 299.
    Status(u16),
    /// It takes no more questions for so many seconds ([`limited_for`]).
    Limited(u64),
    /// Sent on to an address [`hop_allowed`] refuses: that server alone, as the rest of an
    /// address can be a signed token.
    Refused(String),
    Redirects,
    Request(ureq::Error),
}

impl std::fmt::Display for FetchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Status(s) => write!(f, "HTTP {s}"),
            Self::Limited(0) => write!(f, "too many requests from this network for now"),
            Self::Limited(s) => write!(
                f,
                "too many requests from this network, again in {} min",
                s.div_ceil(60)
            ),
            Self::Refused(to) => write!(
                f,
                "it leads to {to}, where this source's files are not fetched from. If that is the \
                 server's own address, add the source with it"
            ),
            Self::Redirects => write!(f, "sent on too many times"),
            Self::Request(e) => f.write_str(&request_error(e)),
        }
    }
}

/// A failure as the API answers it.
#[derive(Debug)]
struct Failure {
    reason: &'static str,
    message: String,
}

impl Failure {
    /// `what`: the address or file it is about. A server that did not answer is one thing, and
    /// one that did is another: the connection is fine then.
    fn new(s: &Source, what: &str, e: &FetchError) -> Self {
        Self {
            reason: match e {
                FetchError::Request(_) => "repos_unreachable",
                FetchError::Status(404 | 410) => "not_found",
                // The app's sentence for it names GitHub.
                FetchError::Limited(_) if s.host == "github.com" => "rate_limited",
                _ => "source_error",
            },
            message: format!("{what}: {e}"),
        }
    }

    fn answer(self) -> Response {
        let code = if self.reason == "not_found" {
            StatusCode::NOT_FOUND
        } else {
            StatusCode::BAD_GATEWAY
        };
        api_err(code, self.reason, self.message)
    }
}

/// GET `url`, following redirects while `allowed` takes each address, the first one too.
fn fetch(
    allowed: &dyn Fn(&str) -> bool,
    url: &str,
    kind: Kind,
    patience: Option<Duration>,
) -> Result<ureq::http::Response<ureq::Body>, FetchError> {
    let agent = agent(kind);
    let limits = agent.config().timeouts();
    let accept = match kind {
        Kind::List => "application/json",
        // What makes api.github.com give the file and not its description.
        Kind::File => "application/octet-stream",
    };
    let mut current = url.to_string();
    for _ in 0..=MAX_REDIRECTS {
        if !allowed(&current) {
            let to = origin_of(&current).map_or_else(
                || "an address that can't be read".to_string(),
                |(scheme, host, port)| format!("{scheme}://{host}:{port}"),
            );
            return Err(FetchError::Refused(to));
        }
        let resp = agent
            .get(&current)
            .config()
            .timeout_connect(patience.or(limits.connect))
            .timeout_recv_response(patience.or(limits.recv_response))
            .build()
            .header("User-Agent", "ps4upload")
            .header("Accept", accept)
            .call()
            .map_err(FetchError::Request)?;
        let status = resp.status().as_u16();
        if resp.status().is_success() {
            return Ok(resp);
        }
        if let Some(secs) = limited_for(status, resp.headers(), now()) {
            return Err(FetchError::Limited(secs));
        }
        let next = resp
            .headers()
            .get("location")
            .filter(|_| matches!(status, 301 | 302 | 303 | 307 | 308))
            .and_then(|v| v.to_str().ok())
            .and_then(|to| redirected(&current, to));
        match next {
            Some(next) => current = next,
            None => return Err(FetchError::Status(status)),
        }
    }
    Err(FetchError::Redirects)
}

/// A link as an error or the log may show it: without what follows `?` or `#`. A host's file link
/// can carry a signed token there, and the error text goes to the app, the log and bug reports.
fn shown(url: &str) -> &str {
    url.split(['?', '#']).next().unwrap_or(url)
}

/// A failed request in words that never carry a link: the errors that quote one (a redirect to a
/// malformed or plain-http address, which may be a signed one) are named only.
pub(crate) fn request_error(e: &ureq::Error) -> String {
    match e {
        ureq::Error::BadUri(_) => "bad address".into(),
        ureq::Error::RequireHttpsOnly(_) => "not an https address".into(),
        // What is wrong with the answer, without what it quotes of it after `: ` (a redirect's
        // address, a header).
        ureq::Error::Protocol(p) => {
            let said = p.to_string();
            said.split(": ").next().unwrap_or_default().to_string()
        }
        e => e.to_string(),
    }
}

/// A file named for the PS5 and not for the PS4 too: never offered to a PS4.
fn names_ps5(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.contains("ps5") && !n.contains("ps4")
}

/// The payload files of a release (.elf or .bin, none of them the PS5's), the one to take first:
/// those whose name holds `hint`, or without one the PS4's by name, then any .elf, then any .bin.
fn payload_files(assets: &[serde_json::Value], hint: &str) -> Vec<ReleaseFile> {
    let hint = hint.to_ascii_lowercase();
    let lower = |f: &ReleaseFile| f.name.to_ascii_lowercase();
    let mut out: Vec<ReleaseFile> = assets
        .iter()
        .map(|a| ReleaseFile {
            name: a["name"].as_str().unwrap_or("").to_string(),
            size: a["size"].as_u64().unwrap_or(0),
            url: a["browser_download_url"].as_str().unwrap_or("").to_string(),
            id: a["id"].as_u64().unwrap_or(0),
            sha256: a["digest"]
                .as_str()
                .and_then(|d| d.strip_prefix("sha256:"))
                .unwrap_or("")
                .to_ascii_lowercase(),
        })
        .filter(|f| {
            let n = lower(f);
            (n.ends_with(".elf") || n.ends_with(".bin")) && !names_ps5(&n) && n.contains(&hint)
        })
        .collect();
    if hint.is_empty() {
        out.sort_by_key(|f| {
            let n = lower(f);
            (!n.contains("ps4"), !n.ends_with(".elf"))
        });
    }
    out
}

/// What a releases list answered: kept for an hour, so opening Payloads does not ask every project
/// again (GitHub allows 60 questions an hour).
const RELEASES_KEPT: Duration = Duration::from_secs(60 * 60);
static RELEASES: Mutex<Vec<(String, Instant, Vec<Release>)>> = Mutex::new(Vec::new());

/// The source's releases, as read in the last hour when they were.
fn releases_kept_or_read(s: &Source) -> Result<Vec<Release>, Failure> {
    let key = releases_key(s);
    let kept = {
        let g = RELEASES.lock().unwrap_or_else(|e| e.into_inner());
        g.iter()
            .find(|(k, at, _)| *k == key && at.elapsed() < RELEASES_KEPT)
            .map(|(_, _, list)| list.clone())
    };
    match kept {
        Some(list) => Ok(list),
        None => releases_of(s),
    }
}

fn releases_key(s: &Source) -> String {
    format!(
        "{} {}",
        releases_api(&s.host, &s.owner, &s.repo),
        s.asset_hint
    )
}

/// A source's releases, newest first (as the host lists them).
fn releases_of(s: &Source) -> Result<Vec<Release>, Failure> {
    let url = releases_api(&s.host, &s.owner, &s.repo);
    let failed = |e: FetchError| Failure::new(s, &url, &e);
    // It answered, with something else than a list of releases.
    let odd = |why: String| Failure {
        reason: "source_error",
        message: format!("{url}: {why}"),
    };
    let resp = fetch(&|to| hop_allowed(s, to), &url, Kind::List, None).map_err(failed)?;
    let bytes = resp
        .into_body()
        .with_config()
        .limit(16 << 20)
        .read_to_vec()
        .map_err(|e| failed(FetchError::Request(e)))?;
    let v: serde_json::Value = serde_json::from_slice(&bytes).map_err(|e| odd(e.to_string()))?;
    let list = v
        .as_array()
        .ok_or_else(|| odd("not a list of releases".into()))?;
    let list: Vec<Release> = list
        .iter()
        .filter(|r| r["draft"].as_bool() != Some(true))
        .map(|r| {
            let assets = r["assets"].as_array().cloned().unwrap_or_default();
            let files = payload_files(&assets, &s.asset_hint);
            let a = files.first();
            Release {
                tag: r["tag_name"].as_str().unwrap_or("").to_string(),
                name: r["name"].as_str().unwrap_or("").to_string(),
                prerelease: r["prerelease"].as_bool().unwrap_or(false),
                published_at: r["published_at"].as_str().unwrap_or("").to_string(),
                asset: a.map(|a| a.name.clone()).unwrap_or_default(),
                asset_url: a.map(|a| a.url.clone()).unwrap_or_default(),
                size: a.map_or(0, |a| a.size),
                files,
            }
        })
        .filter(|r| !r.tag.is_empty())
        .collect();
    let key = releases_key(s);
    let mut g = RELEASES.lock().unwrap_or_else(|e| e.into_inner());
    g.retain(|(k, at, _)| *k != key && at.elapsed() < RELEASES_KEPT);
    g.push((key, Instant::now(), list.clone()));
    Ok(list)
}

fn find_source(root: &Path, id: &str) -> Result<Source, Box<Response>> {
    sources_of(root)
        .map_err(|e| Box::new(internal(e)))?
        .into_iter()
        .find(|s| s.id == id)
        .ok_or_else(|| Box::new(not_found(id)))
}

/// The source `id`, or the catalog entry of that id as one (not kept yet).
fn source_or_catalog(root: &Path, id: &str) -> Result<Source, Box<Response>> {
    find_source(root, id).or_else(|missing| {
        CATALOG
            .iter()
            .find(|c| c.id == id && !c.asset_hint.is_empty())
            .map(catalog_source)
            .ok_or(missing)
    })
}

/// Keeps `s` among the sources, when it is not one yet.
fn keep_source(root: &Path, s: &Source) -> Result<(), String> {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut all = sources_of(root)?;
    if all.iter().any(|x| x.id == s.id) {
        return Ok(());
    }
    all.push(s.clone());
    write_json(&root.join("sources.json"), &all)
}

/// `GET /api/payloads/sources/{id}/releases` → `{"releases":[{tag, name, prerelease,
/// published_at, asset, asset_url, size, files:[{name, size}]}]}`, as read in the last hour. `id`:
/// a source's, or a catalog entry's.
pub async fn releases(State(st): State<AppState>, UrlPath(id): UrlPath<String>) -> Response {
    let s = match root(&st).and_then(|r| source_or_catalog(&r, &id)) {
        Ok(s) => s,
        Err(r) => return *r,
    };
    match tokio::task::spawn_blocking(move || releases_kept_or_read(&s)).await {
        Ok(Ok(r)) => Json(json!({ "releases": r })).into_response(),
        Ok(Err(e)) => e.answer(),
        Err(_) => internal("reading the releases stopped"),
    }
}

#[derive(Deserialize, Default)]
pub struct DownloadBody {
    /// The release to take; left out, the newest that has a file to send (pre-releases too
    /// when the source has nothing else).
    #[serde(default)]
    tag: Option<String>,
    /// One of the release's `files`; left out, the build of the copy in use, or else the usual one.
    #[serde(default)]
    file: Option<String>,
}

/// The file of `r` to take when none was named: the build of the copy in use (`kept`), so an update
/// never swaps a build picked for one firmware for another. Its name is the same, or the same but
/// for the version in it. Without such a file, the usual one.
fn usual_file<'a>(r: &'a Release, kept: Option<&Version>) -> Option<&'a ReleaseFile> {
    let same_build = |v: &Version| {
        if let Some(f) = r.files.iter().find(|f| safe_name(&f.name) == v.file) {
            return Some(f);
        }
        let old = without_version(&v.file, &v.tag);
        let mut like = r
            .files
            .iter()
            .filter(|f| without_version(&safe_name(&f.name), &r.tag) == old);
        like.next().filter(|_| like.next().is_none())
    };
    kept.and_then(same_build).or_else(|| r.files.first())
}

/// `tool-1.05-14xx.elf` of release `v1.05` → `tool--14xx.elf`.
fn without_version(file: &str, tag: &str) -> String {
    let (file, tag) = (file.to_ascii_lowercase(), tag.to_ascii_lowercase());
    let number = tag.trim_start_matches('v');
    if number.is_empty() {
        return file;
    }
    file.replace(&format!("v{number}"), "").replace(number, "")
}

/// The newest release with a file, preferring full releases.
fn newest(list: &[Release]) -> Option<&Release> {
    list.iter()
        .find(|r| !r.asset_url.is_empty() && !r.prerelease)
        .or_else(|| list.iter().find(|r| !r.asset_url.is_empty()))
}

/// SHA-256 of `b` as lowercase hex.
pub fn sha256_hex(b: &[u8]) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(b)
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect()
}

fn safe_name(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || "-_.".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect::<String>()
        .trim_start_matches('.')
        .to_string()
}

/// The folder a release's file is kept in, below its source's folder: the tag made safe, never
/// empty or a dot name (`..` used to come out as `""`, the source's own folder), and a short hash
/// of the tag itself, so two tags that read the same once made safe (`v1/2`, `v1_2`) keep apart.
fn version_dir_name(tag: &str) -> String {
    let readable: String = safe_name(tag).chars().take(64).collect();
    let readable = readable.trim_matches('.');
    let readable = if readable.is_empty() {
        "release"
    } else {
        readable
    };
    format!("{readable}-{}", &sha256_hex(tag.as_bytes())[..8])
}

/// The folder `v`'s file is in, when that is one folder directly inside `source_dir` (and so
/// neither the source's own folder nor anything outside it): the one to remove with it.
fn own_version_dir(source_dir: &Path, v: &Version) -> Option<PathBuf> {
    let dir = Path::new(&v.path).parent()?;
    (dir.parent() == Some(source_dir)
        && dir
            .file_name()
            .is_some_and(|n| n != "." && n != ".." && !n.is_empty()))
    .then(|| dir.to_path_buf())
}

/// The oldest versions beyond [`KEEP_VERSIONS`] go, files and all: each one's own folder only,
/// and never one a kept version still uses.
fn evict_beyond_limit(source_dir: &Path, versions: &mut Vec<Version>) {
    while versions.len() > KEEP_VERSIONS {
        let Some(old) = versions.pop() else { break };
        let Some(old_dir) = own_version_dir(source_dir, &old) else {
            continue;
        };
        let shared = versions
            .iter()
            .any(|x| own_version_dir(source_dir, x).as_deref() == Some(old_dir.as_path()));
        if !shared {
            let _ = std::fs::remove_dir_all(&old_dir);
        }
    }
}

fn download_blocking(
    root: &Path,
    s: &Source,
    tag: Option<String>,
    file: Option<String>,
) -> Result<Version, Box<Response>> {
    download_inner(root, s, tag, file).map_err(Box::new)
}

/// Whether the downloaded `bytes` are the file the release lists, and a payload.
fn check_download(f: &ReleaseFile, bytes: &[u8]) -> Result<(), &'static str> {
    if f.size > 0 && f.size != bytes.len() as u64 {
        return Err("download_cut_short");
    }
    if !f.sha256.is_empty() && f.sha256 != sha256_hex(bytes) {
        return Err("checksum_mismatch");
    }
    if f.name.to_ascii_lowercase().ends_with(".elf") && !ps4upload_core::payload::is_elf(bytes) {
        return Err("not_payload");
    }
    Ok(())
}

/// How long github.com gets to start answering while there is another address to ask.
const GITHUB_PATIENCE: Duration = Duration::from_secs(8);

/// Where GitHub hands out the same file besides github.com, which some networks don't let through
/// while api.github.com and GitHub's file host answer. None for another host.
fn other_address(s: &Source, f: &ReleaseFile) -> Option<String> {
    (s.host == "github.com" && f.id != 0).then(|| {
        format!(
            "https://api.github.com/repos/{}/{}/releases/assets/{}",
            s.owner, s.repo, f.id
        )
    })
}

/// The bytes at `usual`; at `other` when `usual` gives no answer within `patience` or breaks off.
/// An answer is final, also a refusal, and when neither has the file the reason is `usual`'s.
fn read_file(
    allowed: &dyn Fn(&str) -> bool,
    usual: &str,
    other: Option<&str>,
    patience: Duration,
) -> Result<Vec<u8>, FetchError> {
    let read = |url: &str, patience: Option<Duration>| {
        fetch(allowed, url, Kind::File, patience)?
            .into_body()
            .with_config()
            .limit(MAX_BYTES + 1)
            .read_to_vec()
            .map_err(FetchError::Request)
    };
    let why = match read(usual, other.map(|_| patience)) {
        Err(FetchError::Request(e)) => e,
        done => return done,
    };
    let Some(other) = other else {
        return Err(FetchError::Request(why));
    };
    ps4upload_core::clog!(
        Info,
        "payloads",
        "{}: {}; asking {other}",
        shown(usual),
        request_error(&why)
    );
    // Slow, not silent: its usual time, when the other has nothing either.
    read(other, None).or_else(|_| match why {
        ureq::Error::Timeout(_) => read(usual, None),
        why => Err(FetchError::Request(why)),
    })
}

// Each early return is an answer for the client; boxed once, in download_blocking.
#[allow(clippy::result_large_err)]
fn download_inner(
    root: &Path,
    s: &Source,
    tag: Option<String>,
    file: Option<String>,
) -> Result<Version, Response> {
    let list = releases_of(s).map_err(Failure::answer)?;
    let r = match &tag {
        Some(t) => list.iter().find(|r| &r.tag == t).ok_or_else(|| {
            api_err(
                StatusCode::NOT_FOUND,
                "not_found",
                format!("no release {t}"),
            )
        })?,
        None => newest(&list).ok_or_else(|| {
            api_err(
                StatusCode::NOT_FOUND,
                "not_found",
                "no release has a .elf or .bin file to send",
            )
        })?,
    };
    let wanted = match &file {
        Some(n) => r.files.iter().find(|f| &f.name == n),
        None => {
            let k = kept_of(root, &s.id).map_err(internal)?;
            usual_file(r, k.versions.iter().find(|v| v.tag == k.current))
        }
    };
    let Some(f) = wanted.filter(|f| !f.url.is_empty()) else {
        return Err(api_err(
            StatusCode::NOT_FOUND,
            "not_found",
            format!("release {} has no such .elf or .bin file to send", r.tag),
        ));
    };
    let file = safe_name(&f.name);
    if file.is_empty() || !ps4upload_core::payload::is_payload_file_name(&file) {
        return Err(api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "the release's file is not a .elf or .bin",
        ));
    }
    let other = other_address(s, f);
    let allowed = |to: &str| hop_allowed(s, to);
    let bytes = read_file(&allowed, &f.url, other.as_deref(), GITHUB_PATIENCE).map_err(|e| {
        match e {
            // Some sites put a browser check in front of their files: a program is turned away
            // while a person in a browser gets the file. Said as it is, and not got around.
            FetchError::Status(403) => api_err(
                StatusCode::BAD_GATEWAY,
                "browser_only",
                format!("{}: HTTP 403, for a web browser only", shown(&f.url)),
            ),
            e @ FetchError::Refused(_) => {
                ps4upload_core::clog!(Warn, "payloads", "{}: {}: {e}", s.id, f.name);
                Failure::new(s, &f.name, &e).answer()
            }
            e => Failure::new(s, shown(&f.url), &e).answer(),
        }
    })?;
    if bytes.is_empty() || bytes.len() as u64 > MAX_BYTES {
        return Err(api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "the file is empty or bigger than a payload can be",
        ));
    }
    if let Err(reason) = check_download(f, &bytes) {
        return Err(api_err(
            StatusCode::BAD_GATEWAY,
            reason,
            format!("{} is not the file its release lists: not kept", f.name),
        ));
    }
    let dir = root.join(&s.id).join(version_dir_name(&r.tag));
    let path = dir.join(&file);
    std::fs::create_dir_all(&dir)
        .and_then(|_| std::fs::write(&path, &bytes))
        .map_err(|e| internal(format!("{}: {e}", path.display())))?;
    let v = Version {
        tag: r.tag.clone(),
        file,
        path: path.display().to_string(),
        size: bytes.len() as u64,
        downloaded_at: now(),
        sha256: sha256_hex(&bytes),
    };
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut k = kept_of(root, &s.id).map_err(internal)?;
    k.versions.retain(|x| x.tag != v.tag);
    k.versions.insert(0, v.clone());
    evict_beyond_limit(&root.join(&s.id), &mut k.versions);
    k.current = v.tag.clone();
    write_json(&root.join(&s.id).join("versions.json"), &k).map_err(internal)?;
    Ok(v)
}

/// The newest release of a catalog entry, downloaded and kept like any source's (the entry is
/// added as a source first when it is not one yet). For the offline sign-in (np_signin.rs).
pub(crate) async fn fetch_catalog_newest(
    st: &AppState,
    cid: &str,
) -> Result<Version, Box<Response>> {
    let root = root(st)?;
    let Some(c) = CATALOG.iter().find(|c| c.id == cid) else {
        return Err(Box::new(not_found(cid)));
    };
    let s = catalog_source(c);
    keep_source(&root, &s).map_err(|e| Box::new(internal(e)))?;
    match tokio::task::spawn_blocking(move || download_blocking(&root, &s, None, None)).await {
        Ok(r) => r,
        Err(_) => Err(Box::new(internal("the download stopped"))),
    }
}

/// `POST /api/payloads/sources/{id}/download {tag?, file?}` → the source (as listed), the download
/// now `current`: send its `path` with `POST /api/ps4/payloads/send`. `id`: a source's, or a catalog
/// entry's, which is kept as a source once it is downloaded.
pub async fn download(
    State(st): State<AppState>,
    UrlPath(id): UrlPath<String>,
    body: Option<Json<DownloadBody>>,
) -> Response {
    let root = match root(&st) {
        Ok(r) => r,
        Err(r) => return *r,
    };
    let s = match source_or_catalog(&root, &id) {
        Ok(s) => s,
        Err(r) => return *r,
    };
    let body = body.map(|b| b.0).unwrap_or_default();
    let tag = body.tag.filter(|t| !t.trim().is_empty());
    let file = body.file.filter(|f| !f.is_empty());
    let (r2, s2) = (root.clone(), s.clone());
    match tokio::task::spawn_blocking(move || download_blocking(&r2, &s2, tag, file)).await {
        Ok(Ok(v)) => {
            if let Err(e) = keep_source(&root, &s) {
                return internal(e);
            }
            ps4upload_core::clog!(
                Info,
                "payloads",
                "{} {} downloaded ({} bytes)",
                s.id,
                v.tag,
                v.size
            );
            Json(source_view(&root, &s)).into_response()
        }
        Ok(Err(r)) => *r,
        Err(_) => internal("the download stopped"),
    }
}

/// `POST /api/payloads/sources/{id}/rollback {tag?}` → the source (as listed): the kept copy
/// before the current one (or `tag`) is current again. Nothing kept to go back to: 409 `none`.
pub async fn rollback(
    State(st): State<AppState>,
    UrlPath(id): UrlPath<String>,
    body: Option<Json<DownloadBody>>,
) -> Response {
    let root = match root(&st) {
        Ok(r) => r,
        Err(r) => return *r,
    };
    let s = match find_source(&root, &id) {
        Ok(s) => s,
        Err(r) => return *r,
    };
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut k = match kept_of(&root, &id) {
        Ok(k) => k,
        Err(e) => return internal(e),
    };
    let want = body.and_then(|b| b.0.tag).filter(|t| !t.trim().is_empty());
    let target = match want {
        Some(t) => k.versions.iter().find(|v| v.tag == t),
        None => k
            .versions
            .iter()
            .position(|v| v.tag == k.current)
            .and_then(|i| k.versions.get(i + 1)),
    }
    .cloned();
    let Some(target) = target.filter(|t| Path::new(&t.path).is_file()) else {
        return api_err(
            StatusCode::CONFLICT,
            "none",
            "there is no earlier copy kept to go back to",
        );
    };
    k.current = target.tag.clone();
    if let Err(e) = write_json(&root.join(&id).join("versions.json"), &k) {
        return internal(e);
    }
    ps4upload_core::clog!(Info, "payloads", "{id} back to {}", target.tag);
    Json(source_view(&root, &s)).into_response()
}

#[derive(Deserialize)]
pub struct CheckQuery {
    /// Take what was read in the last hour instead of asking every project again.
    #[serde(default)]
    kept: bool,
}

/// The last update check, per source.
static LAST_CHECK: Mutex<Option<serde_json::Value>> = Mutex::new(None);

/// `POST /api/payloads/updates/check` → `{"checked_at", "updates":[{id, name, current, latest,
/// newer, error?}]}`: each source with a download, against its newest release. `?kept=true` takes
/// what was read in the last hour instead of asking again.
pub async fn check_updates(State(st): State<AppState>, Query(q): Query<CheckQuery>) -> Response {
    let root = match root(&st) {
        Ok(r) => r,
        Err(r) => return *r,
    };
    let r2 = root.clone();
    let rows = tokio::task::spawn_blocking(move || {
        sources_of(&r2)?
            .iter()
            .map(|s| {
                let k = kept_of(&r2, &s.id)?;
                let mut row = json!({
                    "id": s.id,
                    "name": s.name,
                    "current": k.current,
                    "latest": null,
                    "newer": false,
                });
                let read = if q.kept {
                    releases_kept_or_read(s)
                } else {
                    releases_of(s)
                };
                match read {
                    Ok(list) => {
                        if let Some(n) = newest(&list) {
                            row["latest"] = json!(n.tag);
                            row["newer"] = json!(
                                !k.current.is_empty()
                                    && n.tag != k.current
                                    && !k.versions.iter().any(|v| v.tag == n.tag)
                            );
                        }
                    }
                    Err(e) => row["error"] = json!(e.message),
                }
                Ok(row)
            })
            .collect::<Result<Vec<_>, String>>()
    })
    .await
    .unwrap_or_else(|_| Err("the check stopped".into()));
    let rows = match rows {
        Ok(rows) => rows,
        Err(e) => return internal(e),
    };
    let v = json!({ "checked_at": now(), "updates": rows });
    *LAST_CHECK.lock().unwrap_or_else(|e| e.into_inner()) = Some(v.clone());
    Json(v).into_response()
}

/// `GET /api/payloads/updates` → the last check (`checked_at` null before the first).
pub async fn updates() -> Response {
    let v = LAST_CHECK
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .unwrap_or_else(|| json!({ "checked_at": null, "updates": [] }));
    Json(v).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(files: &[ReleaseFile]) -> Vec<&str> {
        files.iter().map(|f| f.name.as_str()).collect()
    }

    #[test]
    fn a_link_to_a_catalog_project_takes_its_ps4_file() {
        let link = |owner: &str, repo: &str, hint: &str| {
            source_from_link(
                "github.com".into(),
                owner.into(),
                repo.into(),
                repo.into(),
                hint.into(),
            )
        };
        // nanoDNS names its PS5 build just nanodns.elf.
        let s = link("drakmor", "nanodns", "nanodns.elf");
        assert_eq!(
            (s.id.as_str(), s.asset_hint.as_str()),
            ("nanodns", "nanodns-ps4.elf")
        );
        assert_eq!(
            link("ItsJokerZz", "nexHEN", "PS4.bin").asset_hint,
            "PS4.bin"
        );
        // Another project whose name comes out as a catalog entry's id keeps apart from it.
        assert_eq!(link("np", "fake-signin", "").id, "source-np-fake-signin");
    }

    #[test]
    fn a_download_must_be_the_file_its_release_lists() {
        let elf = b"\x7fELF payload".to_vec();
        let file = |name: &str, size: u64, sha: String| ReleaseFile {
            name: name.into(),
            size,
            url: String::new(),
            id: 0,
            sha256: sha,
        };
        let n = elf.len() as u64;
        assert!(check_download(&file("a.elf", n, sha256_hex(&elf)), &elf).is_ok());
        assert!(check_download(&file("a.elf", 0, String::new()), &elf).is_ok());
        for (f, why) in [
            (file("a.elf", n + 1, String::new()), "download_cut_short"),
            (file("a.elf", n, sha256_hex(b"other")), "checksum_mismatch"),
        ] {
            assert_eq!(check_download(&f, &elf), Err(why));
        }
        let page = file("a.elf", 0, String::new());
        assert_eq!(check_download(&page, b"<html>"), Err("not_payload"));
        assert!(check_download(&file("a.bin", 0, String::new()), b"raw").is_ok());
    }

    /// Answers every connection with `reply` (nothing at all when it is empty); its address, and how
    /// often it was asked.
    fn host(reply: &'static str) -> (String, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
        use std::io::{Read, Write};
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/file.elf", l.local_addr().unwrap());
        let asked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let n = asked.clone();
        std::thread::spawn(move || {
            let mut open = Vec::new();
            for mut c in l.incoming().flatten() {
                n.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                if reply.is_empty() {
                    open.push(c);
                    continue;
                }
                let _ = c.read(&mut [0; 2048]);
                let _ = c.write_all(reply.as_bytes());
            }
        });
        (url, asked)
    }

    #[test]
    fn a_file_comes_from_githubs_other_address_only_when_the_usual_is_silent() {
        const FILE: &str = "HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\nfile";
        const CUT: &str = "HTTP/1.1 200 OK\r\nContent-Length: 9\r\nConnection: close\r\n\r\nfile";
        const GONE: &str =
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        let soon = Duration::from_millis(300);
        let asked = |n: &std::sync::Arc<std::sync::atomic::AtomicUsize>| {
            n.load(std::sync::atomic::Ordering::SeqCst)
        };
        let long = Duration::from_secs(20);
        // It answers: nobody else is asked, whatever the answer is.
        for (reply, good) in [(FILE, true), (GONE, false)] {
            let (other, n) = host(FILE);
            assert_eq!(
                read_file(&|_| true, &host(reply).0, Some(&other), long).is_ok(),
                good
            );
            assert_eq!(asked(&n), 0);
        }
        // Silent, not there, or broken off.
        let nobody = {
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            format!("http://{}/file.elf", l.local_addr().unwrap())
        };
        for (usual, patience) in [
            (host("").0, soon),
            (nobody.clone(), long),
            (host(CUT).0, long),
        ] {
            let (other, n) = host(FILE);
            assert_eq!(
                read_file(&|_| true, &usual, Some(&other), patience).unwrap(),
                b"file"
            );
            assert_eq!(asked(&n), 1);
        }
        // Neither has it: the reason is the usual address's.
        let e = read_file(&|_| true, &nobody, Some(&host(GONE).0), long).unwrap_err();
        assert!(matches!(e, FetchError::Request(_)), "{e}");
        assert!(read_file(&|_| true, &nobody, None, long).is_err());
    }

    fn source(host: &str) -> Source {
        Source {
            id: "x".into(),
            name: "x".into(),
            host: host.into(),
            owner: "o".into(),
            repo: "r".into(),
            asset_hint: String::new(),
        }
    }

    /// Answers a request for the releases with `list`, and any other with a redirect to `to`.
    fn release_server(list: impl Fn(&str) -> String, to: &str) -> String {
        use std::io::{Read, Write};
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", l.local_addr().unwrap());
        let (list, to) = (list(&base), to.to_string());
        std::thread::spawn(move || {
            for mut c in l.incoming().flatten() {
                let mut buf = [0; 4096];
                let n = c.read(&mut buf).unwrap_or(0);
                let answer = if String::from_utf8_lossy(&buf[..n]).contains("/api/v1/") {
                    let n = list.len();
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {n}\r\nConnection: close\r\n\r\n{list}"
                    )
                } else {
                    format!("HTTP/1.1 302 Found\r\nLocation: {to}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                };
                let _ = c.write_all(answer.as_bytes());
            }
        });
        base
    }

    /// The host of a source names the file's address, and can send the download on: never to
    /// something else on this computer, whose answer would be kept as the payload to send.
    #[test]
    fn a_release_cannot_point_the_download_at_this_computer() {
        const FILE: &str = "HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\nfile";
        let (other, asked) = host(FILE);
        let release = |url: &str| {
            json!([{"tag_name": "v1", "assets": [
                {"name": "x.bin", "size": 4, "browser_download_url": url}]}])
            .to_string()
        };
        let named = release_server(|_| release(&other), "/");
        let sent_on = release_server(|base| release(&format!("{base}/o/r/x.bin")), &other);
        let dir = crate::sources::test_dir("payload-hops");
        for base in [named, sent_on] {
            let s = source(&base);
            assert_eq!(releases_of(&s).unwrap()[0].asset, "x.bin");
            let kept = download_blocking(&dir, &s, None, None);
            assert!(kept.is_err(), "{base}");
        }
        assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 0);
        assert!(kept_of(&dir, "x").unwrap().versions.is_empty());
        // The same file on the source's own address is taken: a server at home.
        let own = source(other.trim_end_matches("/file.elf"));
        let got = read_file(&|to| hop_allowed(&own, to), &other, None, GITHUB_PATIENCE);
        assert_eq!(got.unwrap(), b"file");
    }

    /// A project that is gone, a server's limit and a file that takes long are not a connection
    /// that is down.
    #[test]
    fn a_failure_of_a_source_says_which_it_is() {
        const GONE: &str =
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        const BROKEN: &str = "HTTP/1.1 500 Oops\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        const PAGE: &str = "HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\npage";
        const LIMIT: &str = "HTTP/1.1 403 Forbidden\r\nX-RateLimit-Remaining: 0\r\n\
             Retry-After: 1801\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        let asked = |reply: &'static str| {
            let at = host(reply).0;
            releases_of(&source(at.trim_end_matches("/file.elf"))).unwrap_err()
        };
        assert_eq!(asked(GONE).reason, "not_found");
        assert_eq!(asked(BROKEN).reason, "source_error");
        assert_eq!(asked(PAGE).reason, "source_error");
        let limit = asked(LIMIT);
        assert!(
            limit.message.contains("again in 31 min"),
            "{}",
            limit.message
        );
        let nobody = releases_of(&source("http://127.0.0.1:1")).unwrap_err();
        assert_eq!(nobody.reason, "repos_unreachable");
        let github = Failure::new(&source("github.com"), "x", &FetchError::Limited(0));
        assert_eq!(github.reason, "rate_limited");

        let mut h = ureq::http::HeaderMap::new();
        assert_eq!(limited_for(403, &h, 100), None, "a plain refusal");
        h.insert("x-ratelimit-remaining", "0".parse().unwrap());
        assert_eq!(limited_for(403, &h, 100), Some(0));
        h.insert("x-ratelimit-reset", "160".parse().unwrap());
        assert_eq!(limited_for(429, &h, 100), Some(60));
        assert_eq!(limited_for(404, &h, 100), None);

        // A file may take as long as bytes keep coming; a list may not.
        assert_eq!(agent(Kind::File).config().timeouts().global, None);
        assert!(agent(Kind::File)
            .config()
            .timeouts()
            .recv_response
            .is_some());
        assert!(agent(Kind::List).config().timeouts().global.is_some());
    }

    /// A list that is there and can't be read is not an empty one: a source added then would be
    /// the only one left.
    #[test]
    fn a_list_that_cannot_be_read_is_not_written_over() {
        let dir = crate::sources::test_dir("payload-lists");
        assert!(sources_of(&dir).unwrap().is_empty(), "none yet");
        // A folder in its place, as a file another program holds or one of another user would be.
        std::fs::create_dir_all(dir.join("sources.json")).unwrap();
        std::fs::create_dir_all(dir.join("x").join("versions.json")).unwrap();
        assert!(sources_of(&dir).is_err());
        assert!(kept_of(&dir, "x").is_err());
        assert!(keep_source(&dir, &source("github.com")).is_err());
        assert!(dir.join("sources.json").is_dir());
    }

    #[test]
    fn a_source_fetches_from_its_own_server_and_the_internet_only() {
        let allowed = |host: &str, url: &str| hop_allowed(&source(host), url);
        for url in [
            "https://api.github.com/repos/o/r/releases",
            "https://github.com/o/r/releases/download/1/a.elf",
            "https://release-assets.githubusercontent.com/x?sig=1",
        ] {
            assert!(allowed("github.com", url), "{url}");
        }
        for url in [
            "http://github.com/o/r",
            "https://github.com:8443/o/r",
            "https://github.com.evil.example/x",
            "https://notgithub.com/x",
            "https://files.example/x",
        ] {
            assert!(!allowed("github.com", url), "{url}");
        }
        // Another server may keep its files elsewhere on the internet.
        assert!(allowed("git.example.org", "https://files.example/x?sig=1"));
        for own in [
            "http://192.168.1.5:3000",
            "gitea.lan:3000",
            "git.example.org",
        ] {
            assert!(
                allowed(own, &format!("{}/o/r/x.elf", web_base(own))),
                "{own}"
            );
            for url in [
                "http://127.0.0.1:19310/api/x",
                "https://127.0.0.1/x",
                "https://127.1/x",
                "https://0x7f.1/x",
                "https://[::1]/x",
                "https://localhost/x",
                "https://192.168.1.6/x",
                "https://169.254.169.254/x",
                "https://nas.local/x",
                "https://git.example.org@127.0.0.1/x",
                "http://files.example/x",
                "file:///etc/passwd",
            ] {
                assert!(!allowed(own, url), "{own} to {url}");
            }
        }
        assert_eq!(
            redirected("https://a:1/x?y", "/z").as_deref(),
            Some("https://a:1/z")
        );
        assert_eq!(
            redirected("https://a/x", "//b/z").as_deref(),
            Some("https://b/z")
        );
        assert_eq!(redirected("https://a/x", "z"), None);
    }

    #[test]
    fn only_github_has_another_address() {
        let entry = source;
        let list = [serde_json::json!({"name": "a.elf", "id": 77, "size": 1,
            "browser_download_url": "https://github.com/o/r/releases/download/1/a.elf"})];
        let f = &payload_files(&list, "")[0];
        assert_eq!(
            other_address(&entry("github.com"), f).as_deref(),
            Some("https://api.github.com/repos/o/r/releases/assets/77")
        );
        assert_eq!(other_address(&entry("git.example.org"), f), None);
        let f = &payload_files(&[serde_json::json!({"name": "a.elf"})], "")[0];
        assert_eq!(other_address(&entry("github.com"), f), None);
    }

    #[test]
    fn an_error_never_shows_a_links_token() {
        let signed = "https://files.example/a/tool.elf?X-Amz-Signature=SECRET&x=1#frag";
        assert_eq!(shown(signed), "https://files.example/a/tool.elf");
        assert_eq!(shown("https://h/o/r/tool.bin"), "https://h/o/r/tool.bin");
        for e in [
            ureq::Error::BadUri(signed.into()),
            ureq::Error::RequireHttpsOnly(signed.into()),
        ] {
            assert!(!request_error(&e).contains("SECRET"), "{e}");
        }
        assert_eq!(
            request_error(&ureq::Error::StatusCode(404)),
            "http status: 404"
        );
    }

    /// Going back takes a kept .bin as it is: only a .elf download is checked for the ELF magic,
    /// and going back checks nothing but that the file is still there.
    #[test]
    fn a_raw_bin_is_never_refused_for_not_being_an_elf() {
        let bin = ReleaseFile {
            name: "loader.BIN".into(),
            size: 3,
            url: String::new(),
            id: 0,
            sha256: String::new(),
        };
        assert!(check_download(&bin, b"raw").is_ok());
    }

    #[test]
    fn every_tag_gets_its_own_folder() {
        let names: Vec<String> = [".", "..", "...", "", "v1/2", "v1_2", "v1.0"]
            .iter()
            .map(|t| version_dir_name(t))
            .collect();
        for n in &names {
            assert!(!n.is_empty() && !n.starts_with('.'), "{n}");
            assert!(!n.contains('/') && !n.contains('\\'), "{n}");
        }
        let unique: std::collections::HashSet<_> = names.iter().collect();
        assert_eq!(unique.len(), names.len(), "{names:?}");
        assert!(names[0].starts_with("release-"), "{}", names[0]);
        assert!(names[6].starts_with("v1.0-"), "{}", names[6]);
        assert_eq!(version_dir_name("v1.0"), names[6]);
    }

    #[test]
    fn eviction_removes_only_that_versions_own_folder() {
        let root = crate::test_tmp::temp_path(format!("ps4u-evict-{}", std::process::id()));
        let src = root.join("src1");
        let version = |tag: &str| {
            let dir = src.join(version_dir_name(tag));
            std::fs::create_dir_all(&dir).unwrap();
            let path = dir.join("p.elf");
            std::fs::write(&path, b"x").unwrap();
            Version {
                tag: tag.into(),
                file: "p.elf".into(),
                path: path.display().to_string(),
                size: 1,
                downloaded_at: 0,
                sha256: String::new(),
            }
        };
        let mut versions: Vec<Version> = ["4", "3", "2"].iter().map(|t| version(t)).collect();
        // The oldest: a tag that made safe used to be the source's own folder, and an entry from
        // an older engine whose file sits right in it.
        versions.push(version(".."));
        versions.push(Version {
            path: src.join("legacy.elf").display().to_string(),
            ..version("...")
        });
        std::fs::write(src.join("legacy.elf"), b"x").unwrap();
        std::fs::write(src.join("versions.json"), b"{}").unwrap();
        evict_beyond_limit(&src, &mut versions);
        assert_eq!(versions.len(), KEEP_VERSIONS);
        for v in &versions {
            assert!(Path::new(&v.path).is_file(), "{} went", v.tag);
        }
        assert!(!src.join(version_dir_name("..")).exists());
        assert!(src.join("versions.json").is_file());
        assert!(src.join("legacy.elf").is_file());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn nexhen_sends_its_ps4_elf_and_never_the_ps5_one() {
        let assets: Vec<serde_json::Value> = ["nexHEN-PS4.bin", "nexHEN-PS4.elf", "nexHEN-PS5.elf"]
            .iter()
            .map(|n| serde_json::json!({ "name": n }))
            .collect();
        let hint = CATALOG
            .iter()
            .find(|c| c.id == "nexhen")
            .unwrap()
            .asset_hint;
        assert_eq!(names(&payload_files(&assets, hint)), ["nexHEN-PS4.elf"]);
        // No catalog entry sends a PS5 build.
        for c in CATALOG {
            assert!(
                !c.asset_hint.to_ascii_lowercase().contains("ps5"),
                "{}",
                c.id
            );
        }
    }

    #[test]
    fn an_update_keeps_the_build_that_was_picked() {
        let release = |tag: &str, names: &[&str]| Release {
            tag: tag.into(),
            name: tag.into(),
            prerelease: false,
            published_at: String::new(),
            asset: String::new(),
            asset_url: String::new(),
            size: 0,
            files: names
                .iter()
                .map(|n| ReleaseFile {
                    name: n.to_string(),
                    size: 1,
                    url: "http://x".into(),
                    id: 0,
                    sha256: String::new(),
                })
                .collect(),
        };
        let kept = |tag: &str, file: &str| Version {
            tag: tag.into(),
            file: file.into(),
            path: String::new(),
            size: 1,
            downloaded_at: 0,
            sha256: String::new(),
        };
        let pick = |r: &Release, k: Option<&Version>| usual_file(r, k).map(|f| f.name.clone());
        let r = release("v1.06", &["tool.elf", "tool-14xx.elf"]);
        // Nothing here yet: the usual one.
        assert_eq!(pick(&r, None).as_deref(), Some("tool.elf"));
        assert_eq!(
            pick(&r, Some(&kept("v1.05", "tool-14xx.elf"))).as_deref(),
            Some("tool-14xx.elf")
        );
        assert_eq!(
            pick(&r, Some(&kept("v1.05", "tool.elf"))).as_deref(),
            Some("tool.elf")
        );
        // The version is part of the name.
        let r = release("v1.06", &["tool-1.06.elf", "tool-1.06-14xx.elf"]);
        assert_eq!(
            pick(&r, Some(&kept("v1.05", "tool-1.05-14xx.elf"))).as_deref(),
            Some("tool-1.06-14xx.elf")
        );
        // That build is gone: the usual one.
        assert_eq!(
            pick(&r, Some(&kept("v1.05", "other.elf"))).as_deref(),
            Some("tool-1.06.elf")
        );
        assert_eq!(
            pick(&release("v2", &[]), Some(&kept("v1", "tool.elf"))),
            None
        );
    }

    #[test]
    fn repository_pages_and_assets() {
        assert_eq!(
            parse_repo_url("https://github.com/ps5-payload-dev/ftpsrv/"),
            Some((
                "github.com".into(),
                "ps5-payload-dev".into(),
                "ftpsrv".into()
            ))
        );
        assert_eq!(
            parse_repo_url("http://192.168.1.5:3000/me/tool.git"),
            Some(("http://192.168.1.5:3000".into(), "me".into(), "tool".into()))
        );
        assert_eq!(parse_repo_url("https://github.com/only-owner"), None);
        assert_eq!(parse_repo_url("ftp://x/a/b"), None);
        assert_eq!(parse_repo_url("https://github.com/a/../b"), None);
        assert_eq!(
            releases_api("github.com", "o", "r"),
            "https://api.github.com/repos/o/r/releases?per_page=20"
        );
        assert_eq!(
            releases_api("git.example.org", "o", "r"),
            "https://git.example.org/api/v1/repos/o/r/releases?limit=20"
        );
        let assets: Vec<serde_json::Value> = serde_json::from_value(json!([
            {"name": "ftpsrv-ps5.elf"}, {"name": "ftpsrv-ps4.elf"}, {"name": "notes.txt"}
        ]))
        .unwrap();
        // Never the PS5's, whatever the hint.
        for hint in ["ftpsrv-ps4", "", "ftpsrv"] {
            assert_eq!(names(&payload_files(&assets, hint)), ["ftpsrv-ps4.elf"]);
        }
        assert!(payload_files(&assets, "nothing").is_empty());
        assert!(payload_files(&assets, "ps5").is_empty());
        let plain: Vec<serde_json::Value> = serde_json::from_value(json!([
            {"name": "tool.bin"}, {"name": "tool.elf"}, {"name": "tool-ps4.bin"}
        ]))
        .unwrap();
        assert_eq!(
            names(&payload_files(&plain, "")),
            ["tool-ps4.bin", "tool.elf", "tool.bin"]
        );
        // Every catalog entry with a file names a PS4 build and a real project page.
        for c in CATALOG {
            assert!(c.homepage.starts_with("https://"), "{}", c.id);
            assert!(!c.asset_hint.contains("ps5"), "{}", c.id);
        }
    }
}
