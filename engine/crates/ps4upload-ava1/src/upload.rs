//! Uploads to the PS4 through AVA1's own upload jobs (the data plane), after ps5upload-ava1's
//! `upload.rs`, essentials only.
//!
//! - **One job per transfer**: a file is a `JF_SINGLE_FILE` job to `<dest>/<name>` (written as
//!   `<name>.ava-part` and renamed into place by the helper); a folder is one job whose root is
//!   `<dest>/<folder name>`.
//! - **Resume**: the job id is the transfer's own. Sending the same job again (a dropped session,
//!   or the user's retry) makes the helper answer with what its journal already holds durably,
//!   and only the rest is sent. The sender's outboards stay in `<ava dir>/send/<job>` until the
//!   job succeeds, so even a restarted engine does not re-read what it already hashed.
//! - **Read-back**: when the helper says it can (`CAP_READBACK`), large files are read back from
//!   the drive and checked before they count as written.
//! - A lost session is retried with a backoff while the job keeps making progress; a refusal, a
//!   cancel or an unreadable source ends it.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use ava1::manifest::{self, Manifest};
use ava1::send::{send_job, Progress, SendError, SendOptions};
use ava1::source::LocalSource;

use crate::client::{classify, Client};
use crate::gen;

/// Sessions lost in a row (with no durable progress between them) before the upload gives up.
pub const MAX_LOST: u32 = 6;
/// "Busy" answers to the job's open in a row before it gives up.
pub const MAX_BUSY: u32 = 8;

/// Why an upload ended without finishing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UploadError {
    /// A stable token: `cancelled`, `source`, `refused`, `no_room`, `busy`, or one of
    /// [`crate::client`]'s (`helper_not_running`, `not_paired`, `unreachable`, ...).
    pub reason: &'static str,
    pub message: String,
}

impl std::fmt::Display for UploadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

fn fail(reason: &'static str, message: impl Into<String>) -> UploadError {
    UploadError {
        reason,
        message: message.into(),
    }
}

/// What a finished upload did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Uploaded {
    /// Where it is on the PS4 (the file, or the folder).
    pub dest: String,
    pub files: u32,
    pub bytes: u64,
    /// Bytes this run sent (less than `bytes` after a resume).
    pub sent: u64,
    /// Whether the helper read the large files back from its drive.
    pub readback: bool,
}

/// Knobs for one upload (tests pace it).
#[derive(Debug, Clone, Default)]
pub struct Tuning {
    /// Bytes/s for the whole job.
    pub bandwidth_cap: Option<u64>,
    /// The first wait after a lost session (doubles up to 4 s); default 250 ms.
    pub backoff: Option<Duration>,
}

/// `dir` + `/` + `name`, one slash between.
pub fn join_remote(dir: &str, name: &str) -> String {
    format!("{}/{}", dir.trim_end_matches('/'), name)
}

/// What a local file or folder becomes: its manifest, the folder it is read from, the job root
/// on the PS4 and the job flags.
pub fn plan(src: &Path, dest_dir: &str) -> Result<(Manifest, PathBuf, String, u32), UploadError> {
    let meta = std::fs::metadata(src)
        .map_err(|e| fail("source", format!("cannot read {}: {e}", src.display())))?;
    let name = src
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| fail("source", format!("{} has no usable name", src.display())))?;
    let root = join_remote(dest_dir, name);
    if meta.is_dir() {
        let source = LocalSource::new(src.to_path_buf());
        let m = manifest::walk(&source, &|_: &str| false)
            .map_err(|e| fail("source", format!("cannot list {}: {e}", src.display())))?;
        Ok((m, src.to_path_buf(), root, 0))
    } else {
        let parent = src
            .parent()
            .ok_or_else(|| fail("source", "the file has no folder"))?
            .to_path_buf();
        let source = LocalSource::new(parent.clone());
        let m = manifest::single(&source, name)
            .map_err(|e| fail("source", format!("cannot read {}: {e}", src.display())))?;
        Ok((m, parent, root, gen::JF_SINGLE_FILE))
    }
}

/// The job id as 32 hex digits.
pub fn hex(id: &[u8; 16]) -> String {
    ava1::hex::encode(id)
}

