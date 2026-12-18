//! Making PS4 packages: small made-up game and update folders, built in the test; no game's data.

use ps4upload_fpkg::ps4_pkg_write::{param_sfo, SfoField};

use super::*;

const CONTENT_ID: &str = "UP9999-TEST00042_00-PS4UPLOADTESTGAM";

/// A game (`gd`) or update (`gp`) folder: param.sfo, an icon and a few files.
pub(super) fn game_folder(
    dir: &std::path::Path,
    category: &str,
    app_ver: &str,
    files: &[(&str, Vec<u8>)],
) {
    let sfo = param_sfo(&[
        ("APP_TYPE", SfoField::Number(1)),
        ("APP_VER", SfoField::Text(app_ver, 8)),
        ("ATTRIBUTE", SfoField::Number(0)),
        ("CATEGORY", SfoField::Text(category, 4)),
        ("CONTENT_ID", SfoField::Text(CONTENT_ID, 48)),
        ("DOWNLOAD_DATA_SIZE", SfoField::Number(0)),
        ("SYSTEM_VER", SfoField::Number(0x0505_0000)),
        ("TITLE", SfoField::Text("Package Test", 128)),
        ("TITLE_ID", SfoField::Text("TEST00042", 12)),
        ("VERSION", SfoField::Text("01.00", 8)),
    ])
    .unwrap();
    std::fs::create_dir_all(dir.join("sce_sys")).unwrap();
    std::fs::write(dir.join("sce_sys/param.sfo"), sfo).unwrap();
    std::fs::write(dir.join("sce_sys/icon0.png"), b"\x89PNG\r\n\x1a\nicon").unwrap();
    for (name, bytes) in files {
        let p = dir.join(name);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, bytes).unwrap();
    }
}

