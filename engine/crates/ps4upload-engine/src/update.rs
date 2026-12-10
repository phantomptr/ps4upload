//! `GET /api/update/check`: is a newer PS4Upload release out on GitHub?
//!
//! Stable checks use GitHub's Latest release, the same source as the signed updater manifest.
//! The release list remains available for clients checking prereleases. Each source is cached.

use std::cmp::Ordering;
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::{api_err, AppState, VERSION};

/// The project's releases, newest first.
pub const RELEASES_API_URL: &str =
    "https://api.github.com/repos/phantomptr/ps4upload/releases?per_page=20";
/// The release pages the app may link to (its opener allows only these).
pub const RELEASES_PAGE: &str = "https://github.com/phantomptr/ps4upload/releases";
const TIMEOUT: Duration = Duration::from_secs(10);
const KEEP_OK: Duration = Duration::from_secs(60 * 60);
const KEEP_FAILED: Duration = Duration::from_secs(2 * 60);
/// A "check now" still reuses an answer this fresh.
const REFRESH_MIN: Duration = Duration::from_secs(30);
/// The most of GitHub's answer that is read.
const MAX_BODY: u64 = 2 << 20;

/// The releases URL and the last answer.
pub struct Updates {
    url: String,
    stable_url: String,
    last: UpdateCache,
    stable: UpdateCache,
}

type UpdateCache = Mutex<Option<(Instant, Result<Value, String>)>>;

impl Default for Updates {
    fn default() -> Self {
        Updates::new(RELEASES_API_URL)
    }
}

impl Updates {
    /// A check against `url` (tests: a stand-in on loopback).
    pub fn new(url: &str) -> Updates {
        let base = url.split('?').next().unwrap_or(url).trim_end_matches('/');
        Updates {
            url: url.to_string(),
            stable_url: format!("{base}/latest"),
            last: Mutex::new(None),
            stable: Mutex::new(None),
        }
    }
}

/// True when `latest` is a higher version than `current`: `major.minor.patch` first, then a
/// release beats its own pre-releases, and pre-releases compare by their parts (rc1 < rc2 <
/// rc10). A leading `v` and build metadata (`+...`) are ignored.
pub fn is_newer(current: &str, latest: &str) -> bool {
    compare(latest, current) == Ordering::Greater
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Tok {
    // First, so a number sorts before text.
    Num(u64),
    Text(String),
}

fn pre_tokens(pre: &str) -> Vec<Tok> {
    let mut out = Vec::new();
    let mut run = String::new();
    let mut digits = false;
    let flush = |run: &mut String, digits: bool, out: &mut Vec<Tok>| {
        if run.is_empty() {
            return;
        }
        out.push(if digits {
            Tok::Num(run.parse().unwrap_or(u64::MAX))
        } else {
            Tok::Text(run.to_ascii_lowercase())
        });
        run.clear();
    };
    for ch in pre.chars() {
        if matches!(ch, '.' | '-' | '_') {
            flush(&mut run, digits, &mut out);
            continue;
        }
        let d = ch.is_ascii_digit();
        if d != digits {
            flush(&mut run, digits, &mut out);
            digits = d;
        }
        run.push(ch);
    }
    flush(&mut run, digits, &mut out);
    out
}

fn parts(s: &str) -> (Vec<u64>, Option<&str>) {
    let s = s.trim();
    let s = s.strip_prefix(['v', 'V']).unwrap_or(s);
    let no_build = s.split('+').next().unwrap_or(s);
    let mut split = no_build.splitn(2, '-');
    let core = split.next().unwrap_or("");
    let nums = core
        .split('.')
        .map(|p| p.parse::<u64>().unwrap_or(0))
        .collect();
    (nums, split.next())
}

fn compare(a: &str, b: &str) -> Ordering {
    let (an, ap) = parts(a);
    let (bn, bp) = parts(b);
    for i in 0..an.len().max(bn.len()) {
        let o = an
            .get(i)
            .copied()
            .unwrap_or(0)
            .cmp(&bn.get(i).copied().unwrap_or(0));
        if o != Ordering::Equal {
            return o;
        }
    }
    match (ap, bp) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Greater,
        (Some(_), None) => Ordering::Less,
        (Some(x), Some(y)) => pre_tokens(x).cmp(&pre_tokens(y)),
    }
}

