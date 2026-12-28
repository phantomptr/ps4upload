//! A folder of many small files on a server, read the way an upload to the PS4 reads it: the
//! sender's reader threads ([`READERS`]) take one file after another from a common list, open it and
//! read it whole.

use std::collections::VecDeque;
use std::io::{Read, Write};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use ava1::source::{ReadAt, Source};

use super::pool::{Pool, RealConnector, Remote};
use super::store::{self, Protocol, Secret, Store};
use super::{stream, RemoteError};

/// `SendOptions::upload`'s readers, which an upload does not change.
const READERS: usize = 8;

fn read_whole(f: &mut dyn ReadAt, data: &mut [u8]) -> std::io::Result<()> {
    let mut n = 0;
    while n < data.len() {
        match f.read_at(n as u64, &mut data[n..])? {
            0 => return Err(std::io::ErrorKind::UnexpectedEof.into()),
            got => n += got,
        }
    }
    Ok(())
}

/// Reads every file as the sender does; the first error ends it, as it ends the job.
fn read_side_by_side(
    source: &Arc<dyn Source>,
    files: Vec<(String, u64)>,
) -> std::io::Result<Vec<(String, Vec<u8>)>> {
    let queue = Mutex::new(VecDeque::from(files));
    let failed: Mutex<Option<std::io::Error>> = Mutex::new(None);
    let read = Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..READERS {
            s.spawn(|| loop {
                if failed.lock().unwrap().is_some() {
                    return;
                }
                let Some((name, size)) = queue.lock().unwrap().pop_front() else {
                    return;
                };
                let mut data = vec![0u8; size as usize];
                match source
                    .open(&name)
                    .and_then(|mut f| read_whole(f.as_mut(), &mut data))
                {
                    Ok(()) => read.lock().unwrap().push((name, data)),
                    Err(e) => {
                        failed.lock().unwrap().get_or_insert(e);
                    }
                }
            });
        }
    });
    let read = read.into_inner().unwrap();
    failed.into_inner().unwrap().map_or(Ok(read), Err)
}

fn listed(source: &Arc<dyn Source>) -> Vec<(String, u64)> {
    let all = source.list("").unwrap();
    all.into_iter()
        .filter(|(_, m)| !m.is_dir)
        .map(|(name, m)| (name, m.size))
        .collect()
}

fn saved(conn: store::Connection, secret: Secret, folder: &str) -> Arc<dyn Source> {
    let saved = Store::open(&super::test_dir("many")).unwrap();
    let id = saved.add(conn, secret).unwrap().conn.id;
    let remote = Remote {
        store: Arc::new(saved),
        pool: Arc::new(Pool::new(Box::new(RealConnector))),
    };
    stream::source(Arc::new(remote), id, folder)
}

fn body(i: usize) -> Vec<u8> {
    format!("the bytes of {i} ").repeat(1 + i % 50).into_bytes()
}