async fn wait_build(a: SocketAddr, id: &str) -> serde_json::Value {
    for _ in 0..1200 {
        let (code, v) = req(a, "GET", &format!("/api/fpkg/builds/{id}"), b"").await;
        assert_eq!(code, 200, "{v}");
        if v["state"] != "running" {
            return v;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("build {id} never ended");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_game_and_its_update_become_one_package() {
    let dir = TempDir::new("fpkg");
    let (game, update, out) = (dir.0.join("game"), dir.0.join("update"), dir.0.join("out"));
    game_folder(
        &game,
        "gd",
        "01.00",
        &[
            ("eboot.bin", data(200_000)),
            ("data/level1.bin", data(70_000)),
            ("data/level2.bin", b"old level 2".to_vec()),
        ],
    );
    game_folder(
        &update,
        "gp",
        "01.05",
        &[
            ("data/level2.bin", b"new level 2".to_vec()),
            ("data/level3.bin", b"added by the update".to_vec()),
        ],
    );
    let a = start(state(None)).await;
    let src = |p: &std::path::Path| p.to_string_lossy().into_owned();

    // The game alone: it can be made into a package, next to itself by default.
    let (code, v) = req(
        a,
        "POST",
        "/api/fpkg/inspect",
        &body(json!({ "source": src(&game) })),
    )
    .await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(
        (v["kind"].as_str(), v["can_build"].as_bool()),
        (Some("game"), Some(true)),
        "{v}"
    );
    assert_eq!(v["title_id"], "TEST00042");
    assert_eq!(v["files"], 5);
    assert_eq!(v["output_dir"], src(&dir.0));
    assert_eq!(v["name"], format!("{CONTENT_ID}-A0100-V0100"));
    assert!(
        v["estimate"].as_u64().unwrap() > v["bytes"].as_u64().unwrap(),
        "{v}"
    );

    // The update alone is no game: it says to choose its game.
    let (code, v) = req(
        a,
        "POST",
        "/api/fpkg/inspect",
        &body(json!({ "source": src(&update) })),
    )
    .await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(
        (v["kind"].as_str(), v["can_build"].as_bool()),
        (Some("patch"), Some(false)),
        "{v}"
    );
    assert_eq!(v["why_code"], "needs_game");
    let (code, v) = req(
        a,
        "POST",
        "/api/fpkg/build",
        &body(json!({ "source": src(&update), "output_dir": src(&out) })),
    )
    .await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (400, Some("needs_game")),
        "{v}"
    );
    assert!(!out.exists(), "a refused build wrote nothing");

    // Together: the game at the update's version.
    let pair = json!({ "source": src(&game), "update": src(&update), "output_dir": src(&out) });
    let (code, v) = req(a, "POST", "/api/fpkg/inspect", &body(pair.clone())).await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["merge"]["update_version"], "01.05", "{v}");
    assert_eq!(
        (
            v["merge"]["replaced"].as_u64(),
            v["merge"]["added"].as_u64()
        ),
        (Some(3), Some(1)),
        "{v}"
    );
    assert_eq!(v["version"], "01.05");
    assert_eq!(v["room"], true);
    let (code, v) = req(a, "POST", "/api/fpkg/build", &body(pair.clone())).await;
    assert_eq!(code, 202, "{v}");
    let id = v["id"].as_str().unwrap().to_string();
    let done = wait_build(a, &id).await;
    assert_eq!(done["state"], "done", "{done}");
    assert_eq!(done["progress"], 1.0);
    let output = std::path::PathBuf::from(done["output"].as_str().unwrap());
    assert_eq!(output, out.join(format!("{CONTENT_ID}-A0105-V0100.pkg")));
    assert_eq!(
        std::fs::metadata(&output).unwrap().len(),
        done["size"].as_u64().unwrap()
    );
    assert!(!out
        .join(format!("{CONTENT_ID}-A0105-V0100.pkg.partial"))
        .exists());

    // The library reads it as a game at 01.05, and the package's files are the merged ones.
    let p = library::read_package(&output).unwrap();
    assert_eq!(
        (p.kind.as_str(), p.version.as_str(), p.title_id.as_str()),
        ("game", "01.05", "TEST00042")
    );
    let mut tree = ps4upload_fpkg::source::open(&output).unwrap();
    assert_eq!(tree.read("data/level2.bin").unwrap(), b"new level 2");
    assert_eq!(
        tree.read("data/level3.bin").unwrap(),
        b"added by the update"
    );
    assert_eq!(tree.read("data/level1.bin").unwrap(), data(70_000));

    // What is inside it, and one of its files.
    let (code, v) = req(
        a,
        "POST",
        "/api/fpkg/files",
        &body(json!({ "source": src(&output) })),
    )
    .await;
    assert_eq!(code, 200, "{v}");
    assert!(
        v["files"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["path"] == "data/level2.bin" && f["size"] == 11),
        "{v}"
    );
    let at = format!("/api/fpkg/file?source={}&path=", src(&output));
    let (code, head, bytes) = raw(a, "GET", &format!("{at}data/level2.bin"), b"").await;
    assert_eq!((code, bytes), (200, b"new level 2".to_vec()));
    assert!(head.contains("level2.bin"), "{head}");
    let (code, v) = req(a, "GET", &format!("{at}../level2.bin"), b"").await;
    assert_eq!((code, v["reason"].as_str()), (404, Some("not_found")));

    // The package as a game folder again: its files, and no second one over it.
    let as_folder = json!({ "source": src(&output), "output_dir": src(&out), "make": "folder" });
    let (code, v) = req(a, "POST", "/api/fpkg/build", &body(as_folder.clone())).await;
    assert_eq!(code, 202, "{v}");
    assert_eq!(v["make"], "folder");
    let made = wait_build(a, v["id"].as_str().unwrap()).await;
    assert_eq!(made["state"], "done", "{made}");
    let folder = out.join("TEST00042-app");
    assert_eq!(made["output"], src(&folder));
    assert_eq!(
        std::fs::read(folder.join("data/level2.bin")).unwrap(),
        b"new level 2"
    );
    assert!(!out.join("TEST00042-app.partial").exists());
    let (code, v) = req(a, "POST", "/api/fpkg/build", &body(as_folder)).await;
    assert_eq!((code, v["reason"].as_str()), (409, Some("exists")), "{v}");
    // A folder is one already.
    let (code, _) = req(
        a,
        "POST",
        "/api/fpkg/build",
        &body(json!({ "source": src(&game), "output_dir": src(&out), "make": "folder" })),
    )
    .await;
    assert_eq!(code, 400);

    // Made again: the package there is never replaced, unless a second name is asked for.
    let (code, v) = req(a, "POST", "/api/fpkg/build", &body(pair.clone())).await;
    assert_eq!((code, v["reason"].as_str()), (409, Some("exists")), "{v}");
    let mut both = pair.clone();
    both["keep_both"] = true.into();
    both["gentle"] = true.into();
    let (code, v) = req(a, "POST", "/api/fpkg/build", &body(both)).await;
    assert_eq!(code, 202, "{v}");
    let again = wait_build(a, v["id"].as_str().unwrap()).await;
    assert_eq!(again["state"], "done", "{again}");
    assert!(
        again["output"]
            .as_str()
            .unwrap()
            .ends_with("-V0100 (2).pkg"),
        "{again}"
    );

    let (code, v) = req(a, "GET", "/api/fpkg/builds", b"").await;
    assert_eq!(code, 200);
    assert_eq!(v["builds"].as_array().unwrap().len(), 3, "{v}");
    let (code, v) = req(a, "GET", "/api/fpkg/builds/nope", b"").await;
    assert_eq!((code, v["reason"].as_str()), (404, Some("not_found")));
}

#[tokio::test(flavor = "multi_thread")]
async fn sources_that_are_not_games_are_refused_in_words() {
    let dir = TempDir::new("fpkg-bad");
    let a = start(state(None)).await;
    let path = |p: &std::path::Path| p.to_string_lossy().into_owned();
    for (source, code, reason) in [
        (String::new(), 400, "bad_request"),
        ("relative/game".to_string(), 400, "bad_request"),
        (path(&dir.0.join("missing")), 404, "not_found"),
        (path(&dir.0), 400, "not_a_game"),
        (
            dir.file("x.pkg", b"not a package at all"),
            400,
            "not_a_package",
        ),
        (dir.file("x.txt", b"text"), 400, "bad_request"),
    ] {
        let (c, v) = req(
            a,
            "POST",
            "/api/fpkg/inspect",
            &body(json!({ "source": source })),
        )
        .await;
        assert_eq!(
            (c, v["reason"].as_str()),
            (code, Some(reason)),
            "{source}: {v}"
        );
    }
    // An update to merge that is a game is not an update.
    let (game, other) = (dir.0.join("g"), dir.0.join("h"));
    game_folder(&game, "gd", "01.00", &[("eboot.bin", data(10))]);
    game_folder(&other, "gd", "01.00", &[("eboot.bin", data(10))]);
    let (c, v) = req(
        a,
        "POST",
        "/api/fpkg/inspect",
        &body(json!({ "source": path(&game), "update": path(&other) })),
    )
    .await;
    assert_eq!(
        (c, v["reason"].as_str()),
        (400, Some("not_an_update")),
        "{v}"
    );
    // A name that is a path.
    let (c, v) = req(
        a,
        "POST",
        "/api/fpkg/build",
        &body(json!({ "source": path(&game), "name": "../escape" })),
    )
    .await;
    assert_eq!((c, v["reason"].as_str()), (400, Some("bad_request")), "{v}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stopped_build_leaves_nothing_behind() {
    let dir = TempDir::new("fpkg-stop");
    let game = dir.0.join("game");
    // Big enough that the build is still writing when it is stopped.
    game_folder(&game, "gd", "01.00", &[("eboot.bin", data(64 << 20))]);
    let a = start(state(None)).await;
    let (code, v) = req(
        a,
        "POST",
        "/api/fpkg/build",
        &body(json!({ "source": game.to_string_lossy(), "gentle": true })),
    )
    .await;
    assert_eq!(code, 202, "{v}");
    let id = v["id"].as_str().unwrap().to_string();
    // One build at a time.
    let (code, busy) = req(
        a,
        "POST",
        "/api/fpkg/build",
        &body(json!({ "source": game.to_string_lossy(), "keep_both": true })),
    )
    .await;
    if code == 409 {
        assert_eq!(
            (busy["reason"].as_str(), busy["id"].as_str()),
            (Some("busy"), Some(id.as_str()))
        );
    }
    let (code, _) = req(a, "POST", &format!("/api/fpkg/builds/{id}/cancel"), b"").await;
    assert_eq!(code, 200);
    let end = wait_build(a, &id).await;
    // A fast machine may have finished first; otherwise it stopped and cleaned up.
    if end["state"] == "cancelled" {
        let left: Vec<_> = std::fs::read_dir(&dir.0)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".pkg") || n.ends_with(".partial"))
            .collect();
        // Stopped while it was read back: the whole package is kept, to be checked later.
        match end["unchecked"]["path"].as_str() {
            Some(kept) => assert_eq!(
                left,
                [std::path::Path::new(kept)
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .into_owned()]
            ),
            None => assert!(left.is_empty(), "{left:?}"),
        }
    } else {
        assert_eq!(end["state"], "done", "{end}");
    }
}

