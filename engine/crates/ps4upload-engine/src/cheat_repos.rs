//! Cheat repositories: GoldHEN cheat files from the public community repositories, found for the
//! games installed on a PS4 and added through the usual cheats path (`cheats::add`).
//!
//! `GET /api/cheats/repos` lists the repositories, `GET /api/cheats/repos/search?q=` finds files by
//! title ID or game name, `GET /api/ps4/cheats/available?addr=` lists, for each installed game,
//! the files the repositories have for it (and which ones are for the installed version), and
//! `POST /api/ps4/cheats/download {addr, repo_id, filename}` fetches one to this computer and
//! queues its upload to where GoldHEN reads it.
//!
//! The repositories are the PS4 ones of the sibling project's list: the GoldHEN repository
//! publishes index files (`json.txt`, `shn.txt`, `mc4.txt`, one `<file>=<game>` per line); the
//! HEN cheats collection publishes none and is listed through GitHub's git-trees API (rate
//! limited, so a listing is kept an hour). Only PS4 title IDs are kept. Nothing is ever sent
//! anywhere but these two hosts' plain GET requests.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::{api_err, missing_addr, need_addr, no_client, AppState};

/// One community repository of cheat files.
#[derive(Debug, Clone, Serialize)]
pub struct Repo {
    pub id: String,
    pub name: String,
    /// Its page, for the app's link.
    pub url: String,
    /// Where the index files are (`json.txt`, ...); with no index files, `tree_api` lists it.
    #[serde(skip)]
    pub raw_base: String,
    #[serde(skip)]
    pub index_files: Vec<String>,
    /// Where the `json/`, `shn/`, `mc4/` folders are.
    #[serde(skip)]
    pub content_base: String,
    #[serde(skip)]
    pub tree_api: String,
    /// The folder inside the tree holding the format folders (`cheats/`).
    #[serde(skip)]
    pub tree_prefix: String,
}

/// The PS4 repositories, in the order a file name found in two is credited to.
pub fn repos() -> Vec<Repo> {
    #[cfg(test)]
    if let Some(r) = TEST_REPOS.lock().unwrap().clone() {
        return r;
    }
    vec![
        Repo {
            id: "goldhen".into(),
            name: "GoldHEN/GoldHEN_Cheat_Repository".into(),
            url: "https://github.com/GoldHEN/GoldHEN_Cheat_Repository".into(),
            raw_base: "https://raw.githubusercontent.com/GoldHEN/GoldHEN_Cheat_Repository/main/"
                .into(),
            index_files: vec!["json.txt".into(), "shn.txt".into(), "mc4.txt".into()],
            content_base:
                "https://raw.githubusercontent.com/GoldHEN/GoldHEN_Cheat_Repository/main/".into(),
            tree_api: String::new(),
            tree_prefix: String::new(),
        },
        Repo {
            id: "henmix".into(),
            name: "TeeKay87/HEN-Cheats-Collection".into(),
            url: "https://github.com/TeeKay87/HEN-Cheats-Collection".into(),
            raw_base: "https://raw.githubusercontent.com/TeeKay87/HEN-Cheats-Collection/master/"
                .into(),
            index_files: Vec::new(),
            content_base:
                "https://raw.githubusercontent.com/TeeKay87/HEN-Cheats-Collection/master/cheats/"
                    .into(),
            tree_api:
                "https://api.github.com/repos/TeeKay87/HEN-Cheats-Collection/git/trees/master?recursive=1"
                    .into(),
            tree_prefix: "cheats/".into(),
        },
    ]
}

#[cfg(test)]
pub(crate) static TEST_REPOS: Mutex<Option<Vec<Repo>>> = Mutex::new(None);

/// One file a repository has.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Entry {
    pub filename: String,
    /// The game's name from the index ("" for a repository listed through its tree).
    pub game_title: String,
    /// "json" | "shn" | "mc4"
    pub format: String,
    pub repo_id: String,
    pub title_id: String,
    /// The game version the file is for ("01.07"); "" when its name does not say.
    pub game_version: String,
}

