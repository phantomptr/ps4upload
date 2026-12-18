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
    agent: ureq::Agent,
    /// Downloads left open after a read, for the read that follows on from them.
    open: Arc<std::sync::Mutex<Vec<Open>>>,
}

impl LinkFile {
    pub fn open_at(url: &str, size: u64) -> Arc<dyn RemoteFile> {
        Arc::new(LinkFile {
            url: url.to_string(),
            size,
            agent: agent(),
            open: Arc::default(),
        })
    }
}

/// The most downloads of one link kept open at once (the PS4 may read a few places in turn).
const KEEP_OPEN: usize = 4;

/// One download of a link, from where the last read ended to the end of the file. A read that
/// follows on takes the next bytes of the same answer, so reading a file in order is one
/// connection, not a new request (and a new start at low speed) for every piece.
pub(crate) struct Open {
    at: u64,
    body: ureq::BodyReader<'static>,
}

/// `len` bytes of the link from `offset` on (fewer only at the end of the file). It goes on from
/// `held` when that one is at `offset`, and otherwise (or when that connection dropped) asks
/// the server again, from `offset` to the end. `held` is what to read on from next time.
pub(crate) fn read_on(
    agent: &ureq::Agent,
    url: &str,
    size: u64,
    held: &mut Option<Open>,
    offset: u64,
    len: u64,
) -> Result<Vec<u8>, RemoteError> {
    if let Some(mut h) = held.take().filter(|h| h.at == offset) {
        if let Ok(b) = take(&mut h.body, len) {
            if b.len() as u64 == len {
                h.at += len;
                *held = Some(h);
                return Ok(b);
            }
        }
        // That connection ended early: ask again below.
    }
    let end = size.saturating_sub(1).max(offset);
    let r = agent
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
    let mut body = r.into_body().into_reader();
    let out = take(&mut body, len).map_err(|e| io(url, e))?;
    if out.len() as u64 == len {
        *held = Some(Open {
            at: offset + len,
            body,
        });
    }
    Ok(out)
}

/// Up to `len` bytes from `r` (fewer only at its end).
fn take(r: &mut impl std::io::Read, len: u64) -> std::io::Result<Vec<u8>> {
    use std::io::Read;
    let mut out = Vec::new();
    r.by_ref().take(len).read_to_end(&mut out)?;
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
        let (url, size, agent, open) = (
            self.url.clone(),
            self.size,
            self.agent.clone(),
            self.open.clone(),
        );
        tokio::task::spawn_blocking(move || {
            let lock = || open.lock().unwrap_or_else(|e| e.into_inner());
            let mut held = {
                let mut all = lock();
                all.iter()
                    .position(|o| o.at == offset)
                    .map(|i| all.remove(i))
            };
            let r = read_on(&agent, &url, size, &mut held, offset, len);
            if let Some(h) = held {
                let mut all = lock();
                if all.len() >= KEEP_OPEN {
                    all.remove(0);
                }
                all.push(h);
            }
            r
        })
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

// ---------------------------------------------------------------- A link into a PS4 folder

/// The most one ranged read asks the link's server for.
const SEND_READ: u64 = 8 << 20;
/// Tries of one ranged read before the upload ends (the upload itself resumes from what the PS4
/// holds on a retry).
const SEND_TRIES: u32 = 4;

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
    url: String,
    name: String,
    size: u64,
    cancel: Arc<std::sync::atomic::AtomicBool>,
    fault: std::sync::Mutex<Option<String>>,
}

