//! Stream & install: the PS4's own installer downloads a package straight from this computer.
//!
//! The engine's API stays on loopback (it has no password). Packages are served by a second,
//! separate listener on the network ([`LAN_PORT`], started on the first stream install), which
//! answers only `GET`/`HEAD /pkg-host/<token>/<name>.pkg` for files registered here, each under
//! its own random 128-bit token; anything else is a 404. Range requests are answered (the
//! installer resumes and reads in pieces). A registration ends when the engine stops or after
//! [`IDLE_LIMIT`] without a request.

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::body::Body;
use axum::extract::{Path as UrlPath, State};
use axum::http::{header, HeaderMap, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncSeekExt};

use crate::{api_err, AppState};

/// The package server's port: PS4Upload's own (PS5Upload's engine serves on 19113).
pub const LAN_PORT: u16 = 19124;
/// A registration nobody asked for in this long is dropped.
pub const IDLE_LIMIT: Duration = Duration::from_secs(6 * 3600);
const CHUNK: usize = 1 << 20;

/// What the installer needs from a package's header (offsets checked on a real PS4 package).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PkgInfo {
    pub content_id: String,
    pub title_id: String,
    pub content_type: u32,
    pub content_flags: u32,
    pub size: u64,
    /// "PS4GD", "PS4AC", "PS4AL", "PS4DP"; None for a type the installer does not take.
    pub bgft_type: Option<&'static str>,
    pub patch: bool,
}

pub const HEADER_NEED: usize = 0x438;

/// Parses a PS4 package header (the first [`HEADER_NEED`] bytes).
pub fn parse_header(b: &[u8]) -> Option<PkgInfo> {
    if b.len() < HEADER_NEED || &b[..4] != b"\x7fCNT" {
        return None;
    }
    let cid = &b[0x40..0x64];
    if !cid.iter().all(|c| (0x20..=0x7e).contains(c)) {
        return None;
    }
    let content_id = String::from_utf8(cid.to_vec()).ok()?;
    if content_id.as_bytes()[6] != b'-' || content_id.as_bytes()[16] != b'_' {
        return None;
    }
    let be32 = |o: usize| u32::from_be_bytes(b[o..o + 4].try_into().unwrap());
    let content_type = be32(0x74);
    let content_flags = be32(0x78);
    let size = u64::from_be_bytes(b[0x430..0x438].try_into().unwrap());
    const PATCH: u32 = 0x0010_0000 | 0x0040_0000 | 0x4100_0000 | 0x6000_0000;
    Some(PkgInfo {
        title_id: content_id[7..16].to_string(),
        content_id,
        content_type,
        content_flags,
        size,
        bgft_type: match content_type {
            0x1A => Some("PS4GD"),
            0x1B => Some("PS4AC"),
            0x1C => Some("PS4AL"),
            0x1E => Some("PS4DP"),
            _ => None,
        },
        patch: content_flags & PATCH != 0,
    })
}

struct Entry {
    path: PathBuf,
    size: u64,
    last: Instant,
}

#[derive(Default)]
pub struct PkgHost {
    entries: Mutex<HashMap<String, Entry>>,
    /// The listener's port once started.
    port: tokio::sync::Mutex<Option<u16>>,
}

impl PkgHost {
    /// Registers `path` and returns its token.
    pub fn register(&self, path: &Path, size: u64) -> String {
        let mut t = [0u8; 16];
        getrandom_fill(&mut t);
        let token: String = t.iter().map(|b| format!("{b:02x}")).collect();
        let mut e = self.entries.lock().unwrap();
        e.retain(|_, v| v.last.elapsed() < IDLE_LIMIT);
        e.insert(
            token.clone(),
            Entry {
                path: path.to_path_buf(),
                size,
                last: Instant::now(),
            },
        );
        token
    }

    /// `path` was registered or read by the PS4 within `within`: an install may be using it.
    pub fn served_within(&self, path: &Path, within: Duration) -> bool {
        self.entries
            .lock()
            .unwrap()
            .values()
            .any(|v| v.path == path && v.last.elapsed() < within)
    }

    fn lookup(&self, token: &str) -> Option<(PathBuf, u64)> {
        let mut e = self.entries.lock().unwrap();
        let v = e.get_mut(token)?;
        if v.last.elapsed() >= IDLE_LIMIT {
            e.remove(token);
            return None;
        }
        v.last = Instant::now();
        Some((v.path.clone(), v.size))
    }

