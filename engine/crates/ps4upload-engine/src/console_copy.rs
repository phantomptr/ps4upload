//! Copying files and folders from one PS4 to another (Files › Copy to another PS4). The bytes go
//! through this computer: read from the first PS4, sent to the second as an upload, so a copy is
//! an ordinary transfer (`transfers` module) with progress, pause, cancel and retry, and the
//! helpers need nothing new (`ps4upload_ava1::copy`). Not tried on a PS4 yet.
//!
//! - `POST /api/ps4/fs/copy-to/check {addr, path, to, dest}` → what it would move and whether it
//!   fits, and what is already there. Changes nothing.
//! - `POST /api/ps4/fs/copy-to {addr, path, to, dest, overwrite?}` → `{id}`: a transfer. Something
//!   with that name already there and no `overwrite`: 409 `exists`.
//!
//! Both ends follow the upload's path rules (`path_policy`): inside a writable folder, never the
//! helper's own folder or save data. Symbolic links below a folder are left out.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use ps4upload_ava1::client as ava1_client;
use ps4upload_ava1::copy::{self, Contents, FROM_GONE, TO_GONE};
use ps4upload_ava1::upload::join_remote;
use ps4upload_ava1::{classify, gen, Client, UploadError};
use serde::Deserialize;
use serde_json::json;

use crate::{api_err, ava1_err, missing_addr, need_addr, no_client, path_policy, AppState};

/// A transfer whose source is another PS4.
#[derive(Clone, Debug)]
pub struct CopyFrom {
    /// The PS4 it is read from.
    pub addr: String,
    /// Asked for: what is there with that name may be replaced.
    pub overwrite: bool,
    /// The checks before the first byte passed: a resumed copy has its room already.
    cleared: Arc<AtomicBool>,
    /// What it was sending last ([`listing`]).
    sent: Arc<Mutex<Option<String>>>,
    /// What is there was seen to be its own: it goes on over it.
    placed: Arc<AtomicBool>,
}

impl CopyFrom {
    pub fn new(addr: String, overwrite: bool) -> CopyFrom {
        CopyFrom {
            addr,
            overwrite,
            cleared: Arc::default(),
            sent: Arc::default(),
            placed: Arc::default(),
        }
    }

    /// One an earlier engine left unfinished, as it was then: its own empty folder on the PS4
    /// copied to, or its own finished copy, is not somebody else's.
    pub fn kept(
        addr: String,
        overwrite: bool,
        cleared: bool,
        sent: Option<String>,
        placed: bool,
    ) -> CopyFrom {
        CopyFrom {
            addr,
            overwrite,
            cleared: Arc::new(cleared.into()),
            sent: Arc::new(Mutex::new(sent)),
            placed: Arc::new(placed.into()),
        }
    }

