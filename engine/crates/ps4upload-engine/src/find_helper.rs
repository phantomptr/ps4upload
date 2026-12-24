//! Finding the PS4Upload helper by its own ports, for a PS4 that does not answer discovery (its
//! Remote Play is off) and to say which of the PS4s found run the helper.
//!
//! Only the helper's ports are opened: 9130, and 9131 ("still running"), which is closed again
//! with one line that says the version (`PS4Upload 0.0.9`; a helper from before that says
//! nothing). Never a loader's port: an empty connection there is harmful. A whole network is asked
//! at most [`AT_ONCE`] addresses at a time, within a time limit.

use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use tokio::io::AsyncReadExt;
use tokio::net::TcpStream;
use tokio::task::JoinSet;
use tokio::time::{timeout, timeout_at, Instant};

/// Addresses asked at once: well under a phone's limit on open sockets.
const AT_ONCE: usize = 96;
/// How long one address may take to answer.
const CONNECT: Duration = Duration::from_millis(500);
/// Ports no console, router or computer listens on.
const NOBODYS_PORTS: [u16; 2] = [47_113, 58_317];
/// How long the helper's line may take.
const LINE: Duration = Duration::from_millis(400);
/// Once a helper was found and the caller is in a hurry, how long the others are given.
const QUICK_GRACE: Duration = Duration::from_millis(250);

/// The helper's ports (tests use others).
#[derive(Clone, Copy, Debug)]
pub struct Ports {
    pub helper: u16,
    pub life: u16,
}

impl Ports {
    pub fn of(st: &crate::AppState) -> Ports {
        Ports {
            helper: st.lifecycle.helper_port,
            life: st.lifecycle.life_port,
        }
    }
}

/// A helper that runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Helper {
    /// Its version, from one that says it.
    pub version: Option<String>,
}

/// The version in the helper's line.
fn parse_line(line: &[u8]) -> Option<String> {
    let v = std::str::from_utf8(line)
        .ok()?
        .strip_prefix("PS4Upload ")?
        .split(['\r', '\n'])
        .next()?
        .trim();
    let ok = !v.is_empty()
        && v.len() <= 32
        && v.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'+'));
    ok.then(|| v.to_string())
}

/// Opens the "still running" port: `None` when it is shut, else what its line says.
async fn life_line(host: &str, port: u16) -> Option<Option<String>> {
    let mut s = match timeout(CONNECT, TcpStream::connect((host, port))).await {
        Ok(Ok(s)) => s,
        _ => return None,
    };
    let mut buf = [0u8; 64];
    let mut n = 0;
    let end = Instant::now() + LINE;
    while n < buf.len() && !buf[..n].contains(&b'\n') {
        match timeout_at(end, s.read(&mut buf[n..])).await {
            Ok(Ok(got)) if got > 0 => n += got,
            _ => break,
        }
    }
    Some(parse_line(&buf[..n]))
}

/// The version the helper on `host` says it is on its "still running" port. Only a helper that
/// keeps a list of devices says one.
pub async fn version_line(host: &str, ports: Ports) -> Option<String> {
    life_line(host, ports.life).await.flatten()
}

/// Whether whatever is at `host` takes a connection on any port, also on ones nobody uses: a VPN's
/// own server does, then never says a word. It is no PS4.
pub async fn answers_everything(host: &str) -> bool {
    answers_on_all(host, NOBODYS_PORTS).await
}

async fn answers_on_all(host: &str, ports: [u16; 2]) -> bool {
    let open = |port| async move {
        matches!(
            timeout(CONNECT, TcpStream::connect((host, port))).await,
            Ok(Ok(_))
        )
    };
    let (a, b) = tokio::join!(open(ports[0]), open(ports[1]));
    a && b
}

/// Whether the helper runs on `host`. Both of its ports have to be open: something else may
/// listen on one of them. One that does not say its version is only believed when the address does
/// not answer on every port.
pub async fn look(host: &str, ports: Ports) -> Option<Helper> {
    match timeout(CONNECT, TcpStream::connect((host, ports.helper))).await {
        Ok(Ok(_)) => {}
        _ => return None,
    }
    let version = life_line(host, ports.life).await?;
    if version.is_none() && answers_everything(host).await {
        ps4upload_core::clog!(Info, "net", "{host} answers on every port: not a PS4");
        return None;
    }
    Some(Helper { version })
}

