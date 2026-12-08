//! A stand-in PS4 helper for tests: an in-process AVA1 node on 127.0.0.1 whose "PS4" is a
//! scratch folder (`<scratch>/console` is the console's `/`). It answers `node.status`,
//! `node.shutdown`, `fs.list/stat/mkdir/rename/read/freespace`, `job.run` DELETE,
//! `job.list/status/cancel`, and takes uploads through AVA1's real data plane (the crate's
//! `FolderHost`, with resume and journals), so transfers run end to end. Built only for tests
//! (`cfg(test)` or the `test-node` feature).
//!
//! Like the real helper it refuses the trust store (`/data/ps4upload/ava`) and a move between
//! drives: anything under `/mnt/usb0` counts as another drive.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use ava1::conn::Frame;
use ava1::host::FolderHost;
use ava1::keys::Identity;
use ava1::peers::PeerStore;
use ava1::router::{JobHost, JobLink};
use ava1::server::{self, RpcHandler, ServerCtx};
use ava1::session::RpcReply;
use ava1::wire::{FrameMessage, Message};

use crate::client::Client;
use crate::gen;

/// The node's name and the version its `node.status` reports.
pub const NODE_NAME: &str = "test-ps4";
pub const NODE_VERSION: &str = "0.1.0-test";
/// A delete of a path ending in this name runs until it is cancelled (for the jobs tests).
pub const SLOW_DELETE: &str = "slow";

#[derive(Clone, Debug)]
struct FakeJob {
    id: [u8; 16],
    state: u8,
    files: u32,
    cause: Option<String>,
}

#[derive(Default)]
struct NodeState {
    jobs: Vec<FakeJob>,
}

pub struct TestNode {
    pub client: Arc<Client>,
    pub port: u16,
    pub shutdowns: Arc<AtomicU64>,
    /// The node's server context (pairing window, codes).
    pub ctx: Arc<ServerCtx>,
    root: PathBuf,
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

/// The local path of console path `p` (absolute, no `..`), or None.
fn local(root: &Path, p: &str) -> Option<PathBuf> {
    if !p.starts_with('/') || p.split('/').any(|c| c == "..") {
        return None;
    }
    Some(root.join(p.trim_start_matches('/')))
}

fn protected(p: &str) -> bool {
    p == "/data/ps4upload/ava" || p.starts_with("/data/ps4upload/ava/")
}

fn drive(p: &str) -> &'static str {
    if p.starts_with("/mnt/usb0/") {
        "usb0"
    } else {
        "internal"
    }
}

fn io_err(prefix: &str, e: &std::io::Error) -> RpcReply {
    err(
        gen::ERR_IO,
        &format!("{prefix}_errno_{}", e.raw_os_error().unwrap_or(5)),
    )
}

fn kind_of(m: &std::fs::Metadata) -> u8 {
    if m.is_dir() {
        gen::ENTRY_DIR
    } else if m.is_file() {
        gen::ENTRY_FILE
    } else if m.file_type().is_symlink() {
        gen::ENTRY_LINK
    } else {
        gen::ENTRY_OTHER
    }
}