/// A PS4 title ID (CUSA, PLAS, PCJS, ...): four letters and five digits, never a PS5 one (PPSA).
pub fn ps4_title(id: &str) -> bool {
    crate::games::title_id_ok(id) && !id.starts_with("PPSA")
}

/// `CUSA00004_01.07[_2].json` → (title ID, version); empty strings when the name does not fit.
pub fn parse_filename(filename: &str) -> (String, String) {
    let stem = filename.rsplit_once('.').map_or(filename, |(head, _)| head);
    let mut parts = stem.split('_');
    let Some(title) = parts.next() else {
        return (String::new(), String::new());
    };
    let id = title.as_bytes();
    let looks = id.len() == 9
        && id[..4].iter().all(u8::is_ascii_alphabetic)
        && id[4..].iter().all(u8::is_ascii_digit);
    if !looks {
        return (String::new(), String::new());
    }
    let version = parts
        .next()
        .filter(|v| {
            !v.is_empty() && v.chars().all(|c| c.is_ascii_digit() || c == '.') && v.contains('.')
        })
        .unwrap_or("")
        .to_string();
    (title.to_ascii_uppercase(), version)
}

/// `filename=game title`; blank and `#` lines skipped.
pub fn parse_index_line(line: &str) -> Option<(String, String)> {
    let line = line.trim();
    if line.is_empty() || line.starts_with('#') {
        return None;
    }
    let (filename, title) = line.split_once('=')?;
    let filename = filename.trim();
    (!filename.is_empty()).then(|| (filename.to_string(), title.trim().to_string()))
}

fn format_from_index(index: &str) -> &'static str {
    match index {
        "shn.txt" => "shn",
        "mc4.txt" => "mc4",
        _ => "json",
    }
}

/// Exactly `<prefix><format>/<file>`, the file's extension agreeing with its folder.
pub fn tree_entry(path: &str, prefix: &str) -> Option<(String, &'static str)> {
    let (dir, filename) = path.strip_prefix(prefix)?.split_once('/')?;
    if filename.is_empty() || filename.contains('/') {
        return None;
    }
    let format = match dir {
        "json" => "json",
        "shn" => "shn",
        "mc4" => "mc4",
        _ => return None,
    };
    let ext = filename.rsplit_once('.')?.1;
    ext.eq_ignore_ascii_case(format)
        .then(|| (filename.to_string(), format))
}

/// The most one index, listing or cheat file may be.
const FETCH_MAX: u64 = 64 << 20;
/// An index or listing is read again after this long.
const KEEP: Duration = Duration::from_secs(3600);
/// And one of which a part could not be read.
const KEEP_PART: Duration = Duration::from_secs(60);

fn fetch(url: &str) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(20)))
        .build();
    let agent = ureq::Agent::new_with_config(config);
    let resp = agent
        .get(url)
        .header("User-Agent", "ps4upload")
        .call()
        .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    resp.into_body()
        .into_reader()
        .take(FETCH_MAX + 1)
        .read_to_end(&mut out)
        .map_err(|e| e.to_string())?;
    if out.len() as u64 > FETCH_MAX {
        return Err(format!("{url} is too big"));
    }
    Ok(out)
}

/// (filename, game title, format) of each file of one repository.
type Listing = Arc<Vec<(String, String, String)>>;

/// When it was read, the listing, and what of it could not be read.
type Kept = Mutex<HashMap<String, (Instant, Listing, Option<String>)>>;

fn kept() -> &'static Kept {
    static K: OnceLock<Kept> = OnceLock::new();
    K.get_or_init(Default::default)
}