/// The helpers among `hosts`, asked for at most `budget`. `quick`: the answer comes as soon as one
/// was found.
pub async fn sweep(
    hosts: Vec<Ipv4Addr>,
    ports: Ports,
    budget: Duration,
    quick: bool,
) -> Vec<(Ipv4Addr, Helper)> {
    let mut end = Instant::now() + budget;
    let turns = Arc::new(tokio::sync::Semaphore::new(AT_ONCE));
    let mut asks = JoinSet::new();
    for ip in hosts {
        let turns = turns.clone();
        asks.spawn(async move {
            let _turn = turns.acquire().await.ok()?;
            look(&ip.to_string(), ports).await.map(|h| (ip, h))
        });
    }
    let mut found = Vec::new();
    // Past the limit the asks still running are dropped (and so closed) with the set.
    while let Ok(Some(r)) = timeout_at(end, asks.join_next()).await {
        if let Ok(Some(hit)) = r {
            found.push(hit);
            if quick {
                end = end.min(Instant::now() + QUICK_GRACE);
            }
        }
    }
    found.sort_by_key(|(ip, _)| *ip);
    found
}

/// How long a sweep of `nets` networks of 254 addresses may take.
pub fn budget(wait: Duration, nets: usize) -> Duration {
    wait.max(Duration::from_millis(1800) * nets.max(1) as u32)
        .min(Duration::from_secs(5))
}

/// The addresses of `nets` to ask: never this device's own.
pub fn hosts_of(nets: &[[u8; 3]]) -> Vec<Ipv4Addr> {
    ps4upload_core::ddp::sweep_targets(nets, &ps4upload_core::ddp::local_private_ipv4s(), 0)
        .into_iter()
        .filter_map(|a| match a {
            SocketAddr::V4(a) => Some(*a.ip()),
            SocketAddr::V6(_) => None,
        })
        .collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use tokio::io::AsyncWriteExt;
    use tokio::net::TcpListener;

    /// A stand-in for the helper's two ports on loopback; its "still running" port says `line`.
    pub(crate) async fn stand_in(line: &'static [u8]) -> Ports {
        let helper = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let life = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let ports = Ports {
            helper: helper.local_addr().unwrap().port(),
            life: life.local_addr().unwrap().port(),
        };
        tokio::spawn(async move {
            loop {
                let _ = helper.accept().await;
            }
        });
        tokio::spawn(async move {
            while let Ok((mut s, _)) = life.accept().await {
                let _ = s.write_all(line).await;
            }
        });
        ports
    }

    #[test]
    fn the_line_gives_the_version_or_nothing() {
        assert_eq!(parse_line(b"PS4Upload 0.0.9\n").as_deref(), Some("0.0.9"));
        assert_eq!(
            parse_line(b"PS4Upload 1.2.3-beta.1\r\n").as_deref(),
            Some("1.2.3-beta.1")
        );
        for bad in [
            &b""[..],
            b"\n",
            b"PS4Upload \n",
            b"SSH-2.0-x\n",
            b"PS4Upload <b>\n",
            b"\xff\xfe",
        ] {
            assert_eq!(parse_line(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn a_sweep_has_a_limit() {
        let s = Duration::from_secs;
        assert_eq!(budget(Duration::from_millis(50), 1).as_millis(), 1800);
        assert_eq!(budget(s(3), 1), s(3));
        assert_eq!(budget(s(1), 4), s(5));
    }

    #[tokio::test]
    async fn an_address_that_takes_every_connection_is_told_from_one_with_open_ports() {
        let a = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let b = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let ports = [
            a.local_addr().unwrap().port(),
            b.local_addr().unwrap().port(),
        ];
        assert!(answers_on_all("127.0.0.1", ports).await);
        drop(b);
        assert!(!answers_on_all("127.0.0.1", ports).await);
        // This computer listens on neither of them.
        assert!(!answers_everything("127.0.0.1").await);
    }

    #[tokio::test]
    async fn a_helper_is_known_by_its_two_ports() {
        let new = stand_in(b"PS4Upload 0.0.9\n").await;
        let h = look("127.0.0.1", new).await.expect("found");
        assert_eq!(h.version.as_deref(), Some("0.0.9"));
        // One from before the line.
        let old = stand_in(b"").await;
        assert_eq!(look("127.0.0.1", old).await, Some(Helper { version: None }));
        assert_eq!(version_line("127.0.0.1", old).await, None);
        // Something else on the helper's port only.
        let shut = TcpListener::bind("127.0.0.1:0")
            .await
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let other = Ports { life: shut, ..new };
        assert_eq!(look("127.0.0.1", other).await, None);
        let hits = sweep(vec![Ipv4Addr::LOCALHOST], new, Duration::from_secs(3), true).await;
        assert_eq!(hits.len(), 1);
        assert!(sweep(vec![], new, Duration::from_secs(3), false)
            .await
            .is_empty());
    }
}