/// A WebDAV server with `files` files in `/d`; it lists number `wrong` one byte short, and counts the
/// questions about a single file in `asked`.
fn webdav(files: usize, wrong: Option<usize>, asked: Arc<AtomicUsize>) -> u16 {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let serve = move |mut s: std::net::TcpStream| {
        let mut head = Vec::new();
        let mut b = [0u8];
        while !head.ends_with(b"\r\n\r\n") {
            if s.read(&mut b).unwrap_or(0) == 0 {
                return;
            }
            head.push(b[0]);
        }
        let head = String::from_utf8(head).unwrap().to_ascii_lowercase();
        let field = |name: &str| {
            head.lines()
                .find_map(|l| l.strip_prefix(name))
                .map(|v| v.trim().to_string())
        };
        let len = field("content-length:").map_or(0, |v| v.parse().unwrap());
        s.read_exact(&mut vec![0u8; len]).unwrap();
        let path = head.split(' ').nth(1).unwrap();
        let (status, range, body) = if head.starts_with("propfind") {
            let one = |href: &str, prop: &str| {
                format!("<D:response><D:href>{href}</D:href><D:propstat><D:prop>{prop}</D:prop></D:propstat></D:response>")
            };
            let mut xml = r#"<?xml version="1.0"?><D:multistatus xmlns:D="DAV:">"#.to_string();
            let folder = "<D:resourcetype><D:collection/></D:resourcetype>";
            if path.contains(".dat") {
                asked.fetch_add(1, Ordering::SeqCst);
            }
            xml += &one("/d/", folder);
            if field("depth:").as_deref() == Some("1") {
                for i in 0..files {
                    let size = body(i).len() - usize::from(wrong == Some(i));
                    let prop =
                        format!("<D:resourcetype/><D:getcontentlength>{size}</D:getcontentlength>");
                    xml += &one(&format!("/d/{i}.dat"), &prop);
                }
            }
            xml += "</D:multistatus>";
            ("207 Multi-Status", String::new(), xml.into_bytes())
        } else {
            let i = path.trim_start_matches("/d/").trim_end_matches(".dat");
            let all = body(i.parse().unwrap());
            let range = field("range:").unwrap();
            let (from, to) = range
                .strip_prefix("bytes=")
                .unwrap()
                .split_once('-')
                .unwrap();
            let from: usize = from.parse().unwrap();
            let to = to.parse::<usize>().unwrap().min(all.len() - 1);
            let range = format!("Content-Range: bytes {from}-{to}/{}\r\n", all.len());
            ("206 Partial Content", range, all[from..=to].to_vec())
        };
        let head = format!(
            "HTTP/1.1 {status}\r\n{range}Content-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        let _ = s.write_all(&[head.into_bytes(), body].concat());
    };
    // Ends with the test's process: nothing else waits for it.
    std::thread::spawn(move || {
        let serve = Arc::new(serve);
        for s in listener.incoming().flatten() {
            let serve = Arc::clone(&serve);
            std::thread::spawn(move || serve(s));
        }
    });
    port
}

/// Every small file was asked about before it was read, one more round trip each, although its folder
/// had just listed it. One that is another size than listed still ends the upload.
#[tokio::test(flavor = "multi_thread")]
async fn small_files_are_not_asked_about_again_and_a_wrong_size_is_noticed() {
    const FILES: usize = 60;
    for wrong in [None, Some(20)] {
        let asked = Arc::new(AtomicUsize::new(0));
        let mut conn = store::conn("t", Protocol::Webdav);
        conn.host = "127.0.0.1".into();
        conn.port = webdav(FILES, wrong, Arc::clone(&asked));
        conn.share = String::new();
        conn.user = String::new();
        let source = saved(conn, Secret::None, "/d");
        let read = tokio::task::spawn_blocking(move || {
            let files = listed(&source);
            assert_eq!(files.len(), FILES);
            read_side_by_side(&source, files)
        })
        .await
        .unwrap();
        match wrong {
            None => {
                let read = read.unwrap();
                assert_eq!(read.len(), FILES);
                for (name, data) in read {
                    let i = name.trim_end_matches(".dat").parse().unwrap();
                    assert!(data == body(i), "{name}");
                }
            }
            Some(i) => {
                let e = read.unwrap_err().to_string();
                assert!(e.contains(&format!("{i}.dat is ")), "{e}");
                assert!(e.contains("the server listed it as"), "{e}");
            }
        }
        assert_eq!(asked.load(Ordering::SeqCst), 0);
    }
}

/// Files a second from real servers, set in `PS4UPLOAD_RATE_TEST` as
/// `smb=host:445/share/many,ftp=host:21/many,...`, user and password `t` (NFS: 1000:1000; with
/// `PS4UPLOAD_RATE_KEY`, a private key file, SFTP signs in as `PS4UPLOAD_RATE_USER` with that). Put a
/// delay on the way to them or the round trips do not show.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs file servers; see the doc comment"]
async fn files_a_second() {
    let Ok(servers) = std::env::var("PS4UPLOAD_RATE_TEST") else {
        return;
    };
    for server in servers.split(',') {
        let (kind, at) = server.split_once('=').unwrap();
        let (addr, folder) = at.split_once('/').unwrap();
        let (host, port) = addr.split_once(':').unwrap();
        let protocol = match kind {
            "smb" => Protocol::Smb,
            "ftp" => Protocol::Ftp,
            "sftp" => Protocol::Sftp,
            "webdav" => Protocol::Webdav,
            "nfs" => Protocol::Nfs,
            other => panic!("{other}?"),
        };
        let mut conn = store::conn("t", protocol);
        conn.host = host.into();
        conn.port = port.parse().unwrap();
        conn.user = "t".into();
        conn.from_root = true;
        conn.share = String::new();
        let mut folder = format!("/{folder}");
        if kind == "smb" {
            let (share, rest) = folder[1..].split_once('/').unwrap();
            conn.share = share.into();
            folder = format!("/{rest}");
        }
        let mut secret = Secret::Password {
            password: "t".into(),
        };
        if kind == "nfs" {
            conn.user = "1000:1000".into();
            secret = Secret::None;
        }
        if kind == "sftp" {
            if let Ok(key) = std::env::var("PS4UPLOAD_RATE_KEY") {
                conn.user = std::env::var("PS4UPLOAD_RATE_USER").unwrap();
                secret = Secret::Key {
                    pem: std::fs::read_to_string(key).unwrap(),
                    passphrase: None,
                };
            }
            let unknown = super::sftp_fs::SftpFs::connect(&conn, &secret).await;
            let Err(RemoteError::HostKey { fingerprint, .. }) = unknown.map(|_| ()) else {
                panic!("expected an unknown key");
            };
            conn.host_key = Some(fingerprint);
        }
        let source = saved(conn, secret, &folder);
        let kind = kind.to_string();
        tokio::task::spawn_blocking(move || {
            let t = Instant::now();
            let files = listed(&source);
            let listed = t.elapsed();
            let n = files.len();
            let t = Instant::now();
            read_side_by_side(&source, files).unwrap();
            let took = t.elapsed();
            eprintln!(
                "{kind}: {n} files listed in {} ms, read in {} ms: {:.1} ms a file, {:.0} files a second",
                listed.as_millis(),
                took.as_millis(),
                took.as_secs_f64() * 1000.0 / n as f64,
                n as f64 / took.as_secs_f64()
            );
        })
        .await
        .unwrap();
    }
}
