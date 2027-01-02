//! Lists of download links: from a server on this computer to the stand-in PS4.

use std::collections::HashMap;
use std::sync::Mutex;

use axum::http::{header, HeaderMap, Uri};
use serde_json::Value;

use super::*;
use crate::archive_links::{ArchiveLinks, FILE};
use crate::library::fixture::{self, sfo_with, Pkg};

const KEY: &str = "SECRETKEY";

/// A request: the path, and the range when it named one.
type Asked = (String, Option<(u64, u64)>);

/// A download server: its files by path, and the ranges it was asked for.
#[derive(Clone, Default)]
struct Host {
    files: Arc<Mutex<HashMap<String, Vec<u8>>>>,
    asked: Arc<Mutex<Vec<Asked>>>,
    /// Paths it answers with an error for now.
    down: Arc<Mutex<Vec<String>>>,
    /// Paths it sends only whole.
    whole: Arc<Mutex<Vec<String>>>,
    port: u16,
}

impl Host {
    async fn start(files: &[(&str, Vec<u8>)]) -> Host {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let host = Host {
            port: l.local_addr().unwrap().port(),
            ..Host::default()
        };
        for (path, body) in files {
            host.put(path, body.clone());
        }
        let me = host.clone();
        let app = Router::new().fallback(move |uri: Uri, headers: HeaderMap| {
            let me = me.clone();
            async move { me.answer(&uri, &headers) }
        });
        tokio::spawn(async move { axum::serve(l, app).await });
        host
    }

    fn put(&self, path: &str, body: Vec<u8>) {
        let mut files = self.files.lock().unwrap();
        files.insert(format!("/{path}"), body);
    }

    fn answer(&self, uri: &Uri, headers: &HeaderMap) -> Response {
        let path = uri.path().to_string();
        let files = self.files.lock().unwrap();
        let has = |of: &Mutex<Vec<String>>| of.lock().unwrap().contains(&path[1..].to_string());
        let Some(body) = files
            .get(&path)
            .filter(|_| uri.query() == Some("key=SECRETKEY"))
        else {
            return StatusCode::NOT_FOUND.into_response();
        };
        if has(&self.down) {
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        }
        let range = headers.get(header::RANGE).and_then(|v| v.to_str().ok());
        let size = body.len() as u64;
        let range = crate::pkg_host::parse_range(range, size).ok().flatten();
        let range = range.filter(|_| !has(&self.whole));
        self.asked.lock().unwrap().push((path.clone(), range));
        match range {
            None => body.clone().into_response(),
            Some((s, e)) => (
                StatusCode::PARTIAL_CONTENT,
                [(header::CONTENT_RANGE, format!("bytes {s}-{e}/{size}"))],
                body[s as usize..=e as usize].to_vec(),
            )
                .into_response(),
        }
    }

    fn link(&self, path: &str) -> String {
        format!("http://127.0.0.1:{}/{path}?key={KEY}", self.port)
    }
}

fn pkg(title: &str, category: &str, version: &str) -> Vec<u8> {
    let id = format!("UP0102-{title}_00-{category}{}", "0".repeat(14));
    fixture::bytes(&Pkg {
        content_id: &id,
        flags: if category == "GP" {
            0x0040_0000
        } else {
            0x0A00_0000
        },
        sfo: sfo_with(
            &[
                ("TITLE", "A game"),
                ("TITLE_ID", title),
                ("APP_VER", version),
                ("CATEGORY", &category.to_lowercase()),
            ],
            &[],
        ),
        ..Default::default()
    })
}

fn zip_of(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    for (name, body) in files {
        z.start_file(*name, opts).unwrap();
        std::io::Write::write_all(&mut z, body).unwrap();
    }
    z.finish().unwrap().into_inner()
}

struct Set {
    node: TestNode,
    dir: TempDir,
    st: AppState,
    a: SocketAddr,
}