/// One repository's (filename, game title, format) list, from the cache while it is fresh, and why
/// a part of it is missing when one is.
fn listing(repo: &Repo) -> Result<(Listing, Option<String>), String> {
    let key = format!("{}|{}", repo.id, repo.raw_base);
    if let Some((at, v, missing)) = kept().lock().unwrap().get(&key).cloned() {
        let keep = if missing.is_none() { KEEP } else { KEEP_PART };
        if at.elapsed() < keep {
            return Ok((v, missing));
        }
    }
    let mut missing = None;
    let mut out = Vec::new();
    if repo.index_files.is_empty() {
        let bytes = fetch(&repo.tree_api)?;
        let v: serde_json::Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        let nodes = v["tree"]
            .as_array()
            .ok_or_else(|| format!("{}: no tree in the answer", repo.id))?;
        if v["truncated"] == true {
            missing = Some("its list of files came only in part".to_string());
        }
        for n in nodes {
            if n["type"].as_str() != Some("blob") {
                continue;
            }
            if let Some((f, fmt)) = n["path"]
                .as_str()
                .and_then(|p| tree_entry(p, &repo.tree_prefix))
            {
                out.push((f, String::new(), fmt.to_string()));
            }
        }
    } else {
        let mut read = 0;
        for idx in &repo.index_files {
            match fetch(&format!("{}{idx}", repo.raw_base)) {
                Ok(b) => {
                    read += 1;
                    for line in String::from_utf8_lossy(&b).lines() {
                        if let Some((f, t)) = parse_index_line(line) {
                            out.push((f, t, format_from_index(idx).to_string()));
                        }
                    }
                }
                Err(e) => missing = Some(format!("{idx}: {e}")),
            }
        }
        if read == 0 {
            return Err(missing.unwrap_or_default());
        }
    }
    let v = Arc::new(out);
    kept()
        .lock()
        .unwrap()
        .insert(key, (Instant::now(), Arc::clone(&v), missing.clone()));
    Ok((v, missing))
}

/// Every PS4 entry of every repository that `keep` takes, a file name once (its first
/// repository), and the repositories that could not be read, or not all of.
fn entries(keep: &dyn Fn(&Entry) -> bool) -> (Vec<Entry>, Vec<String>) {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut failed = Vec::new();
    for repo in repos() {
        match listing(&repo) {
            Ok((list, missing)) => {
                if let Some(e) = missing {
                    ps4upload_core::clog!(Warn, "cheats", "repository {} in part: {e}", repo.id);
                    failed.push(format!("{}: {e}", repo.id));
                }
                for (filename, game_title, format) in list.iter() {
                    let (title_id, game_version) = parse_filename(filename);
                    if !ps4_title(&title_id) {
                        continue;
                    }
                    let e = Entry {
                        filename: filename.clone(),
                        game_title: game_title.clone(),
                        format: format.clone(),
                        repo_id: repo.id.clone(),
                        title_id,
                        game_version,
                    };
                    if keep(&e) && seen.insert(filename.clone()) {
                        out.push(e);
                    }
                }
            }
            Err(e) => {
                ps4upload_core::clog!(Warn, "cheats", "repository {} not read: {e}", repo.id);
                failed.push(format!("{}: {e}", repo.id));
            }
        }
    }
    (out, failed)
}

/// Searches off the async threads (the first one fetches the indexes).
async fn entries_async(
    keep: impl Fn(&Entry) -> bool + Send + 'static,
) -> Result<(Vec<Entry>, Vec<String>), Box<Response>> {
    let r = tokio::task::spawn_blocking(move || entries(&keep))
        .await
        .map_err(|_| {
            api_err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal",
                "the search stopped",
            )
        })?;
    if r.0.is_empty() && !r.1.is_empty() && r.1.len() >= repos().len() {
        return Err(Box::new(api_err(
            StatusCode::BAD_GATEWAY,
            "repos_unreachable",
            format!(
                "no cheat repository could be reached (check the internet connection): {}",
                r.1[0]
            ),
        )));
    }
    Ok(r)
}

/// `GET /api/cheats/repos` → `{"repos":[{id, name, url}]}`.
pub async fn list_repos() -> Response {
    Json(json!({ "repos": repos() })).into_response()
}

#[derive(Deserialize)]
pub struct SearchQuery {
    /// Part of a title ID or a game's name; empty lists everything (up to the limit).
    #[serde(default)]
    q: Option<String>,
}

/// Results a search returns at most.
const SEARCH_MAX: usize = 500;

