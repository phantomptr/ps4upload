//! What Mesh Drive (mesh_drive.rs) asks of a PS4, as plain blocking calls: a pass runs on a thread
//! of its own for as long as its copies take, and the helper's calls are the async client's. Every
//! function here waits on the runtime the engine serves on, so none may be called from an async
//! task (the routes go through `spawn_blocking`).

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use anyhow::{anyhow, bail, Result};
use ps4upload_ava1::client::{HELPER_NOT_RUNNING, UNREACHABLE};
use ps4upload_ava1::upload::Tuning;
use ps4upload_ava1::{classify, gen, Client};
use serde_json::Value;

use crate::AppState;

/// What the calls need: the engine's state and the runtime its connections live on.
#[derive(Clone)]
struct Io {
    st: AppState,
    rt: tokio::runtime::Handle,
}

static IO: RwLock<Option<Io>> = RwLock::new(None);

/// Called once the engine serves (again, on a phone that came back).
pub fn start(st: AppState) {
    #[cfg(test)]
    if PINNED.load(std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    set(st);
}

/// A test that syncs with a stand-in PS4 of its own: until [`Pinned`] goes, no engine another test
/// starts takes these calls to its PS4.
#[cfg(test)]
static PINNED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg(test)]
pub struct Pinned;

#[cfg(test)]
impl Drop for Pinned {
    fn drop(&mut self) {
        PINNED.store(false, std::sync::atomic::Ordering::SeqCst);
    }
}

#[cfg(test)]
pub fn start_pinned(st: AppState) -> Pinned {
    PINNED.store(true, std::sync::atomic::Ordering::SeqCst);
    set(st);
    Pinned
}

fn set(st: AppState) {
    let io = Io {
        st,
        rt: tokio::runtime::Handle::current(),
    };
    *IO.write().unwrap_or_else(|e| e.into_inner()) = Some(io);
}

fn io() -> Result<Io> {
    IO.read()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .ok_or_else(|| anyhow!("the engine is not serving yet"))
}

fn client() -> Result<(Io, Arc<Client>)> {
    let io = io()?;
    let c = io
        .st
        .client
        .clone()
        .ok_or_else(|| anyhow!("this engine has no identity"))?;
    Ok((io, c))
}

/// This engine's id among a PS4's devices (its key, hex).
pub fn id_hex() -> Option<String> {
    let (_, c) = client().ok()?;
    Some(ava1::hex::encode(&c.public_key()))
}

/// The reason of a PS4 in rest mode, next to `ps4upload_ava1::client`'s own.
pub const REST: &str = "rest_mode";

/// A call that failed: why, as a token (the client's, [`REST`], or the word the helper refused
/// with), and in words.
#[derive(Debug)]
pub struct CallError {
    pub reason: String,
    pub message: String,
}

impl std::fmt::Display for CallError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for CallError {}

/// The token of the first [`CallError`] in `e`.
pub fn reason_of(e: &anyhow::Error) -> Option<&str> {
    e.chain()
        .find_map(|c| c.downcast_ref::<CallError>())
        .map(|c| c.reason.as_str())
}

pub fn call_error(reason: &str, message: impl Into<String>) -> anyhow::Error {
    anyhow::Error::new(CallError {
        reason: reason.to_string(),
        message: message.into(),
    })
}

fn failed(addr: &str, e: &ava1::Ava1Error) -> anyhow::Error {
    let f = classify(e);
    // A PS4 in rest mode refuses like one whose helper is not running: it says which itself.
    if (f.reason == HELPER_NOT_RUNNING || f.reason == UNREACHABLE) && standby(addr) == Some(620) {
        return call_error(REST, "the PS4 is in rest mode");
    }
    let message = match e {
        // The helper's own words (`fs_stat_failed_errno_2`): what `is_not_found` reads.
        ava1::Ava1Error::Refused { message, .. } if !message.is_empty() => message.clone(),
        _ => f.message,
    };
    call_error(f.reason, message)
}