    /// Starts the network listener once (on [`LAN_PORT`], or any free port when that is taken)
    /// and returns its port.
    pub async fn ensure_listening(self: &Arc<Self>) -> std::io::Result<u16> {
        let mut port = self.port.lock().await;
        if let Some(p) = *port {
            return Ok(p);
        }
        let l = match tokio::net::TcpListener::bind(("0.0.0.0", LAN_PORT)).await {
            Ok(l) => l,
            Err(_) => tokio::net::TcpListener::bind(("0.0.0.0", 0)).await?,
        };
        let p = l.local_addr()?.port();
        let app = Router::new()
            .route("/pkg-host/{token}/{name}", get(serve).head(serve))
            .with_state(self.clone());
        tokio::spawn(async move {
            let _ = axum::serve(l, app).await;
        });
        ps4upload_core::clog!(Info, "install", "package server listening on port {p}");
        *port = Some(p);
        Ok(p)
    }
}

fn getrandom_fill(buf: &mut [u8]) {
    // /dev/urandom on macOS/Linux; elsewhere a time+address mix (Windows has no /dev/urandom).
    use std::io::Read;
    if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
        if f.read_exact(buf).is_ok() {
            return;
        }
    }
    let mut x = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0) as u64
        ^ (buf.as_ptr() as u64);
    for b in buf.iter_mut() {
        // splitmix64
        x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = x;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        *b = (z ^ (z >> 31)) as u8;
    }
}

/// One `bytes=a-b` / `bytes=a-` / `bytes=-n` range within `size`; None = the whole file.
/// Err(()) = a range that cannot be satisfied.
pub(crate) fn parse_range(h: Option<&str>, size: u64) -> Result<Option<(u64, u64)>, ()> {
    let Some(h) = h else { return Ok(None) };
    let Some(spec) = h.trim().strip_prefix("bytes=") else {
        return Ok(None);
    };
    if spec.contains(',') {
        return Ok(None); // several ranges: the whole file is a valid answer
    }
    let (a, b) = spec.split_once('-').ok_or(())?;
    let (start, end) = if a.is_empty() {
        let n: u64 = b.parse().map_err(|_| ())?;
        if n == 0 {
            return Err(());
        }
        (size.saturating_sub(n), size - 1)
    } else {
        let s: u64 = a.parse().map_err(|_| ())?;
        let e = if b.is_empty() {
            size.saturating_sub(1)
        } else {
            b.parse::<u64>()
                .map_err(|_| ())?
                .min(size.saturating_sub(1))
        };
        (s, e)
    };
    if size == 0 || start >= size || start > end {
        return Err(());
    }
    Ok(Some((start, end)))
}

async fn serve(
    State(host): State<Arc<PkgHost>>,
    method: Method,
    UrlPath((token, _name)): UrlPath<(String, String)>,
    headers: HeaderMap,
) -> Response {
    let Some((path, size)) = host.lookup(&token) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let range = match parse_range(
        headers.get(header::RANGE).and_then(|v| v.to_str().ok()),
        size,
    ) {
        Ok(r) => r,
        Err(()) => {
            return (
                StatusCode::RANGE_NOT_SATISFIABLE,
                [(header::CONTENT_RANGE, format!("bytes */{size}"))],
            )
                .into_response()
        }
    };
    let (start, end) = range.unwrap_or((0, size.saturating_sub(1)));
    let len = if size == 0 { 0 } else { end - start + 1 };
    let mut resp = Response::builder()
        .status(if range.is_some() {
            StatusCode::PARTIAL_CONTENT
        } else {
            StatusCode::OK
        })
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CONTENT_LENGTH, len.to_string());
    if range.is_some() {
        resp = resp.header(header::CONTENT_RANGE, format!("bytes {start}-{end}/{size}"));
    }
    if method == Method::HEAD {
        return resp.body(Body::empty()).unwrap().into_response();
    }
    let mut f = match tokio::fs::File::open(&path).await {
        Ok(f) => f,
        Err(_) => return StatusCode::NOT_FOUND.into_response(),
    };
    if f.seek(std::io::SeekFrom::Start(start)).await.is_err() {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }
    let stream = futures_util::stream::unfold((f, len), |(mut f, left)| async move {
        if left == 0 {
            return None;
        }
        let mut buf = vec![0u8; CHUNK.min(left as usize)];
        match f.read(&mut buf).await {
            Ok(0) => None,
            Ok(n) => {
                buf.truncate(n);
                Some((
                    Ok::<_, std::io::Error>(axum::body::Bytes::from(buf)),
                    (f, left - n as u64),
                ))
            }
            Err(e) => Some((Err(e), (f, 0))),
        }
    });
    resp.body(Body::from_stream(stream))
        .unwrap()
        .into_response()
}

