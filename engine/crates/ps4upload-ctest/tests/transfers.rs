//! Uploads into the helper's real data layer (AVA1's C receiver under the helper's path rules)
//! from the engine's Rust sender: a file, a folder, a resume after a cancel, an archive unpacked
//! on the way, and the helper's own jobs (delete, a .zip extracted on the PS4, copy and move),
//! with job.list / job.status / job.cancel.
#![cfg(unix)]

use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use ava1::send::Progress;
use ps4upload_ava1::{gen, upload, upload_archive, Tuning};
use ps4upload_ctest::{data, helper, local_dir, wait_job, Trust, CONSOLE};
use serde_json::json;

fn id() -> [u8; 16] {
    ava1::keys::random_bytes().unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_arrives_whole() {
    let h = helper(Trust::Launcher);
    let c = h.client();
    let dest = h.dir("up-file");
    let src = local_dir("file").join("game.pkg");
    let body = data(3_000_000);
    std::fs::write(&src, &body).unwrap();
    let up = upload(
        &c,
        CONSOLE,
        id(),
        &src,
        &dest,
        Arc::default(),
        Arc::default(),
        &Tuning::default(),
    )
    .await
    .expect("upload");
    assert_eq!(up.dest, format!("{dest}/game.pkg"));
    assert_eq!(up.bytes, body.len() as u64);
    assert_eq!(up.files, 1);
    assert_eq!(std::fs::read(&up.dest).unwrap(), body);
    // No partial file left.
    assert!(!std::path::Path::new(&format!("{dest}/game.pkg.ava-part")).exists());
}

/// The helper's own receiver asks for a damaged block alone, and the file ends whole.
#[tokio::test(flavor = "multi_thread")]
async fn only_a_damaged_block_is_sent_again() {
    const BAD: usize = (9 << 20) + 5;
    let h = helper(Trust::Launcher);
    let c = h.client();
    let dest = h.dir("up-damaged");
    let src = local_dir("damaged").join("game.pkg");
    let mut body = data(24 << 20);
    // Only this test's file is touched (the fault is the whole process's).
    body[BAD..BAD + 8].copy_from_slice(b"DAMAGEME");
    std::fs::write(&src, &body).unwrap();
    let mut left = 3;
    ava1::damage::test::set(Some(Box::new(move |_, off, d| {
        let at = (BAD as u64).checked_sub(off).map(|n| n as usize);
        let Some(at) = at.filter(|&n| left > 0 && d.get(n..n + 8) == Some(b"DAMAGEME")) else {
            return;
        };
        left -= 1;
        d[at] ^= 0x10;
    })));
    let progress = Arc::new(Progress::default());
    let up = upload(
        &c,
        CONSOLE,
        id(),
        &src,
        &dest,
        progress.clone(),
        Arc::default(),
        &Tuning::default(),
    )
    .await;
    ava1::damage::test::set(None);
    let up = up.expect("upload");
    assert!(std::fs::read(&up.dest).unwrap() == body);
    assert_eq!(progress.damaged_blocks.load(Ordering::Relaxed), 3);
    assert_eq!(progress.files_restarted.load(Ordering::Relaxed), 0);
    assert!(up.sent < (24 << 20) + (8 << 20), "{} bytes sent", up.sent);
}

/// Six damaged blocks in one entry of a zip: each is unpacked and sent again, with no whole pass
/// over. The reader used to refuse the fourth step back, which ended the upload.
#[tokio::test(flavor = "multi_thread")]
async fn damaged_blocks_of_a_zip_entry_are_sent_again() {
    let h = helper(Trust::Launcher);
    let c = h.client();
    let body = data((40 << 20) + 5);
    for deflate in [true, false] {
        let dest = h.dir(if deflate { "zip-dmg-d" } else { "zip-dmg-s" });
        let zip = local_dir("zip-dmg").join("game.zip");
        write_zip(&zip, &[("big.bin", &body, deflate)]);
        let hit = Arc::new(std::sync::Mutex::new(std::collections::BTreeSet::new()));
        let seen = hit.clone();
        ava1::damage::test::set(Some(Box::new(move |_, off, d| {
            for block in [2u64, 7, 12, 17, 22, 40] {
                let at = (block << 20) + 3;
                let here = (off..off + d.len() as u64).contains(&at);
                if here && seen.lock().unwrap().insert(block) {
                    d[(at - off) as usize] ^= 0x10;
                }
            }
        })));
        let progress = Arc::new(Progress::default());
        let up = upload_archive(
            &c,
            CONSOLE,
            id(),
            &zip,
            Default::default(),
            &dest,
            progress.clone(),
            Arc::default(),
            &Tuning::default(),
        )
        .await;
        ava1::damage::test::set(None);
        up.unwrap_or_else(|e| panic!("deflate {deflate}: {e}"));
        assert!(std::fs::read(format!("{dest}/big.bin")).unwrap() == body);
        let hit = hit.lock().unwrap().len() as u64;
        assert!(hit >= 5, "{hit} blocks were damaged");
        assert_eq!(progress.damaged_blocks.load(Ordering::Relaxed), hit);
        assert_eq!(progress.files_restarted.load(Ordering::Relaxed), 0);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_folder_arrives_with_its_tree() {
    let h = helper(Trust::Launcher);
    let c = h.client();
    let dest = h.dir("up-dir");
    let src = local_dir("Game");
    std::fs::create_dir_all(src.join("sce_sys/trophy")).unwrap();
    std::fs::write(src.join("eboot.bin"), data(700_000)).unwrap();
    std::fs::write(src.join("sce_sys/param.sfo"), b"sfo").unwrap();
    std::fs::write(src.join("sce_sys/trophy/t.ucp"), data(5000)).unwrap();
    std::fs::write(src.join("empty.txt"), b"").unwrap();
    let up = upload(
        &c,
        CONSOLE,
        id(),
        &src,
        &dest,
        Arc::default(),
        Arc::default(),
        &Tuning::default(),
    )
    .await
    .expect("upload");
    assert_eq!(up.dest, format!("{dest}/Game"));
    assert_eq!(up.files, 4);
    for rel in [
        "eboot.bin",
        "sce_sys/param.sfo",
        "sce_sys/trophy/t.ucp",
        "empty.txt",
    ] {
        assert_eq!(
            std::fs::read(format!("{dest}/Game/{rel}")).unwrap(),
            std::fs::read(src.join(rel)).unwrap(),
            "{rel}"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cancelled_upload_resumes_without_resending_what_landed() {
    let h = helper(Trust::Launcher);
    let c = h.client();
    let dest = h.dir("up-resume");
    let src = local_dir("resume").join("big.bin");
    let body = data(12 * 1024 * 1024);
    std::fs::write(&src, &body).unwrap();
    let job = id();
    let progress: Arc<Progress> = Arc::default();
    let cancel = Arc::new(AtomicBool::new(false));
    let slow = Tuning {
        bandwidth_cap: Some(4 * 1024 * 1024),
        ..Tuning::default()
    };
    let run = {
        let (c, src, dest, progress, cancel, slow) = (
            h.client(),
            src.clone(),
            dest.clone(),
            progress.clone(),
            cancel.clone(),
            slow.clone(),
        );
        tokio::spawn(
            async move { upload(&c, CONSOLE, job, &src, &dest, progress, cancel, &slow).await },
        )
    };
    let landed = ps4upload_ctest::eventually(20, || {
        progress.bytes_durable.load(Ordering::Relaxed) >= 2 * 1024 * 1024
    })
    .await;
    assert!(landed, "nothing became durable");
    cancel.store(true, Ordering::Relaxed);
    let e = run.await.unwrap().expect_err("cancelled");
    assert_eq!(e.reason, "cancelled", "{e}");
    // The same job again: only the rest goes.
    let up = upload(
        &c,
        CONSOLE,
        job,
        &src,
        &dest,
        Arc::default(),
        Arc::default(),
        &Tuning::default(),
    )
    .await
    .expect("resume");
    assert_eq!(std::fs::read(format!("{dest}/big.bin")).unwrap(), body);
    assert!(
        up.sent < up.bytes,
        "the resume sent everything again ({} of {})",
        up.sent,
        up.bytes
    );
}

/// A cancel right after the start (nothing landed yet; the job may still be opening), then the
/// same job again at once: the helper takes it (pause, then resume, at once in the app).
#[tokio::test(flavor = "multi_thread")]
async fn files_deleted_on_the_ps4_come_back_with_the_same_job() {
    let h = helper(Trust::Launcher);
    let c = h.client();
    let dest = h.dir("up-again");
    let src = local_dir("Again");
    for n in 0..12 {
        std::fs::write(src.join(format!("{n}.bin")), data(3000 + n)).unwrap();
    }
    let job = id();
    for again in [false, true] {
        let up = upload(
            &c,
            CONSOLE,
            job,
            &src,
            &dest,
            Arc::default(),
            Arc::default(),
            &Tuning::default(),
        )
        .await
        .expect("upload");
        for n in 0..12 {
            let name = format!("{n}.bin");
            assert_eq!(
                std::fs::read(format!("{dest}/Again/{name}")).ok(),
                std::fs::read(src.join(&name)).ok(),
                "{name}, again: {again}"
            );
        }
        if again {
            assert!(up.sent > 0 && up.sent < up.bytes, "sent {}", up.sent);
        } else {
            for n in 0..4 {
                std::fs::remove_file(format!("{dest}/Again/{n}.bin")).unwrap();
            }
        }
    }
}

/// A folder sent on after it changed (an upload, or a copy from another PS4, which is one): a file
/// that is gone from the source since is not in the copy either.
#[tokio::test(flavor = "multi_thread")]
async fn a_folder_that_changed_before_the_retry_leaves_nothing_old_behind() {
    let h = helper(Trust::Launcher);
    let dest = h.dir("up-changed");
    let src = local_dir("Changed");
    for n in 0..12 {
        std::fs::write(src.join(format!("{n}.bin")), data(600_000 + n)).unwrap();
    }
    let job = id();
    let progress: Arc<Progress> = Arc::default();
    let cancel = Arc::new(AtomicBool::new(false));
    let slow = Tuning {
        bandwidth_cap: Some(2 * 1024 * 1024),
        ..Tuning::default()
    };
    let run = {
        let (c, src, dest) = (h.client(), src.clone(), dest.clone());
        let (progress, cancel) = (progress.clone(), cancel.clone());
        tokio::spawn(
            async move { upload(&c, CONSOLE, job, &src, &dest, progress, cancel, &slow).await },
        )
    };
    let landed = ps4upload_ctest::eventually(20, || {
        progress.bytes_durable.load(Ordering::Relaxed) >= 2 * 1024 * 1024
    })
    .await;
    assert!(landed, "nothing became durable");
    cancel.store(true, Ordering::Relaxed);
    run.await.unwrap().expect_err("cancelled");

    for n in 0..11 {
        std::fs::remove_file(src.join(format!("{n}.bin"))).unwrap();
    }
    std::fs::write(src.join("new.bin"), data(1000)).unwrap();
    upload(
        &h.client(),
        CONSOLE,
        job,
        &src,
        &dest,
        Arc::default(),
        Arc::default(),
        &Tuning::default(),
    )
    .await
    .expect("sent on");
    let mut got: Vec<String> = std::fs::read_dir(format!("{dest}/Changed"))
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    got.sort();
    assert_eq!(got, ["11.bin", "new.bin"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cancel_at_the_start_then_the_same_job_again_at_once() {
    let h = helper(Trust::Launcher);
    let c = h.client();
    let dest = h.dir("up-cancel-early");
    let src = local_dir("early").join("e.bin");
    let body = data(6 * 1024 * 1024);
    std::fs::write(&src, &body).unwrap();
    let job = id();
    let cancel = Arc::new(AtomicBool::new(false));
    let progress: Arc<Progress> = Arc::default();
    let slow = Tuning {
        bandwidth_cap: Some(2 * 1024 * 1024),
        ..Tuning::default()
    };
    let run = {
        let (c, src, dest, progress, cancel) = (
            h.client(),
            src.clone(),
            dest.clone(),
            progress.clone(),
            cancel.clone(),
        );
        tokio::spawn(
            async move { upload(&c, CONSOLE, job, &src, &dest, progress, cancel, &slow).await },
        )
    };
    // As soon as the job is open (its size known), before anything is durable.
    ps4upload_ctest::eventually(10, || progress.bytes_total.load(Ordering::Relaxed) > 0).await;
    cancel.store(true, Ordering::Relaxed);
    let r = run.await.unwrap();
    assert!(r.is_err(), "{r:?}");
    let up = tokio::time::timeout(
        Duration::from_secs(30),
        upload(
            &c,
            CONSOLE,
            job,
            &src,
            &dest,
            Arc::default(),
            Arc::default(),
            &Tuning::default(),
        ),
    )
    .await
    .expect("the second run was not taken within 30 s")
    .expect("the same job again");
    assert_eq!(up.bytes, body.len() as u64);
    assert_eq!(std::fs::read(format!("{dest}/e.bin")).unwrap(), body);
}

#[tokio::test(flavor = "multi_thread")]
async fn uploads_into_the_trust_store_or_outside_the_roots_are_refused() {
    let h = helper(Trust::Launcher);
    let c = h.client();
    let src = local_dir("refused").join("x.bin");
    std::fs::write(&src, b"x").unwrap();
    for dest in ["/data/ps4upload/ava", "/system/priv", "/"] {
        let e = upload(
            &c,
            CONSOLE,
            id(),
            &src,
            dest,
            Arc::default(),
            Arc::default(),
            &Tuning::default(),
        )
        .await
        .expect_err(dest);
        assert_eq!(e.reason, "refused", "{dest}: {e}");
    }
}

fn write_zip(path: &std::path::Path, files: &[(&str, &[u8], bool)]) {
    let f = std::fs::File::create(path).unwrap();
    let mut z = zip::ZipWriter::new(f);
    for (name, body, deflate) in files {
        let opts = zip::write::SimpleFileOptions::default().compression_method(if *deflate {
            zip::CompressionMethod::Deflated
        } else {
            zip::CompressionMethod::Stored
        });
        z.start_file(*name, opts).unwrap();
        z.write_all(body).unwrap();
    }
    z.finish().unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_zip_is_unpacked_on_the_way() {
    let h = helper(Trust::Launcher);
    let c = h.client();
    let dest = h.dir("up-zip");
    let big = data(400_000);
    let zip = local_dir("zip").join("Game.zip");
    write_zip(
        &zip,
        &[
            ("Game/eboot.bin", &big, true),
            ("Game/sce_sys/param.sfo", b"sfo", false),
        ],
    );
    let up = upload_archive(
        &c,
        CONSOLE,
        id(),
        &zip,
        Default::default(),
        &dest,
        Arc::default(),
        Arc::default(),
        &Tuning::default(),
    )
    .await
    .expect("upload_archive");
    assert_eq!(up.files, 2);
    assert_eq!(
        std::fs::read(format!("{dest}/Game/eboot.bin")).unwrap(),
        big
    );
    assert_eq!(
        std::fs::read(format!("{dest}/Game/sce_sys/param.sfo")).unwrap(),
        b"sfo"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_helper_extracts_a_zip_already_on_the_ps4() {
    let h = helper(Trust::Launcher);
    let c = h.client();
    let d = h.dir("extract");
    let big = data(250_000);
    write_zip(
        std::path::Path::new(&format!("{d}/a.zip")),
        &[
            ("dir/big.bin", &big, true),
            ("dir/small.txt", b"small", false),
            ("top.txt", b"top", true),
        ],
    );
    let args = json!({"path": format!("{d}/a.zip"), "dest": format!("{d}/out")}).to_string();
    let job = c
        .job_run(CONSOLE, gen::JOB_OP_ARCHIVE_EXTRACT, args.as_bytes())
        .await
        .expect("job.run extract");
    let st = wait_job(&c, job, 20).await;
    assert_eq!(st.state, Some(1), "{st:?}");
    assert_eq!(std::fs::read(format!("{d}/out/dir/big.bin")).unwrap(), big);
    assert_eq!(
        std::fs::read(format!("{d}/out/dir/small.txt")).unwrap(),
        b"small"
    );
    assert_eq!(std::fs::read(format!("{d}/out/top.txt")).unwrap(), b"top");

    // Again without overwrite: the files are there, the job fails with EXISTS.
    let job = c
        .job_run(CONSOLE, gen::JOB_OP_ARCHIVE_EXTRACT, args.as_bytes())
        .await
        .unwrap();
    let st = wait_job(&c, job, 20).await;
    assert_eq!(st.state, Some(2), "{st:?}");
    assert_eq!(st.code, Some(ava1::gen::ERR_EXISTS), "{st:?}");
    // With overwrite it works.
    let args = json!({"path": format!("{d}/a.zip"), "dest": format!("{d}/out"), "overwrite": "1"})
        .to_string();
    let job = c
        .job_run(CONSOLE, gen::JOB_OP_ARCHIVE_EXTRACT, args.as_bytes())
        .await
        .unwrap();
    assert_eq!(wait_job(&c, job, 20).await.state, Some(1));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_zip_that_climbs_out_of_its_folder_is_refused() {
    let h = helper(Trust::Launcher);
    let c = h.client();
    let d = h.dir("zipslip");
    write_zip(
        std::path::Path::new(&format!("{d}/evil.zip")),
        &[("../../escaped.txt", b"evil", false)],
    );
    let args = json!({"path": format!("{d}/evil.zip"), "dest": format!("{d}/out")}).to_string();
    let job = c
        .job_run(CONSOLE, gen::JOB_OP_ARCHIVE_EXTRACT, args.as_bytes())
        .await
        .unwrap();
    let st = wait_job(&c, job, 20).await;
    assert_eq!(st.state, Some(2), "{st:?}");
    assert!(!h.data.join("escaped.txt").exists());
    assert!(!h.base.join("escaped.txt").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_damaged_zip_fails_its_job() {
    let h = helper(Trust::Launcher);
    let c = h.client();
    let d = h.dir("badzip");
    std::fs::write(format!("{d}/bad.zip"), data(5000)).unwrap();
    let args = json!({"path": format!("{d}/bad.zip"), "dest": format!("{d}/out")}).to_string();
    let job = c
        .job_run(CONSOLE, gen::JOB_OP_ARCHIVE_EXTRACT, args.as_bytes())
        .await
        .unwrap();
    let st = wait_job(&c, job, 20).await;
    assert_eq!(st.state, Some(2), "{st:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn delete_removes_a_tree_and_refuses_the_store() {
    let h = helper(Trust::Launcher);
    let c = h.client();
    let d = h.dir("delete");
    std::fs::create_dir_all(format!("{d}/t/a/b")).unwrap();
    for i in 0..30 {
        std::fs::write(format!("{d}/t/a/b/f{i}"), b"x").unwrap();
    }
    let args = json!({ "path": format!("{d}/t") }).to_string();
    let job = c
        .job_run(CONSOLE, gen::JOB_OP_DELETE, args.as_bytes())
        .await
        .expect("job.run delete");
    let st = wait_job(&c, job, 20).await;
    assert_eq!(st.state, Some(1), "{st:?}");
    assert!(!std::path::Path::new(&format!("{d}/t")).exists());

    for p in ["/data/ps4upload/ava", "/data/ps4upload", "/data", "/system"] {
        let args = json!({ "path": p }).to_string();
        match c
            .job_run(CONSOLE, gen::JOB_OP_DELETE, args.as_bytes())
            .await
        {
            Err(_) => {}
            Ok(job) => {
                let st = wait_job(&c, job, 20).await;
                assert_eq!(st.state, Some(2), "{p} was deleted: {st:?}");
            }
        }
    }
    assert!(h.helper_root().join("ava/identity").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn copy_and_move_on_the_ps4() {
    let h = helper(Trust::Launcher);
    let c = h.client();
    let d = h.dir("copy");
    std::fs::create_dir_all(format!("{d}/src/sub")).unwrap();
    std::fs::write(format!("{d}/src/sub/f.bin"), data(200_000)).unwrap();
    std::fs::write(format!("{d}/src/g.txt"), b"g").unwrap();
    let job = c
        .job_copy(
            CONSOLE,
            &format!("{d}/src"),
            &format!("{d}/copy"),
            false,
            false,
        )
        .await
        .expect("job.copy");
    assert_eq!(wait_job(&c, job, 30).await.state, Some(1));
    assert_eq!(
        std::fs::read(format!("{d}/copy/sub/f.bin")).unwrap(),
        std::fs::read(format!("{d}/src/sub/f.bin")).unwrap()
    );
    assert!(
        std::path::Path::new(&format!("{d}/src/g.txt")).exists(),
        "a copy keeps the source"
    );

    // Onto an existing folder without overwrite: refused.
    match c
        .job_copy(
            CONSOLE,
            &format!("{d}/src"),
            &format!("{d}/copy"),
            false,
            false,
        )
        .await
    {
        Err(ava1::Ava1Error::Refused { code, .. }) => assert_eq!(code, ava1::gen::ERR_EXISTS),
        Err(e) => panic!("{e}"),
        Ok(job) => assert_eq!(wait_job(&c, job, 30).await.state, Some(2)),
    }

    let job = c
        .job_copy(
            CONSOLE,
            &format!("{d}/src"),
            &format!("{d}/moved"),
            true,
            false,
        )
        .await
        .expect("job.copy move");
    assert_eq!(wait_job(&c, job, 30).await.state, Some(1));
    assert!(std::path::Path::new(&format!("{d}/moved/g.txt")).exists());
    assert!(
        !std::path::Path::new(&format!("{d}/src/g.txt")).exists(),
        "a move takes the source"
    );
}

/// A copy that runs keeps what it reads and the place it writes to: a delete and a rename of either,
/// or of the folder both are in, say busy. Once it is over they go through.
#[tokio::test(flavor = "multi_thread")]
async fn nothing_is_deleted_or_renamed_under_a_copy() {
    let h = helper(Trust::Launcher);
    let c = h.client();
    let d = h.dir("held");
    std::fs::create_dir_all(format!("{d}/in/src")).unwrap();
    // (Empty on this computer's disk, as long as it is only read.)
    let big = std::fs::File::create(format!("{d}/in/src/big.bin")).unwrap();
    big.set_len(1 << 30).unwrap();
    let (src, dest) = (format!("{d}/in/src"), format!("{d}/in/copy"));
    let copy = c
        .job_copy(CONSOLE, &src, &dest, false, false)
        .await
        .expect("job.copy");
    for _ in 0..500 {
        if std::path::Path::new(&dest).exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    for p in [&src, &dest, &format!("{d}/in"), &format!("{src}/big.bin")] {
        let e = c.fs_rename(CONSOLE, p, &format!("{d}/away")).await;
        assert!(
            matches!(&e, Err(ava1::Ava1Error::Refused { code, .. }) if *code == ava1::gen::ERR_BUSY),
            "{p}: {e:?}"
        );
        let args = json!({ "path": p }).to_string();
        let job = c
            .job_run(CONSOLE, gen::JOB_OP_DELETE, args.as_bytes())
            .await
            .unwrap();
        let st = wait_job(&c, job, 20).await;
        assert_eq!(st.code, Some(ava1::gen::ERR_BUSY), "{p}: {st:?}");
    }
    assert_eq!(c.job_status(CONSOLE, copy).await.unwrap().state, Some(0));
    c.job_cancel(CONSOLE, copy).await.unwrap();
    let args = json!({ "path": format!("{d}/in") }).to_string();
    for _ in 0..100 {
        let job = c
            .job_run(CONSOLE, gen::JOB_OP_DELETE, args.as_bytes())
            .await
            .unwrap();
        if wait_job(&c, job, 20).await.state == Some(1) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(!std::path::Path::new(&format!("{d}/in")).exists());
}

/// A copy that does not fit is refused before it writes anything.
#[tokio::test(flavor = "multi_thread")]
async fn a_copy_without_room_is_refused_at_once() {
    let h = helper(Trust::Launcher);
    let c = h.client();
    let d = h.dir("room");
    std::fs::create_dir_all(format!("{d}/src")).unwrap();
    let big = std::fs::File::create(format!("{d}/src/big.bin")).unwrap();
    big.set_len(8 << 40).unwrap(); // 8 TiB, none of it on the disk
    for mv in [false, true] {
        let e = c
            .job_copy(CONSOLE, &format!("{d}/src"), &format!("{d}/to"), mv, false)
            .await;
        assert!(
            matches!(&e, Err(ava1::Ava1Error::Refused { code, .. }) if *code == ava1::gen::ERR_NO_SPACE),
            "{e:?}"
        );
    }
    assert!(!std::path::Path::new(&format!("{d}/to")).exists());
    assert!(std::path::Path::new(&format!("{d}/src/big.bin")).exists());
    // Into a place that is there, room is not the question: AVA1 replaces file by file, takes what an
    // earlier try left away, or says that it is there.
    std::fs::create_dir_all(format!("{d}/to")).unwrap();
    std::fs::write(format!("{d}/to/mine"), b"x").unwrap();
    let e = c
        .job_copy(
            CONSOLE,
            &format!("{d}/src"),
            &format!("{d}/to"),
            false,
            false,
        )
        .await;
    assert!(
        matches!(&e, Err(ava1::Ava1Error::Refused { code, .. }) if *code == ava1::gen::ERR_EXISTS),
        "{e:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn job_list_shows_this_engines_jobs_and_cancel_stops_one() {
    let h = helper(Trust::Launcher);
    let c = h.client();
    let d = h.dir("jobs");
    std::fs::create_dir_all(format!("{d}/many")).unwrap();
    for i in 0..2000 {
        std::fs::write(format!("{d}/many/f{i}"), b"x").unwrap();
    }
    let args = json!({ "path": format!("{d}/many") }).to_string();
    let job = c
        .job_run(CONSOLE, gen::JOB_OP_DELETE, args.as_bytes())
        .await
        .unwrap();
    let listed = c.job_list(CONSOLE).await.expect("job.list");
    assert!(listed.iter().any(|j| j.job_id == job), "{listed:?}");
    // A cancel may come after the delete already finished: either way the job ends.
    let _ = c.job_cancel(CONSOLE, job).await;
    let st = wait_job(&c, job, 20).await;
    assert_ne!(st.state, Some(0), "{st:?}");
    // An unknown job.
    match c.job_status(CONSOLE, [7; 16]).await {
        Err(ava1::Ava1Error::Refused { code, .. }) => assert_eq!(code, ava1::gen::ERR_UNKNOWN_JOB),
        other => panic!("{other:?}"),
    }
    tokio::time::sleep(Duration::from_millis(10)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn transfers_are_logged_in_the_events_file() {
    let h = helper(Trust::Launcher);
    let c = h.client();
    let dest = h.dir("events");
    let src = local_dir("events").join("e.bin");
    std::fs::write(&src, data(1000)).unwrap();
    upload(
        &c,
        CONSOLE,
        id(),
        &src,
        &dest,
        Arc::default(),
        Arc::default(),
        &Tuning::default(),
    )
    .await
    .unwrap();
    let log = ps4upload_ctest::helper_file("ava1_events.log").expect("ava1_events.log");
    let log = String::from_utf8_lossy(&log);
    assert!(log.contains("payload start: data layer up"), "{log}");
}