/// What the PS4 says of itself over discovery (200 awake, 620 in rest mode), asked at most once
/// per `DDP_KEPT`. None: no answer.
pub fn standby(addr: &str) -> Option<u16> {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    use std::time::Instant;
    const DDP_KEPT: Duration = Duration::from_secs(15);
    type Seen = Mutex<HashMap<String, (Instant, Option<u16>)>>;
    static SEEN: OnceLock<Seen> = OnceLock::new();
    let host = ps4upload_ava1::client::host_of(addr);
    let seen = SEEN.get_or_init(Default::default);
    let kept = seen
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&host)
        .copied();
    if let Some((at, code)) = kept {
        if at.elapsed() < DDP_KEPT {
            return code;
        }
    }
    let code = ps4upload_core::ddp::probe(&host, Duration::from_millis(1200))
        .ok()
        .map(|s| s.code);
    seen.lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(host, (Instant::now(), code));
    code
}

/// The helper's shared documents and locks. `Ok(None)`: a helper without them.
pub mod mesh {
    use super::*;
    use serde_json::json;

    fn ask(addr: &str, method: u16, body: Value) -> Result<Option<Value>> {
        #[cfg(test)]
        if let Some(f) = super::test::mesh_of(addr) {
            return f(method, &body);
        }
        let io = io()?;
        match io
            .rt
            .block_on(crate::mesh_api::call(&io.st, addr, method, body))
        {
            Ok(v) => Ok(v),
            Err(crate::mesh_api::Fail::Ava1(e)) => Err(failed(addr, &e)),
            Err(crate::mesh_api::Fail::Said(t)) => {
                let m = format!("the PS4 said no: {t}");
                Err(call_error(&t, m))
            }
        }
    }

    pub fn doc_get(addr: &str, name: &str) -> Result<Option<Value>> {
        ask(addr, gen::METHOD_MESH_DOC_GET, json!({ "name": name }))
    }

    pub fn doc_put(addr: &str, name: &str, base: u64, doc: &Value) -> Result<Option<Value>> {
        let body = json!({ "name": name, "base": base, "doc": doc });
        ask(addr, gen::METHOD_MESH_DOC_PUT, body)
    }

    pub fn state(addr: &str, since: u64, ev: u64) -> Result<Option<Value>> {
        let body = json!({ "since": since, "ev": ev });
        ask(addr, gen::METHOD_MESH_STATE, body)
    }

    pub fn lock(
        addr: &str,
        op: &str,
        name: &str,
        ttl: u64,
        force: bool,
        label: &str,
        owner: &str,
    ) -> Result<Option<Value>> {
        let body = json!({
            "op": op, "name": name, "ttl": ttl, "force": force,
            "label": crate::mesh_api::lock_label(label), "owner": owner,
        });
        ask(addr, gen::METHOD_MESH_LOCK, body)
    }
}

/// Files on a PS4.
pub mod fs_ops {
    use super::*;

    #[derive(Clone, Copy, Debug)]
    pub struct ListDirOptions {
        pub offset: u64,
        pub limit: u64,
    }

    impl Default for ListDirOptions {
        fn default() -> Self {
            Self {
                offset: 0,
                limit: 256,
            }
        }
    }

    #[derive(Clone, Debug)]
    pub struct Entry {
        pub name: String,
        /// `file`, `dir`, `unknown` (there, but it could not be looked at) or `other`.
        pub kind: &'static str,
        pub size: u64,
        pub mtime: i64,
    }

    #[derive(Clone, Debug)]
    pub struct Page {
        pub entries: Vec<Entry>,
        pub truncated: bool,
    }