    pub fn sent(&self) -> Option<String> {
        self.sent.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn is_placed(&self) -> bool {
        self.placed.load(Ordering::Relaxed)
    }

    pub fn is_cleared(&self) -> bool {
        self.cleared.load(Ordering::Relaxed)
    }
}

#[derive(Deserialize)]
pub struct CopyToBody {
    /// The PS4 it is on.
    #[serde(alias = "host", alias = "console")]
    pub addr: Option<String>,
    /// The file or folder there.
    pub path: Option<String>,
    /// The other PS4's address.
    pub to: Option<String>,
    /// The folder on the other PS4 it goes into.
    pub dest: Option<String>,
    /// Replace files with the same names (a folder keeps its other files).
    #[serde(default)]
    pub overwrite: bool,
    /// An earlier copy's `job_id` (32 hex digits): this one goes on from what it left.
    #[serde(default)]
    pub job_id: Option<String>,
    /// `take`, with `job_id`: take up a copy another device started (`remote_sends`), ending it
    /// there first when it still runs.
    #[serde(default)]
    pub adopt: Option<String>,
    /// Added paused: it waits until it is resumed (Start queue).
    #[serde(default)]
    pub paused: bool,
}

/// A copy as asked for, its paths checked.
struct Ask {
    client: Arc<Client>,
    from: String,
    path: String,
    to: String,
    dest: String,
    target: String,
}

fn bad(m: &str) -> Box<Response> {
    Box::new(api_err(StatusCode::BAD_REQUEST, "bad_request", m))
}

/// A clean absolute path, its trailing slashes dropped.
fn clean(p: Option<String>) -> Option<String> {
    let p = p?.trim().to_string();
    let p = if p.len() > 1 {
        p.trim_end_matches('/').to_string()
    } else {
        p
    };
    (path_policy::is_clean(&p)).then_some(p)
}

fn ask(st: &AppState, b: CopyToBody) -> Result<Ask, Box<Response>> {
    let from = need_addr(b.addr).ok_or_else(|| Box::new(missing_addr()))?;
    let to = crate::given_addr(b.to).ok_or_else(|| bad("to is the other PS4's address"))?;
    if ava1_client::host_of(&from) == ava1_client::host_of(&to) {
        return Err(bad(same()));
    }
    let (Some(path), Some(dest)) = (clean(b.path), clean(b.dest)) else {
        return Err(bad("path and dest are absolute PS4 paths"));
    };
    let name = path.rsplit('/').next().unwrap_or_default();
    let target = join_remote(&dest, name);
    if !path_policy::may_delete(&path) || !path_policy::may_delete(&target) {
        return Err(Box::new(api_err(
            StatusCode::FORBIDDEN,
            "not_allowed",
            "a copy goes from and to the PS4's writable folders (not the helper's own folder or \
             save data)",
        )));
    }
    let client = st.client.clone().ok_or_else(|| Box::new(no_client()))?;
    Ok(Ask {
        client,
        from,
        path,
        to,
        dest,
        target,
    })
}

/// An answer that says which of the two PS4s did not answer.
pub(crate) fn side_err(e: &ava1::Ava1Error, gone: &'static str) -> Response {
    let f = classify(e);
    if [
        ava1_client::UNREACHABLE,
        ava1_client::HELPER_NOT_RUNNING,
        ava1_client::NOT_PAIRED,
        ava1_client::WRONG_CONSOLE,
    ]
    .contains(&f.reason)
    {
        return api_err(StatusCode::BAD_GATEWAY, gone, f.message);
    }
    ava1_err(e)
}

/// What is at `path`: its `ENTRY_*` kind, or None when nothing is.
async fn kind_at(c: &Client, addr: &str, path: &str) -> Result<Option<u8>, ava1::Ava1Error> {
    match c.fs_stat(addr, path).await {
        Ok(s) => Ok(Some(s.kind)),
        Err(ava1::Ava1Error::Refused { message, .. }) if message.ends_with("_errno_2") => Ok(None),
        Err(e) => Err(e),
    }
}

/// Whether both addresses reach one PS4 (its name and its number, its cable and its Wi-Fi): told
/// by the helper's own key. A file copied onto itself would be written over while it is read.
pub(crate) async fn one_ps4(c: &Client, a: &str, b: &str) -> bool {
    match (c.session(a).await, c.session(b).await) {
        (Ok(a), Ok(b)) => a.peer_key() == b.peer_key(),
        _ => false,
    }
}

fn same() -> &'static str {
    "to is another PS4"
}

/// Whether a copy of `kind` may be written over `there` when asked to: a file over a file, a
/// folder into a folder.
fn replaceable(kind: u8, there: u8) -> bool {
    kind == there && matches!(kind, gen::ENTRY_FILE | gen::ENTRY_DIR)
}

/// Room for the whole copy. An existing folder takes only what is new, which the helper checks
/// itself as it goes.
fn fits(bytes: u64, usable: u64, there: Option<u8>) -> bool {
    there == Some(gen::ENTRY_DIR) || bytes <= usable
}