fn mtime(m: &std::fs::Metadata) -> u64 {
    m.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// The `"path"` of a `job.run` DELETE's JSON args.
fn delete_path(args: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(args).ok()?;
    let at = text.find("\"path\"")? + 6;
    let rest = text[at..].trim_start().strip_prefix(':')?.trim_start();
    let rest = rest.strip_prefix('"')?;
    Some(rest[..rest.find('"')?].to_string())
}

fn handle(
    method: u16,
    body: &[u8],
    root: &Path,
    state: &Mutex<NodeState>,
    shutdowns: &AtomicU64,
) -> RpcReply {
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
            let Some(l) = local(root, &p.path).filter(|_| !protected(&p.path)) else {
                return err(gen::ERR_PATH, "fs_stat_path_denied");
            };
            match std::fs::metadata(&l) {
                Ok(m) => ok(gen::FsStat {
                    kind: kind_of(&m),
                    size: if m.is_file() { m.len() } else { 0 },
                    mtime: mtime(&m),
                    mode: 0o777,
                    ..Default::default()
                }
                .to_bytes()
                .unwrap()),
                Err(e) => io_err("fs_stat_failed", &e),
            }
        }
        gen::METHOD_FS_LIST => {
            let Ok(q) = gen::FsList::decode(body) else {
                return err(gen::ERR_PROTOCOL, "bad body");
            };
            let Some(l) = local(root, &q.path).filter(|_| !protected(&q.path)) else {
                return err(gen::ERR_PATH, "fs_list_dir_path_denied");
            };
            let rd = match std::fs::read_dir(&l) {
                Ok(rd) => rd,
                Err(e) => return io_err("fs_list_dir_opendir", &e),
            };
            let mut all: Vec<_> = rd.filter_map(|e| e.ok()).collect();
            all.sort_by_key(|e| e.file_name());
            let limit = if q.limit == 0 { 256 } else { q.limit as usize };
            let skip = q.offset as usize;
            let entries: Vec<_> = all
                .iter()
                .skip(skip)
                .take(limit)
                .map(|e| {
                    let m = e.metadata().ok();
                    gen::FsEntry {
                        name: e.file_name().to_string_lossy().into_owned(),
                        kind: m.as_ref().map(kind_of).unwrap_or(gen::ENTRY_UNKNOWN),
                        size: m.as_ref().filter(|m| m.is_file()).map_or(0, |m| m.len()),
                        mtime: m.as_ref().map(mtime),
                        mode: None,
                    }
                })
                .collect();
            ok(gen::FsListResult {
                total_scanned: (skip + entries.len()) as u32,
                more: u8::from(skip + entries.len() < all.len()),
                entries,
            }
            .to_bytes()
            .unwrap())
        }
        gen::METHOD_FS_MKDIR => {
            let Ok(q) = gen::FsMkdir::decode(body) else {
                return err(gen::ERR_PROTOCOL, "bad body");
            };
            let Some(l) = local(root, &q.path).filter(|_| !protected(&q.path)) else {
                return err(gen::ERR_PATH, "fs_mkdir_path_not_allowed");
            };
            match std::fs::create_dir_all(&l) {
                Ok(()) => ok(Vec::new()),
                Err(e) => io_err("fs_mkdir_failed", &e),
            }
        }
        gen::METHOD_FS_RENAME => {
            let Ok(q) = gen::FsRename::decode(body) else {
                return err(gen::ERR_PROTOCOL, "bad body");
            };
            let (Some(from), Some(to)) = (local(root, &q.from), local(root, &q.to)) else {
                return err(gen::ERR_PATH, "fs_move_path_not_allowed");
            };
            if protected(&q.from) || protected(&q.to) {
                return err(gen::ERR_PATH, "fs_move_path_not_allowed");
            }
            if drive(&q.from) != drive(&q.to) {
                return err(gen::ERR_CROSS_DEVICE, "fs_move_cross_mount");
            }
            if to.symlink_metadata().is_ok() && q.overwrite == 0 {
                return err(gen::ERR_EXISTS, "fs_move_exists");
            }
            match std::fs::rename(&from, &to) {
                Ok(()) => ok(Vec::new()),
                Err(e) => io_err("fs_move_failed", &e),
            }
        }
        gen::METHOD_FS_READ => {
            let Ok(q) = gen::FsRead::decode(body) else {
                return err(gen::ERR_PROTOCOL, "bad body");
            };
            let Some(l) = local(root, &q.path).filter(|_| !protected(&q.path)) else {
                return err(gen::ERR_PATH, "fs_read_path_not_allowed");
            };
            let all = match std::fs::read(&l) {
                Ok(b) => b,
                Err(e) => return io_err("fs_read_stat_failed", &e),
            };
            let start = (q.offset as usize).min(all.len());
            let end = (start + q.len.min(gen::FS_READ_MAX) as usize).min(all.len());
            ok(gen::FsReadResult {
                data: all[start..end].to_vec(),
                eof: u8::from(end == all.len()),
            }
            .to_bytes()
            .unwrap())
        }
        gen::METHOD_FS_FREESPACE => ok(gen::FsFreeSpace {
            usable: 900 << 20,
            free: 1000 << 20,
            total: 4000 << 20,
            reserve: 100 << 20,
            dev: 1,
        }
        .to_bytes()
        .unwrap()),
        gen::METHOD_JOB_RUN => {
            let Ok(r) = gen::JobRun::decode(body) else {
                return err(gen::ERR_PROTOCOL, "bad body");
            };
            if r.op != gen::JOB_OP_DELETE {
                return err(gen::ERR_UNKNOWN_METHOD, "unsupported");
            }
            let Some(path) = delete_path(&r.args) else {
                return err(gen::ERR_PROTOCOL, "fs_delete_missing_path");
            };
            let mut job = FakeJob {
                id: r.job_id,
                state: 1,
                files: 0,
                cause: None,
            };
            match local(root, &path).filter(|_| !protected(&path) && path != "/data") {
                None => {
                    job.state = 2;
                    job.cause = Some("fs_delete_path_not_allowed".into());
                }
                Some(_) if path.ends_with(SLOW_DELETE) => job.state = 0,
                Some(l) => {
                    let gone = if l.is_dir() {
                        std::fs::remove_dir_all(&l)
                    } else {
                        std::fs::remove_file(&l)
                    };
                    match gone {
                        Ok(()) => job.files = 1,
                        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                        Err(e) => {
                            job.state = 2;
                            job.cause = Some(format!("fs_delete_partial: {e}"));
                        }
                    }
                }
            }
            let reply = gen::Status {
                job_id: job.id,
                state: Some(job.state),
                ..Default::default()
            };
            state.lock().unwrap().jobs.push(job);
            ok(reply.to_bytes().unwrap())
        }
        gen::METHOD_JOB_LIST => {
            let jobs = state
                .lock()
                .unwrap()
                .jobs
                .iter()
                .map(|j| gen::JobEntry {
                    job_id: j.id,
                    kind: 4,
                    state: j.state,
                    files_done: j.files,
                    files_total: j.files,
                    bytes_done: 0,
                    bytes_total: 0,
                })
                .collect();
            ok(gen::JobListResult { jobs }.to_bytes().unwrap())
        }
        gen::METHOD_JOB_STATUS | gen::METHOD_JOB_CANCEL => {
            let Ok(r) = gen::JobRef::decode(body) else {
                return err(gen::ERR_PROTOCOL, "bad body");
            };
            let mut st = state.lock().unwrap();
            let Some(j) = st.jobs.iter_mut().find(|j| j.id == r.job_id) else {
                return err(gen::ERR_UNKNOWN_JOB, "unknown job");
            };
            if method == gen::METHOD_JOB_CANCEL {
                if j.state == 0 {
                    j.state = 2;
                    j.cause = Some("cancelled".into());
                }
                return ok(Vec::new());
            }
            ok(gen::Status {
                job_id: j.id,
                files_done: j.files,
                files_total: j.files,
                state: Some(j.state),
                current: j.cause.clone(),
                code: (j.state == 2).then_some(gen::ERR_IO),
                ..Default::default()
            }
            .to_bytes()
            .unwrap())
        }
        _ => err(gen::ERR_UNKNOWN_METHOD, "unknown method"),
    }
}