    fn word(kind: u8) -> &'static str {
        match kind {
            gen::ENTRY_FILE => "file",
            gen::ENTRY_DIR => "dir",
            gen::ENTRY_UNKNOWN => "unknown",
            _ => "other",
        }
    }

    pub fn list_dir(addr: &str, path: &str, o: ListDirOptions) -> Result<Page> {
        let (io, c) = client()?;
        let offset = u32::try_from(o.offset)?;
        let limit = o.limit.min(256) as u16;
        let l = io
            .rt
            .block_on(c.fs_list(addr, path, offset, limit))
            .map_err(|e| failed(addr, &e))?;
        Ok(Page {
            truncated: l.more != 0,
            entries: l
                .entries
                .into_iter()
                .map(|e| Entry {
                    kind: word(e.kind),
                    size: e.size,
                    mtime: e.mtime.unwrap_or(0) as i64,
                    name: e.name,
                })
                .collect(),
        })
    }

    #[derive(Clone, Copy, Debug)]
    pub struct Stat {
        pub kind: &'static str,
        pub size: u64,
        pub mtime: u64,
    }

    pub fn fs_stat(addr: &str, path: &str) -> Result<Stat> {
        let (io, c) = client()?;
        let s = io
            .rt
            .block_on(c.fs_stat(addr, path))
            .map_err(|e| failed(addr, &e))?;
        Ok(Stat {
            kind: word(s.kind),
            size: s.size,
            mtime: s.mtime,
        })
    }

    /// Whether the words of a failed stat mean "nothing there" (ENOENT, and no other number that
    /// starts with a 2).
    pub fn is_not_found(text: &str) -> bool {
        text.split("_errno_2")
            .skip(1)
            .any(|rest| !rest.starts_with(|c: char| c.is_ascii_digit()))
    }

    pub fn fs_mkdir(addr: &str, path: &str) -> Result<()> {
        let (io, c) = client()?;
        io.rt
            .block_on(c.fs_mkdir(addr, path))
            .map_err(|e| failed(addr, &e))
    }

    /// A rename on one drive, never over something that is there.
    pub fn fs_move(addr: &str, from: &str, to: &str) -> Result<()> {
        let (io, c) = client()?;
        io.rt
            .block_on(c.fs_rename(addr, from, to))
            .map_err(|e| failed(addr, &e))
    }

    pub fn fs_delete(addr: &str, path: &str) -> Result<()> {
        let (io, c) = client()?;
        io.rt
            .block_on(crate::remove_helper::delete(&c, addr, path))
            .map_err(|e| anyhow!("delete {path}: {e}"))
    }

    pub fn fs_read(addr: &str, path: &str, offset: u64, len: u64) -> Result<Vec<u8>> {
        let (io, c) = client()?;
        let len = len.min(u64::from(gen::FS_READ_MAX)) as u32;
        let r = io
            .rt
            .block_on(c.fs_read(addr, path, offset, len))
            .map_err(|e| failed(addr, &e))?;
        Ok(r.data)
    }

    /// A small file, written whole (the old one stays until the new one is complete).
    pub fn fs_write(addr: &str, path: &str, data: &[u8]) -> Result<()> {
        let (io, c) = client()?;
        io.rt
            .block_on(c.fs_write(addr, path, data, false))
            .map_err(|e| failed(addr, &e))
    }

    /// Bytes that can be used on the drive holding `path`.
    pub fn free_space(addr: &str, path: &str) -> Result<u64> {
        let (io, c) = client()?;
        io.rt
            .block_on(c.fs_freespace(addr, path))
            .map(|f| f.usable)
            .map_err(|e| failed(addr, &e))
    }

    /// The time on the PS4 (Unix seconds). None: it did not say.
    pub fn clock(addr: &str) -> Option<i64> {
        let (io, c) = client().ok()?;
        let r = io
            .rt
            .block_on(c.call(addr, gen::METHOD_TIME_GET, b"{}", Duration::from_secs(5)))
            .ok()?;
        serde_json::from_slice::<Value>(&r).ok()?["unix"].as_i64()
    }

    /// The file's BLAKE3, hex. Its bytes are read over the network (the PS4's helper has no hash
    /// of its own): only asked for where both sides changed and their sizes are the same.
    pub fn fs_hash(addr: &str, path: &str, cancel: &AtomicBool) -> Result<String> {
        let mut h = blake3::Hasher::new();
        read_whole(addr, path, cancel, |b| {
            h.update(b);
            Ok(())
        })?;
        Ok(h.finalize().to_hex().to_string())
    }

    /// The file `path` of the PS4 into `to`, a new file on this device.
    pub fn download(addr: &str, path: &str, to: &Path, cancel: &AtomicBool) -> Result<()> {
        use std::io::Write;
        let mut f = std::io::BufWriter::new(std::fs::File::create(to)?);
        read_whole(addr, path, cancel, |b| Ok(f.write_all(b)?))?;
        f.flush()?;
        ps4upload_fpkg::durable::sync_all(f.get_ref())?;
        Ok(())
    }

    /// Every byte of `path`, in order. A file that changes, or ends early, while it is read is an
    /// error: half of one version and half of another is nobody's file.
    fn read_whole(
        addr: &str,
        path: &str,
        cancel: &AtomicBool,
        mut take: impl FnMut(&[u8]) -> Result<()>,
    ) -> Result<()> {
        let before = fs_stat(addr, path)?;
        if before.kind != "file" {
            bail!("{path} is not a file");
        }
        let mut at = 0u64;
        while at < before.size {
            if cancel.load(Ordering::SeqCst) {
                bail!("stopped");
            }
            let b = fs_read(addr, path, at, before.size - at)?;
            if b.is_empty() {
                bail!("{path} ended early");
            }
            take(&b)?;
            at += b.len() as u64;
        }
        let after = fs_stat(addr, path)?;
        if (after.size, after.mtime) != (before.size, before.mtime) {
            bail!("{path} changed while it was read");
        }
        Ok(())
    }
}