/// Sets its flag when dropped: a check whose asker went away stops reading the PS4.
struct StopOnDrop(Arc<AtomicBool>);

impl Drop for StopOnDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// `POST /api/ps4/fs/copy-to/check {addr, path, to, dest}` → `{target, folder, files, bytes,
/// links, exists, replaceable, free_bytes, fits}`: what copying `path` from the PS4 `addr` into
/// the folder `dest` of the PS4 `to` would do. `exists`: something with that name is there
/// already; `replaceable`: it can be copied over; `links`: symbolic links that are left out.
pub async fn check(State(st): State<AppState>, Json(b): Json<CopyToBody>) -> Response {
    let a = match ask(&st, b) {
        Ok(a) => a,
        Err(r) => return *r,
    };
    // The quick questions first, so a PS4 that is off is said before a long count.
    let there = match kind_at(&a.client, &a.to, &a.target).await {
        Ok(k) => k,
        Err(e) => return side_err(&e, TO_GONE),
    };
    if one_ps4(&a.client, &a.from, &a.to).await {
        return *bad(same());
    }
    let space = match a.client.fs_freespace(&a.to, &a.dest).await {
        Ok(f) => f.usable,
        Err(e) => return side_err(&e, TO_GONE),
    };
    if let Err(e) = a.client.fs_stat(&a.from, &a.path).await {
        return side_err(&e, FROM_GONE);
    }
    let stop = StopOnDrop(Arc::default());
    let c = match copy::contents(a.client.clone(), &a.from, &a.path, stop.0.clone()).await {
        Ok(c) => c,
        Err(e) => return api_err(StatusCode::BAD_GATEWAY, e.reason, e.message),
    };
    let kind = if c.is_dir {
        gen::ENTRY_DIR
    } else {
        gen::ENTRY_FILE
    };
    let bytes = c.manifest.bytes();
    Json(json!({
        "target": a.target,
        "folder": c.is_dir,
        "files": c.manifest.files(),
        "bytes": bytes,
        "links": c.links,
        "exists": there.is_some(),
        "replaceable": there.is_some_and(|t| replaceable(kind, t)),
        "free_bytes": space,
        "fits": fits(bytes, space, there),
    }))
    .into_response()
}

fn exists() -> &'static str {
    "something with that name is already on the other PS4"
}

/// `POST /api/ps4/fs/copy-to {addr, path, to, dest, overwrite?, job_id?, adopt?, paused?}` → `{id}`:
/// copies a file or folder
/// from the PS4 `addr` into the folder `dest` of the PS4 `to`, through this computer, as a transfer
/// (`GET /api/transfers` follows it). Something with that name already there and no `overwrite`:
/// 409 `exists`. A PS4 that does not answer: 502 `copy_from_gone` or `copy_to_gone`. When it does
/// not fit, the transfer ends with `no_room` before anything is sent.
pub async fn start(State(st): State<AppState>, Json(b): Json<CopyToBody>) -> Response {
    let job = match b.job_id.as_deref().map(str::trim).filter(|j| !j.is_empty()) {
        None => None,
        Some(j) => match crate::transfers::parse_job_id(j) {
            Some(id) => Some((j.to_ascii_lowercase(), id)),
            None => return *bad("job_id is 32 hex digits"),
        },
    };
    let take = match b.adopt.as_deref().map(str::trim).filter(|a| !a.is_empty()) {
        None => false,
        Some("take") if job.is_some() => true,
        Some("take") => return *bad("taking up a copy needs its job_id"),
        Some(_) => return *bad("adopt is take"),
    };
    // A copy taken up goes on in what it already wrote.
    let overwrite = b.overwrite || take;
    let held = b.paused;
    let a = match ask(&st, b) {
        Ok(a) => a,
        Err(r) => return *r,
    };
    let kind = match a.client.fs_stat(&a.from, &a.path).await {
        Ok(s) => s.kind,
        Err(e) => return side_err(&e, FROM_GONE),
    };
    let there = kind_at(&a.client, &a.to, &a.target).await;
    if one_ps4(&a.client, &a.from, &a.to).await {
        return *bad(same());
    }
    match there {
        Ok(None) => {}
        Ok(Some(there)) if overwrite && replaceable(kind, there) => {}
        Ok(Some(_)) => return api_err(StatusCode::CONFLICT, "exists", exists()),
        Err(e) => return side_err(&e, TO_GONE),
    }
    ps4upload_core::clog!(
        Info,
        "files",
        "copy {} from {} to {} on {}",
        a.path,
        a.from,
        a.target,
        a.to
    );
    if take {
        let hex = job.as_ref().map(|(h, _)| h.as_str()).unwrap_or_default();
        if let Err(e) = crate::remote_sends::take(&st, &a.to, hex).await {
            return api_err(StatusCode::BAD_GATEWAY, TO_GONE, e);
        }
    }
    match st.transfers.add_copy(
        a.client,
        a.to,
        a.path.into(),
        a.dest,
        CopyFrom::new(a.from, overwrite),
        job.map(|(_, id)| id),
        held,
    ) {
        Ok(id) => Json(json!({ "id": id })).into_response(),
        Err(e) => api_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", e.to_string()),
    }
}

