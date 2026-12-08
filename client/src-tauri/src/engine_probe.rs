//! Where the engine listens, and whether it answers. Shared by the desktop sidecar (`engine.rs`)
//! and the engine inside the phone app (`engine_mobile.rs`): the page calls the same address on
//! both.

use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::timeout;

pub const ENGINE_HOST: &str = "127.0.0.1";
pub const ENGINE_PORT: u16 = 19123;
pub const READINESS_PROBE: &str = "/api/version";
const PROBE_TIMEOUT: Duration = Duration::from_millis(800);

/// Whether the engine answers `GET /api/version` with 200. A plain HTTP/1.0 request over TCP:
/// the shell needs no HTTP client crate for one loopback probe.
pub async fn probe() -> bool {
    let attempt = async {
        let mut stream = TcpStream::connect((ENGINE_HOST, ENGINE_PORT)).await.ok()?;
        let req = format!(
            "GET {READINESS_PROBE} HTTP/1.0\r\nHost: {ENGINE_HOST}:{ENGINE_PORT}\r\nConnection: close\r\n\r\n"
        );
        stream.write_all(req.as_bytes()).await.ok()?;
        let mut head = [0u8; 16];
        let mut got = 0;
        while got < head.len() {
            let n = stream.read(&mut head[got..]).await.ok()?;
            if n == 0 {
                break;
            }
            got += n;
        }
        Some(status_is_ok(&head[..got]))
    };
    matches!(timeout(PROBE_TIMEOUT, attempt).await, Ok(Some(true)))
}

/// "HTTP/1.x 200" at the start of an answer.
fn status_is_ok(head: &[u8]) -> bool {
    let text = String::from_utf8_lossy(head);
    let mut parts = text.split_whitespace();
    matches!(parts.next(), Some(v) if v.starts_with("HTTP/")) && parts.next() == Some("200")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_200_status_line_is_ready() {
        assert!(status_is_ok(b"HTTP/1.1 200 OK\r\n"));
        assert!(status_is_ok(b"HTTP/1.0 200 OK"));
        assert!(!status_is_ok(b"HTTP/1.1 404 Not"));
        assert!(!status_is_ok(b"SSH-2.0-OpenSSH"));
        assert!(!status_is_ok(b""));
    }
}