/// This computer's address on the network that reaches `console` (no packet is sent).
pub fn lan_ip_for(console: &str) -> std::io::Result<IpAddr> {
    let host = console.split(':').next().unwrap_or(console);
    let target: SocketAddr = std::net::ToSocketAddrs::to_socket_addrs(&(host, 9))?
        .find(SocketAddr::is_ipv4)
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "no IPv4 address"))?;
    let s = std::net::UdpSocket::bind("0.0.0.0:0")?;
    s.connect(target)?;
    Ok(s.local_addr()?.ip())
}

#[derive(Deserialize)]
pub struct StreamBody {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    /// The .pkg on this computer.
    src: Option<String>,
}

/// `POST /api/ps4/install/stream {addr, src}` → `{ok:true, task, content_id, title_id, type,
/// size, patch, url}`: the PS4's installer downloads `src` from this computer and installs it.
/// Progress: `GET /api/ps4/install/status`.
pub async fn install_stream(State(st): State<AppState>, Json(b): Json<StreamBody>) -> Response {
    let Some(addr) = crate::need_addr(b.addr) else {
        return crate::missing_addr();
    };
    let Some(src) = b.src.filter(|s| !s.trim().is_empty()) else {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "src is the .pkg on this computer",
        );
    };
    let path = PathBuf::from(&src);
    let (info, size) = match read_info(&path) {
        Ok(v) => v,
        Err(e) => return api_err(StatusCode::BAD_REQUEST, "not_a_package", e),
    };
    let Some(ty) = info.bgft_type else {
        return api_err(
            StatusCode::BAD_REQUEST,
            "unsupported",
            format!(
                "this kind of package (type 0x{:x}) cannot be installed",
                info.content_type
            ),
        );
    };
    if info.size != size {
        return api_err(
            StatusCode::BAD_REQUEST,
            "not_a_package",
            format!(
                "the file is {size} bytes but its header says {}: an incomplete copy?",
                info.size
            ),
        );
    }
    let ip = match lan_ip_for(&addr) {
        Ok(ip) => ip,
        Err(e) => {
            return api_err(
                StatusCode::BAD_GATEWAY,
                "unreachable",
                format!("no route to {addr}: {e}"),
            )
        }
    };
    let port = match st.pkg_host.ensure_listening().await {
        Ok(p) => p,
        Err(e) => {
            return api_err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal",
                format!("the package server could not start: {e}"),
            )
        }
    };
    let token = st.pkg_host.register(&path, size);
    let url = format!(
        "http://{ip}:{port}/pkg-host/{token}/{}.pkg",
        info.content_id
    );
    ps4upload_core::clog!(
        Info,
        "install",
        "stream {} ({ty}, {size} bytes) to {addr}",
        info.content_id
    );
    let body = json!({
        "op": "start_url",
        "url": url,
        "content_id": info.content_id,
        "type": ty,
        "size": size.to_string(),
        "patch": if info.patch { "1" } else { "0" },
    });
    let r = crate::api::text_call_pub(
        &st,
        Some(addr),
        ps4upload_ava1::gen::METHOD_PKG_INSTALL,
        body,
    )
    .await;
    if r.status() != StatusCode::OK {
        return r;
    }
    let bytes = axum::body::to_bytes(r.into_body(), 64 << 10)
        .await
        .unwrap_or_default();
    let mut v: serde_json::Value = serde_json::from_slice(&bytes).unwrap_or_default();
    if let Some(o) = v.as_object_mut() {
        o.insert("title_id".into(), json!(info.title_id));
        o.insert("type".into(), json!(ty));
        o.insert("size".into(), json!(size));
        o.insert("patch".into(), json!(info.patch));
        o.insert("url".into(), json!(url));
    }
    Json(v).into_response()
}