/// `GET /api/cheats/repos/search?q=` → `{"entries":[{filename, game_title, format, repo_id,
/// title_id, game_version}], "truncated", "failed":[...]}`: PS4 cheat files whose name or game
/// matches `q` (case does not matter).
pub async fn search(Query(q): Query<SearchQuery>) -> Response {
    let needle = q.q.unwrap_or_default().trim().to_lowercase();
    let (mut found, failed) = match entries_async(move |e| {
        needle.is_empty()
            || e.filename.to_lowercase().contains(&needle)
            || e.game_title.to_lowercase().contains(&needle)
    })
    .await
    {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let truncated = found.len() > SEARCH_MAX;
    found.truncate(SEARCH_MAX);
    Json(json!({ "entries": found, "truncated": truncated, "failed": failed })).into_response()
}

#[derive(Deserialize)]
pub struct AvailableQuery {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
}

/// `GET /api/ps4/cheats/available?addr=` → `{"games":[{title_id, name, version, entries:[{...,
/// "matches"}]}], "failed":[...]}`: for each game installed on the PS4, the cheat files the
/// repositories have for it; `matches` = made for the installed version. Games with none are
/// left out.
pub async fn available(State(st): State<AppState>, Query(q): Query<AvailableQuery>) -> Response {
    let Some(addr) = need_addr(q.addr) else {
        return missing_addr();
    };
    let Some(c) = st.client.clone() else {
        return no_client();
    };
    let games = match crate::games::installed(&st, &c, &addr).await {
        Ok(g) => g,
        Err(r) => return *r,
    };
    let ids: HashSet<String> = games.iter().map(|g| g.title_id.clone()).collect();
    let (found, failed) = match entries_async(move |e| ids.contains(&e.title_id)).await {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let mut out = Vec::new();
    for g in games.iter() {
        let mut mine: Vec<_> = found
            .iter()
            .filter(|e| e.title_id == g.title_id)
            .map(|e| {
                let mut v = serde_json::to_value(e).unwrap_or_default();
                v["matches"] = json!(!e.game_version.is_empty() && e.game_version == g.version);
                v
            })
            .collect();
        if mine.is_empty() {
            continue;
        }
        // The installed version's files first.
        mine.sort_by_key(|v| !v["matches"].as_bool().unwrap_or(false));
        out.push(json!({
            "title_id": g.title_id,
            "name": g.name,
            "version": g.version,
            "entries": mine,
        }));
    }
    Json(json!({ "games": out, "failed": failed })).into_response()
}

#[derive(Deserialize)]
pub struct DownloadBody {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    repo_id: Option<String>,
    filename: Option<String>,
}

/// The folder downloaded cheat files are kept in on this computer.
fn download_dir(st: &AppState) -> std::path::PathBuf {
    #[cfg(test)]
    let _ = st;
    #[cfg(test)]
    let base = crate::sources::test_dir("cheats");
    #[cfg(not(test))]
    let base = st
        .data_dir
        .clone()
        .unwrap_or_else(std::env::temp_dir)
        .join("cheats");
    base
}

/// `POST /api/ps4/cheats/download {addr, repo_id, filename}` → what `POST /api/ps4/cheats/add`
/// answers (`{id, dest, title_id, version, format, local}`): the file is fetched from its
/// repository to this computer and its upload queued to where GoldHEN reads it.
pub async fn download(State(st): State<AppState>, Json(b): Json<DownloadBody>) -> Response {
    let Some(addr) = need_addr(b.addr) else {
        return missing_addr();
    };
    let filename = b.filename.unwrap_or_default().trim().to_string();
    let Some(parsed) = crate::cheats::parse_name(&filename).filter(|f| f.format != "xml") else {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_name",
            "filename is a cheat file name from the repository (CUSA00004_01.07.json, .shn or .mc4)",
        );
    };
    let repo_id = b.repo_id.unwrap_or_default();
    let Some(repo) = repos().into_iter().find(|r| r.id == repo_id) else {
        return api_err(StatusCode::NOT_FOUND, "not_found", "no such repository");
    };
    let urls: Vec<String> = ["json", "shn", "mc4"]
        .iter()
        .filter(|d| **d == parsed.format)
        .chain(
            ["json", "shn", "mc4"]
                .iter()
                .filter(|d| **d != parsed.format),
        )
        .map(|d| format!("{}{d}/{filename}", repo.content_base))
        .collect();
    let got = tokio::task::spawn_blocking(move || {
        let mut last = String::new();
        for u in &urls {
            match fetch(u) {
                Ok(b) => return Ok(b),
                Err(e) => last = e,
            }
        }
        Err(last)
    })
    .await;
    let bytes = match got {
        Ok(Ok(b)) if !b.is_empty() && b.len() <= 8 << 20 => b,
        Ok(Ok(_)) => {
            return api_err(
                StatusCode::BAD_GATEWAY,
                "repos_unreachable",
                "the repository sent an empty or oversized file",
            )
        }
        Ok(Err(e)) => {
            return api_err(
                StatusCode::BAD_GATEWAY,
                "repos_unreachable",
                format!("{filename} could not be downloaded: {e}"),
            )
        }
        Err(_) => {
            return api_err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal",
                "the download stopped",
            )
        }
    };
    let dir = download_dir(&st);
    let local = dir.join(&filename);
    if let Err(e) = std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&local, &bytes)) {
        return api_err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            format!("{}: {e}", local.display()),
        );
    }
    ps4upload_core::clog!(
        Info,
        "cheats",
        "downloaded {filename} from {} ({} bytes)",
        repo.id,
        bytes.len()
    );
    let r = crate::cheats::queue(&st, addr, local.clone()).await;
    if r.status() != StatusCode::OK {
        return r;
    }
    let body = axum::body::to_bytes(r.into_body(), 64 << 10)
        .await
        .unwrap_or_default();
    let mut v: serde_json::Value = serde_json::from_slice(&body).unwrap_or_default();
    v["local"] = json!(local.display().to_string());
    v["repo_id"] = json!(repo.id);
    Json(v).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One index that did not come is said, also while the rest is kept, and the rest still counts.
    #[test]
    fn an_index_that_did_not_come_is_not_an_empty_one() {
        use std::io::{Read, Write};
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let at = l.local_addr().unwrap();
        std::thread::spawn(move || {
            for s in l.incoming() {
                let mut s = s.unwrap();
                let mut head = [0u8; 2048];
                let n = s.read(&mut head).unwrap_or(0);
                let body = "CUSA00004_01.07.json=Some Game\n";
                let answer = if head[..n].starts_with(b"GET /json.txt") {
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    )
                } else {
                    "HTTP/1.1 503 Busy\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into()
                };
                s.write_all(answer.as_bytes()).ok();
            }
        });
        let repo = |index: &[&str]| Repo {
            id: "t".into(),
            name: "t".into(),
            url: String::new(),
            raw_base: format!("http://{at}/"),
            index_files: index.iter().map(|i| i.to_string()).collect(),
            content_base: String::new(),
            tree_api: String::new(),
            tree_prefix: String::new(),
        };
        assert!(listing(&repo(&["shn.txt"])).is_err());
        for _ in 0..2 {
            let (list, missing) = listing(&repo(&["json.txt", "shn.txt"])).unwrap();
            assert_eq!(list.len(), 1);
            assert!(missing.unwrap().starts_with("shn.txt"));
        }
    }

    #[test]
    fn names_and_lines() {
        assert_eq!(
            parse_filename("CUSA00004_01.07_2.json"),
            ("CUSA00004".into(), "01.07".into())
        );
        assert_eq!(
            parse_filename("cusa00004.json"),
            ("CUSA00004".into(), String::new())
        );
        assert_eq!(parse_filename("readme.md"), (String::new(), String::new()));
        assert!(ps4_title("CUSA00004"));
        assert!(ps4_title("PLAS12345"));
        assert!(!ps4_title("PPSA01234"));
        assert_eq!(
            parse_index_line(" CUSA00004_01.07.json = Some Game "),
            Some(("CUSA00004_01.07.json".into(), "Some Game".into()))
        );
        assert_eq!(parse_index_line("# note"), None);
        assert_eq!(parse_index_line("=x"), None);
        assert_eq!(
            tree_entry("cheats/json/CUSA00004_01.07.json", "cheats/"),
            Some(("CUSA00004_01.07.json".into(), "json"))
        );
        assert_eq!(tree_entry("cheats/json/a/b.json", "cheats/"), None);
        assert_eq!(tree_entry("cheats/json/readme.md", "cheats/"), None);
        assert_eq!(tree_entry("other/json/x.json", "cheats/"), None);
    }
}
