//! Reading many small files from an FTP server that sends its answers the way one that never turned
//! Nagle's algorithm off does: a second answer waits until the first is acknowledged. Against a
//! pretend server in this process.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::ftp_fs::FtpFs;
use super::store::{conn, Protocol, Secret};
use super::RemoteFs;

type Files = Arc<BTreeMap<String, Vec<u8>>>;

fn line_from(sock: &mut TcpStream) -> Option<String> {
    let mut out = Vec::new();
    let mut b = [0u8];
    loop {
        match sock.read(&mut b) {
            Ok(1) if b[0] == b'\n' => break,
            Ok(1) => out.push(b[0]),
            _ => return None,
        }
    }
    Some(String::from_utf8(out).unwrap().trim_end().to_string())
}

fn say(sock: &mut TcpStream, text: &str) {
    let _ = sock.write_all(format!("{text}\r\n").as_bytes());
}

fn serve(mut sock: TcpStream, files: &Files) {
    sock.set_nodelay(false).unwrap();
    let mut data: Option<TcpListener> = None;
    say(&mut sock, "220 ready");
    while let Some(l) = line_from(&mut sock) {
        let (cmd, arg) = l.split_once(' ').unwrap_or((l.as_str(), ""));
        let reply = match cmd {
            "USER" => "331 password".to_string(),
            "PASS" => "230 in".into(),
            "TYPE" | "NOOP" => "200 fine".into(),
            "PWD" => "257 \"/\" is the folder".into(),
            "CWD" if arg == "/" => "250 there".into(),
            "REST" => "350 from there".into(),
            "PASV" => {
                let l = TcpListener::bind("127.0.0.1:0").unwrap();
                let p = l.local_addr().unwrap().port();
                data = Some(l);
                format!("227 Passive (127,0,0,1,{},{})", p / 256, p % 256)
            }
            "SIZE" => match files.get(arg) {
                Some(f) => format!("213 {}", f.len()),
                None => "550 no such file".into(),
            },
            "LIST" | "RETR" => {
                let (mut d, _) = data.take().unwrap().accept().unwrap();
                say(&mut sock, "150 go on");
                if let Some(f) = files.get(arg) {
                    let _ = d.write_all(f);
                }
                drop(d);
                "226 done".into()
            }
            "QUIT" => return say(&mut sock, "221 bye"),
            _ => "500 what?".into(),
        };
        say(&mut sock, &reply);
    }
}

/// Its "done" after every file waited for its "go on" to be acknowledged, which was put off for
/// 40 ms.
#[test]
fn reading_from_a_server_that_waits_for_acknowledgements_is_not_slow() {
    const FILES: usize = 60;
    let files: Files = Arc::new(
        (0..FILES)
            .map(|n| (format!("/{n}.dat"), format!("file {n}").into_bytes()))
            .collect(),
    );
    let ctl = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = ctl.local_addr().unwrap().port();
    let served = Arc::clone(&files);
    // Ends with the test's process: nothing else waits for it.
    std::thread::spawn(move || {
        for sock in ctl.incoming().flatten() {
            let files = Arc::clone(&served);
            std::thread::spawn(move || serve(sock, &files));
        }
    });
    let mut c = conn("t", Protocol::Ftp);
    c.host = "127.0.0.1".into();
    c.port = port;
    let secret = Secret::Password {
        password: "t".into(),
    };
    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        let fs = FtpFs::connect(&c, &secret, false).await.unwrap();
        let t0 = Instant::now();
        for (path, body) in files.iter() {
            let f = fs.open(path).await.unwrap();
            assert_eq!(&f.read_at(0, 100).await.unwrap(), body);
        }
        // 40 ms a file is 2.4 s.
        let took = t0.elapsed();
        assert!(took < Duration::from_millis(1800), "{took:?}");
    });
}