/// An update's encrypted trophy file keeps the game's, and an unreadable one is warned about.
#[tokio::test(flavor = "multi_thread")]
async fn trophy_files_are_checked_before_the_build() {
    let dir = TempDir::new("fpkg-trophy");
    let (game, update) = (dir.0.join("game"), dir.0.join("update"));
    let good = [0xDC, 0xA2, 0x4D, 0x00, 1, 2, 3, 4].to_vec();
    let sealed = [0x9E, 0x11, 0x42, 0x07, 5, 6, 7, 8].to_vec();
    let trp = "sce_sys/trophy/trophy00.trp";
    game_folder(
        &game,
        "gd",
        "01.00",
        &[("eboot.bin", data(2_000)), (trp, good.clone())],
    );
    game_folder(&update, "gp", "01.05", &[(trp, sealed)]);
    let a = start(state(None)).await;
    let src = |p: &std::path::Path| p.to_string_lossy().into_owned();
    let pair = json!({ "source": src(&game), "update": src(&update) });
    let (code, v) = req(a, "POST", "/api/fpkg/inspect", &body(pair)).await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["merge"]["kept_game_trophies"], json!([trp]), "{v}");
    assert_eq!(v["trophy_warnings"], json!([]), "{v}");
    // The game alone with an encrypted trophy file: a warning names it.
    std::fs::write(game.join(trp), [0x9E, 0x11, 0x42, 0x07]).unwrap();
    let (code, v) = req(
        a,
        "POST",
        "/api/fpkg/inspect",
        &body(json!({ "source": src(&game) })),
    )
    .await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(
        v["trophy_warnings"],
        json!([{ "kind": "unreadable", "path": trp }]),
        "{v}"
    );
    assert_eq!(v["can_build"], true, "{v}");
}

