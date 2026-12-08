//! One file to the console over `fs.write`, with resume.
//!
//! `fs.write` writes `FSW_CHUNK_MAX` (48 KiB) at a time into `<path>` + [`TMP_SUFFIX`] beside the
//! target, and the last chunk's `FSW_COMMIT` renames it over the target (PROFILE.md §6). A send
//! that stopped half-way leaves that temporary file; a resumed send asks its size with `fs.stat`
//! and goes on from there, one chunk back in case the last write was torn. A chunk at offset 0
//! truncates an abandoned temporary file, so a fresh send always starts clean.
//!
//! Not usable on the PS4 helper yet: it does not implement `fs.write` (it answers unknown
//! method, which [`crate::classify`] reports as `unsupported`). Its uploads go through AVA1's
//! data plane (`job.*` with resume), which this engine does not drive yet. Kept, tested against
//! the stand-in node, for when the helper gains `fs.write`; [`TMP_SUFFIX`] must then match it.
//!
//! This is the small-file path (settings, a payload, a save): a game's worth of data goes through
//! AVA1's data plane (lanes and jobs), which is not wired up yet.

use std::path::Path;

use ava1::Ava1Error;
use tokio::io::{AsyncReadExt, AsyncSeekExt};

use crate::client::Client;
use crate::gen;

/// The helper's temporary file beside the target. Must match the PS4 helper's `fs.write`
/// (payload/src/mgmt_fs.c; ps5upload's is `.ps5upload.tmp`).
pub const TMP_SUFFIX: &str = ".ps4upload.tmp";

/// What a finished upload did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Uploaded {
    /// The file's size.
    pub size: u64,
    /// Where the send started (0 unless it resumed).
    pub resumed_from: u64,
}

/// The offset a resumed send starts at, given the temporary file's size `have` and the local
/// file's `size`: the last whole chunk boundary, less one chunk. Always below `size` (the last
/// chunk must be sent, it carries the commit) unless `size` is 0.
pub fn resume_offset(have: u64, size: u64, chunk: u64) -> u64 {
    if have > size || size == 0 {
        return 0;
    }
    let whole = (have / chunk).saturating_sub(1) * chunk;
    let last_start = (size - 1) / chunk * chunk;
    whole.min(last_start)
}