/// An engine with a stand-in PS4 that installs what it is given by link.
async fn set(tag: &str, titles: &[&str]) -> Set {
    let node = TestNode::start().await;
    node.take_link_installs();
    for t in titles {
        node.put(&format!("/user/app/{t}/app.pkg"), b"x".to_vec());
        node.put(&format!("/user/patch/{t}/patch.pkg"), b"x".to_vec());
    }
    let dir = TempDir::new(tag);
    let mut st = state(Some(node.client.clone()));
    st.data_dir = Some(dir.0.clone());
    st.archive_links = Arc::new(ArchiveLinks::quick(Some(&dir.0)));
    let a = start(st.clone()).await;
    Set { node, dir, st, a }
}

impl Set {
    async fn add(&self, links: &[String], more: Value) -> String {
        let mut b = json!({ "addr": "localhost", "links": links, "install": true });
        for (k, v) in more.as_object().unwrap() {
            b[k] = v.clone();
        }
        let (code, v) = req(self.a, "POST", "/api/archive-links", &body(b)).await;
        assert_eq!(code, 201, "{v}");
        v["id"].as_str().unwrap().to_string()
    }

    async fn list(&self, id: &str) -> Value {
        let (_, v) = req(self.a, "GET", "/api/archive-links?console=localhost", b"").await;
        assert!(!v.to_string().contains(KEY), "a link's key is never shown");
        let lists = v["lists"].as_array().unwrap();
        lists.iter().find(|l| l["id"] == id).cloned().unwrap()
    }