/// Sends `src` (a file or a folder) into the PS4 folder `dest_dir` as job `job_id`. `progress`
/// and `cancel` are the caller's to watch and to set; reuse `job_id` to resume.
#[allow(clippy::too_many_arguments)]
pub async fn upload(
    client: &Client,
    console: &str,
    job_id: [u8; 16],
    src: &Path,
    dest_dir: &str,
    progress: Arc<Progress>,
    cancel: Arc<AtomicBool>,
    tuning: &Tuning,
) -> Result<Uploaded, UploadError> {
    let (m, read_from, root, flags) = plan(src, dest_dir)?;
    let manifest = Arc::new(m);
    let source = Arc::new(LocalSource::new(read_from));
    let persist = client.dir().join("send").join(hex(&job_id));
    let first_wait = tuning.backoff.unwrap_or(Duration::from_millis(250));
    let mut wait = first_wait;
    let (mut lost, mut busy) = (0u32, 0u32);
    let mut durable_seen = progress.bytes_durable.load(Ordering::Relaxed);
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(fail("cancelled", "cancelled"));
        }
        let session = match client.session(console).await {
            Ok(s) => s,
            Err(e) => {
                let f = classify(&e);
                // Only a network hiccup is worth waiting out; anything else is for the person.
                if f.reason != crate::client::UNREACHABLE || lost >= MAX_LOST {
                    return Err(fail(f.reason, f.message));
                }
                lost += 1;
                tokio::time::sleep(wait).await;
                wait = (wait * 2).min(Duration::from_secs(4));
                continue;
            }
        };
        let readback = session.peer_caps() & gen::CAP_READBACK != 0;
        let mut opts = SendOptions::upload(&root);
        opts.flags = if readback {
            flags | gen::JF_READBACK
        } else {
            flags
        };
        opts.persist = Some(persist.clone());
        opts.progress = progress.clone();
        opts.cancel = cancel.clone();
        opts.bandwidth_cap = tuning.bandwidth_cap;
        let sent_before = progress.bytes_sent.load(Ordering::Relaxed);
        let mut link = session.job(job_id);
        match send_job(&mut link, manifest.clone(), source.clone(), opts).await {
            Ok(r) if r.status == gen::STATUS_OK => {
                let _ = std::fs::remove_dir_all(&persist);
                return Ok(Uploaded {
                    dest: root,
                    files: manifest.files(),
                    bytes: manifest.bytes(),
                    sent: progress
                        .bytes_sent
                        .load(Ordering::Relaxed)
                        .saturating_sub(sent_before),
                    readback,
                });
            }
            Ok(r) => return Err(refused(r.status, r.message.unwrap_or_default())),
            Err(SendError::Cancelled) => return Err(fail("cancelled", "cancelled")),
            Err(SendError::Disconnected(why)) => {
                client.forget(console).await;
                let durable = progress.bytes_durable.load(Ordering::Relaxed);
                if durable > durable_seen {
                    (durable_seen, lost, wait) = (durable, 0, first_wait);
                }
                lost += 1;
                if lost > MAX_LOST {
                    return Err(fail(
                        crate::client::UNREACHABLE,
                        format!("the PS4 stopped answering ({why}); retry to go on from where it stopped"),
                    ));
                }
                ps4upload_core::clog!(
                    Info,
                    "transfer",
                    "upload {} to {console}: session lost ({why}); trying again",
                    hex(&job_id)
                );
                tokio::time::sleep(wait).await;
                wait = (wait * 2).min(Duration::from_secs(4));
            }
            Err(SendError::Refused { status, message }) if status == gen::ERR_BUSY => {
                busy += 1;
                if busy > MAX_BUSY {
                    return Err(fail("busy", format!("the PS4 stays busy: {message}")));
                }
                tokio::time::sleep(wait).await;
                wait = (wait * 2).min(Duration::from_secs(4));
            }
            Err(SendError::OpenTimeout(t)) => {
                busy += 1;
                if busy > MAX_BUSY {
                    return Err(fail(
                        crate::client::UNREACHABLE,
                        format!("the PS4 did not answer the upload in {t:?}"),
                    ));
                }
                tokio::time::sleep(wait).await;
            }
            Err(SendError::Refused { status, message }) => return Err(refused(status, message)),
            Err(SendError::NoRoom(d)) => return Err(fail("no_room", d)),
            Err(SendError::Source(e)) => {
                return Err(fail(
                    "source",
                    format!("reading the file on this computer: {e}"),
                ))
            }
            Err(e) => return Err(fail("refused", e.to_string())),
        }
    }
}

fn refused(status: u16, message: String) -> UploadError {
    let reason = match status {
        gen::ERR_NO_SPACE => "no_room",
        gen::ERR_BUSY => "busy",
        gen::ERR_CANCELLED => "cancelled",
        _ => "refused",
    };
    let m = if message.is_empty() {
        format!("the PS4 refused the upload (status {status})")
    } else {
        format!("the PS4 refused the upload: {message}")
    };
    fail(reason, m)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_node::TestNode;

    fn data(len: usize) -> Vec<u8> {
        (0..len).map(|i| (i * 7 % 251) as u8).collect()
    }

    #[test]
    fn remote_joins() {
        assert_eq!(join_remote("/data/", "a.bin"), "/data/a.bin");
        assert_eq!(join_remote("/data", "a.bin"), "/data/a.bin");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_file_and_a_folder_arrive_whole() {
        let node = TestNode::start().await;
        let body = data(300_000);
        let local = node.local_file("a.bin", &body);
        let id = ava1::keys::random_bytes().unwrap();
        let up = upload(
            &node.client,
            &node.console(),
            id,
            &local,
            "/data/games",
            Arc::default(),
            Arc::default(),
            &Tuning::default(),
        )
        .await
        .unwrap();
        assert_eq!(up.dest, "/data/games/a.bin");
        assert_eq!(up.bytes, body.len() as u64);
        assert_eq!(node.file("/data/games/a.bin").as_deref(), Some(&body[..]));

        let dir = node.scratch().join("pc/Game");
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("one.txt"), b"one").unwrap();
        std::fs::write(dir.join("sub/two.bin"), data(400_000)).unwrap();
        let id = ava1::keys::random_bytes().unwrap();
        let up = upload(
            &node.client,
            &node.console(),
            id,
            &dir,
            "/data",
            Arc::default(),
            Arc::default(),
            &Tuning::default(),
        )
        .await
        .unwrap();
        assert_eq!(up.dest, "/data/Game");
        assert_eq!(up.files, 2);
        assert_eq!(
            node.file("/data/Game/one.txt").as_deref(),
            Some(&b"one"[..])
        );
        assert_eq!(node.file("/data/Game/sub/two.bin"), Some(data(400_000)));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_missing_source_is_a_source_error() {
        let node = TestNode::start().await;
        let e = upload(
            &node.client,
            &node.console(),
            [1; 16],
            &node.scratch().join("nope.bin"),
            "/data",
            Arc::default(),
            Arc::default(),
            &Tuning::default(),
        )
        .await
        .unwrap_err();
        assert_eq!(e.reason, "source");
    }
}
