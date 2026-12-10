//! The helper's filesystem methods (payload/src/mgmt_fs.c) through the engine's client: list,
//! stat, mkdir, rename, read, write, chmod, free space, and the path rules that guard them (the
//! trust store, folders outside the writable roots, users' saves).
#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;

use ava1::gen::{ENTRY_DIR, ENTRY_FILE, ERR_EXISTS, ERR_PATH, ERR_PROTOCOL};
use ps4upload_ava1::gen;
use ps4upload_ctest::{data, helper, Trust, CONSOLE};

/// The refusal's code and text, or a panic naming what came back.
fn refusal(r: Result<impl std::fmt::Debug, ava1::Ava1Error>) -> (u16, String) {
    match r {
        Err(ava1::Ava1Error::Refused { code, message }) => (code, message),
        other => panic!("expected a refusal, got {other:?}"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn list_shows_files_and_folders_with_sizes() {
    let h = helper(Trust::Launcher);
    let c = h.client();
    let d = h.dir("list");
    std::fs::create_dir(format!("{d}/sub")).unwrap();
    std::fs::write(format!("{d}/a.bin"), data(1234)).unwrap();
    std::fs::write(format!("{d}/b.txt"), b"hi").unwrap();
    let r = c.fs_list(CONSOLE, &d, 0, 0).await.expect("fs.list");
    let mut names: Vec<_> = r
        .entries
        .iter()
        .map(|e| (e.name.clone(), e.kind, e.size))
        .collect();
    names.sort();
    assert_eq!(
        names,
        vec![
            ("a.bin".into(), ENTRY_FILE, 1234),
            ("b.txt".into(), ENTRY_FILE, 2),
            ("sub".into(), ENTRY_DIR, 0)
        ]
    );
    assert_eq!(r.more, 0);
    assert!(r
        .entries
        .iter()
        .all(|e| e.mtime.is_some() && e.mode.is_some()));
}

#[tokio::test(flavor = "multi_thread")]
async fn list_pages_with_offset_and_limit() {
    let h = helper(Trust::Launcher);
    let c = h.client();
    let d = h.dir("pages");
    for i in 0..25 {
        std::fs::write(format!("{d}/f{i:02}"), b"x").unwrap();
    }
    let mut seen = Vec::new();
    let mut offset = 0;
    loop {
        let r = c.fs_list(CONSOLE, &d, offset, 10).await.unwrap();
        assert!(r.entries.len() <= 10);
        offset += r.entries.len() as u32;
        seen.extend(r.entries.into_iter().map(|e| e.name));
        if r.more == 0 {
            break;
        }
    }
    seen.sort();
    seen.dedup();
    assert_eq!(seen.len(), 25);
}

#[tokio::test(flavor = "multi_thread")]
async fn list_of_a_missing_folder_is_an_error() {
    let h = helper(Trust::Launcher);
    let c = h.client();
    let d = h.dir("missing");
    let (_, msg) = refusal(c.fs_list(CONSOLE, &format!("{d}/nope"), 0, 0).await);
    assert!(msg.contains("opendir"), "{msg}");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_trust_store_is_never_listed_read_or_written() {
    let h = helper(Trust::Launcher);
    let c = h.client();
    let store = "/data/ps4upload/ava";
    let (code, msg) = refusal(c.fs_list(CONSOLE, store, 0, 0).await);
    assert_eq!((code, msg.as_str()), (ERR_PATH, "fs_list_dir_path_denied"));
    let (code, _) = refusal(c.fs_stat(CONSOLE, "/data/ps4upload/ava/identity").await);
    assert_eq!(code, ERR_PATH);
    let (code, msg) = refusal(
        c.fs_read_flags(
            CONSOLE,
            "/data/ps4upload/ava/identity",
            0,
            64,
            gen::FSR_UNSAFE,
        )
        .await,
    );
    assert_eq!((code, msg.as_str()), (ERR_PATH, "fs_read_path_not_allowed"));
    // The kernel's own spelling of /data is guarded too.
    let (code, _) = refusal(c.fs_list(CONSOLE, "/user/data/ps4upload/ava", 0, 0).await);
    assert_eq!(code, ERR_PATH);
    let (code, _) = refusal(c.fs_mkdir(CONSOLE, "/data/ps4upload/ava/x").await);
    assert_eq!(code, ERR_PATH);
    let (code, _) = refusal(
        c.fs_write(CONSOLE, "/data/ps4upload/ava/peers", b"evil", false)
            .await,
    );
    assert_eq!(code, ERR_PATH);
    // A folder above the store cannot be moved away with it.
    let (code, _) = refusal(
        c.fs_rename(CONSOLE, "/data/ps4upload", "/data/elsewhere")
            .await,
    );
    assert_eq!(code, ERR_PATH);
}

#[tokio::test(flavor = "multi_thread")]
async fn paths_with_dot_dot_are_refused() {
    let h = helper(Trust::Launcher);
    let c = h.client();
    let d = h.dir("dots");
    let (code, _) = refusal(c.fs_list(CONSOLE, &format!("{d}/../.."), 0, 0).await);
    assert_eq!(code, ERR_PATH);
    let (code, _) = refusal(c.fs_mkdir(CONSOLE, &format!("{d}/../../escape")).await);
    assert_eq!(code, ERR_PATH);
    let (code, _) = refusal(c.fs_list(CONSOLE, "relative/path", 0, 0).await);
    assert_eq!(code, ERR_PATH);
}

#[tokio::test(flavor = "multi_thread")]
async fn writes_outside_the_writable_roots_are_refused() {
    let h = helper(Trust::Launcher);
    let c = h.client();
    for p in [
        "/system/x",
        "/etc/ps4upload-test",
        "/mnt/sandbox/x",
        "/data",
    ] {
        let (code, _) = refusal(c.fs_mkdir(CONSOLE, p).await);
        assert_eq!(code, ERR_PATH, "{p}");
    }
    let (code, _) = refusal(c.fs_write(CONSOLE, "/system/x.txt", b"x", true).await);
    assert_eq!(code, ERR_PATH);
    let (code, _) = refusal(c.fs_chmod(CONSOLE, "/system/common", 0o777).await);
    assert_eq!(code, ERR_PATH);
}

#[tokio::test(flavor = "multi_thread")]
async fn users_saves_are_never_changed_from_files() {
    let h = helper(Trust::Launcher);
    let c = h.client();
    let p = "/user/home/10000001/savedata/CUSA00001/sdimg_SAVEDATA00";
    let (code, _) = refusal(c.fs_mkdir(CONSOLE, p).await);
    assert_eq!(code, ERR_PATH);
    let (code, _) = refusal(c.fs_rename(CONSOLE, p, "/data/x").await);
    assert_eq!(code, ERR_PATH);
    let (code, _) = refusal(c.fs_chmod(CONSOLE, p, 0o777).await);
    assert_eq!(code, ERR_PATH);
}

#[tokio::test(flavor = "multi_thread")]
async fn mkdir_makes_the_missing_parents() {
    let h = helper(Trust::Launcher);
    let c = h.client();
    let d = h.dir("mkdir");
    let deep = format!("{d}/a/b/c");
    c.fs_mkdir(CONSOLE, &deep).await.expect("fs.mkdir");
    assert!(std::path::Path::new(&deep).is_dir());
    // Again: an existing folder is fine.
    c.fs_mkdir(CONSOLE, &deep).await.expect("fs.mkdir again");
    let st = c.fs_stat(CONSOLE, &deep).await.unwrap();
    assert_eq!(st.kind, ENTRY_DIR);
}

#[tokio::test(flavor = "multi_thread")]
async fn stat_reports_a_files_size_and_mode() {
    let h = helper(Trust::Launcher);
    let c = h.client();
    let d = h.dir("stat");
    let f = format!("{d}/f.bin");
    std::fs::write(&f, data(4321)).unwrap();
    std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o640)).unwrap();
    let st = c.fs_stat(CONSOLE, &f).await.unwrap();
    assert_eq!(st.kind, ENTRY_FILE);
    assert_eq!(st.size, 4321);
    assert_eq!(st.mode, 0o640);
    assert!(st.mtime > 0);
    let (_, msg) = refusal(c.fs_stat(CONSOLE, &format!("{d}/none")).await);
    assert!(msg.starts_with("fs_stat_failed"), "{msg}");
}

#[tokio::test(flavor = "multi_thread")]
async fn rename_moves_on_one_drive_and_refuses_to_overwrite() {
    let h = helper(Trust::Launcher);
    let c = h.client();
    let d = h.dir("rename");
    std::fs::write(format!("{d}/a"), b"A").unwrap();
    std::fs::write(format!("{d}/b"), b"B").unwrap();
    c.fs_rename(CONSOLE, &format!("{d}/a"), &format!("{d}/c"))
        .await
        .expect("fs.rename");
    assert_eq!(std::fs::read(format!("{d}/c")).unwrap(), b"A");
    let (code, msg) = refusal(
        c.fs_rename(CONSOLE, &format!("{d}/c"), &format!("{d}/b"))
            .await,
    );
    assert_eq!((code, msg.as_str()), (ERR_EXISTS, "fs_move_exists"));
    let (code, msg) = refusal(
        c.fs_rename(CONSOLE, &format!("{d}/c"), &format!("{d}/c"))
            .await,
    );
    assert_eq!((code, msg.as_str()), (ERR_PATH, "fs_move_same_path"));
    let (_, msg) = refusal(
        c.fs_rename(CONSOLE, &format!("{d}/c"), &format!("{d}/no/such/dir/x"))
            .await,
    );
    assert!(msg.starts_with("fs_move_dest_dir"), "{msg}");
    // A folder with its contents.
    std::fs::create_dir_all(format!("{d}/tree/sub")).unwrap();
    std::fs::write(format!("{d}/tree/sub/f"), b"f").unwrap();
    c.fs_rename(CONSOLE, &format!("{d}/tree"), &format!("{d}/moved"))
        .await
        .unwrap();
    assert_eq!(std::fs::read(format!("{d}/moved/sub/f")).unwrap(), b"f");
}

#[tokio::test(flavor = "multi_thread")]
async fn read_returns_a_range_and_marks_the_end() {
    let h = helper(Trust::Launcher);
    let c = h.client();
    let d = h.dir("read");
    let body = data(300_000);
    let f = format!("{d}/big.bin");
    std::fs::write(&f, &body).unwrap();
    let r = c
        .fs_read(CONSOLE, &f, 0, 100)
        .await
        .expect("fs.read in a writable root");
    assert_eq!(r.data, &body[..100]);
    // Outside the writable roots only with FSR_UNSAFE.
    let (code, _) = refusal(c.fs_read(CONSOLE, "/etc/hosts", 0, 100).await);
    assert_eq!(code, ERR_PATH);
    assert!(c
        .fs_read_flags(CONSOLE, "/etc/hosts", 0, 100, gen::FSR_UNSAFE)
        .await
        .is_ok());
    let r = c
        .fs_read_flags(CONSOLE, &f, 1000, 5000, gen::FSR_UNSAFE)
        .await
        .unwrap();
    assert_eq!(r.data, &body[1000..6000]);
    assert_eq!(r.eof, 0);
    // More than the limit: capped, never more than FS_READ_MAX.
    let r = c
        .fs_read_flags(CONSOLE, &f, 0, u32::MAX, gen::FSR_UNSAFE)
        .await
        .unwrap();
    assert!(r.data.len() as u32 <= gen::FS_READ_MAX);
    assert_eq!(r.data, &body[..r.data.len()]);
    // The tail.
    let r = c
        .fs_read_flags(CONSOLE, &f, 299_990, 100, gen::FSR_UNSAFE)
        .await
        .unwrap();
    assert_eq!(r.data, &body[299_990..]);
    assert_eq!(r.eof, 1);
    // Past the end: empty, at the end.
    let r = c
        .fs_read_flags(CONSOLE, &f, 1_000_000, 100, gen::FSR_UNSAFE)
        .await
        .unwrap();
    assert!(r.data.is_empty());
    assert_eq!(r.eof, 1);
    // A folder is not a file.
    let (_, msg) = refusal(c.fs_read_flags(CONSOLE, &d, 0, 10, gen::FSR_UNSAFE).await);
    assert_eq!(msg, "fs_read_not_regular_file");
}

#[tokio::test(flavor = "multi_thread")]
async fn write_creates_replaces_and_respects_create_only() {
    let h = helper(Trust::Launcher);
    let c = h.client();
    let d = h.dir("write");
    let f = format!("{d}/settings.json");
    c.fs_write(CONSOLE, &f, b"{\"a\":1}", true)
        .await
        .expect("create");
    assert_eq!(std::fs::read(&f).unwrap(), b"{\"a\":1}");
    let (code, _) = refusal(c.fs_write(CONSOLE, &f, b"again", true).await);
    assert_eq!(code, ERR_EXISTS, "create-only over an existing file");
    c.fs_write(CONSOLE, &f, b"{\"a\":2}", false)
        .await
        .expect("overwrite");
    assert_eq!(std::fs::read(&f).unwrap(), b"{\"a\":2}");
    // No temporary file left behind.
    let left: Vec<_> = std::fs::read_dir(&d)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    assert_eq!(left, vec!["settings.json".to_string()], "{left:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn write_in_many_chunks_lands_whole() {
    let h = helper(Trust::Launcher);
    let c = h.client();
    let d = h.dir("chunks");
    let f = format!("{d}/big.bin");
    let body = data(gen::FSW_CHUNK_MAX as usize * 3 + 777);
    c.fs_write(CONSOLE, &f, &body, true)
        .await
        .expect("chunked write");
    assert_eq!(std::fs::read(&f).unwrap(), body);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_malformed_body_is_a_protocol_error() {
    let h = helper(Trust::Launcher);
    let c = h.client();
    for m in [
        gen::METHOD_FS_LIST,
        gen::METHOD_FS_STAT,
        gen::METHOD_FS_MKDIR,
        gen::METHOD_FS_RENAME,
        gen::METHOD_FS_READ,
        gen::METHOD_FS_WRITE,
        gen::METHOD_FS_CHMOD,
        gen::METHOD_FS_FREESPACE,
    ] {
        let r = c
            .call(
                CONSOLE,
                m,
                &[0xff, 0xff, 0xff],
                std::time::Duration::from_secs(10),
            )
            .await;
        let (code, _) = refusal(r);
        assert!(
            code == ERR_PROTOCOL || code == ERR_PATH,
            "method {m}: {code}"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn chmod_sets_the_permission_bits() {
    let h = helper(Trust::Launcher);
    let c = h.client();
    let d = h.dir("chmod");
    let f = format!("{d}/run.sh");
    std::fs::write(&f, b"#!/bin/sh\n").unwrap();
    c.fs_chmod(CONSOLE, &f, 0o755).await.expect("fs.chmod");
    let mode = std::fs::metadata(&f).unwrap().permissions().mode() & 0o7777;
    assert_eq!(mode, 0o755);
    c.fs_chmod(CONSOLE, &f, 0o600).await.unwrap();
    let mode = std::fs::metadata(&f).unwrap().permissions().mode() & 0o7777;
    assert_eq!(mode, 0o600);
}

#[tokio::test(flavor = "multi_thread")]
async fn freespace_answers_the_drive_of_a_path() {
    let h = helper(Trust::Launcher);
    let c = h.client();
    let d = h.dir("free");
    let f = c.fs_freespace(CONSOLE, &d).await.expect("fs.freespace");
    assert!(f.total > 0);
    assert!(f.free <= f.total);
    assert!(f.usable <= f.total);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_link_cannot_take_a_write_outside_the_roots() {
    let h = helper(Trust::Launcher);
    let c = h.client();
    let d = h.dir("links");
    let outside = h.base.join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    std::os::unix::fs::symlink(&outside, format!("{d}/out")).unwrap();
    let (code, _) = refusal(c.fs_mkdir(CONSOLE, &format!("{d}/out/x")).await);
    assert_eq!(code, ERR_PATH);
    let (code, _) = refusal(c.fs_write(CONSOLE, &format!("{d}/out/f"), b"x", true).await);
    assert_eq!(code, ERR_PATH);
    assert!(!outside.join("x").exists() && !outside.join("f").exists());
}