/// Sends `local` to `remote` on `console`. With `resume`, a temporary file left by an earlier
/// send of the same file is continued; without it, the send starts at 0. `progress(done, size)`
/// is called after each chunk.
pub async fn upload_file(
    client: &Client,
    console: &str,
    local: &Path,
    remote: &str,
    resume: bool,
    mut progress: impl FnMut(u64, u64),
) -> Result<Uploaded, Ava1Error> {
    let mut f = tokio::fs::File::open(local).await?;
    let size = f.metadata().await?.len();
    let chunk = u64::from(gen::FSW_CHUNK_MAX);
    if size == 0 {
        // Neither APPEND nor AT_OFFSET: the whole (empty) file in one call, committed.
        let req = gen::FsWrite {
            path: remote.to_string(),
            flags: gen::FSW_OVERWRITE,
            ..Default::default()
        };
        client.fs_write(console, &req).await?;
        progress(0, 0);
        return Ok(Uploaded {
            size: 0,
            resumed_from: 0,
        });
    }
    let mut offset = 0;
    if resume {
        let tmp = format!("{remote}{TMP_SUFFIX}");
        if let Ok(st) = client.fs_stat(console, &tmp).await {
            offset = resume_offset(st.size, size, chunk);
        }
    }
    let resumed_from = offset;
    f.seek(std::io::SeekFrom::Start(offset)).await?;
    let mut buf = vec![0u8; chunk as usize];
    while offset < size {
        let n = (size - offset).min(chunk) as usize;
        f.read_exact(&mut buf[..n]).await?;
        let last = offset + n as u64 == size;
        let mut flags = gen::FSW_OVERWRITE | gen::FSW_AT_OFFSET;
        if last {
            flags |= gen::FSW_COMMIT;
        }
        let req = gen::FsWrite {
            path: remote.to_string(),
            offset,
            flags,
            data: buf[..n].to_vec(),
            mode: None,
        };
        client.fs_write(console, &req).await?;
        offset += n as u64;
        progress(offset, size);
    }
    Ok(Uploaded { size, resumed_from })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_node::TestNode;

    const C: u64 = gen::FSW_CHUNK_MAX as u64;

    #[test]
    fn resume_offsets() {
        assert_eq!(resume_offset(0, 10 * C, C), 0);
        assert_eq!(resume_offset(C - 1, 10 * C, C), 0);
        assert_eq!(resume_offset(2 * C + 100, 10 * C, C), C);
        // Everything written but not committed: the last chunk goes again.
        assert_eq!(resume_offset(3 * C, 3 * C, C), 2 * C);
        assert_eq!(resume_offset(3 * C, 3 * C + 5, C), 2 * C);
        // A temporary file bigger than the source is another file: start over.
        assert_eq!(resume_offset(5 * C, 3 * C, C), 0);
        assert_eq!(resume_offset(0, 0, C), 0);
    }

    fn data(len: usize) -> Vec<u8> {
        (0..len).map(|i| (i * 7 % 251) as u8).collect()
    }

    #[tokio::test]
    async fn a_file_arrives_whole_and_committed() {
        let node = TestNode::start().await;
        let body = data(2 * C as usize + 1234);
        let local = node.local_file("a.bin", &body);
        let mut seen = Vec::new();
        let up = upload_file(
            &node.client,
            &node.console(),
            &local,
            "/data/a.bin",
            false,
            |d, _| seen.push(d),
        )
        .await
        .unwrap();
        assert_eq!(up.size, body.len() as u64);
        assert_eq!(up.resumed_from, 0);
        assert_eq!(seen.last().copied(), Some(body.len() as u64));
        assert_eq!(node.file("/data/a.bin").as_deref(), Some(&body[..]));
        assert!(node.file(&format!("/data/a.bin{TMP_SUFFIX}")).is_none());
    }

    #[tokio::test]
    async fn a_stopped_send_resumes_one_chunk_back() {
        let node = TestNode::start().await;
        let body = data(4 * C as usize + 10);
        let local = node.local_file("b.bin", &body);
        // An earlier send wrote two chunks and part of a third.
        let tmp = format!("/data/b.bin{TMP_SUFFIX}");
        node.put(&tmp, body[..2 * C as usize + 500].to_vec());
        let up = upload_file(
            &node.client,
            &node.console(),
            &local,
            "/data/b.bin",
            true,
            |_, _| {},
        )
        .await
        .unwrap();
        assert_eq!(up.resumed_from, C);
        assert_eq!(node.write_offsets().first().copied(), Some(C));
        assert_eq!(node.file("/data/b.bin").as_deref(), Some(&body[..]));
    }

    #[tokio::test]
    async fn without_resume_a_leftover_is_started_over() {
        let node = TestNode::start().await;
        let body = data(C as usize + 1);
        let local = node.local_file("c.bin", &body);
        node.put(
            &format!("/data/c.bin{TMP_SUFFIX}"),
            vec![0xEE; 3 * C as usize],
        );
        let up = upload_file(
            &node.client,
            &node.console(),
            &local,
            "/data/c.bin",
            false,
            |_, _| {},
        )
        .await
        .unwrap();
        assert_eq!(up.resumed_from, 0);
        assert_eq!(node.file("/data/c.bin").as_deref(), Some(&body[..]));
    }

    #[tokio::test]
    async fn an_empty_file_is_one_call() {
        let node = TestNode::start().await;
        let local = node.local_file("e.bin", &[]);
        let up = upload_file(
            &node.client,
            &node.console(),
            &local,
            "/data/e.bin",
            true,
            |_, _| {},
        )
        .await
        .unwrap();
        assert_eq!(up.size, 0);
        assert_eq!(node.file("/data/e.bin").as_deref(), Some(&[][..]));
    }
}