/// A copy gives up on a silent PS4 after this long; the pass then ends and the next one goes on.
fn tuning() -> Tuning {
    Tuning {
        away_limit: Some(Duration::from_secs(60)),
        ..Tuning::default()
    }
}

fn new_job() -> Result<[u8; 16]> {
    Ok(ava1::keys::random_bytes()?)
}

/// What an unfinished upload left on this device to resume from, where a pass starts a new job
/// instead.
fn forget_job(c: &Client, job: &[u8; 16]) {
    let dir = c.dir().join("send").join(ps4upload_ava1::upload::hex(job));
    let _ = std::fs::remove_dir_all(dir);
}

/// Uploads of single files that broke off, by what was sent where, and their jobs: the same file
/// sent again goes on from what the PS4 holds instead of from its start. Kept while the engine
/// runs, the last [`UNFINISHED_MAX`].
static UNFINISHED: Mutex<Vec<(String, [u8; 16])>> = Mutex::new(Vec::new());
const UNFINISHED_MAX: usize = 32;

/// What `src` is now, on its way to `dest_dir` on `addr`: a file changed since is another one.
fn upload_key(addr: &str, src: &Path, dest_dir: &str) -> Option<String> {
    let m = std::fs::metadata(src).ok()?;
    let at = m.modified().ok()?;
    Some(format!(
        "{addr}\n{dest_dir}\n{}\n{}\n{at:?}",
        src.display(),
        m.len()
    ))
}

fn unfinished() -> std::sync::MutexGuard<'static, Vec<(String, [u8; 16])>> {
    UNFINISHED.lock().unwrap_or_else(|e| e.into_inner())
}

/// The job to go on with for `key`, taken: a job that fails for another reason than a lost
/// connection is not tried a second time.
fn take_unfinished(key: &str) -> Option<[u8; 16]> {
    let mut l = unfinished();
    let at = l.iter().position(|(k, _)| k == key)?;
    Some(l.remove(at).1)
}

/// Keeps `job` for the next try. Returns the one that has to make room for it.
fn keep_unfinished(key: String, job: [u8; 16]) -> Option<[u8; 16]> {
    let mut l = unfinished();
    l.push((key, job));
    (l.len() > UNFINISHED_MAX).then(|| l.remove(0).1)
}

/// The file `src` of this device into the PS4 folder `dest_dir`, under its own name.
pub fn upload_file(addr: &str, src: &Path, dest_dir: &str, cancel: Arc<AtomicBool>) -> Result<()> {
    let (io, c) = client()?;
    let key = upload_key(addr, src, dest_dir);
    let job = match key.as_deref().and_then(take_unfinished) {
        Some(job) => job,
        None => new_job()?,
    };
    let r = io.rt.block_on(ps4upload_ava1::upload::upload(
        &c,
        addr,
        job,
        src,
        dest_dir,
        Default::default(),
        cancel,
        &tuning(),
    ));
    if let Err(e) = r {
        // The connection broke, or the pass was stopped (its PS4 went to rest, say).
        let cut = crate::transfers::went_away(e.reason) || e.reason == "cancelled";
        let over = match key.filter(|_| cut) {
            Some(key) => keep_unfinished(key, job),
            None => Some(job),
        };
        if let Some(job) = over {
            forget_job(&c, &job);
        }
        return Err(call_error(e.reason, e.message));
    }
    Ok(())
}

