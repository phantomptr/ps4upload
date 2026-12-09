//! Payload catalog, sources, updates and rollback, all feeding the existing send
//! (`POST /api/ps4/payloads/send`, which takes a file on this computer).
//!
//! - The **catalog** (`GET /api/payloads/catalog`) is a short, curated list of known PS4 payloads
//!   with their project and release pages. It is a list of links: nothing in it is downloaded by
//!   itself, and no payload ships with the app.
//! - A **source** is a GitHub or Gitea/Forgejo repository the user adds (a catalog entry can be
//!   added as one in a click). Its releases are read when asked, and its .elf/.bin is downloaded
//!   only when asked (`POST /api/payloads/sources/{id}/download`), into
//!   `<data>/payloads/<id>/<tag>/<file>`.
//! - **Updates**: `POST /api/payloads/updates/check` reads each downloaded source's newest release
//!   and says whether it is newer than the copy here; `GET /api/payloads/updates` is the last check.
//! - **Rollback**: the last [`KEEP_VERSIONS`] downloads of each source are kept;
//!   `POST /api/payloads/sources/{id}/rollback` makes the one before the current one current again.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use axum::extract::{Path as UrlPath, State};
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
        homepage: "https://git.etawen.dev/earthonion/np-fake-signin",
    },
];

/// `GET /api/payloads/catalog` → `{"payloads":[{id, name, role, host, owner, repo, asset_hint,
/// homepage, releases_url}]}`.
pub async fn catalog() -> Response {
    let list: Vec<_> = CATALOG
        .iter()
        .map(|c| {
            let mut v = serde_json::to_value(c).unwrap_or_default();
            v["releases_url"] = json!(releases_page(c.host, c.owner, c.repo));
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

fn read_json<T: for<'a> Deserialize<'a> + Default>(p: &Path) -> T {
    std::fs::read(p)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn write_json<T: Serialize>(p: &Path, v: &T) -> Result<(), String> {
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
    }
    let tmp = p.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(v).unwrap_or_default())
        .and_then(|_| std::fs::rename(&tmp, p))
        .map_err(|e| format!("{}: {e}", p.display()))
}

fn sources_of(root: &Path) -> Vec<Source> {
    read_json(&root.join("sources.json"))
}

fn kept_of(root: &Path, id: &str) -> Kept {
    read_json(&root.join(id).join("versions.json"))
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
    let k = kept_of(root, &s.id);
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
    let list: Vec<_> = sources_of(&root)
        .iter()
        .map(|s| source_view(&root, s))
        .collect();
    Json(json!({ "sources": list })).into_response()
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
        Source {
            id: c.id.into(),
            name: c.name.into(),
            host: c.host.into(),
            owner: c.owner.into(),
            repo: c.repo.into(),
            asset_hint: c.asset_hint.into(),
        }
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
        Source {
            id: slug(&format!("{owner}-{repo}")),
            name,
            host,
            owner,
            repo,
            asset_hint: b.asset_hint.unwrap_or_default().trim().to_string(),
        }
    };
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut all = sources_of(&root);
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
    let mut all = sources_of(&root);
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

fn agent() -> ureq::Agent {
    ureq::Agent::new_with_config(
        ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(60)))
            .build(),
    )
}

/// The file of a release to take: one whose name holds `hint`, else the first .elf, else .bin.
fn pick_asset<'a>(assets: &'a [serde_json::Value], hint: &str) -> Option<&'a serde_json::Value> {
    let name = |a: &serde_json::Value| a["name"].as_str().unwrap_or("").to_ascii_lowercase();
    let payload = |a: &&serde_json::Value| {
        let n = name(a);
        n.ends_with(".elf") || n.ends_with(".bin")
    };
    if !hint.is_empty() {
        let h = hint.to_ascii_lowercase();
        return assets.iter().filter(payload).find(|a| name(a).contains(&h));
    }
    assets
        .iter()
        .find(|a| name(a).ends_with(".elf"))
        .or_else(|| assets.iter().find(|a| name(a).ends_with(".bin")))
}

