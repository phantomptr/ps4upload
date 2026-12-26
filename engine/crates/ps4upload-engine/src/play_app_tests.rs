//! PS4Upload Play's channel: pairing, the token, what an app without one sees, and its intents.

use super::*;
use futures_util::{SinkExt, StreamExt};
use tokio_tungstenite::tungstenite::Message as TMsg;

type App =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

/// The tests share the engine's one hub: they take turns, each from a clean one.
use super::TEST_TURN as TURN;

/// A fresh hub kept in `dir` (None: in memory), with no AVA1 keys pinned.
fn reset(dir: Option<PathBuf>) {
    *TEST_DIR.lock().unwrap() = dir;
    *HUB.lock().unwrap() = None;
    TEST_KEYS.lock().unwrap().clear();
    TEST_IN_CONTAINER.store(false, Ordering::Relaxed);
}

/// The console at `addr` has the AVA1 key `key` (as if this engine pinned it there).
fn pin(addr: &str, key: &str) {
    TEST_KEYS
        .lock()
        .unwrap()
        .push((host_key(addr), key.to_string()));
}

const KEY_A: &str = "aa00000000000000000000000000000000000000000000000000000000000000";
const KEY_B: &str = "bb00000000000000000000000000000000000000000000000000000000000000";
const APP_ID: &str = "0123456789abcdef0123456789abcdef";

/// A pairing made earlier at `console` (with its key and the app's install id): the token.
fn paired_earlier(console: &str, key: Option<&str>, app_id: Option<&str>) -> String {
    with_hub(|h| {
        h.store().add(
            console,
            Some("Living room".into()),
            1,
            key.map(str::to_string),
            app_id.map(str::to_string),
        )
    })
    .unwrap()
    .1
}

async fn connect_hello(url: &str, hello: Value) -> App {
    let (mut ws, _) = tokio_tungstenite::connect_async(url).await.unwrap();
    ws.send(TMsg::Text(json!({ "hello": hello }).to_string().into()))
        .await
        .unwrap();
    ws
}

/// The next `play` event the engine published that has `key`, within 5 s.
async fn next_event(sub: &mut tokio::sync::broadcast::Receiver<Value>, key: &str) -> Value {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        let v = tokio::time::timeout_at(deadline, sub.recv())
            .await
            .unwrap_or_else(|_| panic!("no play event with {key} in time"))
            .unwrap();
        if v.get(key).is_some() {
            return v;
        }
    }
}

fn temp_dir(tag: &str) -> PathBuf {
    let d = crate::test_tmp::temp_path(format!(
        "ps4upload-play-app-{tag}-{}-{}",
        std::process::id(),
        random_hex(4).unwrap()
    ));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn local() -> (ConnectInfo<std::net::SocketAddr>, HeaderMap) {
    let mut h = HeaderMap::new();
    h.insert("host", "127.0.0.1:3000".parse().unwrap());
    (ConnectInfo("127.0.0.1:5555".parse().unwrap()), h)
}

async fn body(r: Response) -> (StatusCode, Value) {
    let status = r.status();
    let b = axum::body::to_bytes(r.into_body(), 1 << 20).await.unwrap();
    (status, serde_json::from_slice(&b).unwrap_or(Value::Null))
}

async fn type_code(code: &str) -> (StatusCode, Value) {
    let (ci, h) = local();
    body(
        pair(
            ci,
            h,
            Json(PairBody {
                code: code.to_string(),
            }),
        )
        .await,
    )
    .await
}

async fn serve() -> String {
    let app = router::<()>();
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(
            l,
            app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
        )
        .await
        .unwrap();
    });
    format!("ws://{addr}/api/play/app")
}

async fn connect(url: &str, token: Option<&str>) -> App {
    let (mut ws, _) = tokio_tungstenite::connect_async(url).await.unwrap();
    let hello = match token {
        Some(t) => json!({"hello": {"token": t, "v": "13.0.0"}}),
        None => json!({"hello": {"v": "13.0.0"}}),
    };
    ws.send(TMsg::Text(hello.to_string().into())).await.unwrap();
    ws
}

/// The next text message with `key`, within 5 s.
async fn next_with(ws: &mut App, key: &str) -> Value {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        let m = tokio::time::timeout_at(deadline, ws.next())
            .await
            .unwrap_or_else(|_| panic!("no message with {key} in time"));
        match m {
            Some(Ok(TMsg::Text(t))) => {
                let v: Value = serde_json::from_str(t.as_str()).unwrap();
                if v.get(key).is_some() {
                    return v;
                }
            }
            Some(Ok(_)) => {}
            other => panic!("closed waiting for {key}: {other:?}"),
        }
    }
}

async fn send(ws: &mut App, v: Value) {
    ws.send(TMsg::Text(v.to_string().into())).await.unwrap();
}

/// Pairs a new app from this computer: its socket and token.
async fn paired_app(url: &str) -> (App, String) {
    let mut app = connect(url, None).await;
    assert_eq!(next_with(&mut app, "doc").await["doc"]["paired"], false);
    send(&mut app, json!({"pair": {}})).await;
    let p = next_with(&mut app, "pairing").await;
    let code = p["pairing"]["code"].as_str().unwrap().to_string();
    assert_eq!(code.len(), CODE_LEN);
    assert_eq!(p["pairing"]["expires_in_s"], PAIR_CODE_TTL.as_secs());
    // Typed as people read it, with the dash and in small letters.
    let typed = crate::join::code_display(&code).to_lowercase();
    let (st, v) = type_code(&typed).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["console"], "127.0.0.1");
    let got = next_with(&mut app, "paired").await;
    assert_eq!(got["paired"]["id"], v["id"]);
    let token = got["paired"]["token"].as_str().unwrap().to_string();
    assert_eq!(token.len(), 64);
    (app, token)
}