/// Several files of the folder `root` into the PS4 folder `dest`, as one job.
pub fn upload_list(
    addr: &str,
    root: &Path,
    rels: &[String],
    dest: &str,
    cancel: Arc<AtomicBool>,
) -> Result<()> {
    let (io, c) = client()?;
    let job = new_job()?;
    let r = io.rt.block_on(ps4upload_ava1::upload::upload_list(
        &c,
        addr,
        job,
        root,
        rels,
        dest,
        Default::default(),
        cancel,
        &tuning(),
    ));
    if let Err(e) = r {
        forget_job(&c, &job);
        return Err(call_error(e.reason, e.message));
    }
    Ok(())
}

/// The file `src` on the PS4 `from` into the folder `dest_dir` of the PS4 `to`, under its own
/// name, through this device.
pub fn console_copy(
    from: &str,
    src: &str,
    to: &str,
    dest_dir: &str,
    cancel: Arc<AtomicBool>,
) -> Result<()> {
    let (io, c) = client()?;
    let job = new_job()?;
    let r = io.rt.block_on(ps4upload_ava1::copy::copy_between(
        c.clone(),
        from,
        src,
        &c,
        to,
        job,
        dest_dir,
        Default::default(),
        cancel,
        &tuning(),
        |_| async { Ok(()) },
    ));
    if let Err(e) = r {
        forget_job(&c, &job);
        return Err(call_error(e.reason, e.message));
    }
    Ok(())
}

/// An install this engine runs on `addr`.
pub fn installing(addr: &str) -> bool {
    let host = ps4upload_ava1::client::host_of(addr);
    !crate::install_runs::running_sources(&host).is_empty()
}

/// Stand-ins for a PS4's documents and locks, by address.
#[cfg(test)]
pub(crate) mod test {
    use super::*;
    use std::collections::HashMap;
    use std::sync::Mutex;

    pub type Mesh = Arc<dyn Fn(u16, &Value) -> Result<Option<Value>> + Send + Sync>;

    static MESH: Mutex<Option<HashMap<String, Mesh>>> = Mutex::new(None);

    pub fn set_mesh(addr: &str, f: Mesh) {
        MESH.lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_or_insert_with(HashMap::new)
            .insert(addr.to_string(), f);
    }

    pub fn mesh_of(addr: &str) -> Option<Mesh> {
        MESH.lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()?
            .get(addr)
            .cloned()
    }

    /// A file that broke off goes on with its job, once, and a file changed since does not.
    #[test]
    fn a_broken_off_upload_goes_on_with_its_job() {
        let dir = crate::test_tmp::temp_path(format!("ps4u-unfinished-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("big.bin");
        std::fs::write(&f, b"0123456789").unwrap();
        let key = || super::upload_key("192.0.2.77", &f, "/data/d").unwrap();
        let first = key();
        assert_eq!(super::take_unfinished(&first), None);
        super::keep_unfinished(first.clone(), [7; 16]);
        assert_eq!(super::take_unfinished(&key()), Some([7; 16]));
        assert_eq!(super::take_unfinished(&first), None, "taken");
        super::keep_unfinished(first, [8; 16]);
        std::fs::write(&f, b"0123456789+").unwrap();
        assert_eq!(super::take_unfinished(&key()), None);
        assert!(super::upload_key("192.0.2.77", &dir.join("none"), "/data/d").is_none());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn only_enoent_means_not_there() {
        use super::fs_ops::is_not_found;
        assert!(is_not_found("fs_stat_failed_errno_2"));
        assert!(is_not_found("read /data/x: fs_stat_failed_errno_2 (x)"));
        for other in ["fs_stat_failed_errno_20", "fs_stat_failed_errno_5", "gone"] {
            assert!(!is_not_found(other), "{other}");
        }
    }
}
