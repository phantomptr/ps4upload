//! `/api/collection/check`: checks copies in the Collection end to end, in the background.
//!
//! A package says how long it is and carries the SHA-256 of its header, of its tables and of its
//! game data. The check reads the whole file once and compares them (`method` `package`). A
//! package whose data digest is blank is only read from the first byte to the last, which finds
//! one cut short or on failing storage, not one whose bytes are wrong (`method` `bytes`).
//!
//! One check reads at a time: two at once on the same drive would only slow both. Only paths that
//! are copies in the Collection can be checked.

use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{api_err, AppState};

/// Finished checks kept for the screen; the oldest go first.
const MAX_KEPT: usize = 200;
const CHUNK: usize = 4 << 20;
const HEADER: usize = 0x1000;
/// The package's table of its data blocks' digests (four bytes a block).
const CHUNK_SHA_ID: u32 = 0x1002;
/// What one slot of that table covers.
const BLOCK: usize = 0x1_0000;
/// A table area bigger than this is not read into memory.
const MAX_TABLES: u64 = 256 << 20;

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Problem {
    /// `truncated` (the file ends early), `data` (the game's data), `structure` (the package's
    /// tables) or `metadata` (its header only).
    pub kind: &'static str,
    pub error: String,
}

/// What the problems add up to, for a screen to say in plain words.
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Damage {
    /// The worst of the problems' kinds.
    pub kind: &'static str,
    /// `data`: blocks that don't match, of how many (0 when the package has no block table).
    pub blocks_bad: u64,
    pub blocks_total: u64,
    /// `truncated`: how long the file is, and how long its header says it should be.
    pub bytes_have: u64,
    pub bytes_need: u64,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct CheckStatus {
    pub path: String,
    /// `queued`, `running`, `ok`, `problems`, `failed` (it could not be checked: `error` says
    /// why) or `cancelled`.
    pub state: &'static str,
    /// `package` (against its own digests) or `bytes` (read from start to end); "" until known.
    pub method: &'static str,
    pub bytes_done: u64,
    pub bytes_total: u64,
    pub problems: Vec<Problem>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub damage: Option<Damage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub started_ms: u64,
    pub finished_ms: u64,
}

impl CheckStatus {
    fn active(&self) -> bool {
        matches!(self.state, "queued" | "running")
    }
}

struct Job {
    status: Mutex<CheckStatus>,
    cancel: AtomicBool,
}

impl Job {
    fn update(&self, f: impl FnOnce(&mut CheckStatus)) {
        f(&mut self.status.lock().unwrap_or_else(|e| e.into_inner()));
    }
    fn status(&self) -> CheckStatus {
        self.status
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }
    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
}

fn jobs() -> &'static Mutex<HashMap<String, Arc<Job>>> {
    static J: OnceLock<Mutex<HashMap<String, Arc<Job>>>> = OnceLock::new();
    J.get_or_init(Mutex::default)
}

/// A check of `path` runs or waits.
pub(super) fn running_on(path: &str) -> bool {
    let all = jobs().lock().unwrap_or_else(|e| e.into_inner());
    all.get(path).is_some_and(|j| j.status().active())
}

/// One check reads at a time; the others wait here, `queued`.
fn turn() -> &'static Mutex<()> {
    static T: OnceLock<Mutex<()>> = OnceLock::new();
    T.get_or_init(Mutex::default)
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

fn all() -> Response {
    let mut checks: Vec<CheckStatus> = jobs()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .values()
        .map(|j| j.status())
        .collect();
    checks.sort_by_key(|c| c.started_ms);
    Json(serde_json::json!({ "checks": checks })).into_response()
}

/// `GET /api/collection/check` → `{checks:[…]}`: every check this engine has run or is running.
pub async fn get_checks() -> Response {
    all()
}

#[derive(Deserialize)]
pub struct CheckReq {
    #[serde(default)]
    paths: Vec<String>,
}

/// `POST /api/collection/check` `{paths}`: checks these copies, one after another, and answers
/// as `GET` does. A copy whose check is queued or running is left to it; a path that is no copy
/// in the Collection: 404 `not_found`.
pub async fn post_check(State(st): State<AppState>, Json(req): Json<CheckReq>) -> Response {
    let known = match super::known_packages(&st).await {
        Ok(k) => k,
        Err(r) => return *r,
    };
    if let Some(p) = req
        .paths
        .iter()
        .find(|p| !known.iter().any(|k| !k.folder && &k.path == *p))
    {
        return api_err(
            StatusCode::NOT_FOUND,
            "not_found",
            format!("{p} is not a copy in the collection"),
        );
    }
    let mut map = jobs().lock().unwrap_or_else(|e| e.into_inner());
    for path in req.paths {
        if map.get(&path).is_some_and(|j| j.status().active()) {
            continue;
        }
        let job = Arc::new(Job {
            status: Mutex::new(CheckStatus {
                path: path.clone(),
                state: "queued",
                started_ms: now_ms(),
                ..CheckStatus::default()
            }),
            cancel: AtomicBool::new(false),
        });
        map.insert(path.clone(), job.clone());
        let handle = tokio::runtime::Handle::current();
        std::thread::spawn(move || run(&job, &path, &handle));
    }
    prune(&mut map);
    drop(map);
    all()
}

