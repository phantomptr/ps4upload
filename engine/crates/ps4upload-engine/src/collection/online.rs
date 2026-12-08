//! A cover for a title that has none here (no package icon, not on the PS4): asked once of a
//! public PS4 title site (no account or key), and kept in `<data dir>/collection/covers`. Best
//! effort: a site that does not know the title is not asked about it again for a day, and one
//! that fails to answer is left alone for an hour. Only with the Collection's online covers
//! setting on.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use serde::{Deserialize, Serialize};

/// A title the site did not know is asked about again after this long.
pub const MISS_RETRY_SECS: i64 = 86_400;
/// The site is asked again this long after it failed to answer.
pub const DOWN_RETRY_SECS: i64 = 3_600;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(8);
/// A page or picture bigger than this is not read.
const MAX_BYTES: u64 = 4 << 20;
const SITE: &str = "orbispatches.com";
const CDN: &str = "https://cdn.orbispatches.com/titles/";

/// What the site last answered. Times are Unix seconds.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Memory {
    /// Title ID: when the site last said it has no cover for it.
    #[serde(default)]
    pub misses: BTreeMap<String, i64>,
    /// When the site last failed to answer.
    #[serde(default)]
    pub down: Option<i64>,
}

impl Memory {
    /// Whether to ask about `id` now.
    pub fn may_ask(&self, id: &str, now: i64) -> bool {
        let recent = |at: i64, secs: i64| now >= at && now - at < secs;
        !self
            .misses
            .get(id)
            .is_some_and(|at| recent(*at, MISS_RETRY_SECS))
            && !self.down.is_some_and(|at| recent(at, DOWN_RETRY_SECS))
    }

    pub fn record(&mut self, id: &str, now: i64, answer: &Result<Option<Vec<u8>>, String>) {
        match answer {
            Ok(Some(_)) => {
                self.misses.remove(id);
                self.down = None;
            }
            Ok(None) => {
                self.misses.insert(id.to_string(), now);
                self.down = None;
            }
            Err(_) => self.down = Some(now),
        }
    }
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn folder(data_dir: &Path) -> PathBuf {
    data_dir.join("collection")
}

/// Where a title's cover is kept.
pub fn cover_file(data_dir: &Path, id: &str) -> PathBuf {
    folder(data_dir).join("covers").join(format!("{id}.img"))
}

fn memory_file(data_dir: &Path) -> PathBuf {
    folder(data_dir).join("online.json")
}

fn read_memory(data_dir: &Path) -> Memory {
    std::fs::read(memory_file(data_dir))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn write_memory(data_dir: &Path, m: &Memory) {
    let f = memory_file(data_dir);
    if let Some(p) = f.parent() {
        let _ = std::fs::create_dir_all(p);
    }
    if let Ok(b) = serde_json::to_vec_pretty(m) {
        let _ = std::fs::write(f, b);
    }
}

/// One lookup at a time: a grid of covers does not send a burst of requests to the site.
fn one_at_a_time() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(Mutex::default)
}

/// The picture's type from its first bytes: PNG or JPEG, else none.
pub fn image_type(b: &[u8]) -> Option<&'static str> {
    if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if b.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg")
    } else {
        None
    }
}

/// The title's cover already kept, or (with `ask`) looked up now. Blocking: call it off the
/// async threads.
pub fn cover(data_dir: &Path, id: &str, ask: bool) -> Option<Vec<u8>> {
    let file = cover_file(data_dir, id);
    if let Ok(b) = std::fs::read(&file) {
        if image_type(&b).is_some() {
            return Some(b);
        }
    }
    if !ask {
        return None;
    }
    let _one = one_at_a_time().lock().unwrap_or_else(|e| e.into_inner());
    // Another lookup may have fetched it while this one waited.
    if let Ok(b) = std::fs::read(&file) {
        if image_type(&b).is_some() {
            return Some(b);
        }
    }
    let mut memory = read_memory(data_dir);
    let now = now();
    if !memory.may_ask(id, now) {
        return None;
    }
    let answer = fetch(id);
    memory.record(id, now, &answer);
    write_memory(data_dir, &memory);
    match answer {
        Ok(Some(b)) => {
            if let Some(p) = file.parent() {
                let _ = std::fs::create_dir_all(p);
            }
            let _ = std::fs::write(&file, &b);
            Some(b)
        }
        Ok(None) => None,
        Err(e) => {
            ps4upload_core::clog!(Info, "collection", "{SITE} did not answer: {e}");
            None
        }
    }
}