/// What a copy holds, in short: each file's place and size. (A copy's times are its own.)
fn listing(m: &ava1::manifest::Manifest) -> String {
    let mut lines: Vec<String> = m
        .entries
        .iter()
        .filter(|e| e.kind == gen::ENTRY_FILE)
        .map(|e| format!("{}:{}\n", e.path, e.size))
        .collect();
    lines.sort();
    blake3::hash(lines.concat().as_bytes()).to_hex().to_string()
}

/// Whether what is at `target` is what the resumed copy `from` put there itself: the empty folder
/// that keeps the name until a folder is done, or the whole of what it sent or is about to send. (A
/// copy can end as failed with everything in place: the source changed meanwhile, or the PS4 went
/// away before it said "done".)
async fn made_here(
    client: &Arc<Client>,
    to: &str,
    target: &str,
    from: &CopyFrom,
    c: &Contents,
) -> Result<bool, UploadError> {
    if from.is_placed() {
        return Ok(true);
    }
    let there = copy::contents(client.clone(), to, target, Arc::default())
        .await
        .map_err(|e| UploadError {
            reason: TO_GONE,
            message: format!(
                "what is on the PS4 copied to could not be looked at: {}",
                e.message
            ),
            source: None,
        })?;
    if there.is_dir && there.links == 0 && there.manifest.entries.is_empty() {
        return Ok(true);
    }
    let has = listing(&there.manifest);
    let ours = has == listing(&c.manifest) || Some(has) == from.sent();
    from.placed.store(ours, Ordering::Relaxed);
    Ok(ours)
}

