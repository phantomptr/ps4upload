//! Install from a link: a package at an http(s) URL.
//!
//! The PS4 downloads an http one straight from the link (the helper's URL install, the same
//! `start_url` Stream & install uses with the engine's own package server). The helper refuses
//! https, so the engine reads such a link itself and passes it on. It always looks first:
//! `HEAD` for its size (a one-byte ranged `GET` when the server does not answer `HEAD`), and the
//! header's few small ranged reads to say what the package is, for the checks before an install.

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
}

fn agent() -> ureq::Agent {
    ureq::Agent::new_with_config(
        ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(15)))
            .timeout_recv_response(Some(Duration::from_secs(30)))
            .timeout_per_read(Some(Duration::from_secs(60)))
            .http_status_as_error(false)
            .build(),
    )
}

fn io(url: &str, e: impl std::fmt::Display) -> RemoteError {
    RemoteError::Unreachable(format!("{url}: {e}"))
}

/// The link's size and whether it takes ranges.
pub fn probe(url: &str) -> Result<Probe, RemoteError> {
    let a = agent();
    if let Ok(r) = a.head(url).header("User-Agent", "ps4upload").call() {
        let s = r.status().as_u16();
        if s == 404 || s == 410 {
            return Err(RemoteError::NotFound(format!("{url}: HTTP {s}")));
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
                return Ok(Probe { size, ranges });
            }
        }
    }
    // No HEAD (or no length): one byte, whose Content-Range says the whole size.
    let r = a
        .get(url)
        .header("User-Agent", "ps4upload")
        .header("Range", "bytes=0-0")
        .call()
        .map_err(|e| io(url, e))?;
    let s = r.status().as_u16();
    if s == 404 || s == 410 {
        return Err(RemoteError::NotFound(format!("{url}: HTTP {s}")));
    }
    if s != 206 {
        return Err(RemoteError::Io(format!(
            "{url}: HTTP {s}; the server does not say the file's size or answer byte ranges"
        )));
    }
    let total = r
        .headers()
        .get("content-range")
        .and_then(|v| v.to_str().ok())
        .and_then(crate::sources::webdav_fs::parse_content_range)
        .and_then(|(_, t)| t)
        .ok_or_else(|| RemoteError::Io(format!("{url}: no file size in the answer")))?;
    Ok(Probe {
        size: total,
        ranges: true,
    })
}

/// A file at a link, read by byte range.
pub struct LinkFile {
    url: String,
    size: u64,
}

impl LinkFile {
    pub fn open_at(url: &str, size: u64) -> Arc<dyn RemoteFile> {
        Arc::new(LinkFile {
            url: url.to_string(),
            size,
        })
    }
}

fn read_range(url: &str, offset: u64, len: u64) -> Result<Vec<u8>, RemoteError> {
    use std::io::Read;
    let end = offset + len - 1;
    let r = agent()
        .get(url)
        .header("User-Agent", "ps4upload")
        .header("Range", &format!("bytes={offset}-{end}"))
        .call()
        .map_err(|e| io(url, e))?;
    let s = r.status().as_u16();
    if s != 206 && !(s == 200 && offset == 0) {
        return Err(RemoteError::Io(format!(
            "{url}: HTTP {s} to a request for bytes {offset}-{end}"
        )));
    }
    let mut out = Vec::new();
    r.into_body()
        .into_reader()
        .take(len)
        .read_to_end(&mut out)
        .map_err(|e| io(url, e))?;
    Ok(out)
}

#[async_trait::async_trait]
impl RemoteFile for LinkFile {
    fn size(&self) -> u64 {
        self.size
    }

    async fn read_at(&self, offset: u64, len: u64) -> Result<Vec<u8>, RemoteError> {
        if offset >= self.size || len == 0 {
            return Ok(Vec::new());
        }
        let len = len.min(self.size - offset);
        let url = self.url.clone();
        tokio::task::spawn_blocking(move || read_range(&url, offset, len))
            .await
            .map_err(|e| RemoteError::Io(e.to_string()))?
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

/// A link's failure as the API answers it: `not_found`, else `link_unreachable`.
pub fn link_err(e: &RemoteError) -> axum::response::Response {
    let (code, reason) = match e {
        RemoteError::NotFound(_) => (axum::http::StatusCode::NOT_FOUND, "not_found"),
        _ => (axum::http::StatusCode::BAD_GATEWAY, "link_unreachable"),
    };
    crate::api_err(code, reason, e.to_string())
}

/// A link's file name: the last part of its path, without the query.
pub fn file_name(url: &str) -> String {
    let path = url.split(['?', '#']).next().unwrap_or(url);
    let last = path.trim_end_matches('/').rsplit('/').next().unwrap_or("");
    let mut out = Vec::new();
    let b = last.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            // `get`: a `%` in front of a letter of two or more bytes has no boundary two bytes
            // on, and slicing there panicked.
            if let Some(v) = last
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

#[cfg(test)]
mod tests {
    use super::*;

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
