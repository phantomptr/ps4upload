//! PS4Upload Play's Host with no helper on the PS4 (#1168): the engine sends its helper first,
//! once, so friends can have controllers of their own (Players 2-4), then hosting goes on.
//!
//! Sending a helper over one that runs is what takes a PS4 down, so this sends only when the PS4
//! itself says there is none: the helper's port (9130) and its "still running" port (9131) both
//! refuse the connection. A slow or silent PS4, one in rest mode, or anything else leaves
//! hosting as it was. Nor within two minutes of the last send (that one may still be starting),
//! or while PS4Upload works on that PS4. It then goes the way every helper send goes
//! (`POST /api/payload/send`: the loader lock, the gate of helper_send.rs), to the ELF loader on
//! 9021 only. One try per Host press.
//!
//! A room opens without the helper too (one friend plays on the stream's own controller, the
//! others watch), so a helper that could not be sent or did not start never stops hosting.

use std::time::Duration;

use axum::body::Bytes;
use axum::extract::{Query, State};
use tokio::net::TcpStream;

use crate::{helper_send, AppState};

/// How long a port is given to answer.
const PROBE: Duration = Duration::from_secs(2);
/// How long the helper is waited for once it was sent.
const READY_WAIT: Duration = Duration::from_secs(if cfg!(test) { 2 } else { 40 });
const READY_POLL: Duration = Duration::from_millis(if cfg!(test) { 50 } else { 1000 });

/// Whether `host` refuses connections on `port` (not: says nothing).
async fn refuses(host: &str, port: u16) -> bool {
    matches!(
        tokio::time::timeout(PROBE, TcpStream::connect((host, port))).await,
        Ok(Err(e)) if e.kind() == std::io::ErrorKind::ConnectionRefused
    )
}

/// Whether a Host press on `console` sends the helper first: the PS4 has none, and one may be
/// sent now.
pub(crate) async fn wanted(st: &AppState, console: &str) -> bool {
    if helper_send::sent_lately(console) || !helper_send::running_on(st, console).is_empty() {
        return false;
    }
    // The PS4 went silent right after a helper send lately: not again by itself.
    if crate::helper_silence::auto_send_refusal(console).is_some() {
        crate::log_at!(
            Info,
            "together",
            "play app: hosting on {console}: the helper is not sent by itself for now (the PS4 \
             stopped answering right after the last send)"
        );
        return false;
    }
    let host = ps4upload_ava1::client::host_of(console);
    refuses(&host, st.lifecycle.helper_port).await && refuses(&host, st.lifecycle.life_port).await
}

/// Sends the helper to `console`'s loader and waits until it answers. False: it was not sent, or
/// did not start in time (logged).
pub(crate) async fn start(st: &AppState, console: &str, loader: u16) -> bool {
    let q = crate::SendQuery {
        host: Some(console.to_string()),
        port: Some(loader),
        force: None,
        confirm: None,
    };
    let r = crate::payload_send(State(st.clone()), Query(q), Bytes::new()).await;
    if !r.status().is_success() {
        let body = axum::body::to_bytes(r.into_body(), 4096)
            .await
            .unwrap_or_default();
        crate::log_at!(
            Info,
            "together",
            "play app: hosting on {console}: the helper was not sent: {}",
            String::from_utf8_lossy(&body)
        );
        return false;
    }
    crate::helper_silence::mark_auto(console);
    let host = ps4upload_ava1::client::host_of(console);
    let until = tokio::time::Instant::now() + READY_WAIT;
    while tokio::time::Instant::now() < until {
        tokio::time::sleep(READY_POLL).await;
        let up = tokio::time::timeout(
            PROBE,
            TcpStream::connect((host.as_str(), st.lifecycle.helper_port)),
        )
        .await;
        if matches!(up, Ok(Ok(_))) {
            crate::log_at!(
                Info,
                "together",
                "play app: hosting on {console}: the helper is up"
            );
            return true;
        }
    }
    crate::log_at!(
        Warn,
        "together",
        "play app: hosting on {console}: the helper was sent but did not answer in {} s",
        READY_WAIT.as_secs()
    );
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;
    use std::sync::Arc;

    /// A port of 127.0.0.1 nothing listens on.
    fn closed() -> u16 {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap().port()
    }

    fn state_with(helper_port: u16, life_port: u16) -> AppState {
        let mut st = crate::tests::state(None);
        st.lifecycle = Arc::new(ps4upload_core::payload::Lifecycle {
            helper_port,
            life_port,
            ..(*st.lifecycle).clone()
        });
        st
    }

    #[tokio::test]
    async fn only_a_console_that_refuses_both_ports_gets_the_helper() {
        let c = "127.0.0.1";
        assert!(wanted(&state_with(closed(), closed()), c).await);
        // It answers: a helper runs.
        let up = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = up.local_addr().unwrap().port();
        assert!(!wanted(&state_with(port, closed()), c).await);
        // Its main port is shut but its process is not gone yet.
        assert!(!wanted(&state_with(closed(), port), c).await);
        // One went there moments ago and may still be starting.
        let late = "localhost";
        assert!(wanted(&state_with(closed(), closed()), late).await);
        helper_send::after_send_for_test(late);
        assert!(!wanted(&state_with(closed(), closed()), late).await);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn the_helper_is_sent_once_and_waited_for() {
        let dir = crate::test_tmp::temp_path(format!("ps4up-host-helper-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let elf = dir.join("ps4upload.elf");
        let image = b"\x7FELF..PS4UPLOAD_HELPER_VERSION=0.1.0;".to_vec();
        std::fs::write(&elf, &image).unwrap();
        // A stand-in loader: the helper's port opens once it has the whole file.
        let helper_port = closed();
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let loader = l.local_addr().unwrap().port();
        let h = std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            let mut v = Vec::new();
            s.read_to_end(&mut v).unwrap();
            (v, std::net::TcpListener::bind(("127.0.0.1", helper_port)))
        });
        let mut st = state_with(helper_port, closed());
        st.helper_elf = Some(elf.clone());
        assert!(start(&st, "127.0.0.1", loader).await);
        let (sent, _up) = h.join().unwrap();
        assert_eq!(sent, image);
        // No loader: not sent, and said so at once (hosting goes on without it).
        let mut st = state_with(closed(), closed());
        st.helper_elf = Some(elf);
        assert!(!start(&st, "127.0.0.1", closed()).await);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