#[derive(Deserialize)]
pub struct CancelReq {
    /// One copy's check; every queued and running check when absent.
    path: Option<String>,
}

/// `POST /api/collection/check/cancel` `{path?}`: stops a copy's check, or every check.
pub async fn post_cancel(Json(req): Json<CancelReq>) -> Response {
    {
        let map = jobs().lock().unwrap_or_else(|e| e.into_inner());
        for (path, j) in map.iter() {
            if req.path.as_ref().is_none_or(|p| p == path) && j.status().active() {
                j.cancel.store(true, Ordering::Relaxed);
                j.update(|s| {
                    if s.state == "queued" {
                        s.state = "cancelled";
                        s.finished_ms = now_ms();
                    }
                });
            }
        }
    }
    all()
}

/// Drops the oldest finished checks past [`MAX_KEPT`].
fn prune(map: &mut HashMap<String, Arc<Job>>) {
    let over = map.len().saturating_sub(MAX_KEPT);
    if over == 0 {
        return;
    }
    let mut done: Vec<(u64, String)> = map
        .iter()
        .map(|(k, j)| (j.status(), k))
        .filter(|(s, _)| !s.active())
        .map(|(s, k)| (s.finished_ms, k.clone()))
        .collect();
    done.sort();
    for (_, k) in done.into_iter().take(over) {
        map.remove(&k);
    }
}

fn run(job: &Job, path: &str, handle: &tokio::runtime::Handle) {
    let _turn = turn().lock().unwrap_or_else(|e| e.into_inner());
    if job.cancelled() {
        job.update(|s| {
            s.state = "cancelled";
            s.finished_ms = now_ms();
        });
        return;
    }
    job.update(|s| s.state = "running");
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let (size, mut read) = open(path, handle)?;
        job.update(|s| s.bytes_total = size);
        check(size, &mut read, &mut |done| {
            job.update(|s| s.bytes_done = done);
            !job.cancelled()
        })
    }))
    .unwrap_or_else(|_| Err("the check stopped on an internal error".into()));
    job.update(|s| {
        s.finished_ms = now_ms();
        match outcome {
            Err(_) if job.cancelled() => s.state = "cancelled",
            Err(e) => {
                s.state = "failed";
                s.error = Some(e);
            }
            Ok(found) => {
                s.state = if found.damage.is_some() {
                    "problems"
                } else {
                    "ok"
                };
                s.method = found.method;
                s.problems = found.problems;
                s.damage = found.damage;
            }
        }
    });
    let s = job.status();
    ps4upload_core::clog!(Info, "collection", "check of {path}: {}", s.state);
}

/// Reads `len` bytes at an offset (fewer at the end of the file).
type ReadAt<'a> = Box<dyn FnMut(u64, usize) -> Result<Vec<u8>, String> + 'a>;

fn open<'a>(path: &str, handle: &'a tokio::runtime::Handle) -> Result<(u64, ReadAt<'a>), String> {
    if crate::sources::path::is_remote(path) {
        let (file, _) = handle
            .block_on(crate::sources::api::open_file(path))
            .map_err(|e| e.to_string())?;
        let size = file.size();
        return Ok((
            size,
            Box::new(move |at, len| {
                handle
                    .block_on(file.read_at(at, len as u64))
                    .map(|b| b.to_vec())
                    .map_err(|e| e.to_string())
            }),
        ));
    }
    let mut f = std::fs::File::open(Path::new(path)).map_err(|e| e.to_string())?;
    let size = f.metadata().map_err(|e| e.to_string())?.len();
    Ok((
        size,
        Box::new(move |at, len| {
            f.seek(SeekFrom::Start(at)).map_err(|e| e.to_string())?;
            let mut b = Vec::with_capacity(len);
            (&mut f)
                .take(len as u64)
                .read_to_end(&mut b)
                .map_err(|e| e.to_string())?;
            Ok(b)
        }),
    ))
}

#[derive(Debug, Default, PartialEq)]
struct Found {
    method: &'static str,
    problems: Vec<Problem>,
    damage: Option<Damage>,
}

fn sha(b: &[u8]) -> [u8; 32] {
    Sha256::digest(b).into()
}