#[tokio::test(flavor = "multi_thread")]
async fn languages_are_found_and_left_out() {
    let dir = TempDir::new("fpkg-langs");
    let (game, out) = (dir.0.join("game"), dir.0.join("out"));
    game_folder(
        &game,
        "gd",
        "01.00",
        &[
            ("eboot.bin", data(20_000)),
            ("Localization/fr-FR/text.bin", data(3_000)),
            ("Localization/de-DE/text.bin", data(5_000)),
            ("sound/vo_fr/line1.wem", data(1_000)),
            ("data/level1.bin", data(10_000)),
        ],
    );
    let a = start(state(None)).await;
    let src = game.to_string_lossy().into_owned();
    let (code, v) = req(
        a,
        "POST",
        "/api/fpkg/languages",
        &body(json!({ "source": src })),
    )
    .await;
    assert_eq!(code, 200, "{v}");
    let langs = v["languages"].as_array().unwrap();
    assert_eq!(langs.len(), 2, "{v}");
    assert_eq!(
        (langs[0]["code"].as_str(), langs[0]["bytes"].as_u64()),
        (Some("de"), Some(5_000))
    );
    assert_eq!(
        (langs[1]["code"].as_str(), langs[1]["files"].as_u64()),
        (Some("fr"), Some(2))
    );

    // Left out: the check says how much, the package holds the rest.
    let ask = json!({ "source": src, "output_dir": out.to_string_lossy(), "leave_out_languages": ["fr"] });
    let (code, v) = req(a, "POST", "/api/fpkg/inspect", &body(ask.clone())).await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(
        (v["left_out_files"].as_u64(), v["left_out_bytes"].as_u64()),
        (Some(2), Some(4_000)),
        "{v}"
    );
    let (code, v) = req(a, "POST", "/api/fpkg/build", &body(ask)).await;
    assert_eq!(code, 202, "{v}");
    let end = wait_build(a, v["id"].as_str().unwrap()).await;
    assert_eq!(end["state"], "done", "{end}");
    let (code, v) = req(
        a,
        "POST",
        "/api/fpkg/files",
        &body(json!({ "source": end["output"] })),
    )
    .await;
    assert_eq!(code, 200, "{v}");
    let paths: Vec<&str> = v["files"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|f| f["path"].as_str())
        .collect();
    assert!(paths.contains(&"Localization/de-DE/text.bin"), "{paths:?}");
    assert!(!paths.iter().any(|p| p.contains("fr")), "{paths:?}");

    // A code no language has is refused before anything is written.
    let (code, v) = req(
        a,
        "POST",
        "/api/fpkg/inspect",
        &body(json!({ "source": src, "leave_out_languages": ["klingon"] })),
    )
    .await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (400, Some("bad_request")),
        "{v}"
    );
}