/// The newest published release in GitHub's list (drafts left out), as the answer's fields.
pub fn newest_release(list: &Value) -> Option<Value> {
    list.as_array()?
        .iter()
        .filter(|r| !r["draft"].as_bool().unwrap_or(false))
        .filter_map(|r| {
            let tag = r["tag_name"].as_str()?.trim();
            (!tag.is_empty()).then_some((tag, r))
        })
        .max_by(|(a, _), (b, _)| compare(a, b))
        .map(|(tag, r)| {
            let page = r["html_url"]
                .as_str()
                .filter(|u| u.starts_with(&format!("{RELEASES_PAGE}/")) && !u.contains(".."))
                .map(str::to_string)
                .unwrap_or_else(|| RELEASES_PAGE.to_string());
            json!({
                "latest": tag.trim_start_matches(['v', 'V']),
                "url": page,
                "prerelease": r["prerelease"].as_bool().unwrap_or(false),
                "published_at": r["published_at"],
                "notes": r["body"].as_str().unwrap_or_default(),
                "assets": r["assets"].as_array().into_iter().flatten()
                    .filter_map(|asset| asset["name"].as_str())
                    .collect::<Vec<_>>(),
            })
        })
}

fn fetch(url: &str, stable: bool) -> Result<Value, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(TIMEOUT))
        .build()
        .into();
    let response = agent
        .get(url)
        .header("Accept", "application/vnd.github+json")
        .header("User-Agent", &format!("ps4upload-engine/{VERSION}"))
        .call();
    if stable && matches!(response, Err(ureq::Error::StatusCode(404))) {
        return Ok(json!([]));
    }
    let text = response
        .map_err(|e| format!("asking GitHub for the releases: {e}"))?
        .body_mut()
        .with_config()
        .limit(MAX_BODY)
        .read_to_string()
        .map_err(|e| format!("reading GitHub's answer: {e}"))?;
    let list: Value =
        serde_json::from_str(&text).map_err(|e| format!("reading GitHub's answer: {e}"))?;
    match (stable, list) {
        (true, r) if r.is_object() && r["prerelease"] == false => Ok(json!([r])),
        (false, r) if r.is_array() => Ok(r),
        _ => Err("GitHub's answer does not match the requested release channel".into()),
    }
}

#[derive(Deserialize)]
pub struct CheckQuery {
    /// Ask GitHub again unless the last answer is under 30 s old.
    refresh: Option<String>,
    channel: Option<String>,
}

