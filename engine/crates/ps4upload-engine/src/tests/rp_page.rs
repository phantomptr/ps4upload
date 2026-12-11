//! The app's Remote Play player on its socket (rp_page.rs), on a stand-in session.

use super::*;
use futures_util::{SinkExt, StreamExt};
use ps4upload_rp::{button, ControllerState, StreamSink};
use tokio_tungstenite::tungstenite::Message as TMsg;

type Ws =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

async fn open(a: SocketAddr, start: serde_json::Value) -> Ws {
    let (mut ws, _) = tokio_tungstenite::connect_async(format!("ws://{a}/api/ps4/rp/ws"))
        .await
        .unwrap();
    ws.send(TMsg::Text(start.to_string().into())).await.unwrap();
    ws
}

/// The next message that `want` takes; pings and the rest are passed over. None: closed.
async fn next<T>(ws: &mut Ws, mut want: impl FnMut(&TMsg) -> Option<T>) -> Option<T> {
    let look = async {
        while let Some(Ok(m)) = ws.next().await {
            if let Some(t) = want(&m) {
                return Some(t);
            }
        }
        None
    };
    tokio::time::timeout(Duration::from_secs(20), look)
        .await
        .expect("a message in time")
}

async fn next_text(ws: &mut Ws, key: &str) -> Option<serde_json::Value> {
    next(ws, |m| match m {
        TMsg::Text(t) => serde_json::from_str::<serde_json::Value>(t)
            .ok()
            .filter(|v| !v[key].is_null()),
        _ => None,
    })
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn a_player_starts_joins_moves_and_hears_the_end() {
    let st = state(None);
    let a = start(st.clone()).await;

    // Nothing to join, and nothing that can be started.
    let mut ws = open(a, json!({"host": "192.0.2.20", "attach_only": true})).await;
    let v = next_text(&mut ws, "stage").await.unwrap();
    assert_eq!(
        (v["stage"].as_str(), v["reason"].as_str()),
        (Some("ended"), Some("no session"))
    );
    let mut ws = open(
        a,
        json!({"host": "192.0.2.20", "regist_key": "", "rp_key": ""}),
    )
    .await;
    let v = next_text(&mut ws, "stage").await.unwrap();
    assert_eq!(v["stage"], "error", "{v}");
    let mut ws = open(a, json!({"fps": 60})).await;
    let v = next_text(&mut ws, "stage").await.unwrap();
    assert!(v["error"].as_str().unwrap().contains("bad start"), "{v}");

    // A session with that PS4, its stream side driven by hand.
    let (tx, pads) = std::sync::mpsc::channel::<ControllerState>();
    let shared = Arc::new(rp_ws::Shared::new());
    let session = Arc::new(rp::Session::new(
        st.rp.next_id(),
        "192.0.2.20",
        ps4upload_rp::StreamConfig::preset(720, 60),
        shared.clone(),
        tx,
        None,
    ));
    assert!(st.rp.insert(session.clone()).is_ok());
    let (_in_tx, in_rx) = std::sync::mpsc::channel();
    let mut sink = rp_ws::WsSink::new(shared.clone(), in_rx);
    sink.video(&[0, 0, 1, 0x67, 1], true);
    sink.video(&[0, 0, 1, 0x65, 1], false);

    // The console written with a port is that console.
    let mut one = open(a, json!({"host": "192.0.2.20:9130", "timing": true})).await;
    let kind = next(&mut one, |m| match m {
        TMsg::Binary(b) => Some(b[0]),
        _ => None,
    })
    .await;
    assert_eq!(kind, Some(0), "the video header");
    let v = next_text(&mut one, "stage").await.unwrap();
    assert_eq!(
        (v["stage"].as_str(), v["attached"].as_bool()),
        (Some("first_frame"), Some(true))
    );
    one.send(TMsg::Text(r#"{"ping":12.5}"#.into()))
        .await
        .unwrap();
    let v = next_text(&mut one, "pong").await.unwrap();
    assert_eq!(v["pong"], 12.5);
    assert!(v["engine_us"].as_u64().is_some());
    sink.video(&[0, 0, 1, 0x65, 2], false);
    let b = next(&mut one, |m| match m {
        TMsg::Binary(b) => Some(b.to_vec()),
        _ => None,
    })
    .await
    .unwrap();
    assert_eq!((b[0], &b[9..]), (7, &[0u8, 0, 1, 0x65, 2][..]));

    // Its controller plays, until the picture is off on this device.
    let until = |want: u32| {
        let pads = &pads;
        async move {
            for _ in 0..500 {
                if pads.try_iter().any(|p| p.buttons == want) {
                    return true;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            false
        }
    };
    let cross = json!({"pad": {"buttons": button::CROSS, "l2": 0, "r2": 0, "lx": 0, "ly": 0, "rx": 0, "ry": 0, "touch": null, "motion": null},
        "pad_from": {"inputs": ["keys"], "pads": []}});
    one.send(TMsg::Text(cross.to_string().into()))
        .await
        .unwrap();
    assert!(until(button::CROSS).await);
    let (_, v) = req(a, "GET", "/api/ps4/rp/controller", b"").await;
    assert_eq!(v["from"]["inputs"], json!(["keys"]), "{v}");
    let (code, v) = req(
        a,
        "POST",
        "/api/ps4/rp/picture",
        br#"{"host":"192.0.2.20","on":false}"#,
    )
    .await;
    assert_eq!((code, v["picture"].as_bool()), (200, Some(false)), "{v}");
    assert!(until(0).await, "what it held is let go");
    assert_eq!(
        next_text(&mut one, "picture").await.unwrap()["picture"],
        false
    );
    one.send(TMsg::Text(cross.to_string().into()))
        .await
        .unwrap();
    one.send(TMsg::Text(r#"{"ping":1}"#.into())).await.unwrap();
    next_text(&mut one, "pong").await.unwrap();
    assert!(
        pads.try_iter().all(|p| p.buttons == 0),
        "off: no controller"
    );
    one.send(TMsg::Text(r#"{"picture":true}"#.into()))
        .await
        .unwrap();
    assert_eq!(
        next_text(&mut one, "picture").await.unwrap()["picture"],
        true
    );

    // What runs, as the app looks for it.
    let (code, v) = req(a, "GET", "/api/ps4/rp/session?passive=1", b"").await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["host"], "192.0.2.20");
    assert_eq!(v["session"], session.id);
    assert_eq!(
        (v["playing"].as_bool(), v["attached"].as_bool()),
        (Some(true), Some(true))
    );
    assert_eq!(
        (v["stopping"].as_bool(), v["picture"].as_bool()),
        (Some(false), Some(true))
    );

    // A second window takes the stream; the first is told, and closed.
    let mut two = open(a, json!({"host": "192.0.2.20", "attach_only": true})).await;
    next_text(&mut two, "stage").await.unwrap();
    assert_eq!(
        next_text(&mut one, "stage").await.unwrap()["stage"],
        "moved"
    );
    assert!(next(&mut one, |m| matches!(m, TMsg::Text(_)).then_some(()))
        .await
        .is_none());

    // Stop, and the end.
    two.send(TMsg::Text(r#"{"stop":true}"#.into()))
        .await
        .unwrap();
    for _ in 0..500 {
        if shared.stop_requested() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(shared.stop_requested());
    shared.set_last_word(json!({"stage": "ended", "frames": 2, "reason": null}));
    shared.finish(None);
    let v = next_text(&mut two, "stage").await.unwrap();
    assert_eq!(
        (v["stage"].as_str(), v["frames"].as_u64()),
        (Some("ended"), Some(2))
    );
    let (_, v) = req(a, "GET", "/api/ps4/rp/session", b"").await;
    assert!(v["host"].is_null() && v["session"].is_null(), "{v}");
    let _ = sink.stopped();
}

/// The host's page hears the room: it is on the room's talk as the host from the moment it shows
/// the stream, in either form of the socket.
#[tokio::test(flavor = "multi_thread")]
async fn a_player_is_on_the_rooms_talk_as_the_host() {
    let st = state(None);
    let a = start(st.clone()).await;
    let (tx, _pads) = std::sync::mpsc::channel::<ControllerState>();
    let shared = Arc::new(rp_ws::Shared::new());
    let session = Arc::new(rp::Session::new(
        st.rp.next_id(),
        "192.0.2.21",
        ps4upload_rp::StreamConfig::preset(720, 60),
        shared.clone(),
        tx,
        None,
    ));
    assert!(st.rp.insert(session).is_ok());
    let mut ws = open(a, json!({"host": "192.0.2.21"})).await;
    ws.send(TMsg::Text(r#"{"ping":1}"#.into())).await.unwrap();
    next_text(&mut ws, "pong").await.unwrap();
    assert!(crate::join_comms::host_listens("192.0.2.21"));
    shared.finish(None);
    next_text(&mut ws, "stage").await.unwrap();
}

/// `GET /api/version` says whether HTTPS is on (`null`: off), for the "Open the secure version"
/// link.
#[tokio::test(flavor = "multi_thread")]
async fn the_version_says_whether_https_is_on() {
    let a = start(state(None)).await;
    let (code, v) = req(a, "GET", "/api/version", b"").await;
    assert_eq!(code, 200);
    assert!(v.get("https").is_some_and(|h| h.is_null()), "{v}");
}