/// A package written in full whose check never ran, as a build stopped during Verify leaves it.
fn unchecked_package(
    game: &std::path::Path,
    out: &std::path::Path,
    name: &str,
) -> std::path::PathBuf {
    use ps4upload_fpkg::ps4_pkg_write as ps4w;
    std::fs::create_dir_all(out).unwrap();
    let partial = out.join(format!("{name}.pkg.partial"));
    let mut tree = ps4upload_fpkg::source::open(game).unwrap();
    let mut file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .open(&partial)
        .unwrap();
    let written = ps4w::write(
        tree.as_mut(),
        &mut file,
        &ps4w::Options::default(),
        &mut |_, _, _| {},
        &std::sync::atomic::AtomicBool::new(false),
    )
    .unwrap();
    crate::fpkg::keep_unchecked(
        &partial,
        &crate::fpkg::Unchecked {
            list: written.read_back_list(),
            output: out.join(format!("{name}.pkg")),
            target: None,
            fingerprint: None,
            title: Some("Package Test".into()),
            version: Some("01.00".into()),
        },
    )
    .unwrap();
    partial
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unchecked_package_is_checked_and_named_or_deleted() {
    let dir = TempDir::new("fpkg-unchecked");
    let (game, out) = (dir.0.join("game"), dir.0.join("out"));
    game_folder(&game, "gd", "01.00", &[("eboot.bin", data(300_000))]);
    let name = format!("{CONTENT_ID}-A0100-V0100");
    let partial = unchecked_package(&game, &out, &name);
    let a = start(state(None)).await;
    let path = |p: &std::path::Path| p.to_string_lossy().into_owned();

    let (code, v) = req(
        a,
        "GET",
        &format!("/api/fpkg/unchecked?dir={}", urlencoding(&path(&out))),
        b"",
    )
    .await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["packages"][0]["path"], path(&partial), "{v}");
    assert_eq!(v["packages"][0]["title"], "Package Test");

    // A build of the same name waits for it to be checked or deleted.
    let ask = json!({ "source": path(&game), "output_dir": path(&out) });
    let (code, v) = req(a, "POST", "/api/fpkg/inspect", &body(ask.clone())).await;
    assert_eq!((code, v["unchecked"].as_bool()), (200, Some(true)), "{v}");
    let (code, v) = req(a, "POST", "/api/fpkg/build", &body(ask)).await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (409, Some("unchecked")),
        "{v}"
    );

    // Cut short: the check fails and the package stays as it was.
    let good = std::fs::read(&partial).unwrap();
    std::fs::write(&partial, &good[..good.len() / 2]).unwrap();
    let (code, v) = req(
        a,
        "POST",
        "/api/fpkg/unchecked/finish",
        &body(json!({ "path": path(&partial) })),
    )
    .await;
    assert_eq!(code, 202, "{v}");
    let end = wait_build(a, v["id"].as_str().unwrap()).await;
    assert_eq!(end["state"], "failed", "{end}");
    assert!(partial.exists() && !out.join(format!("{name}.pkg")).exists());

    // Whole: it is checked and gets its name.
    std::fs::write(&partial, &good).unwrap();
    let (code, v) = req(
        a,
        "POST",
        "/api/fpkg/unchecked/finish",
        &body(json!({ "path": path(&partial) })),
    )
    .await;
    assert_eq!(code, 202, "{v}");
    let end = wait_build(a, v["id"].as_str().unwrap()).await;
    assert_eq!(end["state"], "done", "{end}");
    assert!(out.join(format!("{name}.pkg")).is_file());
    assert!(!partial.exists());
    assert!(!crate::fpkg::check_path(&partial).exists());

    // Another, deleted: only such a package can be.
    let partial = unchecked_package(&game, &out, "second");
    let (code, v) = req(
        a,
        "POST",
        "/api/fpkg/unchecked/delete",
        &body(json!({ "path": path(&out.join(format!("{name}.pkg"))) })),
    )
    .await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (404, Some("not_found")),
        "{v}"
    );
    let (code, v) = req(
        a,
        "POST",
        "/api/fpkg/unchecked/delete",
        &body(json!({ "path": path(&partial) })),
    )
    .await;
    assert_eq!(code, 200, "{v}");
    assert!(!partial.exists() && !crate::fpkg::check_path(&partial).exists());
    assert!(
        out.join(format!("{name}.pkg")).is_file(),
        "the named package stays"
    );
}