impl LinkSource {
    fn meta(&self) -> ava1::source::SourceMeta {
        ava1::source::SourceMeta {
            size: self.size,
            mtime: 0,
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
            agent: agent(),
            open: None,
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
    agent: ureq::Agent,
    /// The download the next read goes on from.
    open: Option<Open>,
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
                match read_on(&self.agent, &self.src.url, size, &mut self.open, off, want) {
                    Ok(b) if !b.is_empty() => break b,
                    Ok(_) => {
                        let m = format!("the link's file ended at {off} of {size} bytes");
                        return Err(self.src.note(m));
                    }
                    Err(e) if tries + 1 >= SEND_TRIES => return Err(self.src.note(e.to_string())),
                    Err(_) => {
                        tries += 1;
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
        .map_err(|e| fail(LINK_SERVER, e.to_string()))?;
    if !probe.ranges {
        return Err(fail(
            LINK_SERVER,
            "the link's server cannot send the file in pieces".to_string(),
        ));
    }
    let src = Arc::new(LinkSource {
        url: url.to_string(),
        name: name.clone(),
        size: probe.size,
        cancel: cancel.clone(),
        fault: std::sync::Mutex::default(),
    });
    let source: Arc<dyn ava1::source::Source> = Arc::new(Shared(src.clone()));
    ps4upload_ava1::upload::upload_from(
        client,
        console,
        job_id,
        source,
        (&name, false),
        dest_dir,
        progress,
        cancel.clone(),
        tuning,
    )
    .await
    .map_err(|e| {
        let fault = src.fault.lock().unwrap_or_else(|e| e.into_inner());
        match &*fault {
            _ if cancel.load(std::sync::atomic::Ordering::Relaxed) => {
                fail("cancelled", "cancelled".to_string())
            }
            Some(m) if e.reason == "source" => fail(LINK_SERVER, format!("reading the link: {m}")),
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

    #[tokio::test(flavor = "multi_thread")]
    async fn reading_a_link_in_order_is_one_download() {
        use axum::http::{header, HeaderMap, StatusCode};
        use axum::response::IntoResponse;
        use std::sync::atomic::{AtomicUsize, Ordering};
        let body: Vec<u8> = (0..(1usize << 20) + 5)
            .map(|i| (i * 7 % 253) as u8)
            .collect();
        let served = Arc::new(body.clone());
        let asked = Arc::new(AtomicUsize::new(0));
        let count = asked.clone();
        let app = axum::Router::new().route(
            "/g.pkg",
            axum::routing::get(move |headers: HeaderMap| {
                let b = served.clone();
                count.fetch_add(1, Ordering::SeqCst);
                async move {
                    let size = b.len() as u64;
                    let r = headers.get(header::RANGE).and_then(|v| v.to_str().ok());
                    let Ok(Some((s, e))) = crate::pkg_host::parse_range(r, size) else {
                        return StatusCode::BAD_REQUEST.into_response();
                    };
                    (
                        StatusCode::PARTIAL_CONTENT,
                        [(header::CONTENT_RANGE, format!("bytes {s}-{e}/{size}"))],
                        b[s as usize..=e as usize].to_vec(),
                    )
                        .into_response()
                }
            }),
        );
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        tokio::spawn(async move {
            let _ = axum::serve(l, app).await;
        });
        let size = body.len() as u64;
        let f = LinkFile::open_at(&format!("http://127.0.0.1:{port}/g.pkg"), size);
        let piece = 300_000u64;
        let mut got = Vec::new();
        while (got.len() as u64) < size {
            let b = f.read_at(got.len() as u64, piece).await.unwrap();
            assert!(!b.is_empty());
            got.extend_from_slice(&b);
        }
        assert_eq!(got, body, "the bytes, in order");
        assert_eq!(
            asked.load(Ordering::SeqCst),
            1,
            "one request for the whole file"
        );
        // A jump back asks again, from there.
        assert_eq!(f.read_at(10, 20).await.unwrap(), body[10..30].to_vec());
        assert_eq!(asked.load(Ordering::SeqCst), 2);
        // And going on from there needs no new request.
        assert_eq!(f.read_at(30, 5).await.unwrap(), body[30..35].to_vec());
        assert_eq!(asked.load(Ordering::SeqCst), 2);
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