/// `GET /api/update/check` with optional `refresh=1` and `channel=stable` → `{ok, current, latest, newer, url, prerelease,
/// published_at, notes, assets, docker, friends_playing, checked_at}` (`latest` null when nothing
/// is published; `docker`: this engine runs in a container, updated by pulling its image;
/// `friends_playing`: who plays through a Play Room now, since updating ends their game); GitHub
/// unreachable: 502 `unreachable`.
pub async fn check(State(st): State<AppState>, Query(q): Query<CheckQuery>) -> Response {
    let refresh = q.refresh.is_some_and(|v| v == "1" || v == "true");
    let stable = q.channel.as_deref() == Some("stable");
    let updates = st.updates.clone();
    let (url, cache) = if stable {
        (&updates.stable_url, &updates.stable)
    } else {
        (&updates.url, &updates.last)
    };
    let cached = cache.lock().ok().and_then(|g| g.clone()).filter(|(at, r)| {
        let keep = match (refresh, r.is_ok()) {
            (true, _) => REFRESH_MIN,
            (false, true) => KEEP_OK,
            (false, false) => KEEP_FAILED,
        };
        at.elapsed() < keep
    });
    let (at, result) = match cached {
        Some(c) => c,
        None => {
            let url = url.clone();
            let r = tokio::task::spawn_blocking(move || fetch(&url, stable))
                .await
                .unwrap_or_else(|e| Err(e.to_string()));
            if let Err(e) = &r {
                ps4upload_core::clog!(Warn, "update", "update check failed: {e}");
            }
            let now = Instant::now();
            if let Ok(mut g) = cache.lock() {
                *g = Some((now, r.clone()));
            }
            (now, r)
        }
    };
    let list = match result {
        Ok(l) => l,
        Err(e) => return api_err(StatusCode::BAD_GATEWAY, "unreachable", e),
    };
    let checked_at = SystemTime::now()
        .checked_sub(at.elapsed())
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let mut out = json!({
        "ok": true,
        "current": VERSION,
        "latest": null,
        "newer": false,
        "url": RELEASES_PAGE,
        "prerelease": false,
        "published_at": null,
        "notes": "",
        "assets": [],
        "docker": crate::room_env::in_container(),
        "friends_playing": crate::join::friends_playing_any()
            .into_iter()
            .map(|(console, friends)| json!({ "console": console, "friends": friends }))
            .collect::<Vec<_>>(),
        "checked_at": checked_at,
    });
    if let Some(r) = newest_release(&list) {
        let newer = r["latest"].as_str().is_some_and(|l| is_newer(VERSION, l));
        for k in [
            "latest",
            "url",
            "prerelease",
            "published_at",
            "notes",
            "assets",
        ] {
            out[k] = r[k].clone();
        }
        out["newer"] = json!(newer);
    }
    Json(out).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_like_releases() {
        assert!(is_newer("0.0.1", "0.0.2"));
        assert!(is_newer("0.0.1", "v0.1.0"));
        assert!(!is_newer("0.0.2", "0.0.1"));
        assert!(!is_newer("0.0.1", "0.0.1"));
        assert!(!is_newer("0.0.1", "0.0.1+build.5"));
        // A release beats its own pre-releases; pre-releases by their numbers.
        assert!(is_newer("0.0.2-rc1", "0.0.2"));
        assert!(!is_newer("0.0.2", "0.0.2-rc9"));
        assert!(is_newer("0.0.2-rc2", "0.0.2-rc10"));
        assert!(is_newer("0.0.1", "0.0.2-beta.1"));
    }

    #[test]
    fn the_newest_published_release_is_picked() {
        let list = json!([
            {"tag_name": "v0.0.3", "draft": true, "html_url": "https://github.com/phantomptr/ps4upload/releases/tag/v0.0.3"},
            {"tag_name": "v0.0.2-rc1", "prerelease": true, "html_url": "https://github.com/phantomptr/ps4upload/releases/tag/v0.0.2-rc1"},
            {"tag_name": "v0.0.2", "prerelease": true, "published_at": "2026-12-01T00:00:00Z", "html_url": "https://github.com/phantomptr/ps4upload/releases/tag/v0.0.2"},
            {"tag_name": "v0.0.1", "html_url": "https://github.com/phantomptr/ps4upload/releases/tag/v0.0.1"}
        ]);
        let r = newest_release(&list).unwrap();
        assert_eq!(r["latest"], "0.0.2");
        assert_eq!(r["prerelease"], true);
        assert_eq!(
            r["url"],
            "https://github.com/phantomptr/ps4upload/releases/tag/v0.0.2"
        );
        assert!(newest_release(&json!([])).is_none());
        // A page anywhere else is never linked.
        let odd = json!([{"tag_name": "v9.0.0", "html_url": "https://example.com/x"}]);
        assert_eq!(newest_release(&odd).unwrap()["url"], RELEASES_PAGE);
    }
}