/// What a work folder holds for builds, apart from empty per-output folders.
fn left_in_work(work: &std::path::Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![work.join(crate::work_dir::SUBDIR)];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            if e.path().is_dir() && d == work.join(crate::work_dir::SUBDIR) {
                stack.push(e.path());
            } else {
                out.push(e.file_name().to_string_lossy().into_owned());
            }
        }
    }
    out
}

#[tokio::test(flavor = "multi_thread")]
async fn a_build_in_a_work_folder_leaves_only_its_result_in_the_output_folder() {
    let dir = TempDir::new("fpkg-work");
    let (game, out, work) = (dir.0.join("game"), dir.0.join("out"), dir.0.join("work"));
    game_folder(&game, "gd", "01.00", &[("eboot.bin", data(150_000))]);
    let a = start(state(None)).await;
    let path = |p: &std::path::Path| p.to_string_lossy().into_owned();
    let ask = json!({ "source": path(&game), "output_dir": path(&out), "work_dir": path(&work) });

    // The check says where it works and how much room there is.
    let (code, v) = req(a, "POST", "/api/fpkg/inspect", &body(ask.clone())).await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["work_dir"], path(&work), "{v}");
    assert_eq!(v["room"], true, "{v}");

    // A package: made there, then only the result goes to the output folder.
    let (code, v) = req(a, "POST", "/api/fpkg/build", &body(ask.clone())).await;
    assert_eq!(code, 202, "{v}");
    let done = wait_build(a, v["id"].as_str().unwrap()).await;
    assert_eq!(
        (done["state"].as_str(), done["moves"].as_bool()),
        (Some("done"), Some(false)),
        "{done}"
    );
    let pkg = out.join(format!("{CONTENT_ID}-A0100-V0100.pkg"));
    assert_eq!(done["output"], path(&pkg));
    assert!(library::read_package(&pkg).is_ok());
    let names: Vec<String> = std::fs::read_dir(&out)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        names,
        [format!("{CONTENT_ID}-A0100-V0100.pkg")],
        "only the result"
    );
    assert!(left_in_work(&work).is_empty(), "{:?}", left_in_work(&work));

    // A game folder of it the same way.
    let as_folder = json!({ "source": path(&pkg), "output_dir": path(&out), "work_dir": path(&work), "make": "folder" });
    let (code, v) = req(a, "POST", "/api/fpkg/build", &body(as_folder)).await;
    assert_eq!(code, 202, "{v}");
    let done = wait_build(a, v["id"].as_str().unwrap()).await;
    assert_eq!(done["state"], "done", "{done}");
    assert_eq!(
        std::fs::read(out.join("TEST00042-app/eboot.bin")).unwrap(),
        data(150_000)
    );
    assert!(left_in_work(&work).is_empty(), "{:?}", left_in_work(&work));

    // A work folder inside the game is refused before anything is written.
    let inside = json!({ "source": path(&game), "output_dir": path(&dir.0.join("other")), "work_dir": path(&game.join("work")) });
    let (code, v) = req(a, "POST", "/api/fpkg/build", &body(inside)).await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (400, Some("bad_request")),
        "{v}"
    );
    assert!(!game.join("work").exists());
    // And one that is not a full path.
    let relative = json!({ "source": path(&game), "work_dir": "work" });
    let (code, v) = req(a, "POST", "/api/fpkg/inspect", &body(relative)).await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (400, Some("bad_request")),
        "{v}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_result_whose_move_failed_is_only_moved_by_the_same_request() {
    let dir = TempDir::new("fpkg-kept");
    let (game, out, work) = (dir.0.join("game"), dir.0.join("out"), dir.0.join("work"));
    game_folder(&game, "gd", "01.00", &[("eboot.bin", data(90_000))]);
    let a = start(state(None)).await;
    let path = |p: &std::path::Path| p.to_string_lossy().into_owned();
    let ask = json!({ "source": path(&game), "output_dir": path(&out), "work_dir": path(&work) });
    let name = format!("{CONTENT_ID}-A0100-V0100.pkg");

    // As a failed move leaves it: the checked result in the work folder, with its request's note.
    let (code, v) = req(
        a,
        "POST",
        "/api/fpkg/build",
        &body(json!({ "source": path(&game), "output_dir": path(&dir.0.join("first")) })),
    )
    .await;
    assert_eq!(code, 202, "{v}");
    let first = wait_build(a, v["id"].as_str().unwrap()).await;
    assert_eq!(first["state"], "done", "{first}");
    let job = crate::work_dir::job_dir(&work, &out);
    std::fs::create_dir_all(&job).unwrap();
    let kept = job.join(&name);
    std::fs::copy(first["output"].as_str().unwrap(), &kept).unwrap();
    let request: crate::fpkg::BuildBody = serde_json::from_value(ask.clone()).unwrap();
    crate::work_dir::note_request(
        &kept,
        &crate::work_dir::fingerprint(&request),
        Some(CONTENT_ID),
    );

    // Another request (here, another name) is never served by it.
    let mut other = ask.clone();
    other["name"] = "Other".into();
    let fp_other = crate::work_dir::fingerprint(
        &serde_json::from_value::<crate::fpkg::BuildBody>(other.clone()).unwrap(),
    );
    assert_ne!(fp_other, crate::work_dir::fingerprint(&request));

    // The same request: nothing is built, the result is only moved.
    let (code, v) = req(a, "POST", "/api/fpkg/build", &body(ask.clone())).await;
    assert_eq!(code, 202, "{v}");
    assert_eq!(v["stage"], "move", "{v}");
    let done = wait_build(a, v["id"].as_str().unwrap()).await;
    assert_eq!(done["state"], "done", "{done}");
    assert_eq!(done["content_id"], CONTENT_ID);
    assert_eq!(
        std::fs::read(out.join(&name)).unwrap(),
        std::fs::read(first["output"].as_str().unwrap()).unwrap()
    );
    assert!(left_in_work(&work).is_empty(), "{:?}", left_in_work(&work));

    // Kept again, but its name is taken in the output folder now: it goes, and the request is
    // refused for the name as without a work folder.
    std::fs::copy(out.join(&name), &kept).unwrap();
    crate::work_dir::note_request(&kept, &crate::work_dir::fingerprint(&request), None);
    let (code, v) = req(a, "POST", "/api/fpkg/build", &body(ask)).await;
    assert_eq!((code, v["reason"].as_str()), (409, Some("exists")), "{v}");
    assert!(left_in_work(&work).is_empty(), "{:?}", left_in_work(&work));
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unchecked_package_in_the_work_folder_is_listed_and_goes_to_the_output_once_checked() {
    let dir = TempDir::new("fpkg-work-unchecked");
    let (game, out, work) = (dir.0.join("game"), dir.0.join("out"), dir.0.join("work"));
    game_folder(&game, "gd", "01.00", &[("eboot.bin", data(120_000))]);
    std::fs::create_dir_all(&out).unwrap();
    let job = crate::work_dir::job_dir(&work, &out);
    let partial = unchecked_package(&game, &job, "G");
    // As a build in a work folder keeps it: named in the work folder, then moved.
    let mut u: crate::fpkg::Unchecked =
        serde_json::from_slice(&std::fs::read(crate::fpkg::check_path(&partial)).unwrap()).unwrap();
    u.target = Some(out.join("G.pkg"));
    crate::fpkg::keep_unchecked(&partial, &u).unwrap();
    let a = start(state(None)).await;
    let path = |p: &std::path::Path| p.to_string_lossy().into_owned();

    // Listed for the output folder only when the work folder is named.
    let list = |work: Option<&std::path::Path>| {
        let mut at = format!("/api/fpkg/unchecked?dir={}", urlencoding(&path(&out)));
        if let Some(w) = work {
            at.push_str(&format!("&work_dir={}", urlencoding(&path(w))));
        }
        at
    };
    let (code, v) = req(a, "GET", &list(None), b"").await;
    assert_eq!(
        (code, v["packages"].as_array().map(Vec::len)),
        (200, Some(0)),
        "{v}"
    );
    let (code, v) = req(a, "GET", &list(Some(&work)), b"").await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["packages"][0]["path"], path(&partial), "{v}");
    assert_eq!(v["packages"][0]["output"], path(&out.join("G.pkg")), "{v}");

    // A build of that name waits for it.
    let ask = json!({ "source": path(&game), "output_dir": path(&out), "work_dir": path(&work), "name": "G" });
    let (code, v) = req(a, "POST", "/api/fpkg/inspect", &body(ask.clone())).await;
    assert_eq!((code, v["unchecked"].as_bool()), (200, Some(true)), "{v}");
    let (code, v) = req(a, "POST", "/api/fpkg/build", &body(ask)).await;
    assert_eq!(
        (code, v["reason"].as_str()),
        (409, Some("unchecked")),
        "{v}"
    );

    // Checked: named, then in the output folder; nothing stays in the work folder.
    let (code, v) = req(
        a,
        "POST",
        "/api/fpkg/unchecked/finish",
        &body(json!({ "path": path(&partial) })),
    )
    .await;
    assert_eq!(code, 202, "{v}");
    assert_eq!(v["output"], path(&out.join("G.pkg")), "{v}");
    let end = wait_build(a, v["id"].as_str().unwrap()).await;
    assert_eq!(end["state"], "done", "{end}");
    assert!(library::read_package(&out.join("G.pkg")).is_ok());
    assert!(left_in_work(&work).is_empty(), "{:?}", left_in_work(&work));
}

fn urlencoding(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'/' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}