/// The cover's address in the site's page for `id`: its icon0 picture on the site's CDN.
pub fn cover_from(html: &str, id: &str) -> Option<String> {
    let needle = format!("{CDN}{id}_");
    let at = html.find(&needle)?;
    let rest = &html[at..];
    let end = rest.find(['"', '\'', ' ', ')', '<']).unwrap_or(rest.len());
    let url = &rest[..end];
    url.contains("/icon0.").then(|| url.to_string())
}

/// `Ok(None)`: the site has no cover for it. `Err`: the site did not answer.
fn fetch(id: &str) -> Result<Option<Vec<u8>>, String> {
    if cfg!(test) {
        return Err("no network in tests".into());
    }
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(REQUEST_TIMEOUT))
        .http_status_as_error(false)
        .build()
        .into();
    let ua = concat!("ps4upload/", env!("CARGO_PKG_VERSION"));
    let mut resp = agent
        .get(&format!("https://{SITE}/{id}"))
        .header("User-Agent", ua)
        .call()
        .map_err(|e| e.to_string())?;
    if resp.status() == 404 {
        return Ok(None);
    }
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status()));
    }
    let html = resp
        .body_mut()
        .with_config()
        .limit(MAX_BYTES)
        .read_to_string()
        .map_err(|e| e.to_string())?;
    let Some(url) = cover_from(&html, id) else {
        return Ok(None);
    };
    let mut resp = agent
        .get(&url)
        .header("User-Agent", ua)
        .call()
        .map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Ok(None);
    }
    let b = resp
        .body_mut()
        .with_config()
        .limit(MAX_BYTES)
        .read_to_vec()
        .map_err(|e| e.to_string())?;
    Ok(image_type(&b).map(|_| b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cover_is_found_in_the_page() {
        let html = r#"<img src="https://cdn.orbispatches.com/titles/CUSA33878_abc/icon0.png" alt="">
            <img src="https://cdn.orbispatches.com/titles/CUSA00001_x/icon0.png">"#;
        assert_eq!(
            cover_from(html, "CUSA33878").as_deref(),
            Some("https://cdn.orbispatches.com/titles/CUSA33878_abc/icon0.png")
        );
        assert!(cover_from(html, "CUSA99999").is_none());
        // Only an icon0 picture is a cover.
        let bg = r#"<div style="background:url(https://cdn.orbispatches.com/titles/CUSA33878_a/pic1.jpg)">"#;
        assert!(cover_from(bg, "CUSA33878").is_none());
    }

    #[test]
    fn misses_and_failures_are_not_asked_again_soon() {
        let mut m = Memory::default();
        assert!(m.may_ask("CUSA1", 1000));
        m.record("CUSA1", 1000, &Ok(None));
        assert!(!m.may_ask("CUSA1", 1000 + 60));
        assert!(m.may_ask("CUSA2", 1060));
        assert!(m.may_ask("CUSA1", 1000 + MISS_RETRY_SECS));
        m.record("CUSA2", 2000, &Err("timeout".into()));
        assert!(!m.may_ask("CUSA3", 2000 + 10), "the site is resting");
        assert!(m.may_ask("CUSA3", 2000 + DOWN_RETRY_SECS));
        m.record("CUSA1", 3000, &Ok(Some(vec![1])));
        assert!(m.misses.is_empty() && m.down.is_none());
        // A clock set back counts as past the wait.
        m.record("CUSA4", 5000, &Ok(None));
        assert!(m.may_ask("CUSA4", 4000));
    }

    #[test]
    fn a_kept_cover_is_served_and_nothing_is_asked_in_tests() {
        let dir = crate::library::fixture::temp_dir("online");
        assert!(cover(&dir, "CUSA33878", true).is_none());
        // The failed ask is remembered: the site rests.
        assert!(read_memory(&dir).down.is_some());
        let f = cover_file(&dir, "CUSA33878");
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(&f, b"\x89PNG\r\n\x1a\nkept").unwrap();
        assert_eq!(
            cover(&dir, "CUSA33878", false).unwrap(),
            b"\x89PNG\r\n\x1a\nkept"
        );
        assert_eq!(image_type(&[0xFF, 0xD8, 0xFF, 0xE0]), Some("image/jpeg"));
        assert_eq!(image_type(b"GIF89a"), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