/// `FolderHost` with the PS4's absolute job roots: `/data/x` is `<console>/data/x`.
struct ConsoleHost(FolderHost);

impl JobHost for ConsoleHost {
    fn accept(&self, link: JobLink, mut first: Frame, peer: [u8; 32]) {
        if first.ty == gen::JobOpen::TYPE {
            if let Ok(mut open) = first.decode::<gen::JobOpen>() {
                if protected(&open.root) {
                    open.root = "../refused".into(); // FolderHost answers ERR_PATH
                } else {
                    open.root = open.root.trim_start_matches('/').to_string();
                }
                if let Ok(b) = open.to_bytes() {
                    first.body = b;
                }
            }
        }
        self.0.accept(link, first, peer)
    }
}

impl TestNode {
    /// Starts the node on 127.0.0.1:0 and a client for it.
    pub async fn start() -> TestNode {
        let scratch = scratch();
        let root = scratch.join("console");
        std::fs::create_dir_all(root.join("data")).expect("console folder");
        let client = Client::open(&scratch.join("ava")).expect("client identity");
        let node_id = Identity::generate().expect("node identity");
        let mut node_peers = PeerStore::in_memory();
        node_peers
            .add(client.public_key(), "test engine")
            .expect("trust the engine");
        client
            .trust(node_id.public(), NODE_NAME)
            .expect("trust the node");
        let shutdowns = Arc::new(AtomicU64::new(0));
        let state: Arc<Mutex<NodeState>> = Arc::default();
        let rpc: RpcHandler = {
            let (root, state, shutdowns) = (root.clone(), state.clone(), shutdowns.clone());
            Box::new(move |m, b| handle(m, b, &root, &state, &shutdowns))
        };
        let host = Arc::new(ConsoleHost(FolderHost {
            root: root.clone(),
            jobs_dir: scratch.join("node-jobs"),
        }));
        let ctx = Arc::new(
            ServerCtx::new(node_id, NODE_NAME, node_peers, rpc)
                .with_mgmt()
                .with_jobs(host),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind 127.0.0.1");
        let port = listener.local_addr().unwrap().port();
        let server = tokio::spawn(server::serve(listener, ctx.clone()));
        TestNode {
            client: Arc::new(client.with_port(port)),
            port,
            shutdowns,
            ctx,
            root,
            scratch,
            _server: server,
        }
    }

    /// A client in its own folder that the node does not trust yet (for pairing).
    pub fn stranger(&self, name: &str) -> Client {
        Client::open(&self.scratch.join(name))
            .expect("client identity")
            .with_port(self.port)
    }

    /// The console address to give the client.
    pub fn console(&self) -> String {
        "127.0.0.1".to_string()
    }

    /// The scratch folder (removed on drop).
    pub fn scratch(&self) -> &Path {
        &self.scratch
    }

    /// Where console path `p` is on this computer.
    pub fn local_path(&self, p: &str) -> PathBuf {
        local(&self.root, p).expect("an absolute console path")
    }

    /// Writes a local file in the scratch folder.
    pub fn local_file(&self, name: &str, body: &[u8]) -> PathBuf {
        let p = self.scratch.join(name);
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d).expect("a local folder");
        }
        std::fs::write(&p, body).expect("write a local file");
        p
    }

    /// A file on the node.
    pub fn file(&self, path: &str) -> Option<Vec<u8>> {
        std::fs::read(self.local_path(path)).ok()
    }

    /// Puts a file on the node (and its folders).
    pub fn put(&self, path: &str, body: Vec<u8>) {
        let p = self.local_path(path);
        std::fs::create_dir_all(p.parent().unwrap()).expect("console folders");
        std::fs::write(p, body).expect("write a console file");
    }
}

impl Drop for TestNode {
    fn drop(&mut self) {
        self._server.abort();
        let _ = std::fs::remove_dir_all(&self.scratch);
    }
}
