//! The harness of the loopback integration tests: the whole engine, built the way its binary builds it
//! (`AppState::from_env` over its own data folder), served on 127.0.0.1 and called over HTTP the
//! way the app calls it, against the stand-in PS4 helper (`ps4upload_ava1::test_node`, a real
//! AVA1 node on 127.0.0.1 whose "PS4" is a scratch folder). Nothing here reaches a console or
//! the network.
//!
//! What the crate's own unit tests cannot show: flows across features (upload, then the Files
//! operations on what landed, then a download), and state that must survive an engine restart
//! (the queue, schedules, transfer settings) because the engine here is started, stopped and
//! started again on the same data folder.

#![allow(dead_code)] // each test file uses part of it

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ps4upload_ava1::test_node::TestNode;
use ps4upload_ava1::Client;
use ps4upload_engine::AppState;
use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

// Test scratch paths removed when the test process exits (engine/test-support/test_tmp.rs).
#[path = "../../../../test-support/test_tmp.rs"]
mod test_tmp;

/// `PS4UPLOAD_DATA_DIR` is read by `AppState::from_env`: set and read under one lock.
static ENV: Mutex<()> = Mutex::new(());

/// A fresh, empty data folder for one engine.
pub fn data_dir(name: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let d = test_tmp::temp_path(format!(
        "ps4upload-tests-{}-{name}-{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// One running engine.
pub struct Engine {
    pub addr: SocketAddr,
    pub data_dir: PathBuf,
    pub state: AppState,
    server: tokio::task::JoinHandle<std::io::Result<()>>,
}

impl Engine {
    /// The engine as its binary starts it, on `data_dir`, talking to `client`'s helper.
    pub async fn start(data_dir: &Path, client: Arc<Client>) -> Engine {
        let mut st = {
            let _g = ENV.lock().unwrap_or_else(|e| e.into_inner());
            std::env::set_var(ps4upload_core_data_dir_env(), data_dir);
            AppState::from_env()
        };
        st.client = Some(client);
        // Discovery goes nowhere (no broadcast on the LAN from a test).
        st.discover = Some((Vec::new(), "127.0.0.1:0".into()));
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        let server = tokio::spawn(ps4upload_engine::serve(l, st.clone()));
        Engine {
            addr,
            data_dir: data_dir.to_path_buf(),
            state: st,
            server,
        }
    }

    /// One request; the status and the JSON answer (`Null` when the body is not JSON).
    pub async fn req(&self, method: &str, path: &str, body: Option<Value>) -> (u16, Value) {
        let (code, raw) = self.raw(method, path, body).await;
        (code, serde_json::from_slice(&raw).unwrap_or(Value::Null))
    }

    /// One request; the status and the raw body.
    pub async fn raw(&self, method: &str, path: &str, body: Option<Value>) -> (u16, Vec<u8>) {
        let mut s = tokio::net::TcpStream::connect(self.addr).await.unwrap();
        let body = body.map(|b| b.to_string()).unwrap_or_default();
        let ctype = if body.is_empty() {
            ""
        } else {
            "Content-Type: application/json\r\n"
        };
        let head = format!(
            "{method} {path} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n{ctype}Content-Length: {}\r\n\r\n",
            self.addr,
            body.len()
        );
        s.write_all(head.as_bytes()).await.unwrap();
        s.write_all(body.as_bytes()).await.unwrap();
        let mut out = Vec::new();
        s.read_to_end(&mut out).await.unwrap();
        let split = out
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .expect("an HTTP answer");
        let head = String::from_utf8_lossy(&out[..split]).to_lowercase();
        let code: u16 = head.split(' ').nth(1).unwrap().parse().unwrap();
        let mut rest = out[split + 4..].to_vec();
        if head.contains("transfer-encoding: chunked") {
            rest = dechunk(&rest);
        }
        (code, rest)
    }

    /// GET with `?addr=127.0.0.1` added.
    pub async fn get(&self, path: &str) -> (u16, Value) {
        let sep = if path.contains('?') { '&' } else { '?' };
        self.req("GET", &format!("{path}{sep}addr=127.0.0.1"), None)
            .await
    }

    /// POST a JSON body with `"addr":"127.0.0.1"` added.
    pub async fn post(&self, path: &str, mut body: Value) -> (u16, Value) {
        if let Some(o) = body.as_object_mut() {
            o.entry("addr").or_insert(Value::from("127.0.0.1"));
        }
        self.req("POST", path, Some(body)).await
    }

    /// The transfer `id` once `ok` holds (up to about 40 s).
    pub async fn wait_transfer(&self, id: &str, ok: impl Fn(&Value) -> bool) -> Value {
        let mut last = Value::Null;
        for _ in 0..1600 {
            let (_, v) = self.req("GET", "/api/transfers", None).await;
            if let Some(t) = v["transfers"]
                .as_array()
                .and_then(|a| a.iter().find(|t| t["id"] == id))
            {
                if ok(t) {
                    return t.clone();
                }
                last = t.clone();
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("transfer {id} never got there: {last}");
    }

    /// Polls `path` (GET) until `ok` holds (up to about 40 s); the last answer.
    pub async fn wait_get(&self, path: &str, ok: impl Fn(&Value) -> bool) -> Value {
        let mut last = Value::Null;
        for _ in 0..1600 {
            let (_, v) = self.req("GET", path, None).await;
            if ok(&v) {
                return v;
            }
            last = v;
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("{path} never got there: {last}");
    }

    /// Stops serving (the engine's background tasks stop with the test's runtime).
    pub fn stop(self) {
        self.server.abort();
    }
}

fn ps4upload_core_data_dir_env() -> &'static str {
    "PS4UPLOAD_DATA_DIR"
}

fn dechunk(mut b: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    loop {
        let Some(nl) = b.windows(2).position(|w| w == b"\r\n") else {
            return out;
        };
        let size = usize::from_str_radix(String::from_utf8_lossy(&b[..nl]).trim(), 16).unwrap_or(0);
        if size == 0 {
            return out;
        }
        out.extend_from_slice(&b[nl + 2..nl + 2 + size]);
        b = &b[nl + 2 + size + 2..];
    }
}

/// The stand-in PS4 and one engine for it, on a fresh data folder.
pub struct Rig {
    pub node: TestNode,
    pub engine: Engine,
}

impl Rig {
    pub async fn start(name: &str) -> Rig {
        let node = TestNode::start().await;
        let engine = Engine::start(&data_dir(name), node.client.clone()).await;
        Rig { node, engine }
    }
}

/// Deterministic test bytes.
pub fn data(n: usize) -> Vec<u8> {
    (0..n).map(|i| (i * 7 + i / 253) as u8).collect()
}
