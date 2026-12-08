//! A stand-in PS4 helper for tests: an in-process AVA1 node on 127.0.0.1 that answers
//! `node.status`, `node.shutdown`, `fs.list`, `fs.stat` and `fs.write` from an in-memory file
//! table, and a [`Client`] in a scratch folder that trusts it (and is trusted by it).
//! Built only for tests (`cfg(test)` or the `test-node` feature).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use ava1::keys::Identity;
use ava1::peers::PeerStore;
use ava1::server::{self, RpcHandler, ServerCtx};
use ava1::session::RpcReply;
use ava1::wire::Message;

use crate::client::Client;
use crate::gen;
use crate::upload::TMP_SUFFIX;

type Files = Arc<Mutex<BTreeMap<String, Vec<u8>>>>;

/// The node's name and the version its `node.status` reports.
pub const NODE_NAME: &str = "test-ps4";
pub const NODE_VERSION: &str = "0.1.0-test";

pub struct TestNode {
    pub client: Arc<Client>,
    pub port: u16,
    pub shutdowns: Arc<AtomicU64>,
    files: Files,
    offsets: Arc<Mutex<Vec<u64>>>,
    scratch: PathBuf,
    _server: tokio::task::JoinHandle<()>,
}

fn ok(body: Vec<u8>) -> RpcReply {
    RpcReply {
        status: gen::STATUS_OK,
        body,
    }
}

fn err(code: u16, text: &str) -> RpcReply {
    RpcReply {
        status: code,
        body: text.as_bytes().to_vec(),
    }
}

/// A fresh scratch folder under the system temp folder, removed when the node is dropped.
fn scratch() -> PathBuf {
    static N: AtomicU64 = AtomicU64::new(0);
    let p = std::env::temp_dir().join(format!(
        "ps4upload-test-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).expect("scratch folder");
    p
}

fn handle(
    method: u16,
    body: &[u8],
    files: &Files,
    offsets: &Mutex<Vec<u64>>,
    shutdowns: &AtomicU64,
) -> RpcReply {
    let mut files = files.lock().unwrap();
    match method {
        gen::METHOD_NODE_STATUS => ok(gen::NodeStatus {
            version: NODE_VERSION.into(),
            ps5_kernel: "9.00".into(),
            instance_id: 42,
            ucred_elevated: 1,
            caps: Some(r#"{"platform":"ps4","fw":"9.00","data":1}"#.into()),
            ..Default::default()
        }
        .to_bytes()
        .unwrap()),
        gen::METHOD_NODE_SHUTDOWN => {
            shutdowns.fetch_add(1, Ordering::SeqCst);
            ok(Vec::new())
        }
        gen::METHOD_FS_STAT => {
            let Ok(p) = gen::FsPath::decode(body) else {
                return err(gen::ERR_PROTOCOL, "bad body");
            };
            match files.get(&p.path) {
                Some(f) => ok(gen::FsStat {
                    size: f.len() as u64,
                    mode: 0o777,
                    ..Default::default()
                }
                .to_bytes()
                .unwrap()),
                None => err(gen::ERR_IO, "fs_stat_failed_errno_2"),
            }
        }
        gen::METHOD_FS_LIST => {
            let Ok(l) = gen::FsList::decode(body) else {
                return err(gen::ERR_PROTOCOL, "bad body");
            };
            let prefix = format!("{}/", l.path.trim_end_matches('/'));
            let entries = files
                .iter()
                .filter_map(|(k, v)| {
                    let name = k.strip_prefix(&prefix)?;
                    (!name.contains('/')).then(|| gen::FsEntry {
                        name: name.to_string(),
                        kind: 0,
                        size: v.len() as u64,
                        mtime: Some(1_700_000_000),
                        mode: None,
                    })
                })
                .collect::<Vec<_>>();
            ok(gen::FsListResult {
                total_scanned: entries.len() as u32,
                entries,
                more: 0,
            }
            .to_bytes()
            .unwrap())
        }
        gen::METHOD_FS_WRITE => {
            let Ok(w) = gen::FsWrite::decode(body) else {
                return err(gen::ERR_PROTOCOL, "bad body");
            };
            if w.flags & (gen::FSW_AT_OFFSET | gen::FSW_APPEND) == 0 {
                files.insert(w.path, w.data);
                return ok(Vec::new());
            }
            offsets.lock().unwrap().push(w.offset);
            let tmp = format!("{}{TMP_SUFFIX}", w.path);
            let f = files.entry(tmp.clone()).or_default();
            if w.offset == 0 {
                f.clear();
            }
            let end = w.offset as usize + w.data.len();
            if f.len() < end {
                f.resize(end, 0);
            }
            f[w.offset as usize..end].copy_from_slice(&w.data);
            if w.flags & gen::FSW_COMMIT != 0 {
                let done = files.remove(&tmp).unwrap_or_default();
                files.insert(w.path, done);
            }
            ok(Vec::new())
        }
        _ => err(gen::ERR_UNKNOWN_METHOD, "unknown method"),
    }
}

impl TestNode {
    /// Starts the node on 127.0.0.1:0 and a client for it.
    pub async fn start() -> TestNode {
        let scratch = scratch();
        let client = Client::open(&scratch.join("ava")).expect("client identity");
        let node_id = Identity::generate().expect("node identity");
        let mut node_peers = PeerStore::in_memory();
        node_peers
            .add(client.public_key(), "test engine")
            .expect("trust the engine");
        client
            .trust(node_id.public(), NODE_NAME)
            .expect("trust the node");
        let files: Files = Arc::default();
        let offsets: Arc<Mutex<Vec<u64>>> = Arc::default();
        let shutdowns = Arc::new(AtomicU64::new(0));
        let rpc: RpcHandler = {
            let (files, offsets, shutdowns) = (files.clone(), offsets.clone(), shutdowns.clone());
            Box::new(move |m, b| handle(m, b, &files, &offsets, &shutdowns))
        };
        let ctx = Arc::new(ServerCtx::new(node_id, NODE_NAME, node_peers, rpc).with_mgmt());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind 127.0.0.1");
        let port = listener.local_addr().unwrap().port();
        let server = tokio::spawn(server::serve(listener, ctx));
        TestNode {
            client: Arc::new(client.with_port(port)),
            port,
            shutdowns,
            files,
            offsets,
            scratch,
            _server: server,
        }
    }

    /// The console address to give the client.
    pub fn console(&self) -> String {
        "127.0.0.1".to_string()
    }

    /// The scratch folder (removed on drop).
    pub fn scratch(&self) -> &Path {
        &self.scratch
    }

    /// Writes a local file in the scratch folder.
    pub fn local_file(&self, name: &str, body: &[u8]) -> PathBuf {
        let p = self.scratch.join(name);
        std::fs::write(&p, body).expect("write a local file");
        p
    }

    /// A file on the node.
    pub fn file(&self, path: &str) -> Option<Vec<u8>> {
        self.files.lock().unwrap().get(path).cloned()
    }

    /// Puts a file on the node.
    pub fn put(&self, path: &str, body: Vec<u8>) {
        self.files.lock().unwrap().insert(path.to_string(), body);
    }

    /// The offsets of every chunked `fs.write`, in order.
    pub fn write_offsets(&self) -> Vec<u64> {
        self.offsets.lock().unwrap().clone()
    }
}

impl Drop for TestNode {
    fn drop(&mut self) {
        self._server.abort();
        let _ = std::fs::remove_dir_all(&self.scratch);
    }
}