fn read_info(path: &Path) -> Result<(PkgInfo, u64), String> {
    use std::io::Read;
    let mut f = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let size = f.metadata().map_err(|e| e.to_string())?.len();
    let mut b = vec![0u8; HEADER_NEED];
    f.read_exact(&mut b)
        .map_err(|_| "this is not a PS4 package (too short)".to_string())?;
    let info = parse_header(&b).ok_or_else(|| "this is not a PS4 package".to_string())?;
    Ok((info, size))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(ty: u32, flags: u32, size: u64) -> Vec<u8> {
        let mut b = vec![0u8; HEADER_NEED];
        b[..4].copy_from_slice(b"\x7fCNT");
        b[0x40..0x64].copy_from_slice(b"UP0102-CUSA33878_00-SLUS007480000000");
        b[0x74..0x78].copy_from_slice(&ty.to_be_bytes());
        b[0x78..0x7c].copy_from_slice(&flags.to_be_bytes());
        b[0x430..0x438].copy_from_slice(&size.to_be_bytes());
        b
    }

    #[test]
    fn headers() {
        let i = parse_header(&header(0x1A, 0x0A00_0000, 4_971_429_888)).unwrap();
        assert_eq!(i.title_id, "CUSA33878");
        assert_eq!(i.bgft_type, Some("PS4GD"));
        assert!(!i.patch);
        assert_eq!(i.size, 4_971_429_888);
        assert!(parse_header(&header(0x1A, 0x0040_0000, 1)).unwrap().patch);
        assert_eq!(
            parse_header(&header(0x1B, 0, 1)).unwrap().bgft_type,
            Some("PS4AC")
        );
        assert_eq!(parse_header(&header(0x99, 0, 1)).unwrap().bgft_type, None);
        let mut bad = header(0x1A, 0, 1);
        bad[1] = b'X';
        assert!(parse_header(&bad).is_none());
        assert!(parse_header(&header(0x1A, 0, 1)[..HEADER_NEED - 1]).is_none());
    }

    #[test]
    fn ranges() {
        assert_eq!(parse_range(None, 100), Ok(None));
        assert_eq!(parse_range(Some("bytes=0-9"), 100), Ok(Some((0, 9))));
        assert_eq!(parse_range(Some("bytes=90-"), 100), Ok(Some((90, 99))));
        assert_eq!(parse_range(Some("bytes=-10"), 100), Ok(Some((90, 99))));
        assert_eq!(parse_range(Some("bytes=50-500"), 100), Ok(Some((50, 99))));
        assert_eq!(parse_range(Some("bytes=100-"), 100), Err(()));
        assert_eq!(parse_range(Some("bytes=9-3"), 100), Err(()));
        assert_eq!(parse_range(Some("bytes=0-1,5-6"), 100), Ok(None));
    }

    #[tokio::test]
    async fn serves_only_registered_files_with_ranges() {
        let dir = std::env::temp_dir().join(format!("ps4upload-pkghost-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("x.pkg");
        let data: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
        std::fs::write(&f, &data).unwrap();
        let host = Arc::new(PkgHost::default());
        let token = host.register(&f, data.len() as u64);
        let app = Router::new()
            .route("/pkg-host/{token}/{name}", get(serve).head(serve))
            .with_state(host.clone());
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let a = l.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
        let get = |path: String, range: Option<&'static str>| async move {
            use tokio::io::AsyncWriteExt;
            let mut s = tokio::net::TcpStream::connect(a).await.unwrap();
            let r = range.map(|r| format!("Range: {r}\r\n")).unwrap_or_default();
            s.write_all(
                format!("GET {path} HTTP/1.1\r\nHost: x\r\n{r}Connection: close\r\n\r\n")
                    .as_bytes(),
            )
            .await
            .unwrap();
            let mut out = Vec::new();
            s.read_to_end(&mut out).await.unwrap();
            out
        };
        let whole = get(format!("/pkg-host/{token}/a.pkg"), None).await;
        assert!(whole.starts_with(b"HTTP/1.1 200"));
        assert!(whole.ends_with(&data[data.len() - 1000..]));
        let part = get(format!("/pkg-host/{token}/a.pkg"), Some("bytes=1000-1009")).await;
        let text = String::from_utf8_lossy(&part);
        assert!(text.starts_with("HTTP/1.1 206"), "{text}");
        assert!(
            text.contains("content-range: bytes 1000-1009/300000"),
            "{text}"
        );
        assert!(part.ends_with(&data[1000..1010]));
        let nope = get(
            "/pkg-host/00000000000000000000000000000000/a.pkg".into(),
            None,
        )
        .await;
        assert!(nope.starts_with(b"HTTP/1.1 404"));
        let other = get("/api/version".into(), None).await;
        assert!(other.starts_with(b"HTTP/1.1 404"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
