//! The weekly soak (.github/workflows/ava1-soak.yml): whole jobs against the helper's real C,
//! round after round, for AVA1_SOAK_MINUTES (default 2): small and large uploads, a cancel and
//! its resume, a .zip extracted on the PS4, a delete, Files calls in between. After every round
//! the helper must be back where it started: no job running, its open descriptors as before (a
//! few allowed for sessions closing), its memory bounded (AVA1_SOAK_RSS_MB, Linux). Built with
//! `AVA1_CTEST_SANITIZE=1` the C runs under ASan + UBSan (and LSan at the end) the whole time.
//!
//!   AVA1_SOAK_MINUTES=10 cargo test -p ps4upload-ctest --test soak -- --ignored --nocapture
#![cfg(unix)]

use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use ava1::send::Progress;
use ps4upload_ava1::{gen, upload, Tuning};
use ps4upload_ctest::{data, helper, local_dir, wait_job, Trust, CONSOLE};
use serde_json::json;

fn open_fds() -> usize {
    let dir = if std::path::Path::new("/proc/self/fd").exists() {
        "/proc/self/fd"
    } else {
        "/dev/fd"
    };
    std::fs::read_dir(dir).map(|d| d.count()).unwrap_or(0)
}

fn rss_mb() -> Option<u64> {
    let s = std::fs::read_to_string("/proc/self/status").ok()?;
    let kb: u64 = s
        .lines()
        .find(|l| l.starts_with("VmRSS:"))?
        .split_whitespace()
        .nth(1)?
        .parse()
        .ok()?;
    Some(kb / 1024)
}

fn zip_bytes(files: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, body) in files {
        z.start_file(
            *name,
            zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated),
        )
        .unwrap();
        z.write_all(body).unwrap();
    }
    z.finish().unwrap().into_inner()
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "the weekly soak: run with --ignored"]
async fn soak_whole_jobs_leave_nothing_behind() {
    let minutes: u64 = std::env::var("AVA1_SOAK_MINUTES")
        .ok()
        .and_then(|m| m.parse().ok())
        .unwrap_or(2);
    let rss_cap: u64 = std::env::var("AVA1_SOAK_RSS_MB")
        .ok()
        .and_then(|m| m.parse().ok())
        .unwrap_or(1024);
    let h = helper(Trust::Launcher);
    let c = h.client();
    let src = local_dir("soak");
    let small: Vec<_> = (0..40).map(|i| data(1000 + i * 37)).collect();
    for (i, b) in small.iter().enumerate() {
        std::fs::write(src.join(format!("s{i}.bin")), b).unwrap();
    }
    let big_path = local_dir("soak-big").join("big.bin");
    let big = data(24 << 20);
    std::fs::write(&big_path, &big).unwrap();

    // Warm up once so the baseline counts what a running helper keeps open anyway.
    c.node_status(CONSOLE).await.unwrap();
    let base_fds = open_fds();
    let end = Instant::now() + Duration::from_secs(minutes * 60);
    let mut round = 0u32;
    while round == 0 || Instant::now() < end {
        round += 1;
        let dest = h.dir(&format!("soak/r{}", round % 3));

        // Many small files, one job.
        let up = upload(
            &c,
            CONSOLE,
            ava1::keys::random_bytes().unwrap(),
            &src,
            &dest,
            Arc::default(),
            Arc::default(),
            &Tuning::default(),
        )
        .await
        .unwrap_or_else(|e| panic!("round {round}: small files: {e}"));
        assert_eq!(up.files, small.len() as u32);

        // A large one, cancelled part way, then resumed to the end.
        let job = ava1::keys::random_bytes().unwrap();
        let cancel = Arc::new(AtomicBool::new(false));
        let progress: Arc<Progress> = Arc::default();
        let run = {
            let (c2, p, d, pr, ca) = (
                h.client(),
                big_path.clone(),
                dest.clone(),
                progress.clone(),
                cancel.clone(),
            );
            tokio::spawn(async move {
                let slow = Tuning {
                    bandwidth_cap: Some(32 << 20),
                    backoff: None,
                    away_limit: None,
                };
                upload(&c2, CONSOLE, job, &p, &d, pr, ca, &slow).await
            })
        };
        ps4upload_ctest::eventually(30, || {
            progress.bytes_durable.load(Ordering::Relaxed) > 4 << 20
        })
        .await;
        cancel.store(true, Ordering::Relaxed);
        let _ = run.await.unwrap();
        upload(
            &c,
            CONSOLE,
            job,
            &big_path,
            &dest,
            Arc::default(),
            Arc::default(),
            &Tuning::default(),
        )
        .await
        .unwrap_or_else(|e| panic!("round {round}: resume: {e}"));
        assert_eq!(
            std::fs::metadata(format!("{dest}/big.bin")).unwrap().len(),
            big.len() as u64
        );

        // A .zip on the PS4, extracted there.
        std::fs::write(
            format!("{dest}/a.zip"),
            zip_bytes(&[("x/one.bin", data(70_000)), ("x/two.txt", b"two".to_vec())]),
        )
        .unwrap();
        let args = json!({"path": format!("{dest}/a.zip"), "dest": format!("{dest}/unz"), "overwrite": "1"}).to_string();
        let j = c
            .job_run(CONSOLE, gen::JOB_OP_ARCHIVE_EXTRACT, args.as_bytes())
            .await
            .unwrap();
        assert_eq!(
            wait_job(&c, j, 60).await.state,
            Some(1),
            "round {round}: extract"
        );

        // Files calls, then the round's folder deleted.
        let l = c.fs_list(CONSOLE, &dest, 0, 0).await.unwrap();
        assert!(!l.entries.is_empty());
        c.fs_write(CONSOLE, &format!("{dest}/note.txt"), b"soak", false)
            .await
            .unwrap();
        let j = c
            .job_run(
                CONSOLE,
                gen::JOB_OP_DELETE,
                json!({ "path": dest }).to_string().as_bytes(),
            )
            .await
            .unwrap();
        assert_eq!(
            wait_job(&c, j, 60).await.state,
            Some(1),
            "round {round}: delete"
        );

        // Back to the baseline.
        let jobs = c.job_list(CONSOLE).await.unwrap();
        assert!(
            jobs.iter().all(|j| j.state != 0),
            "round {round}: a job still runs: {jobs:?}"
        );
        let settled = ps4upload_ctest::eventually(20, || open_fds() <= base_fds + 8).await;
        assert!(
            settled,
            "round {round}: descriptors {} (baseline {base_fds})",
            open_fds()
        );
        if let Some(mb) = rss_mb() {
            assert!(
                mb <= rss_cap,
                "round {round}: {mb} MiB resident (cap {rss_cap})"
            );
        }
        eprintln!(
            "soak round {round}: ok, fds {} (baseline {base_fds}), rss {:?} MiB",
            open_fds(),
            rss_mb()
        );
    }
}