/// The checks of a copy about to send its first byte: nothing there it may not replace (looked
/// at again: the transfer may have waited a while), and room for it. A resumed copy asks again about
/// the first, and goes on over what it made there itself ([`made_here`]).
pub(crate) async fn clear(
    client: &Arc<Client>,
    to: &str,
    target: &str,
    from: &CopyFrom,
    c: &Contents,
) -> Result<(), UploadError> {
    let refuse = |reason, message: String| UploadError {
        reason,
        message,
        source: None,
    };
    if one_ps4(client, &from.addr, to).await {
        return Err(refuse("refused", same().to_string()));
    }
    let resumed = from.cleared.load(Ordering::Relaxed);
    if c.links > 0 && !resumed {
        ps4upload_core::clog!(
            Warn,
            "transfer",
            "copy to {target}: {} symbolic link(s) left out",
            c.links
        );
    }
    let gone = |e: ava1::Ava1Error| refuse(TO_GONE, classify(&e).message);
    let there = kind_at(client, to, target).await.map_err(gone)?;
    let kind = if c.is_dir {
        gen::ENTRY_DIR
    } else {
        gen::ENTRY_FILE
    };
    if let Some(t) = there {
        let may = if from.overwrite {
            replaceable(kind, t)
        } else {
            resumed && replaceable(kind, t) && made_here(client, to, target, from, c).await?
        };
        if !may {
            return Err(refuse("exists", exists().to_string()));
        }
    }
    let sends = Some(listing(&c.manifest));
    if resumed {
        *from.sent.lock().unwrap_or_else(|e| e.into_inner()) = sends;
        return Ok(());
    }
    let usable = client.fs_freespace(to, target).await.map_err(gone)?.usable;
    let bytes = c.manifest.bytes();
    if !fits(bytes, usable, there) {
        return Err(refuse(
            "no_room",
            format!(
                "not enough free space on the PS4 copied to: the files need {bytes} bytes, \
                 {usable} bytes are free"
            ),
        ));
    }
    *from.sent.lock().unwrap_or_else(|e| e.into_inner()) = sends;
    from.cleared.store(true, Ordering::Relaxed);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ps4upload_ava1::test_node::TestNode;

    /// A copy whose files all arrived and that ended as failed goes on over them with Retry; what
    /// somebody else put there meanwhile stays.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_retry_goes_over_its_own_copy_and_no_other() {
        let node = TestNode::start().await;
        let (other, both) = node.start_second().await;
        let (a, b) = ("127.0.0.1", "localhost");
        let of = |path: &'static str| {
            let both = both.clone();
            async move { copy::contents(both, a, path, Arc::default()).await.unwrap() }
        };
        for (path, file) in [("/data/g.pkg", "/data/g.pkg"), ("/data/G", "/data/G/a.bin")] {
            node.put(file, vec![1; 1000]);
            let c = of(path).await;
            let from = CopyFrom::new(a.into(), false);
            clear(&both, b, path, &from, &c).await.unwrap();
            // All of it arrived; the answer did not.
            other.put(file, vec![1; 1000]);
            clear(&both, b, path, &from, &c).await.unwrap();
            // The source changed since: still its own copy, over a restart too.
            node.put(file, vec![2; 2000]);
            let c = of(path).await;
            let kept = || CopyFrom::kept(a.into(), false, true, from.sent(), false);
            clear(&both, b, path, &kept(), &c).await.unwrap();
            // Somebody else's.
            let e = clear(&both, b, path, &CopyFrom::new(a.into(), false), &c)
                .await
                .unwrap_err();
            assert_eq!(e.reason, "exists", "{path}");
            other.put(file, vec![3; 777]);
            let e = clear(&both, b, path, &kept(), &c).await.unwrap_err();
            assert_eq!(e.reason, "exists", "{path}");
        }
    }

    #[test]
    fn only_like_replaces_like() {
        assert!(replaceable(gen::ENTRY_FILE, gen::ENTRY_FILE));
        assert!(replaceable(gen::ENTRY_DIR, gen::ENTRY_DIR));
        assert!(!replaceable(gen::ENTRY_DIR, gen::ENTRY_FILE));
        assert!(!replaceable(gen::ENTRY_FILE, gen::ENTRY_LINK));
    }

    #[test]
    fn a_whole_copy_needs_room_for_all_of_it() {
        assert!(fits(10, 10, None));
        assert!(!fits(11, 10, None));
        // A file copied over another is written beside it first.
        assert!(!fits(11, 10, Some(gen::ENTRY_FILE)));
        assert!(fits(11, 10, Some(gen::ENTRY_DIR)));
    }

    #[test]
    fn paths_are_absolute_and_clean() {
        let c = |p: &str| clean(Some(p.to_string()));
        assert_eq!(c(" /data/x/ ").as_deref(), Some("/data/x"));
        assert_eq!(c("/data/../system"), None);
        assert_eq!(c("data"), None);
        assert_eq!(clean(None), None);
    }
}