    async fn until(&self, id: &str, state: &str) -> Value {
        for _ in 0..1200 {
            let l = self.list(id).await;
            if l["active"] == false && l["state"] == state {
                return l;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("never {state}: {}", self.list(id).await);
    }

    /// What this engine kept, in a folder of its own for the one that starts after it. This one is
    /// not really gone: a list is over a moment before its last save, which must not write over
    /// what a test changes in the file.
    fn next_start(&self) -> std::path::PathBuf {
        let to = self.dir.0.join("next");
        std::fs::create_dir(&to).unwrap();
        for f in [FILE, "sources.key"] {
            std::fs::copy(self.dir.0.join(f), to.join(f)).unwrap();
        }
        to
    }

    async fn press(&self, id: &str, what: &str, b: Value) -> (u16, Value) {
        let route = format!("/api/archive-links/{id}/{what}");
        req(self.a, "POST", &route, &body(b)).await
    }
}

fn folder(l: &Value) -> std::path::PathBuf {
    l["folder"].as_str().unwrap().into()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_list_downloads_unpacks_installs_in_order_and_clears_up() {
    let (game, update) = (
        pkg("CUSA00001", "GD", "01.00"),
        pkg("CUSA00001", "GP", "01.05"),
    );
    let split = pkg("CUSA00002", "GD", "01.00");
    let host = Host::start(&[
        (
            "u.zip",
            zip_of(&[("in/update.pkg", &update), ("read.txt", b"hi")]),
        ),
        ("g.zip", zip_of(&[("Game/game.pkg", &game)])),
        ("S_0.pkg", split[..5000].to_vec()),
        ("S_1.pkg", split[5000..].to_vec()),
    ])
    .await;
    host.whole.lock().unwrap().push("S_1.pkg".into());
    let s = set("links-all", &["CUSA00001", "CUSA00002"]).await;
    let links = ["u.zip", "g.zip", "S_0.pkg", "S_1.pkg"].map(|p| host.link(p));
    let id = s.add(&links, json!({})).await;
    let kept = std::fs::read_to_string(s.dir.0.join(FILE)).unwrap();
    assert!(!kept.contains(KEY), "encrypted on disk");
    let l = s.until(&id, "done").await;
    // The game before its update, though the update's archive came first.
    let asked = s.node.link_installs();
    let asked: Vec<(&str, &str)> = asked
        .iter()
        .map(|b| {
            (
                b["content_id"].as_str().unwrap(),
                b["size"].as_str().unwrap(),
            )
        })
        .collect();
    let place = |id: &str| asked.iter().position(|a| a.0.contains(id)).unwrap();
    assert_eq!(asked.len(), 3, "{asked:?}");
    let (game, update) = (place("CUSA00001_00-GD"), place("CUSA00001_00-GP"));
    assert!(game < update, "{asked:?}");
    // Its parts as the one package they are.
    let size = split.len().to_string();
    assert_eq!(asked[place("CUSA00002")].1, size);
    for u in l["units"].as_array().unwrap() {
        assert_eq!(u["packages"][0]["status"], "done", "{l}");
    }
    assert!(!folder(&l).exists(), "what it downloaded is gone: {l}");
    assert_eq!(l["has_files"], false);
    let report = crate::archive_links::diag_summary().to_string();
    assert!(!report.contains(KEY));
}

#[tokio::test(flavor = "multi_thread")]
async fn files_stay_when_asked_or_when_nobody_saw_the_install() {
    let host = Host::start(&[
        ("a.pkg", pkg("CUSA00001", "GD", "01.00")),
        ("b.pkg", pkg("CUSA00003", "GD", "01.00")),
    ])
    .await;
    // CUSA00003's folder never comes.
    let s = set("links-keep", &["CUSA00001"]).await;
    let kept = s.add(&[host.link("a.pkg")], json!({ "keep": true })).await;
    let l = s.until(&kept, "done").await;
    assert!(folder(&l).join("a.pkg").is_file());
    let unseen = s.add(&[host.link("b.pkg")], json!({})).await;
    let u = s.until(&unseen, "done").await;
    assert_eq!(u["units"][0]["packages"][0]["status"], "unverified", "{u}");
    assert!(folder(&u).join("b.pkg").is_file());
    // Neither goes in a second time.
    let (code, _) = s.press(&unseen, "retry", json!({})).await;
    assert_eq!(code, 200);
    s.until(&unseen, "done").await;
    assert_eq!(s.node.link_installs().len(), 2);
    // Forgotten, the files stay; with `files`, they go.
    let (_, v) = s.press(&unseen, "remove", json!({})).await;
    assert_eq!(v["files_left"], true, "{v}");
    assert!(folder(&u).join("b.pkg").is_file());
    let (code, v) = s.press(&kept, "remove", json!({ "files": true })).await;
    assert_eq!((code, &v["files_left"]), (200, &json!(false)), "{v}");
    assert!(!folder(&l).exists());
    let (code, _) = s.press(&kept, "retry", json!({})).await;
    assert_eq!(code, 404);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_download_goes_on_from_what_arrived_after_a_restart() {
    let whole = pkg("CUSA00001", "GD", "01.00");
    let host = Host::start(&[("a.pkg", whole.clone())]).await;
    let s = set("links-restart", &["CUSA00001"]).await;
    host.down.lock().unwrap().push("a.pkg".into());
    let id = s
        .add(&[host.link("a.pkg")], json!({ "install": false }))
        .await;
    let l = s.until(&id, "failed").await;
    assert_eq!(l["links"][0]["code"], "link_failed", "{l}");
    // As an engine that stopped in the middle leaves it.
    let next = s.stopped_in_the_middle(&l, whole.len());
    std::fs::write(folder(&l).join("a.pkg.partial"), &whole[..6000]).unwrap();
    host.down.lock().unwrap().clear();
    host.asked.lock().unwrap().clear();
    let again = s.started_again(&next).await;
    let l = again.until(&id, "done").await;
    assert_eq!(std::fs::read(folder(&l).join("a.pkg")).unwrap(), whole);
    assert!(!folder(&l).join("a.pkg.partial").exists());
    let asked = host.asked.lock().unwrap().clone();
    // One byte to know the file, both ends of what is there, a few places between them as the
    // server gives no date, and what is missing.
    let asked: Vec<_> = asked.iter().filter_map(|(_, r)| *r).collect();
    let end = whole.len() as u64 - 1;
    assert_eq!(asked[..3], [(0, 0), (0, 99), (5900, 5999)]);
    assert_eq!(asked.last(), Some(&(6000, end)));
    let between = &asked[3..asked.len() - 1];
    assert!(between.len() <= 16 && between.iter().all(|(a, b)| b - a == 99 && *b < 6000));
}

impl Set {
    /// The data folder of the next engine, where the list's one link was running when this one
    /// stopped. Its file is known: `a.pkg`, `size` bytes.
    fn stopped_in_the_middle(&self, l: &Value, size: usize) -> std::path::PathBuf {
        let next = self.next_start();
        let file = next.join(FILE);
        let mut kept: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        let link = &mut kept["lists"][0]["links"][0];
        link["status"] = json!("running");
        link["name"] = json!("a.pkg");
        link["total"] = json!(size);
        std::fs::write(&file, kept.to_string()).unwrap();
        std::fs::create_dir_all(folder(l)).unwrap();
        next
    }

    /// The next engine, which starts its own work.
    async fn started_again(self, next: &std::path::Path) -> Set {
        let mut st = self.st.clone();
        st.archive_links = Arc::new(ArchiveLinks::quick(Some(next)));
        st.transfers = Arc::default();
        Set {
            a: start(st.clone()).await,
            st,
            ..self
        }
    }
}

/// Without a date from the server, a download goes on only from a start that is the link's file now.
#[tokio::test(flavor = "multi_thread")]
async fn a_download_never_goes_on_from_another_file() {
    let now = pkg("CUSA00001", "GD", "01.00");
    let mut old = now.clone();
    old[1000..5000].iter_mut().for_each(|b| *b ^= 0x5A);
    let host = Host::start(&[("a.pkg", now.clone())]).await;
    let s = set("links-mixed", &[]).await;
    host.down.lock().unwrap().push("a.pkg".into());
    let id = s
        .add(&[host.link("a.pkg")], json!({ "install": false }))
        .await;
    let l = s.until(&id, "failed").await;
    let next = s.stopped_in_the_middle(&l, now.len());
    std::fs::write(folder(&l).join("a.pkg.partial"), &old[..6000]).unwrap();
    host.down.lock().unwrap().clear();
    let again = s.started_again(&next).await;
    again.until(&id, "done").await;
    assert!(std::fs::read(folder(&l).join("a.pkg")).unwrap() == now);
}

/// The engine stopped after a file had its name and before the list knew. The link's own file is not
/// loaded a second time; another one of the same size is never taken for it.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_of_the_same_size_is_taken_only_when_it_is_the_links() {
    let now = pkg("CUSA00001", "GD", "01.00");
    let mut old = now.clone();
    let middle = old.len() / 3..old.len() / 3 * 2;
    old[middle].iter_mut().for_each(|b| *b ^= 0x5A);
    for (there, whole, state) in [
        (&now, false, "done"),
        (&old, false, "failed"),
        (&now, true, "done"),
        (&old, true, "failed"),
    ] {
        let host = Host::start(&[("a.pkg", now.clone())]).await;
        let s = set("links-same-size", &[]).await;
        host.down.lock().unwrap().push("a.pkg".into());
        let id = s
            .add(&[host.link("a.pkg")], json!({ "install": false }))
            .await;
        let l = s.until(&id, "failed").await;
        let next = s.stopped_in_the_middle(&l, now.len());
        std::fs::write(folder(&l).join("a.pkg"), there).unwrap();
        host.down.lock().unwrap().clear();
        host.asked.lock().unwrap().clear();
        if whole {
            host.whole.lock().unwrap().push("a.pkg".into());
        }
        let again = s.started_again(&next).await;
        let l = again.until(&id, state).await;
        if state == "failed" {
            assert_eq!(l["links"][0]["code"], "exists", "{l}");
        }
        // Whichever it is, it is left as it was.
        assert_eq!(&std::fs::read(folder(&l).join("a.pkg")).unwrap(), there);
        if !whole {
            let asked = host.asked.lock().unwrap().clone();
            let bytes: u64 = asked
                .iter()
                .filter_map(|(_, r)| *r)
                .map(|(a, b)| b - a + 1)
                .sum();
            assert!(bytes <= 1601, "a few bytes tell: {asked:?}");
        }
    }
}

/// The engine stopped while it handed a package to the PS4: nobody knows whether the install began.
/// It is found on the queue and never started again by itself; a person's retry does that.
#[tokio::test(flavor = "multi_thread")]
async fn an_install_whose_end_is_unknown_is_not_repeated() {
    let host = Host::start(&[("a.pkg", pkg("CUSA00001", "GD", "01.00"))]).await;
    let s = set("links-unknown", &["CUSA00001"]).await;
    let id = s
        .add(&[host.link("a.pkg")], json!({ "install": false }))
        .await;
    let l = s.until(&id, "done").await;
    let src = folder(&l).join("a.pkg");
    let next = s.next_start();
    let file = next.join(FILE);
    let mut kept: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    let list = &mut kept["lists"][0];
    list["install"] = json!(true);
    list["planned"] = json!(true);
    // The item's id was not written down yet: only its tag.
    list["units"] = json!([{ "id": "0123456789", "archive": null, "status": "running",
        "files": ["a.pkg"], "checked": true, "stage": "install", "error": null, "code": null,
        "packages": [{ "file": "a.pkg", "status": "waiting", "queue_item": null,
                       "ticket": "T", "message": null, "code": null }] }]);
    std::fs::write(&file, kept.to_string()).unwrap();
    let line = s.dir.0.join("line.json");
    let item = json!({ "id": "q1", "console": "localhost", "addr": "localhost", "kind": "install",
        "label": "a.pkg", "status": "running", "phase": "starting", "tag": "T",
        "request": { "src": src }, "added_at_ms": 1, "started_at_ms": 1 });
    std::fs::write(&line, json!({ "version": 1, "items": [item] }).to_string()).unwrap();
    let mut st = s.st.clone();
    st.archive_links = Arc::new(ArchiveLinks::quick(Some(&next)));
    // A new engine: it starts its own work.
    st.transfers = Arc::default();
    let quick = queue::Timing {
        tick: Duration::from_millis(20),
        settle: Duration::ZERO,
        install_poll: Duration::from_millis(20),
        back: Duration::from_millis(400),
    };
    let answers: queue::Probe = Arc::new(|_| Box::pin(async { true }));
    st.queue = Arc::new(queue::Queue::build(Some(line), answers, quick));
    let again = Set {
        a: start(st.clone()).await,
        st,
        ..s
    };
    let l = again.until(&id, "failed").await;
    assert_eq!(l["units"][0]["packages"][0]["code"], "interrupted", "{l}");
    assert!(again.node.link_installs().is_empty());
    assert!(src.is_file());
    again.press(&id, "retry", json!({})).await;
    again.until(&id, "done").await;
    assert_eq!(again.node.link_installs().len(), 1);
}

/// As a power cut can leave it: the list says unpacked, and the package is empty.
#[tokio::test(flavor = "multi_thread")]
async fn a_damaged_unpacked_package_comes_out_of_the_archive_again() {
    let zip = zip_of(&[("a.pkg", &pkg("CUSA00001", "GD", "01.00"))]);
    let host = Host::start(&[("g.zip", zip)]).await;
    let s = set("links-damaged", &["CUSA00001"]).await;
    let id = s.add(&[host.link("g.zip")], json!({ "keep": true })).await;
    let l = s.until(&id, "done").await;
    let next = s.next_start();
    let file = next.join(FILE);
    let mut kept: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    let unit = &mut kept["lists"][0]["units"][0];
    assert_eq!(unit["unpacked"], true, "{unit}");
    (unit["status"], unit["checked"]) = (json!("waiting"), json!(false));
    unit["packages"] = json!([]);
    let at = format!("unpacked-{}", &unit["id"].as_str().unwrap()[..8]);
    let package = folder(&l).join(at).join("a.pkg");
    std::fs::write(&file, kept.to_string()).unwrap();
    std::fs::write(&package, b"").unwrap();
    let mut st = s.st.clone();
    st.archive_links = Arc::new(ArchiveLinks::quick(Some(&next)));
    // A new engine: it starts its own work.
    st.transfers = Arc::default();
    let again = Set {
        a: start(st.clone()).await,
        st,
        ..s
    };
    let l = again.until(&id, "failed").await;
    assert_eq!(l["units"][0]["packages"][0]["code"], "not_a_package", "{l}");
    again.press(&id, "retry", json!({})).await;
    again.until(&id, "done").await;
    assert!(std::fs::metadata(&package).unwrap().len() > 0);
    assert_eq!(again.node.link_installs().len(), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_list_opens_no_link_into_the_home_network() {
    let host = Host::start(&[("a.pkg", pkg("CUSA00001", "GD", "01.00"))]).await;
    let mut s = set("links-home", &[]).await;
    // As the running engine has it.
    s.st.archive_links = Arc::new(ArchiveLinks::from_data_dir(Some(&s.dir.0)));
    s.a = start(s.st.clone()).await;
    let id = s.add(&[host.link("a.pkg")], json!({})).await;
    let l = s.until(&id, "failed").await;
    assert_eq!(l["links"][0]["code"], "link_home", "{l}");
    assert!(host.asked.lock().unwrap().is_empty(), "nobody was asked");
}

#[tokio::test(flavor = "multi_thread")]
async fn what_cannot_be_used_says_why() {
    let evil = zip_of(&[("../../evil.pkg", &pkg("CUSA00001", "GD", "01.00"))]);
    let host = Host::start(&[
        ("evil.zip", evil),
        ("none.zip", zip_of(&[("read.txt", b"hi")])),
        ("lone_1.pkg", b"the end of something".to_vec()),
        ("d1/same.zip", zip_of(&[("a.txt", b"1")])),
        ("d2/same.zip", zip_of(&[("a.txt", b"2")])),
    ])
    .await;
    let s = set("links-bad", &[]).await;
    for (path, code) in [("evil.zip", "archive_unsafe"), ("none.zip", "no_packages")] {
        let id = s.add(&[host.link(path)], json!({})).await;
        let l = s.until(&id, "failed").await;
        assert_eq!(l["units"][0]["code"], code, "{l}");
        assert!(folder(&l).join(path).is_file(), "the download stays");
    }
    assert!(!s.dir.0.join("evil.pkg").exists() && !s.dir.0.join("links/evil.pkg").exists());
    let id = s.add(&[host.link("lone_1.pkg")], json!({})).await;
    let l = s.until(&id, "failed").await;
    assert_eq!(l["units"][0]["packages"][0]["code"], "later_part", "{l}");
    let both = ["d1/same.zip", "d2/same.zip"].map(|p| host.link(p));
    let id = s.add(&both, json!({})).await;
    let l = s.until(&id, "failed").await;
    assert_eq!(l["links"][1]["code"], "same_name", "{l}");
    let gone = s.add(&[host.link("nothing.zip")], json!({})).await;
    let l = s.until(&gone, "failed").await;
    assert_eq!(l["links"][0]["code"], "link_gone", "{l}");
    assert!(s.node.link_installs().is_empty());
    // A bad request is refused by the link's place, never by the link.
    let b = body(json!({ "addr": "localhost", "links": [host.link("a"), "ftp://h/SECRETKEY"] }));
    let (code, v) = req(s.a, "POST", "/api/archive-links", &b).await;
    assert_eq!((code, v["reason"].as_str()), (400, Some("bad_link")));
    assert!(!v.to_string().contains(KEY), "{v}");
}

/// Before the first byte: a file bigger than the disk is not begun.
#[tokio::test(flavor = "multi_thread")]
async fn a_download_that_does_not_fit_is_not_begun() {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    let app = Router::new().fallback(|| async {
        let size = 1u64 << 60;
        (
            StatusCode::PARTIAL_CONTENT,
            [(header::CONTENT_RANGE, format!("bytes 0-0/{size}"))],
            "x",
        )
    });
    tokio::spawn(async move { axum::serve(l, app).await });
    let s = set("links-room", &[]).await;
    let link = format!("http://127.0.0.1:{port}/big.pkg?key={KEY}");
    let id = s.add(&[link], json!({})).await;
    let l = s.until(&id, "failed").await;
    assert_eq!(l["links"][0]["code"], "no_room_here", "{l}");
    let said = l["links"][0]["error"].as_str().unwrap();
    assert!(said.contains("free"), "{said}");
    assert!(!folder(&l).join("big.pkg.partial").exists());
}

/// A RAR without its last part says which one is missing, and goes on once it is there.
#[tokio::test(flavor = "multi_thread")]
async fn a_missing_part_is_named() {
    if !ps4upload_ava1::archive::rar_helper::helper_path().is_file() {
        eprintln!("skipped: build ps4upload-unrar first (cargo build -p ps4upload-unrar)");
        return;
    }
    let part = |n: u32| {
        let rar = format!("../ps4upload-ava1/testdata/rar/pw-rar5-multi.part{n}.rar");
        std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(rar)).unwrap()
    };
    let host = Host::start(&[("My%20G.part1.rar", part(1)), ("My%20G.part2.rar", part(2))]).await;
    let s = set("links-part", &[]).await;
    let links = [1, 2].map(|n| host.link(&format!("My%20G.part{n}.rar")));
    let id = s.add(&links, json!({ "password": "pässwörd RAR5" })).await;
    let l = s.until(&id, "failed").await;
    assert_eq!(l["units"][0]["code"], "archive_part_missing", "{l}");
    let said = l["units"][0]["error"].as_str().unwrap();
    assert!(said.contains("My G.part3.rar"), "{said}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_list_is_stopped_and_goes_on() {
    let host = Host::start(&[("a.pkg", pkg("CUSA00001", "GD", "01.00"))]).await;
    let s = set("links-stop", &["CUSA00001"]).await;
    host.down.lock().unwrap().push("a.pkg".into());
    let id = s.add(&[host.link("a.pkg")], json!({})).await;
    let (code, _) = s.press(&id, "cancel", json!({})).await;
    assert_eq!(code, 200);
    s.until(&id, "cancelled").await;
    let (code, _) = s.press(&id, "cancel", json!({ "item": "none" })).await;
    assert_eq!(code, 404);
    host.down.lock().unwrap().clear();
    s.press(&id, "retry", json!({})).await;
    s.until(&id, "done").await;
    assert_eq!(s.node.link_installs().len(), 1);
}

/// Asked for, asked again when it is not the right one, and never shown or kept as it is.
#[tokio::test(flavor = "multi_thread")]
async fn a_password_is_asked_for() {
    if !ps4upload_ava1::archive::rar_helper::helper_path().is_file() {
        eprintln!("skipped: build ps4upload-unrar first (cargo build -p ps4upload-unrar)");
        return;
    }
    let rar = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../ps4upload-ava1/testdata/rar/pw-rar5-headers.rar");
    let host = Host::start(&[("x.rar", std::fs::read(rar).unwrap())]).await;
    let s = set("links-pw", &[]).await;
    let id = s.add(&[host.link("x.rar")], json!({})).await;
    let l = s.until(&id, "needs_password").await;
    assert_eq!(l["units"][0]["code"], "archive_password_required", "{l}");
    s.press(&id, "password", json!({ "password": "not it" }))
        .await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    let l = s.until(&id, "needs_password").await;
    assert_eq!(l["units"][0]["code"], "archive_password_wrong", "{l}");
    assert!(!l.to_string().contains("not it"));
    let kept = std::fs::read_to_string(s.dir.0.join(FILE)).unwrap();
    assert!(!kept.contains("not it"), "encrypted on disk");
    // Typed with "Remember": kept only when it is the archive's own.
    let right = "pässwörd RAR5";
    for (typed, count) in [("nor this", 0), (right, 1)] {
        let b = json!({ "password": typed, "remember": true });
        let (code, v) = s.press(&id, "password", b).await;
        assert_eq!(code, 200, "{v}");
        let (_, v) = req(s.a, "GET", "/api/archive-passwords", b"").await;
        assert_eq!(v["count"], count, "{v}");
        tokio::time::sleep(Duration::from_millis(100)).await;
        let next = if count == 0 {
            "needs_password"
        } else {
            "failed"
        };
        s.until(&id, next).await;
    }
    // The next list with such an archive opens it without asking (it holds no package).
    let id = s.add(&[host.link("x.rar")], json!({})).await;
    let l = s.until(&id, "failed").await;
    assert_eq!(l["units"][0]["code"], "no_packages", "{l}");
}