#[test]
fn a_store_keeps_only_the_tokens_hash_and_reads_it_back_after_a_restart() {
    let dir = temp_dir("store");
    let path = dir.join(PAIRED_FILE);
    let mut s = Store::open(Some(path.clone()));
    let (id, token) = s
        .add("192.168.1.50", Some("Living room".into()), 7, None, None)
        .unwrap();
    assert_eq!(s.check(&token).map(|a| a.id.clone()), Some(id.clone()));
    assert!(s.check("0".repeat(64).as_str()).is_none());
    assert!(s.check("").is_none());
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(!text.contains(&token), "the token itself is never kept");
    assert!(text.contains(&sha256_hex(&token)));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    // A restart: the same token still works, for the same console.
    let s = Store::open(Some(path.clone()));
    let a = s.check(&token).unwrap();
    assert_eq!(
        (a.id.as_str(), a.console.as_str()),
        (id.as_str(), "192.168.1.50")
    );
    assert_eq!(a.name.as_deref(), Some("Living room"));
    // Unpaired: gone, after a restart too.
    let mut s = Store::open(Some(path.clone()));
    assert!(s.remove(&id).unwrap());
    assert!(!s.remove(&id).unwrap());
    assert!(Store::open(Some(path.clone())).check(&token).is_none());
    // A damaged file is set aside, not written over.
    std::fs::write(&path, b"{not json").unwrap();
    assert!(Store::open(Some(path.clone())).apps.is_empty());
    assert!(path.with_extension("json.bad").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_store_holds_so_many_apps_and_the_one_seen_longest_ago_makes_room() {
    let mut s = Store::open(None);
    let first = s.add("10.0.0.1", None, 1, None, None).unwrap();
    for i in 0..MAX_PAIRED {
        s.add(&format!("10.0.1.{i}"), None, 100 + i as u64, None, None)
            .unwrap();
    }
    assert_eq!(s.apps.len(), MAX_PAIRED);
    assert!(s.check(&first.1).is_none());
}

#[test]
fn the_log_says_which_news_and_never_what_is_in_it() {
    let doc =
        json!({"console": "192.168.1.50", "doc": {"together": {"guests": [{"name": "Mia"}]}}});
    assert_eq!(publish_line("play", &doc), "play app: play doc");
    let code = json!({"pair_waiting": {"console": "192.168.1.50", "code_display": "KMX-4R7"}});
    assert_eq!(publish_line("play", &code), "play app: play pair_waiting");
}

#[test]
fn ten_wrong_codes_lock_pairing_and_void_the_codes_waiting() {
    let mut p = Pairing::default();
    let t = Instant::now();
    let (tx, _rx) = mpsc::channel(4);
    let ip: IpAddr = "192.168.1.50".parse().unwrap();
    let (code, _) = p.request("192.168.1.50", ip, 1, tx, t).unwrap();
    for i in 1..BAD_CODES_BEFORE_LOCK {
        assert_eq!(
            p.confirm("ZZZZZZ", t).err(),
            Some(ConfirmErr::Wrong(BAD_CODES_BEFORE_LOCK - i))
        );
    }
    assert_eq!(
        p.confirm("ZZZZZZ", t).err(),
        Some(ConfirmErr::Locked(PAIR_LOCK.as_secs()))
    );
    // Locked: even the right code does nothing now, and it is void after.
    assert!(matches!(p.confirm(&code, t), Err(ConfirmErr::Locked(_))));
    let later = t + PAIR_LOCK + Duration::from_secs(1);
    assert_eq!(p.confirm(&code, later).err(), Some(ConfirmErr::Wrong(9)));
    assert_eq!(p.locked_s(later), None);
}

#[test]
fn codes_expire_are_one_per_console_and_asking_is_limited_per_address() {
    let mut p = Pairing::default();
    let t = Instant::now();
    let ip: IpAddr = "192.168.1.50".parse().unwrap();
    let (tx, _rx) = mpsc::channel(4);
    let (a, _) = p.request("192.168.1.50", ip, 1, tx.clone(), t).unwrap();
    // The same console asks again: the first code stops working.
    let (b, _) = p.request("192.168.1.50", ip, 2, tx.clone(), t).unwrap();
    assert_eq!(p.pending.len(), 1);
    assert_ne!(a, b);
    // A third ask this minute still gets a code; a fourth is too many.
    assert!(p.request("192.168.1.50", ip, 3, tx.clone(), t).is_ok());
    assert_eq!(
        p.request("192.168.1.50", ip, 4, tx.clone(), t).err(),
        Some("slow_down")
    );
    // An expired code does not pair.
    let mut p = Pairing::default();
    let (c, _) = p.request("192.168.1.51", ip, 1, tx, t).unwrap();
    assert!(p
        .confirm(&c, t + PAIR_CODE_TTL + Duration::from_secs(1))
        .is_err());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_app_pairs_with_the_code_on_the_tv_and_its_token_works_after_a_restart() {
    let _turn = TURN.lock().await;
    let dir = temp_dir("pair");
    reset(Some(dir.clone()));
    let url = serve().await;
    let (mut app, token) = paired_app(&url).await;
    // Paired: the full status.
    let d = next_with(&mut app, "doc").await;
    assert_eq!(d["doc"]["paired"], true, "{d}");
    assert!(d["doc"]["together"].is_object());
    assert_eq!(d["doc"]["console"]["addr"], "127.0.0.1");
    // No helper heard from: its version and app API are not known (null, not missing).
    assert!(d["doc"]["helper"]["version"].is_null(), "{d}");
    assert!(d["doc"]["helper"].get("app_api").is_some());
    // Listed for PS4Upload, connected, never with its token.
    let (ci, h) = local();
    let (_, list) = body(paired(ci, h).await).await;
    assert_eq!(list["apps"][0]["connected"], true, "{list}");
    assert!(!list.to_string().contains(&token));
    drop(app);
    // The engine restarts: the token still works.
    reset(Some(dir.clone()));
    let mut again = connect(&url, Some(&token)).await;
    let d = next_with(&mut again, "doc").await;
    assert_eq!(d["doc"]["paired"], true, "{d}");
    // Unpaired from PS4Upload: the app is told at once and sees only the minimal status.
    let id = list["apps"][0]["id"].as_str().unwrap().to_string();
    let (ci, h) = local();
    let (_, r) = body(unpair(ci, h, Json(UnpairBody { id })).await).await;
    assert_eq!(r["ok"], true);
    assert_eq!(next_with(&mut again, "auth").await["auth"], "revoked");
    let d = next_with(&mut again, "doc").await;
    assert_eq!(d["doc"]["paired"], false);
    // …and the token no longer works.
    let mut third = connect(&url, Some(&token)).await;
    assert_eq!(next_with(&mut third, "auth").await["auth"], "invalid");
    reset(None);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_app_unpaired_without_hearing_of_it_does_nothing_more() {
    let _turn = TURN.lock().await;
    reset(None);
    let url = serve().await;
    let (mut app, _) = paired_app(&url).await;
    assert_eq!(next_with(&mut app, "doc").await["doc"]["paired"], true);
    // Its pairing is gone and the word of it never reached its socket.
    with_hub(|h| h.store().apps.clear());
    send(
        &mut app,
        json!({"decide": {"ask": 1, "allow": true}, "req": 7}),
    )
    .await;
    assert_eq!(next_with(&mut app, "auth").await["auth"], "revoked");
    let d = next_with(&mut app, "done").await;
    assert_eq!(d["error"], "not_paired", "{d}");
    reset(None);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_app_without_a_token_gets_only_that_the_engine_is_there() {
    let _turn = TURN.lock().await;
    reset(None);
    let console = "127.0.0.1";
    let _rx = crate::join::test_party_with_ask(console, 9_001, "Secret Friend");
    let url = serve().await;
    let mut app = connect(&url, None).await;
    let d = next_with(&mut app, "doc").await;
    assert_eq!(
        d,
        json!({"doc": {"engine": true, "version": env!("CARGO_PKG_VERSION"), "paired": false}})
    );
    // Asking for anything else is refused, and nothing about the party leaks.
    send(
        &mut app,
        json!({"decide": {"ask": 9_001, "allow": true}, "req": 3}),
    )
    .await;
    let r = next_with(&mut app, "done").await;
    assert_eq!(
        r,
        json!({"done": "decide", "ok": false, "error": "not_paired", "req": 3})
    );
    let mut wrong = connect(&url, Some(&"ab".repeat(32))).await;
    assert_eq!(next_with(&mut wrong, "auth").await["auth"], "invalid");
    let d = next_with(&mut wrong, "doc").await;
    assert!(!d.to_string().contains("Secret Friend"));
    assert!(d["doc"].get("together").is_none());
    crate::join::test_close_party(console);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ten_wrong_codes_typed_in_ps4upload_lock_pairing() {
    let _turn = TURN.lock().await;
    reset(None);
    let url = serve().await;
    let mut app = connect(&url, None).await;
    next_with(&mut app, "doc").await;
    send(&mut app, json!({"pair": {}})).await;
    let code = next_with(&mut app, "pairing").await["pairing"]["code"]
        .as_str()
        .unwrap()
        .to_string();
    // Not a code at all: refused without counting.
    assert_eq!(type_code("hello!").await.1["error"], "code");
    let wrong = if code == "AAAAAA" { "BBBBBB" } else { "AAAAAA" };
    for left in (1..BAD_CODES_BEFORE_LOCK).rev() {
        let (st, v) = type_code(wrong).await;
        assert_eq!(st, StatusCode::BAD_REQUEST);
        assert_eq!(v["tries_left"], left);
    }
    let (st, v) = type_code(wrong).await;
    assert_eq!(st, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(v["error"], "locked");
    // The right code no longer pairs either, and the app is never sent a token.
    let (st, _) = type_code(&code).await;
    assert_eq!(st, StatusCode::TOO_MANY_REQUESTS);
    let (ci, h) = local();
    let (_, list) = body(paired(ci, h).await).await;
    assert!(list["locked_s"].as_u64().is_some_and(|s| s > 0), "{list}");
    assert_eq!(list["apps"], json!([]));
    // An app asking for a code meanwhile is told.
    send(&mut app, json!({"pair": {}, "req": 1})).await;
    assert_eq!(next_with(&mut app, "done").await["error"], "locked");
    reset(None);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_first_answer_to_an_ask_wins() {
    let _turn = TURN.lock().await;
    reset(None);
    let console = "127.0.0.1";
    let rx = crate::join::test_party_with_ask(console, 9_002, "Sam");
    let url = serve().await;
    let (mut app, _token) = paired_app(&url).await;
    let d = next_with(&mut app, "doc").await;
    assert_eq!(d["doc"]["together"]["pending"][0]["name"], "Sam", "{d}");
    assert!(d["doc"]["together"]["invite"]["code"].is_string());
    send(
        &mut app,
        json!({"decide": {"ask": 9_002, "allow": true}, "req": 1}),
    )
    .await;
    let r = next_with(&mut app, "done").await;
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(rx.await.unwrap(), crate::join::Decision::Allow);
    // A second answer (here, or from PS4Upload) is too late.
    send(
        &mut app,
        json!({"decide": {"ask": 9_002, "allow": false}, "req": 2}),
    )
    .await;
    let r = next_with(&mut app, "done").await;
    assert_eq!(r["error"], "already_answered");
    assert_eq!(r["req"], 2);
    assert_eq!(
        crate::join::decide_on(console, 9_002, crate::join::Decision::Allow),
        Err("already_answered")
    );
    // The app's own state shows in the status.
    send(
        &mut app,
        json!({"app": {"open": true, "foreground": true, "v": "13.0.0"}}),
    )
    .await;
    next_with(&mut app, "done").await;
    let mut seen = false;
    for _ in 0..20 {
        let d = next_with(&mut app, "doc").await;
        if d["doc"]["app"]["foreground"] == true {
            assert_eq!(d["doc"]["app"]["v"], "13.0.0");
            seen = true;
            break;
        }
    }
    assert!(seen);
    crate::join::test_close_party(console);
    reset(None);
}

#[test]
fn the_steady_status_leaves_out_what_changes_all_the_time() {
    let v = json!({"a": 1, "together": {"guests": [{"rtt_ms": 30, "name": "x"}],
        "invite": {"expires_in_s": 100, "code": "C"}}});
    assert_eq!(
        steady(&v),
        json!({"a": 1, "together": {"guests": [{"name": "x"}], "invite": {"code": "C"}}})
    );
}

#[test]
fn an_app_on_a_mapped_address_is_its_ipv4_console() {
    assert_eq!(
        console_of("::ffff:192.168.1.50".parse().unwrap()),
        "192.168.1.50"
    );
    assert_eq!(console_of("192.168.1.50".parse().unwrap()), "192.168.1.50");
}

#[test]
fn the_hello_keeps_a_usable_install_id_and_drops_anything_else() {
    let h = |v: Value| parse_hello(&json!({ "hello": v })).unwrap();
    assert_eq!(h(json!({"app_id": APP_ID})).app_id.as_deref(), Some(APP_ID));
    // base64url of 16 bytes (22 characters) is an install id too.
    assert!(h(json!({"app_id": "AbCdEfGhIjKlMnOpQrSt-_"}))
        .app_id
        .is_some());
    for bad in [
        json!("short"),
        json!("x".repeat(65)),
        json!("0123456789abcdef0123456789abcde!"),
        json!(12),
    ] {
        assert_eq!(h(json!({ "app_id": bad })).app_id, None, "{bad}");
    }
    assert_eq!(h(json!({})), Hello::default());
    assert!(parse_hello(&json!({"hi": {}})).is_none());
}

#[test]
fn a_paired_apps_file_from_before_still_reads_and_learns_the_new_fields() {
    let dir = temp_dir("old-file");
    let path = dir.join(PAIRED_FILE);
    let token = "ab".repeat(32);
    // What 13.0.0's first builds wrote: no console key, no install id.
    let old = json!({"version": 1, "apps": [{
        "id": "0a0b0c0d",
        "token_sha256": sha256_hex(&token),
        "console": "192.168.1.50",
        "name": "Living room",
        "paired_unix": 5,
        "last_seen_unix": null,
    }]});
    std::fs::write(&path, old.to_string()).unwrap();
    let mut s = Store::open(Some(path.clone()));
    let a = s.check(&token).unwrap().clone();
    assert_eq!(
        (a.console_key.as_deref(), a.app_id.as_deref()),
        (None, None)
    );
    // Seen again: what it did not have is kept from now on, and survives a restart.
    s.seen(&a.id, 9, Some(KEY_A.into()), Some(APP_ID.into()));
    let a = Store::open(Some(path.clone()))
        .check(&token)
        .unwrap()
        .clone();
    assert_eq!(a.console_key.as_deref(), Some(KEY_A));
    assert_eq!(a.app_id.as_deref(), Some(APP_ID));
    assert_eq!(a.last_seen_unix, Some(9));
    // …but never replaced once known.
    s.seen(&a.id, 10, Some(KEY_B.into()), Some("z".repeat(32)));
    let a = s.check(&token).unwrap();
    assert_eq!(a.console_key.as_deref(), Some(KEY_A));
    assert_eq!(a.app_id.as_deref(), Some(APP_ID));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_same_app_paired_again_replaces_its_old_pairing() {
    let mut s = Store::open(None);
    let (_, first) = s
        .add("10.0.0.1", None, 1, None, Some(APP_ID.into()))
        .unwrap();
    let (_, other) = s.add("10.0.0.2", None, 1, None, None).unwrap();
    let (_, second) = s
        .add("10.0.0.1", None, 2, None, Some(APP_ID.into()))
        .unwrap();
    assert!(s.check(&first).is_none());
    assert!(s.check(&second).is_some());
    assert!(s.check(&other).is_some());
    assert_eq!(s.apps.len(), 2);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_console_that_moved_keeps_its_pairing_when_its_ava1_key_proves_it() {
    let _turn = TURN.lock().await;
    reset(None);
    let url = serve().await;
    // Paired at 192.168.1.50; the same console (the same AVA1 key) now answers at 127.0.0.1.
    let token = paired_earlier("192.168.1.50", Some(KEY_A), None);
    pin("127.0.0.1", KEY_A);
    let mut app = connect(&url, Some(&token)).await;
    let d = next_with(&mut app, "doc").await;
    assert_eq!(d["doc"]["paired"], true, "{d}");
    assert_eq!(d["doc"]["console"]["addr"], "127.0.0.1");
    let a = with_hub(|h| h.store().check(&token).cloned()).unwrap();
    assert_eq!(a.console, "127.0.0.1", "re-bound to the new address");
    // A token whose console has another key than the one at this address: another console, even
    // with the same install id.
    let other = paired_earlier("192.168.1.60", Some(KEY_B), Some(APP_ID));
    let mut app2 = connect_hello(&url, json!({"token": other, "app_id": APP_ID})).await;
    assert_eq!(next_with(&mut app2, "auth").await["auth"], "other_console");
    assert_eq!(next_with(&mut app2, "doc").await["doc"]["paired"], false);
    let b = with_hub(|h| h.store().check(&other).cloned()).unwrap();
    assert_eq!(b.console, "192.168.1.60", "left where it was");
    reset(None);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_moved_console_with_no_key_is_confirmed_in_ps4upload_with_one_click() {
    let _turn = TURN.lock().await;
    reset(None);
    let url = serve().await;
    let token = paired_earlier("192.168.1.50", None, Some(APP_ID));
    let mut sub = test_events().subscribe();
    let mut app = connect_hello(&url, json!({"token": token, "app_id": APP_ID})).await;
    assert_eq!(next_with(&mut app, "auth").await["auth"], "confirm_move");
    assert_eq!(next_with(&mut app, "doc").await["doc"]["paired"], false);
    // PS4Upload's own feed is told, and lists it.
    let ev = next_event(&mut sub, "moved").await;
    assert_eq!(
        ev["moved"],
        json!({"console": "127.0.0.1", "id": ev["moved"]["id"], "name": "Living room",
            "addr_old": "192.168.1.50", "addr_new": "127.0.0.1"})
    );
    let (ci, hd) = local();
    let (_, list) = body(paired(ci, hd).await).await;
    assert_eq!(list["moves"][0]["addr_new"], "127.0.0.1", "{list}");
    assert_eq!(list["moves"][0]["addr_old"], "192.168.1.50");
    // Not moved until confirmed.
    let a = with_hub(|h| h.store().check(&token).cloned()).unwrap();
    assert_eq!(a.console, "192.168.1.50");
    // From another computer: refused.
    let lan = ConnectInfo("192.168.1.9:5555".parse().unwrap());
    let mut lan_h = HeaderMap::new();
    lan_h.insert("host", "192.168.1.2:3000".parse().unwrap());
    let r = moved(
        lan,
        lan_h,
        Json(MovedBody {
            console_old: None,
            addr: "127.0.0.1".into(),
            ok: true,
        }),
    )
    .await;
    assert!(!r.status().is_success());
    // One click here: moved, and the app is told at once.
    let (ci, hd) = local();
    let (st, v) = body(
        moved(
            ci,
            hd,
            Json(MovedBody {
                console_old: Some("192.168.1.50".into()),
                addr: "127.0.0.1".into(),
                ok: true,
            }),
        )
        .await,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["moved"], true);
    assert_eq!(v["console"], "127.0.0.1");
    assert_eq!(next_with(&mut app, "auth").await["auth"], "moved");
    let d = next_with(&mut app, "doc").await;
    assert_eq!(d["doc"]["paired"], true, "{d}");
    // Nothing waits any more; the token works here from now on.
    let (ci, hd) = local();
    let (st, v) = body(
        moved(
            ci,
            hd,
            Json(MovedBody {
                console_old: None,
                addr: "127.0.0.1".into(),
                ok: true,
            }),
        )
        .await,
    )
    .await;
    assert_eq!(
        (st, v["error"].as_str()),
        (StatusCode::NOT_FOUND, Some("not_waiting"))
    );
    let mut again = connect_hello(&url, json!({"token": token, "app_id": APP_ID})).await;
    assert_eq!(next_with(&mut again, "doc").await["doc"]["paired"], true);
    reset(None);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_moved_console_needs_the_same_install_id_and_can_be_refused() {
    let _turn = TURN.lock().await;
    reset(None);
    let url = serve().await;
    let token = paired_earlier("192.168.1.50", None, Some(APP_ID));
    // No install id, or another one: another console (as before).
    for hello in [
        json!({"token": token}),
        json!({"token": token, "app_id": "f".repeat(32)}),
    ] {
        let mut app = connect_hello(&url, hello).await;
        assert_eq!(next_with(&mut app, "auth").await["auth"], "other_console");
    }
    // A pairing that never had an install id is never offered.
    let plain = paired_earlier("192.168.1.51", None, None);
    let mut app = connect_hello(&url, json!({"token": plain, "app_id": APP_ID})).await;
    assert_eq!(next_with(&mut app, "auth").await["auth"], "other_console");
    // Refused in PS4Upload: the app is told it is another console; nothing moved.
    let mut app = connect_hello(&url, json!({"token": token, "app_id": APP_ID})).await;
    assert_eq!(next_with(&mut app, "auth").await["auth"], "confirm_move");
    let (ci, hd) = local();
    let (st, v) = body(
        moved(
            ci,
            hd,
            Json(MovedBody {
                console_old: None,
                addr: "127.0.0.1".into(),
                ok: false,
            }),
        )
        .await,
    )
    .await;
    assert_eq!((st, v["moved"].as_bool()), (StatusCode::OK, Some(false)));
    assert_eq!(next_with(&mut app, "auth").await["auth"], "other_console");
    let a = with_hub(|h| h.store().check(&token).cloned()).unwrap();
    assert_eq!(a.console, "192.168.1.50");
    reset(None);
}

async fn click_pair(console: &str) -> (StatusCode, Value) {
    let (ci, h) = local();
    body(
        pair_confirm(
            ci,
            h,
            Json(PairConfirmBody {
                console: console.to_string(),
            }),
        )
        .await,
    )
    .await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_code_on_the_tv_is_offered_to_ps4upload_and_pairs_with_one_click() {
    let _turn = TURN.lock().await;
    reset(None);
    let url = serve().await;
    let mut sub = test_events().subscribe();
    let mut feed = HashMap::new();
    // Nothing waits: nothing to click.
    let (st, v) = click_pair("127.0.0.1").await;
    assert_eq!(
        (st, v["error"].as_str()),
        (StatusCode::NOT_FOUND, Some("not_waiting"))
    );
    let mut app = connect_hello(&url, json!({"app_id": APP_ID})).await;
    next_with(&mut app, "doc").await;
    send(&mut app, json!({"pair": {}})).await;
    let code = next_with(&mut app, "pairing").await["pairing"]["code"]
        .as_str()
        .unwrap()
        .to_string();
    let shown = crate::join::code_display(&code);
    // PS4Upload's own feed and list show the code to compare.
    waiting_round(&mut feed, Instant::now());
    let ev = next_event(&mut sub, "pair_waiting").await;
    assert_eq!(ev["pair_waiting"]["console"], "127.0.0.1");
    assert_eq!(ev["pair_waiting"]["code_display"], shown.as_str());
    // Told once, not every look.
    waiting_round(&mut feed, Instant::now());
    let (ci, h) = local();
    let (_, list) = body(paired(ci, h).await).await;
    assert_eq!(list["waiting"][0]["code_display"], shown.as_str(), "{list}");
    assert!(list["waiting"][0].get("name").is_some());
    // From another computer: refused, and the code still waits.
    let lan = ConnectInfo("192.168.1.9:5555".parse().unwrap());
    let mut lan_h = HeaderMap::new();
    lan_h.insert("host", "192.168.1.2:3000".parse().unwrap());
    let r = pair_confirm(
        lan,
        lan_h,
        Json(PairConfirmBody {
            console: "127.0.0.1".into(),
        }),
    )
    .await;
    assert!(!r.status().is_success());
    // One click: paired exactly as typing the code would, install id kept.
    let (st, v) = click_pair("127.0.0.1").await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["console"], "127.0.0.1");
    let got = next_with(&mut app, "paired").await;
    assert_eq!(got["paired"]["id"], v["id"]);
    let token = got["paired"]["token"].as_str().unwrap().to_string();
    let a = with_hub(|h| h.store().check(&token).cloned()).unwrap();
    assert_eq!(a.app_id.as_deref(), Some(APP_ID));
    assert_eq!(next_with(&mut app, "doc").await["doc"]["paired"], true);
    // The code no longer waits: the feed says so, and a second click finds nothing.
    waiting_round(&mut feed, Instant::now());
    let ev = next_event(&mut sub, "pair_ended").await;
    assert_eq!(ev["pair_ended"]["console"], "127.0.0.1");
    let (st, _) = click_pair("127.0.0.1").await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    // The code typed by hand still works too.
    let (_app2, _token2) = paired_app(&url).await;
    reset(None);
}

#[test]
fn a_click_is_not_a_guess_but_a_lock_still_holds() {
    let mut p = Pairing::default();
    let t = Instant::now();
    let (tx, _rx) = mpsc::channel(4);
    let ip: IpAddr = "192.168.1.50".parse().unwrap();
    p.request("192.168.1.50", ip, 1, tx, t).unwrap();
    // Clicking a console with nothing waiting does not count toward the lock.
    for _ in 0..BAD_CODES_BEFORE_LOCK + 2 {
        assert!(matches!(
            p.take("192.168.1.51", t),
            Err(ConfirmErr::Wrong(_))
        ));
    }
    assert_eq!(p.locked_s(t), None);
    // Locked by wrong codes typed: a click waits too.
    for _ in 0..BAD_CODES_BEFORE_LOCK {
        let _ = p.confirm("ZZZZZZ", t);
    }
    assert!(matches!(
        p.take("192.168.1.50", t),
        Err(ConfirmErr::Locked(_))
    ));
}

#[test]
fn a_grant_is_renewed_while_handed_and_works_once_for_its_console() {
    let mut h = Hub::default();
    let t = Instant::now();
    let (g, ttl) = h.grant_for("192.168.1.50", Some(KEY_A.into()), t).unwrap();
    assert_eq!(ttl, GRANT_TTL.as_secs());
    // 32 random bytes, base64url without padding.
    assert_eq!(g.len(), 64);
    assert!(g.bytes().all(|c| c.is_ascii_hexdigit()));
    assert!(valid_grant(&g));
    // Handed again later: the same grant, good for another full TTL.
    let later = t + GRANT_RENEW;
    let (g2, _) = h.grant_for("192.168.1.50:9130", None, later).unwrap();
    assert_eq!(g, g2);
    let near_end = t + GRANT_TTL + Duration::from_secs(60);
    // Another console's grant is another one.
    let (other, _) = h.grant_for("192.168.1.60", None, t).unwrap();
    assert_ne!(g, other);
    // From another console: refused, and used up all the same.
    assert_eq!(
        h.take_grant(&other, Some("192.168.1.50"), None, t),
        Err(GrantErr::WrongConsole)
    );
    assert_eq!(
        h.take_grant(&other, Some("192.168.1.60"), None, t),
        Err(GrantErr::Unknown)
    );
    // Its own console, after the first TTL (it was renewed): works, once.
    assert_eq!(
        h.take_grant(&g, Some("192.168.1.50"), None, near_end),
        Ok("192.168.1.50".to_string())
    );
    assert_eq!(
        h.take_grant(&g, Some("192.168.1.50"), None, near_end),
        Err(GrantErr::Unknown)
    );
    // Past its time: expired (and gone).
    let (g3, _) = h.grant_for("192.168.1.50", None, t).unwrap();
    assert_ne!(g3, g);
    let past = t + GRANT_TTL + Duration::from_secs(1);
    assert_eq!(
        h.take_grant(&g3, Some("192.168.1.50"), None, past),
        Err(GrantErr::Expired)
    );
    // The same console at another address (its tailnet one: the same AVA1 key) is it.
    let (g4, _) = h.grant_for("192.168.1.50", Some(KEY_A.into()), t).unwrap();
    assert_eq!(
        h.take_grant(&g4, Some("100.64.0.9"), Some(KEY_A), t),
        Ok("192.168.1.50".to_string())
    );
    let (g5, _) = h.grant_for("192.168.1.50", Some(KEY_A.into()), t).unwrap();
    assert_eq!(
        h.take_grant(&g5, Some("100.64.0.9"), Some(KEY_B), t),
        Err(GrantErr::WrongConsole)
    );
    assert_eq!(
        h.take_grant("x".repeat(43).as_str(), Some("192.168.1.50"), None, t),
        Err(GrantErr::Unknown)
    );
}

#[test]
fn the_helpers_hello_says_where_the_app_reaches_this_engine() {
    let v = hello_body(19310);
    assert_eq!(v["play"]["port"], 19310);
    assert_eq!(v["play"]["join_ws"], "/api/join/ws");
    assert_eq!(v["play"]["app_ws"], "/api/play/app");
    assert_eq!(v["app"], env!("CARGO_PKG_VERSION"));
    assert!(matches!(v["kind"].as_str(), Some("desktop" | "docker")));
    // The helper keeps names up to 63 bytes and versions up to 23.
    assert!(v["name"].as_str().unwrap().len() <= 63);
    assert!(v["app"].as_str().unwrap().len() <= 23);
    // The helper's method numbers.
    assert_eq!((METHOD_MESH_HELLO, METHOD_PLAY_GRANT), (173, 204));
}

#[tokio::test]
async fn no_grant_is_handed_while_no_console_can_reach_this_engine() {
    let _turn = TURN.lock().await;
    reset(None);
    set_listen("127.0.0.1:19310".parse().unwrap());
    assert!(!send_grant("10.0.0.7", Instant::now()).await);
    assert!(with_hub(|h| h.grants.is_empty()));
    reset(None);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_app_with_its_helpers_grant_is_paired_without_a_code() {
    let _turn = TURN.lock().await;
    reset(None);
    let url = serve().await;
    let (g, _) = with_hub(|h| h.grant_for("127.0.0.1", None, Instant::now())).unwrap();
    let mut app = connect_hello(&url, json!({"grant": g, "app_id": APP_ID})).await;
    let p = next_with(&mut app, "paired").await;
    let token = p["paired"]["token"].as_str().unwrap().to_string();
    assert_eq!(token.len(), 64);
    assert_eq!(next_with(&mut app, "doc").await["doc"]["paired"], true);
    let a = with_hub(|h| h.store().check(&token).cloned()).unwrap();
    assert_eq!(
        (a.console.as_str(), a.app_id.as_deref()),
        ("127.0.0.1", Some(APP_ID))
    );
    // The token works on its own from now on; the grant is used up.
    let mut again = connect_hello(&url, json!({"token": token})).await;
    assert_eq!(next_with(&mut again, "doc").await["doc"]["paired"], true);
    let mut reuse = connect_hello(&url, json!({"grant": g})).await;
    let r = next_with(&mut reuse, "auth").await;
    assert_eq!(r, json!({"auth": "grant_invalid", "why": "unknown"}));
    assert_eq!(next_with(&mut reuse, "doc").await["doc"]["paired"], false);
    // A grant handed to another console's helper does not pair this one, and is used up.
    let (other, _) = with_hub(|h| h.grant_for("192.168.1.50", None, Instant::now())).unwrap();
    let mut wrong = connect_hello(&url, json!({"grant": other})).await;
    assert_eq!(
        next_with(&mut wrong, "auth").await,
        json!({"auth": "grant_invalid", "why": "wrong_console"})
    );
    assert!(with_hub(|h| h.grants.is_empty()));
    // A bad token with a good grant: paired by the grant, never told the token is invalid.
    let (g3, _) = with_hub(|h| h.grant_for("127.0.0.1", None, Instant::now())).unwrap();
    let mut both = connect_hello(&url, json!({"token": "ab".repeat(32), "grant": g3})).await;
    let first = next_with(&mut both, "paired").await;
    assert!(first["paired"]["token"].is_string());
    reset(None);
}

// ── An engine in a container (Docker Desktop: every app looks like loopback) ─────────────────────

#[test]
fn only_the_containers_own_translated_addresses_hide_the_console() {
    let gw: Option<IpAddr> = Some("172.17.0.1".parse().unwrap());
    let hides = |ip: &str| nat_address(ip.parse().unwrap(), gw);
    // Loopback (Docker Desktop's host networking), its VM, the bridge's gateway, mapped or not.
    assert!(hides("127.0.0.1"));
    assert!(hides("::1"));
    assert!(hides("192.168.65.1"));
    assert!(hides("192.168.65.254"));
    assert!(hides("::ffff:192.168.65.3"));
    assert!(hides("172.17.0.1"));
    // A console's real LAN address is its own, even in a container.
    assert!(!hides("192.168.1.50"));
    assert!(!hides("192.168.66.1"));
    assert!(!hides("172.17.0.5"));
    assert!(!hides("10.0.0.7"));
    assert!(!nat_address("192.168.1.50".parse().unwrap(), None));
    // Outside a container nothing hides it (this computer's own loopback included).
    let _turn = TURN.blocking_lock();
    reset(None);
    assert!(!container_nat_peer("127.0.0.1".parse().unwrap()));
    assert!(!container_nat_peer("192.168.65.1".parse().unwrap()));
}

#[test]
fn the_containers_gateway_is_read_from_the_route_table() {
    let table = "Iface\tDestination\tGateway \tFlags\tRefCnt\tUse\tMetric\tMask\n\
                 eth0\t0011AC00\t00000000\t0001\t0\t0\t0\t0000FFFF\n\
                 eth0\t00000000\t010011AC\t0003\t0\t0\t0\t00000000\n";
    assert_eq!(default_gateway(table), Some("172.17.0.1".parse().unwrap()));
    assert_eq!(default_gateway("Iface\tDestination\tGateway\n"), None);
    assert_eq!(default_gateway("h\neth0\t00000000\t00000000\t0001\n"), None);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn in_a_container_the_helpers_grant_says_which_console_and_a_claim_does_not() {
    let _turn = TURN.lock().await;
    reset(None);
    TEST_IN_CONTAINER.store(true, Ordering::Relaxed);
    let url = serve().await;
    // The PS4 at 192.168.1.50 reaches the engine as 127.0.0.1 (Docker Desktop): its helper's
    // grant pairs that console, not the address it seems to come from (before: wrong_console).
    let (g, _) = with_hub(|h| h.grant_for("192.168.1.50", None, Instant::now())).unwrap();
    let mut app = connect_hello(&url, json!({"grant": g, "app_id": APP_ID})).await;
    let token = next_with(&mut app, "paired").await["paired"]["token"]
        .as_str()
        .unwrap()
        .to_string();
    let d = next_with(&mut app, "doc").await;
    assert_eq!(d["doc"]["paired"], true);
    assert_eq!(d["doc"]["console"]["addr"], "192.168.1.50");
    let a = with_hub(|h| h.store().check(&token).cloned()).unwrap();
    assert_eq!(a.console, "192.168.1.50");
    assert!(!with_hub(|h| h
        .store()
        .apps
        .iter()
        .any(|a| a.console == "127.0.0.1")));
    // Its token, from the same translated address, acts on its own console.
    let mut again = connect_hello(&url, json!({"token": token, "app_id": APP_ID})).await;
    let d = next_with(&mut again, "doc").await;
    assert_eq!(d["doc"]["paired"], true);
    assert_eq!(d["doc"]["console"]["addr"], "192.168.1.50");

    // Anything else from there gets nothing: a made-up grant, a made-up token, and a hello that
    // names a console (the app's word is never taken for which console it is).
    let mut forged = connect_hello(
        &url,
        json!({"grant": "x".repeat(43), "console": "192.168.1.50", "addr": "192.168.1.50"}),
    )
    .await;
    assert_eq!(
        next_with(&mut forged, "auth").await,
        json!({"auth": "grant_invalid", "why": "unknown"})
    );
    let d = next_with(&mut forged, "doc").await;
    assert_eq!(d["doc"]["paired"], false);
    assert_eq!(d["doc"]["address_hidden"], true);
    assert!(d["doc"].get("console").is_none());
    let mut bad_token = connect_hello(&url, json!({"token": "ab".repeat(32)})).await;
    assert_eq!(
        next_with(&mut bad_token, "auth").await,
        json!({"auth": "invalid"})
    );
    // No code either: it would pair whatever console the address names.
    send(&mut forged, json!({"pair": {}, "req": 7})).await;
    assert_eq!(
        next_with(&mut forged, "done").await,
        json!({"done": "pair", "ok": false, "error": "address_hidden", "req": 7})
    );
    assert!(with_hub(|h| h.pairing.pending.is_empty()));
    // Still just one pairing, the real one.
    assert_eq!(with_hub(|h| h.store().apps.len()), 1);
    // A pairing an older engine made for the translated address itself names no console: its
    // token stops working, so the app pairs again through its helper.
    let old = paired_earlier("127.0.0.1", None, None);
    let mut stale = connect_hello(&url, json!({"token": old})).await;
    assert_eq!(
        next_with(&mut stale, "auth").await,
        json!({"auth": "invalid"})
    );
    assert_eq!(next_with(&mut stale, "doc").await["doc"]["paired"], false);
    reset(None);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn outside_a_container_the_address_still_decides() {
    let _turn = TURN.lock().await;
    reset(None);
    let url = serve().await;
    // The same grant for 192.168.1.50 from 127.0.0.1 with the engine not in a container: the
    // app is not on that console, as before.
    let (g, _) = with_hub(|h| h.grant_for("192.168.1.50", None, Instant::now())).unwrap();
    let mut app = connect_hello(&url, json!({"grant": g})).await;
    assert_eq!(
        next_with(&mut app, "auth").await,
        json!({"auth": "grant_invalid", "why": "wrong_console"})
    );
    let d = next_with(&mut app, "doc").await;
    assert!(d["doc"].get("address_hidden").is_none());
    // A token paired on 192.168.1.50 does not act from another address (here: 127.0.0.1).
    let token = paired_earlier("192.168.1.50", None, None);
    let mut other = connect_hello(&url, json!({"token": token})).await;
    assert_eq!(
        next_with(&mut other, "auth").await,
        json!({"auth": "other_console"})
    );
    // A code still pairs the address it comes from.
    let (_app, _token) = paired_app(&url).await;
    reset(None);
}

// ── What a PS4 host does not do ────────────────────────────────────────────────────────────────

#[tokio::test]
async fn a_ps4_host_answers_the_ps5_only_intents_plainly() {
    let _turn = TURN.lock().await;
    reset(None);
    for kind in [
        "assign",
        "take_back",
        "give_back",
        "retry_pick",
        "take_back_all",
        "users",
        "keep_awake",
    ] {
        assert_eq!(
            act(
                kind,
                &json!({"player": 2, "user": 1, "mode": "always"}),
                "192.0.2.80"
            )
            .await,
            Err("unsupported".to_string()),
            "{kind}"
        );
    }
    reset(None);
}

#[tokio::test]
async fn hosting_from_the_couch_needs_the_engines_remote_play() {
    // The tests run without the engine's state: the start says so in one word, and nothing is
    // left marked as starting.
    let _turn = TURN.lock().await;
    reset(None);
    let (tx, _rx) = mpsc::channel(4);
    let r = host(&json!({"set": {}}), "192.0.2.81", None, &tx).await;
    assert!(r.is_err(), "{r:?}");
    assert!(with_hub(|h| !h.hosting.contains(&host_key("192.0.2.81"))));
    assert_eq!(
        couch::progress("192.0.2.81", 1),
        couch::CouchProgress::Ended("ended".into())
    );
    reset(None);
}

/// #1168: Host with no helper on the PS4 sends it once first, says so, and goes on either way; an
/// app that did not ask, or a PS4 not known to have none, changes nothing.
#[tokio::test]
async fn hosting_starts_a_missing_helper_first() {
    let _turn = TURN.lock().await;
    reset(None);
    let c = "192.0.2.82";
    let sends = || test_no_helper(|m| m.get(c).copied());
    let (tx, mut rx) = mpsc::channel(4);
    // Not known to be absent: straight on (no engine state here, so the start is refused).
    assert!(host(&json!({"start_helper": true}), c, None, &tx)
        .await
        .is_err());
    assert_eq!(sends(), None);
    test_no_helper(|m| m.insert(c.to_string(), 0));
    // An app that did not ask.
    assert!(host(&json!({}), c, None, &tx).await.is_err());
    assert_eq!(sends(), Some(0));
    // Asked: sent once, then on to Remote Play, whose step the app is told.
    let r = host(&json!({"start_helper": true}), c, Some(json!(9)), &tx)
        .await
        .unwrap();
    assert_eq!(r["stage"], "helper");
    let m = tokio::time::timeout(Duration::from_secs(5), rx.recv())
        .await
        .unwrap();
    let Some(ToApp::Say(m)) = m else {
        panic!("no step told")
    };
    assert_eq!(
        m["hosting"],
        json!({"stage": "failed", "error": "unavailable", "req": 9})
    );
    assert_eq!(sends(), Some(1));
    assert!(with_hub(|h| !h.hosting.contains(&host_key(c))));
    test_no_helper(|m| m.remove(c));
    reset(None);
}

#[tokio::test]
async fn behind_a_container_nobody_is_offered_its_me_for_seeming_local() {
    let _turn = TURN.lock().await;
    reset(None);
    let local: std::net::IpAddr = "127.0.0.1".parse().unwrap();
    let anyone = crate::join::ClientInfo::default();
    // On the engine's own computer, its own browser is the host's device.
    assert!(crate::join::own_device(&anyone, local));
    // In a container (Docker Desktop) every guest arrives as loopback: that proves nothing.
    TEST_IN_CONTAINER.store(true, Ordering::Relaxed);
    assert!(!crate::join::own_device(&anyone, local));
    assert!(!crate::join::own_device(
        &anyone,
        "192.168.65.1".parse().unwrap()
    ));
    reset(None);
}

/// The next binary message, within 5 s.
async fn next_binary(ws: &mut App) -> Vec<u8> {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        let m = tokio::time::timeout_at(deadline, ws.next())
            .await
            .expect("no binary message in time");
        match m {
            Some(Ok(TMsg::Binary(b))) => return b.to_vec(),
            Some(Ok(_)) => {}
            other => panic!("closed waiting for a binary message: {other:?}"),
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_tv_talks_and_hears_the_room_as_its_host() {
    use crate::join_voice::{parse_bundle, up_frame, KIND_VOICE_DOWN};
    let _turn = TURN.lock().await;
    reset(None);
    let url = serve().await;
    let (mut app, _token) = paired_app(&url).await;
    let d = next_with(&mut app, "doc").await;
    assert_eq!(d["doc"]["remote_play"]["host_voice"], true, "{d}");
    // A guest in the room on this console, talking.
    let console = "127.0.0.1";
    let sam_id = 0x5a5a;
    let mut sam = crate::join_comms::attach(console, sam_id, "Sam", Some(2), false);
    sam.on_text(r#"{"notice": 1}"#);
    sam.on_text(r#"{"mic": "on"}"#);
    // The TV joins the room's talk as the host (the notice accepted there) and turns its mic on.
    send(
        &mut app,
        json!({"voice_link": {"on": true, "notice": 1}, "req": 4}),
    )
    .await;
    let done = next_with(&mut app, "done").await;
    assert_eq!(done["done"], "voice_link");
    assert_eq!(done["ok"], true, "{done}");
    assert_eq!(done["req"], 4);
    send(&mut app, json!({"room_mic": "on"})).await;
    let v = loop {
        let v = next_with(&mut app, "voice").await;
        if v["voice"]["mic_from"] == "tv" {
            break v;
        }
    };
    assert_eq!(v["voice"]["mic"], "on");
    assert_eq!(v["voice"]["you"], 0, "the TV speaks as the host");
    // The TV's frame reaches Sam as the host's voice (speaker 0).
    app.send(TMsg::Binary(up_frame(9, 120, &[7; 40]).into()))
        .await
        .unwrap();
    let got = loop {
        let m = tokio::time::timeout(Duration::from_secs(5), sam.next(false))
            .await
            .expect("Sam hears nothing");
        if let axum::extract::ws::Message::Binary(b) = m {
            break b.to_vec();
        }
    };
    let frames = parse_bundle(&got).unwrap();
    assert_eq!((frames[0].0, frames[0].1), (0, 9));
    assert_eq!(frames[0].2, &[7; 40][..]);
    // Sam's frame reaches the TV in a bundle.
    assert!(sam.on_binary(&up_frame(3, 90, &[5; 20])));
    let b = next_binary(&mut app).await;
    assert_eq!(b[0], KIND_VOICE_DOWN);
    let frames = parse_bundle(&b).unwrap();
    let sid = crate::join_comms::sid_of(console, sam_id).expect("Sam is in the room");
    assert_eq!((frames[0].0, frames[0].1), (sid, 3));
    // Off: the host's mic goes with it.
    send(&mut app, json!({"voice_link": {"on": false}})).await;
    assert_eq!(next_with(&mut app, "done").await["on"], false);
    assert!(!crate::join_comms::host_mic_on(console));
    drop(sam);
    crate::join_comms::room_closed(console);
    reset(None);
}

/// Closing the room forgets the Remote Play session its `host` started (#1169): a later close,
/// or another console's, never ends it again.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn closing_the_room_lets_go_of_its_remote_play() {
    let _t = TURN.lock().await;
    reset(None);
    let (a, b) = ("192.0.2.71", "192.0.2.72");
    with_hub(|h| {
        h.couch.insert(host_key(a), 7);
        h.couch.insert(host_key(b), 8);
    });
    let v = act("close", &json!({"confirm_friends": true}), a)
        .await
        .unwrap();
    assert_eq!(v["left"], json!([]));
    assert_eq!(with_hub(|h| h.couch.get(&host_key(a)).copied()), None);
    assert_eq!(with_hub(|h| h.couch.get(&host_key(b)).copied()), Some(8));
    // no friends in: closing needs no confirmation
    assert!(act("close", &json!({}), a).await.is_ok());
}

/// The Remote Play session the room's `host` started ends with the room, but one the host watches
/// in PS4Upload keeps running (#1169).
#[test]
fn a_watched_stream_outlives_its_room() {
    use ps4upload_rp::StreamConfig;
    let shared = std::sync::Arc::new(crate::rp_ws::Shared::new());
    let (tx, _rx) = std::sync::mpsc::channel();
    let s = crate::rp::Session::new(
        1,
        "192.0.2.73",
        StreamConfig::preset(720, 30),
        shared.clone(),
        tx,
        None,
    );
    let _page = shared.add_viewer();
    couch::release_session(&s);
    assert!(!shared.stop_requested(), "a page watches it");

    let shared = std::sync::Arc::new(crate::rp_ws::Shared::new());
    let (tx, _rx) = std::sync::mpsc::channel();
    let s = crate::rp::Session::new(
        2,
        "192.0.2.73",
        StreamConfig::preset(720, 30),
        shared.clone(),
        tx,
        None,
    );
    couch::release_session(&s);
    assert!(
        shared.stop_requested(),
        "nobody watches: it ends with the room"
    );
}
