//! Reading one file from the PS4's FTP server (port 2121 on many jailbroken PS4s), for the bug
//! report when the helper does not answer: its start-up log says why. Read-only (anonymous
//! login, passive mode, RETR), every step bounded by [`STEP`]; the address the server names for
//! the data connection is ignored in favour of the console's own (servers often name 127.0.0.1).

use std::time::Duration;

use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio::time::timeout;

pub const FTP_PORT: u16 = 2121;
const STEP: Duration = Duration::from_secs(5);

fn err(msg: impl Into<String>) -> std::io::Error {
    std::io::Error::other(msg.into())
}

async fn reply<R: AsyncBufReadExt + Unpin>(r: &mut R) -> std::io::Result<(u16, String)> {
    // A multi-line reply ("123-...") ends with a line "123 ...".
    let mut first: Option<u16> = None;
    let mut all = String::new();
    loop {
        let mut line = String::new();
        let n = timeout(STEP, r.read_line(&mut line))
            .await
            .map_err(|_| err("the FTP server did not answer"))??;
        if n == 0 {
            return Err(err("the FTP server closed the connection"));
        }
        all.push_str(&line);
        let code: Option<u16> = line.get(..3).and_then(|c| c.parse().ok());
        if first.is_none() {
            first = code;
        }
        if code.is_some() && code == first && line.as_bytes().get(3) == Some(&b' ') {
            return Ok((code.unwrap_or(0), all));
        }
    }
}

/// The data port from a 227 reply: "227 Entering Passive Mode (h1,h2,h3,h4,p1,p2)".
pub fn pasv_port(text: &str) -> Option<u16> {
    let inner = text.split('(').nth(1)?.split(')').next()?;
    let n: Vec<u16> = inner
        .split(',')
        .filter_map(|x| x.trim().parse().ok())
        .collect();
    (n.len() == 6 && n[4] <= 255 && n[5] <= 255).then(|| n[4] * 256 + n[5])
}

/// The last `max` bytes of `path` on `host`'s FTP server at `port`.
pub async fn fetch_tail(host: &str, port: u16, path: &str, max: usize) -> std::io::Result<Vec<u8>> {
    if path.contains(['\r', '\n']) {
        return Err(err("bad path"));
    }
    let ctl = timeout(STEP, TcpStream::connect((host, port)))
        .await
        .map_err(|_| err("no FTP server"))??;
    let (rd, mut wr) = ctl.into_split();
    let mut rd = BufReader::new(rd);
    let (c, _) = reply(&mut rd).await?;
    if c != 220 {
        return Err(err(format!("FTP greeting {c}")));
    }
    let mut cmd = async |line: String| -> std::io::Result<(u16, String)> {
        wr.write_all(line.as_bytes()).await?;
        reply(&mut rd).await
    };
    let (c, _) = cmd("USER anonymous\r\n".into()).await?;
    if c == 331 {
        let (c, _) = cmd("PASS ps4upload@\r\n".into()).await?;
        if c != 230 && c != 202 {
            return Err(err(format!("FTP login {c}")));
        }
    } else if c != 230 {
        return Err(err(format!("FTP login {c}")));
    }
    let _ = cmd("TYPE I\r\n".into()).await?;
    let (c, text) = cmd("PASV\r\n".into()).await?;
    let dport = (c == 227)
        .then(|| pasv_port(&text))
        .flatten()
        .ok_or_else(|| err("FTP passive mode refused"))?;
    let mut data = timeout(STEP, TcpStream::connect((host, dport)))
        .await
        .map_err(|_| err("FTP data connection timed out"))??;
    let (c, _) = cmd(format!("RETR {path}\r\n")).await?;
    if c != 150 && c != 125 {
        return Err(err(format!("FTP RETR {c}")));
    }
    let mut out = Vec::new();
    let mut buf = vec![0u8; 64 << 10];
    loop {
        let n = timeout(STEP, data.read(&mut buf))
            .await
            .map_err(|_| err("FTP data stalled"))??;
        if n == 0 {
            break;
        }
        out.extend_from_slice(&buf[..n]);
        if out.len() > max * 4 {
            // Keep memory bounded on a huge file: only the end matters.
            out.drain(..out.len() - max);
        }
    }
    drop(data);
    let _ = cmd("QUIT\r\n".into()).await;
    if out.len() > max {
        out.drain(..out.len() - max);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    #[test]
    fn pasv() {
        assert_eq!(
            pasv_port("227 Entering Passive Mode (127,0,0,1,195,80)."),
            Some(195 * 256 + 80)
        );
        assert_eq!(pasv_port("227 nope"), None);
        assert_eq!(pasv_port("227 (1,2,3,4,999,1)"), None);
    }

    /// A tiny FTP server: anonymous login, PASV naming 127.0.0.1, RETR of one file.
    #[tokio::test]
    async fn fetches_the_end_of_a_file() {
        let ctl = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = ctl.local_addr().unwrap().port();
        let content: Vec<u8> = (0..5000u32).map(|i| b'a' + (i % 26) as u8).collect();
        let body = content.clone();
        tokio::spawn(async move {
            let (s, _) = ctl.accept().await.unwrap();
            let (r, mut w) = s.into_split();
            let mut r = BufReader::new(r);
            w.write_all(b"220-hello\r\n220 ready\r\n").await.unwrap();
            let data = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let dp = data.local_addr().unwrap().port();
            loop {
                let mut line = String::new();
                if r.read_line(&mut line).await.unwrap() == 0 {
                    break;
                }
                let up = line.to_ascii_uppercase();
                if up.starts_with("USER") {
                    w.write_all(b"331 pass\r\n").await.unwrap();
                } else if up.starts_with("PASS") {
                    w.write_all(b"230 in\r\n").await.unwrap();
                } else if up.starts_with("TYPE") {
                    w.write_all(b"200 ok\r\n").await.unwrap();
                } else if up.starts_with("PASV") {
                    w.write_all(
                        format!(
                            "227 Entering Passive Mode (127,0,0,1,{},{})\r\n",
                            dp / 256,
                            dp % 256
                        )
                        .as_bytes(),
                    )
                    .await
                    .unwrap();
                } else if up.starts_with("RETR") && line.contains("/data/ps4upload/startup.log") {
                    w.write_all(b"150 here\r\n").await.unwrap();
                    let (mut d, _) = data.accept().await.unwrap();
                    d.write_all(&body).await.unwrap();
                    drop(d);
                    w.write_all(b"226 done\r\n").await.unwrap();
                } else if up.starts_with("QUIT") {
                    w.write_all(b"221 bye\r\n").await.unwrap();
                    break;
                } else {
                    w.write_all(b"550 no\r\n").await.unwrap();
                }
            }
        });
        let got = fetch_tail("127.0.0.1", port, "/data/ps4upload/startup.log", 1000)
            .await
            .unwrap();
        assert_eq!(got, content[content.len() - 1000..]);
        assert!(fetch_tail("127.0.0.1", 1, "/x", 10).await.is_err());
    }
}
