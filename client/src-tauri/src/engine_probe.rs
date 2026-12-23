//! Where the engine listens, and whether it answers. Shared by the desktop sidecar (`engine.rs`)
//! and the engine inside the phone app (`engine_mobile.rs`): the page calls the same address on
//! both.

use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::timeout;

pub const ENGINE_HOST: &str = "127.0.0.1";
pub const ENGINE_PORT: u16 = 19310;
pub const READINESS_PROBE: &str = "/api/version";
const PROBE_TIMEOUT: Duration = Duration::from_millis(800);
/// More than the answer ever is.
const MAX_ANSWER: u64 = 16 * 1024;

/// Why the engine did not start the last time it was tried; none once it answers.
static START_ERROR: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

pub fn note_start(error: Option<&str>) {
    *START_ERROR.lock().unwrap_or_else(|e| e.into_inner()) = error.map(str::to_string);
}

/// For the page, which otherwise only sees an engine that does not answer.
#[tauri::command]
pub fn engine_start_error() -> Option<String> {
    START_ERROR
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

/// The version of the PS4Upload engine answering `GET /api/version` on `port`; `None` when
/// nothing answers, or something else does. A plain HTTP/1.0 request over TCP: the shell needs
/// no HTTP client for one loopback probe.
pub async fn version_on(port: u16) -> Option<String> {
    Some(answer_on(port).await?.version)
}

/// What an engine says of itself.
#[derive(Debug, PartialEq, Eq)]
pub struct Answer {
    pub version: String,
    /// It runs in a container (Docker): it sees other files than this app, and keeps its own
    /// settings, so the app does not take it for its own.
    pub container: bool,
}

/// [`version_on`], with the rest of the answer.
pub async fn answer_on(port: u16) -> Option<Answer> {
    let attempt = async {
        let mut stream = TcpStream::connect((ENGINE_HOST, port)).await.ok()?;
        let req = format!(
            "GET {READINESS_PROBE} HTTP/1.0\r\nHost: {ENGINE_HOST}:{port}\r\nConnection: close\r\n\r\n"
        );
        stream.write_all(req.as_bytes()).await.ok()?;
        let mut answer = Vec::new();
        // Not read_to_end's own error: what came before one still counts.
        let _ = stream.take(MAX_ANSWER).read_to_end(&mut answer).await;
        engine_answer(&answer)
    };
    timeout(PROBE_TIMEOUT, attempt).await.ok().flatten()
}

/// What is in a 200 answer of our engine's `/api/version`
/// (`{"name": "ps4upload-engine", "version": ...}`).
fn engine_answer(answer: &[u8]) -> Option<Answer> {
    let text = String::from_utf8_lossy(answer);
    let (head, body) = text.split_once("\r\n\r\n")?;
    let mut status = head.split_whitespace();
    if !status.next()?.starts_with("HTTP/") || status.next()? != "200" {
        return None;
    }
    let v: serde_json::Value = serde_json::from_str(body.trim()).ok()?;
    if v["name"] != "ps4upload-engine" {
        return None;
    }
    Some(Answer {
        version: v["version"].as_str()?.to_string(),
        container: v["container"] == true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_our_engines_answer_counts() {
        let ok = b"HTTP/1.0 200 OK\r\ncontent-type: application/json\r\n\r\n{\"name\":\"ps4upload-engine\",\"version\":\"0.0.8\"}";
        let host = Answer {
            version: "0.0.8".into(),
            container: false,
        };
        assert_eq!(engine_answer(ok), Some(host));
        let docker = b"HTTP/1.0 200 OK\r\n\r\n{\"name\":\"ps4upload-engine\",\"version\":\"0.0.8\",\"container\":true}";
        assert!(engine_answer(docker).is_some_and(|a| a.container));
        // Another program on the port, even one that answers 200, and an engine that is not ready.
        for other in [
            &b"HTTP/1.1 200 OK\r\n\r\n<html>hello</html>"[..],
            b"HTTP/1.1 200 OK\r\n\r\n{\"name\":\"something\",\"version\":\"0.0.8\"}",
            b"HTTP/1.1 404 Not Found\r\n\r\n{\"name\":\"ps4upload-engine\",\"version\":\"0.0.8\"}",
            b"HTTP/1.1 200 OK",
            b"SSH-2.0-OpenSSH",
            b"",
        ] {
            assert_eq!(engine_answer(other), None);
        }
    }

    #[tokio::test]
    async fn a_port_nothing_listens_on_has_no_engine() {
        let free = std::net::TcpListener::bind((ENGINE_HOST, 0)).unwrap();
        let port = free.local_addr().unwrap().port();
        drop(free);
        assert_eq!(version_on(port).await, None);
    }
}