/// The package checked against itself. `told(bytes done)` is called as it reads and returns
/// `false` to stop.
fn check(
    size: u64,
    read: &mut dyn FnMut(u64, usize) -> Result<Vec<u8>, String>,
    told: &mut dyn FnMut(u64) -> bool,
) -> Result<Found, String> {
    let h = read(0, HEADER)?;
    if h.len() < HEADER || crate::pkg_host::parse_header(&h).is_none() {
        return Err("this is not a PS4 package".into());
    }
    let be32 = |o: usize| u32::from_be_bytes(h[o..o + 4].try_into().unwrap_or_default());
    let be64 = |o: usize| u64::from_be_bytes(h[o..o + 8].try_into().unwrap_or_default());
    let slot = |o: usize| -> [u8; 32] { h[o..o + 32].try_into().unwrap_or_default() };
    let (body_at, body_len) = (be64(0x20), be64(0x28));
    let (pfs_at, pfs_len) = (be64(0x410), be64(0x418));
    let pfs_end = pfs_at.saturating_add(pfs_len);
    let need = be64(0x430).max(pfs_end);

    let mut out = Found::default();
    if size < need {
        // The end is not there: nothing after it is worth reading.
        out.method = "package";
        out.problems.push(Problem {
            kind: "truncated",
            error: format!("the file is {size} bytes and its header says {need}"),
        });
        out.damage = Some(Damage {
            kind: "truncated",
            bytes_have: size,
            bytes_need: need,
            ..Damage::default()
        });
        return Ok(out);
    }

    // The header and the tables. A blank digest says nothing.
    let mut bad = |kind: &'static str, error: &str| {
        out.problems.push(Problem {
            kind,
            error: error.into(),
        })
    };
    if slot(0xFE0) != [0; 32] && slot(0xFE0) != sha(&h[..0xFE0]) {
        bad("metadata", "the header does not match its digest");
    }
    let body_end = body_at.saturating_add(body_len);
    let mut blocks: Option<Vec<u8>> = None;
    if body_len > 0 && body_len <= MAX_TABLES && body_end <= size {
        let body = read(body_at, body_len as usize)?;
        if slot(0x160) != [0; 32] && slot(0x160) != sha(&body) {
            bad("structure", "the tables do not match their digest");
        }
    }
    // The data blocks' digests, to say how much of the data is bad.
    let (count, table) = (be32(0x10).min(4096) as usize, u64::from(be32(0x18)));
    let t = read(table, count * 32)?;
    for e in t.as_chunks::<32>().0 {
        let f = |o: usize| u32::from_be_bytes(e[o..o + 4].try_into().unwrap_or_default());
        let (at, len) = (u64::from(f(16)), u64::from(f(20)));
        if f(0) == CHUNK_SHA_ID && len <= MAX_TABLES && at + len <= size {
            blocks = Some(read(at, len as usize)?);
        }
    }

    // The game's data, once from its first byte to its last.
    let wanted = slot(0x440);
    let digest = pfs_len > 0 && wanted != [0; 32];
    out.method = if digest { "package" } else { "bytes" };
    let first_block = pfs_at / BLOCK as u64;
    let usable = pfs_at.is_multiple_of(BLOCK as u64)
        && blocks
            .as_ref()
            .is_some_and(|b| b.len() as u64 / 4 >= pfs_end.div_ceil(BLOCK as u64));
    let mut whole = Sha256::new();
    let (mut seen, mut wrong) = (0u64, 0u64);
    let end = if digest { pfs_end } else { size };
    let mut at = if digest { pfs_at } else { 0 };
    while at < end {
        if !told(at) {
            return Err("cancelled".into());
        }
        let n = (CHUNK as u64).min(end - at) as usize;
        let b = read(at, n)?;
        if b.len() != n {
            return Err("the file became shorter while it was read".into());
        }
        if digest {
            whole.update(&b);
            if let (true, Some(t)) = (usable, &blocks) {
                for (k, block) in b.chunks(BLOCK).enumerate() {
                    let i = (first_block + (at - pfs_at) / BLOCK as u64 + k as u64) as usize * 4;
                    seen += 1;
                    if t[i..i + 4] != sha(block)[..4] {
                        wrong += 1;
                    }
                }
            }
        }
        at += n as u64;
    }
    told(size);
    if digest && <[u8; 32]>::from(whole.finalize()) != wanted {
        // Every block right by the package's own table: only the header's word is off.
        if usable && wrong == 0 {
            out.problems.push(Problem {
                kind: "metadata",
                error: "the header's digest of the game's data does not match it".into(),
            });
        } else {
            out.problems.push(Problem {
                kind: "data",
                error: "the game's data does not match the package's digest of it".into(),
            });
        }
    }
    let worst = ["data", "structure", "metadata"]
        .into_iter()
        .find(|k| out.problems.iter().any(|p| p.kind == *k));
    out.damage = worst.map(|kind| Damage {
        kind,
        blocks_bad: if kind == "data" { wrong } else { 0 },
        blocks_total: if kind == "data" && wrong > 0 { seen } else { 0 },
        ..Damage::default()
    });
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PFS_AT: usize = 0x2_0000;
    const PFS_LEN: usize = 0x2_0000;

    /// A package with a table area, two data blocks and every digest right.
    fn package() -> Vec<u8> {
        let mut b = vec![0u8; PFS_AT + PFS_LEN];
        b[..4].copy_from_slice(b"\x7fCNT");
        b[0x40..0x64].copy_from_slice(b"UP0000-CUSA07211_00-GAMEONE000000000");
        b[0x74..0x78].copy_from_slice(&0x1Au32.to_be_bytes());
        b[0x10..0x14].copy_from_slice(&1u32.to_be_bytes());
        b[0x18..0x1C].copy_from_slice(&0x2000u32.to_be_bytes());
        b[0x20..0x28].copy_from_slice(&0x2000u64.to_be_bytes());
        b[0x28..0x30].copy_from_slice(&0x1000u64.to_be_bytes());
        b[0x410..0x418].copy_from_slice(&(PFS_AT as u64).to_be_bytes());
        b[0x418..0x420].copy_from_slice(&(PFS_LEN as u64).to_be_bytes());
        b[0x430..0x438].copy_from_slice(&((PFS_AT + PFS_LEN) as u64).to_be_bytes());
        for (i, v) in b[PFS_AT..].iter_mut().enumerate() {
            *v = (i % 251) as u8;
        }
        // The block table: four slots (the two blocks before the data are not looked at).
        let mut e = [0u8; 32];
        e[..4].copy_from_slice(&CHUNK_SHA_ID.to_be_bytes());
        e[16..20].copy_from_slice(&0x2100u32.to_be_bytes());
        e[20..24].copy_from_slice(&16u32.to_be_bytes());
        b[0x2000..0x2020].copy_from_slice(&e);
        for k in 0..2 {
            let d = sha(&b[PFS_AT + k * BLOCK..PFS_AT + (k + 1) * BLOCK]);
            b[0x2108 + k * 4..0x210C + k * 4].copy_from_slice(&d[..4]);
        }
        let d = sha(&b[PFS_AT..]);
        b[0x440..0x460].copy_from_slice(&d);
        let d = sha(&b[0x2000..0x3000]);
        b[0x160..0x180].copy_from_slice(&d);
        let d = sha(&b[..0xFE0]);
        b[0xFE0..0x1000].copy_from_slice(&d);
        b
    }

    fn look(b: &[u8]) -> Found {
        check(
            b.len() as u64,
            &mut |at, len| {
                let at = (at as usize).min(b.len());
                Ok(b[at..(at + len).min(b.len())].to_vec())
            },
            &mut |_| true,
        )
        .unwrap()
    }

    fn kind(f: &Found) -> &'static str {
        f.damage.as_ref().map_or("", |d| d.kind)
    }

    #[test]
    fn a_good_package_has_no_problems() {
        let f = look(&package());
        assert_eq!(f.method, "package");
        assert_eq!(f.problems, []);
        assert_eq!(f.damage, None);
    }

    #[test]
    fn damage_is_told_apart() {
        // One wrong byte in the data: one of two blocks.
        let mut b = package();
        b[PFS_AT + BLOCK + 7] ^= 1;
        let f = look(&b);
        assert_eq!(kind(&f), "data");
        let d = f.damage.unwrap();
        assert_eq!((d.blocks_bad, d.blocks_total), (1, 2));
        // Cut short.
        let b = package();
        let f = look(&b[..b.len() - 10]);
        assert_eq!(kind(&f), "truncated");
        assert_eq!(f.damage.unwrap().bytes_need, b.len() as u64);
        // The tables.
        let mut b = package();
        b[0x2800] ^= 1;
        assert_eq!(kind(&look(&b)), "structure");
        // The header alone.
        let mut b = package();
        b[0x200] ^= 1;
        assert_eq!(kind(&look(&b)), "metadata");
    }

    #[test]
    fn a_blank_digest_is_only_read_through() {
        let mut b = package();
        b[0x440..0x460].fill(0);
        b[0xFE0..0x1000].fill(0);
        let f = look(&b);
        assert_eq!((f.method, f.damage), ("bytes", None));
    }

    #[test]
    fn what_is_not_a_package_is_not_checked() {
        let junk = vec![0u8; 0x2000];
        assert!(check(
            junk.len() as u64,
            &mut |at, len| Ok(junk[at as usize..at as usize + len].to_vec()),
            &mut |_| true
        )
        .is_err());
    }

    #[test]
    fn it_stops_when_told_to() {
        let b = package();
        let r = check(
            b.len() as u64,
            &mut |at, len| Ok(b[at as usize..(at as usize + len).min(b.len())].to_vec()),
            &mut |_| false,
        );
        assert!(r.is_err());
    }
}