/// A source's releases, newest first (as the host lists them).
fn releases_of(s: &Source) -> Result<Vec<Release>, String> {
    let url = releases_api(&s.host, &s.owner, &s.repo);
    let resp = agent()
        .get(&url)
        .header("User-Agent", "ps4upload")
        .header("Accept", "application/json")
        .call()
        .map_err(|e| format!("{url}: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("{url}: HTTP {}", resp.status().as_u16()));
    }
    let bytes = resp
        .into_body()
        .with_config()
        .limit(16 << 20)
        .read_to_vec()
        .map_err(|e| format!("{url}: {e}"))?;
    let v: serde_json::Value = serde_json::from_slice(&bytes).map_err(|e| format!("{url}: {e}"))?;
    let list = v
        .as_array()
        .ok_or_else(|| format!("{url}: not a list of releases"))?;
    Ok(list
        .iter()
        .filter(|r| r["draft"].as_bool() != Some(true))
        .map(|r| {
            let assets = r["assets"].as_array().cloned().unwrap_or_default();
            let a = pick_asset(&assets, &s.asset_hint);
            Release {
                tag: r["tag_name"].as_str().unwrap_or("").to_string(),
                name: r["name"].as_str().unwrap_or("").to_string(),
                prerelease: r["prerelease"].as_bool().unwrap_or(false),
                published_at: r["published_at"].as_str().unwrap_or("").to_string(),
                asset: a.and_then(|a| a["name"].as_str()).unwrap_or("").to_string(),
                asset_url: a
                    .and_then(|a| a["browser_download_url"].as_str())
                    .unwrap_or("")
                    .to_string(),
                size: a.and_then(|a| a["size"].as_u64()).unwrap_or(0),
            }
        })
        .filter(|r| !r.tag.is_empty())
        .collect())
}

fn find_source(root: &Path, id: &str) -> Result<Source, Box<Response>> {
    sources_of(root)
        .into_iter()
        .find(|s| s.id == id)
        .ok_or_else(|| Box::new(not_found(id)))
}

fn unreachable(e: String) -> Response {
    api_err(StatusCode::BAD_GATEWAY, "repos_unreachable", e)
}

/// `GET /api/payloads/sources/{id}/releases` → `{"releases":[{tag, name, prerelease,
/// published_at, asset, asset_url, size}]}`.
pub async fn releases(State(st): State<AppState>, UrlPath(id): UrlPath<String>) -> Response {
    let s = match root(&st).and_then(|r| find_source(&r, &id)) {
        Ok(s) => s,
        Err(r) => return *r,
    };
    match tokio::task::spawn_blocking(move || releases_of(&s)).await {
        Ok(Ok(r)) => Json(json!({ "releases": r })).into_response(),
        Ok(Err(e)) => unreachable(e),
        Err(_) => internal("reading the releases stopped"),
    }
}

#[derive(Deserialize, Default)]
pub struct DownloadBody {
    /// The release to take; left out, the newest that has a file to send (pre-releases too
    /// when the source has nothing else).
    #[serde(default)]
    tag: Option<String>,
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
) -> Result<Version, Box<Response>> {
    download_inner(root, s, tag).map_err(Box::new)
}

// Each early return is an answer for the client; boxed once, in download_blocking.
#[allow(clippy::result_large_err)]
fn download_inner(root: &Path, s: &Source, tag: Option<String>) -> Result<Version, Response> {
    let list = releases_of(s).map_err(unreachable)?;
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
    if r.asset_url.is_empty() {
        return Err(api_err(
            StatusCode::NOT_FOUND,
            "not_found",
            format!("release {} has no .elf or .bin file to send", r.tag),
        ));
    }
    let file = safe_name(&r.asset);
    if file.is_empty() || !ps4upload_core::payload::is_payload_file_name(&file) {
        return Err(api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "the release's file is not a .elf or .bin",
        ));
    }
    let resp = agent()
        .get(&r.asset_url)
        .header("User-Agent", "ps4upload")
        .call()
        .map_err(|e| unreachable(format!("{}: {e}", r.asset_url)))?;
    let bytes = resp
        .into_body()
        .with_config()
        .limit(MAX_BYTES + 1)
        .read_to_vec()
        .map_err(|e| unreachable(format!("{}: {e}", r.asset_url)))?;
    if bytes.is_empty() || bytes.len() as u64 > MAX_BYTES {
        return Err(api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "the file is empty or bigger than a payload can be",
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
    let mut k = kept_of(root, &s.id);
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
    let s = Source {
        id: c.id.into(),
        name: c.name.into(),
        host: c.host.into(),
        owner: c.owner.into(),
        repo: c.repo.into(),
        asset_hint: c.asset_hint.into(),
    };
    {
        let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut all = sources_of(&root);
        if !all.iter().any(|x| x.id == s.id) {
            all.push(s.clone());
            write_json(&root.join("sources.json"), &all).map_err(|e| Box::new(internal(e)))?;
        }
    }
    match tokio::task::spawn_blocking(move || download_blocking(&root, &s, None)).await {
        Ok(r) => r,
        Err(_) => Err(Box::new(internal("the download stopped"))),
    }
}

/// `POST /api/payloads/sources/{id}/download {tag?}` → the source (as listed), the download now
/// `current`: send its `path` with `POST /api/ps4/payloads/send`.
pub async fn download(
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
    let tag = body.and_then(|b| b.0.tag).filter(|t| !t.trim().is_empty());
    let (r2, s2) = (root.clone(), s.clone());
    match tokio::task::spawn_blocking(move || download_blocking(&r2, &s2, tag)).await {
        Ok(Ok(v)) => {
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
    let mut k = kept_of(&root, &id);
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

/// The last update check, per source.
static LAST_CHECK: Mutex<Option<serde_json::Value>> = Mutex::new(None);

/// `POST /api/payloads/updates/check` → `{"checked_at", "updates":[{id, name, current, latest,
/// newer, error?}]}`: each source with a download, against its newest release.
pub async fn check_updates(State(st): State<AppState>) -> Response {
    let root = match root(&st) {
        Ok(r) => r,
        Err(r) => return *r,
    };
    let r2 = root.clone();
    let rows = tokio::task::spawn_blocking(move || {
        sources_of(&r2)
            .iter()
            .map(|s| {
                let k = kept_of(&r2, &s.id);
                let mut row = json!({
                    "id": s.id,
                    "name": s.name,
                    "current": k.current,
                    "latest": null,
                    "newer": false,
                });
                match releases_of(s) {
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
                    Err(e) => row["error"] = json!(e),
                }
                row
            })
            .collect::<Vec<_>>()
    })
    .await
    .unwrap_or_default();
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
        let root = std::env::temp_dir().join(format!("ps4u-evict-{}", std::process::id()));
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
        assert_eq!(pick_asset(&assets, hint).unwrap()["name"], "nexHEN-PS4.elf");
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
        assert_eq!(
            pick_asset(&assets, "ftpsrv-ps4").unwrap()["name"],
            "ftpsrv-ps4.elf"
        );
        assert_eq!(pick_asset(&assets, "").unwrap()["name"], "ftpsrv-ps5.elf");
        assert!(pick_asset(&assets, "nothing").is_none());
        // Every catalog entry with a file names a PS4 build and a real project page.
        for c in CATALOG {
            assert!(c.homepage.starts_with("https://"), "{}", c.id);
            assert!(!c.asset_hint.contains("ps5"), "{}", c.id);
        }
    }
}
