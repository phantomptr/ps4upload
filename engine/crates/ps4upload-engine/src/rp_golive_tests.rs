//! Go live without a console or a real ffmpeg: the HTTP contract of `/api/stream/*`, the run
//! loop with a pretend ffmpeg (a shell script that prints what ffmpeg prints), and what ffmpeg is
//! given (never a site's key). No test downloads anything or reaches a real site; the pretend
//! sites are local (golive_native/test_server.rs).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use ps4upload_rp::rp_stream::StreamConfig;

use super::*;
use crate::rp_live::TestSession;

fn ffmpeg() -> FfmpegCmd {
    FfmpegCmd {
        program: PathBuf::from("ffmpeg"),
        lib_dir: None,
    }
}

pub(crate) fn tmp_dir(name: &str) -> PathBuf {
    let d = crate::test_tmp::temp_path(format!(
        "ps4upload-{name}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn dest(port: u16, key: &str, name: &str) -> Dest {
    Dest {
        id: format!("{name}-{port}"),
        label: name.into(),
        preset: golive_dest::preset("custom").unwrap(),
        out: Output {
            url: format!("rtmp://127.0.0.1:{port}/live/{key}"),
            format: "flv",
        },
        secrets: vec![key.to_string()],
        bandwidth_test: false,
    }
}

async fn wait_for(r: &Run, secs: u64, what: &str, f: impl Fn(&serde_json::Value) -> bool) {
    let end = Instant::now() + Duration::from_secs(secs);
    loop {
        let s = r.status();
        if f(&s) {
            return;
        }
        assert!(Instant::now() < end, "timed out waiting for {what}: {s:#}");
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

#[test]
fn no_test_session_is_left_behind() {
    let _turn = crate::rp_live::LIVE_TEST_LOCK.blocking_lock();
    {
        let _s = TestSession::start("10.0.0.9", StreamConfig::default());
        assert!(crate::rp_live::session_running());
    }
    assert!(!crate::rp_live::session_running());
}

// ---- The HTTP contract ----

/// The routes lib.rs registers.
fn router() -> axum::Router {
    use axum::routing::{get, post};
    axum::Router::new()
        .route("/api/stream/status", get(status))
        .route("/api/stream/start", post(start))
        .route("/api/stream/stop", post(stop))
        .route("/api/stream/destinations", post(add_destination))
        .route(
            "/api/stream/destinations/{id}",
            post(update_destination).delete(remove_destination),
        )
}

async fn serve() -> String {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(
            l,
            router().into_make_service_with_connect_info::<std::net::SocketAddr>(),
        )
        .await
        .unwrap();
    });
    format!("http://{addr}")
}

/// A request as a client makes it: (status, JSON body).
async fn call(method: &'static str, url: String, body: Option<&str>) -> (u16, serde_json::Value) {
    let body = body.map(str::to_string);
    tokio::task::spawn_blocking(move || {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .proxy(None)
            .build()
            .into();
        let mut r = match (method, body) {
            ("GET", _) => agent.get(&url).call(),
            ("DELETE", _) => agent.delete(&url).call(),
            (_, Some(b)) => agent
                .post(&url)
                .header("content-type", "application/json")
                .send(b.as_str()),
            (_, None) => agent.post(&url).send_empty(),
        }
        .unwrap();
        let text = r.body_mut().read_to_string().unwrap_or_default();
        (
            r.status().as_u16(),
            serde_json::from_str(&text).unwrap_or(serde_json::Value::Null),
        )
    })
    .await
    .unwrap()
}

/// The panel sends only what changes: this failed with 422 ("missing field `preset`"), so the
/// tick and Twitch's test switch never worked.
#[tokio::test]
async fn changing_a_saved_site_over_http_names_only_what_changes() {
    let base = serve().await;
    let d = format!("{base}/api/stream/destinations");
    let (st, v) = call(
        "POST",
        d.clone(),
        Some(r#"{"preset":"twitch","key":"live_12345678_abcd","bandwidth_test":true}"#), // gitleaks:allow (a made-up key)
    )
    .await;
    assert_eq!(st, 200, "{v}");
    assert_eq!(v["key_hint"], "…abcd");
    assert_eq!(v["key_lost"], false);
    assert_eq!(v["enabled"], true);
    assert_eq!(v["bandwidth_test"], true);
    assert!(!v.to_string().contains("live_12345678"), "{v}");
    let id = v["id"].as_str().unwrap().to_string();
    let one = format!("{d}/{id}");

    let (st, v) = call("POST", one.clone(), Some(r#"{"enabled":false}"#)).await;
    assert_eq!((st, &v["enabled"]), (200, &serde_json::json!(false)), "{v}");
    assert_eq!(v["preset"], "twitch");
    assert_eq!(v["key_hint"], "…abcd");
    let (st, v) = call("POST", one.clone(), Some(r#"{"bandwidth_test":false}"#)).await;
    assert_eq!(
        (st, &v["bandwidth_test"]),
        (200, &serde_json::json!(false)),
        "{v}"
    );
    assert_eq!(v["enabled"], false, "the other field stays");
    let (st, v) = call("POST", one.clone(), Some(r#"{"key":"x"}"#)).await;
    assert_eq!(
        (st, v["reason"].as_str()),
        (400, Some("key_missing")),
        "{v}"
    );

    // The status lists it, without its key.
    let (st, v) = call("GET", format!("{base}/api/stream/status"), None).await;
    assert_eq!(st, 200);
    for field in ["ffmpeg", "session", "presets", "destinations", "live"] {
        assert!(v.get(field).is_some(), "{field}: {v}");
    }
    assert!(v["store_error"].is_null(), "{v}");
    assert!(v["ffmpeg"]["needs_own"].is_boolean(), "{v}");
    let row = v["destinations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["id"] == id.as_str())
        .unwrap();
    assert_eq!(row["enabled"], false);
    assert!(!v.to_string().contains("live_12345678"), "{v}");

    let (st, v) = call("DELETE", one.clone(), None).await;
    assert_eq!((st, &v["ok"]), (200, &serde_json::json!(true)), "{v}");
    let (st, v) = call("DELETE", one.clone(), None).await;
    assert_eq!((st, v["reason"].as_str()), (404, Some("not_found")), "{v}");
    let (st, v) = call("POST", one, Some(r#"{"enabled":true}"#)).await;
    assert_eq!((st, v["reason"].as_str()), (404, Some("not_found")), "{v}");
}

#[tokio::test]
async fn refusals_have_a_code_and_a_sentence() {
    // No session and no run of another test in the way.
    let _turn = crate::rp_live::LIVE_TEST_LOCK.lock().await;
    let base = serve().await;
    let d = format!("{base}/api/stream/destinations");
    let start_url = format!("{base}/api/stream/start");
    for (url, body, status, code) in [
        (d.clone(), r#"{"key":"abcd1234"}"#, 400, "preset_unknown"),
        (
            d.clone(),
            r#"{"preset":"nowhere","key":"abcd1234"}"#,
            400,
            "preset_unknown",
        ),
        (d.clone(), r#"{"preset":"twitch"}"#, 400, "key_missing"),
        (
            d.clone(),
            r#"{"preset":"twitch","key":"has space"}"#,
            400,
            "key_invalid",
        ),
        (
            d.clone(),
            r#"{"preset":"kick","key":"sk_us_abcd"}"#,
            400,
            "server_missing",
        ),
        (
            d.clone(),
            r#"{"preset":"custom","url":"http://x"}"#,
            400,
            "url_invalid",
        ),
        (start_url.clone(), r#"{}"#, 400, "no_destinations"),
        (
            start_url.clone(),
            r#"{"destinations":[]}"#,
            400,
            "no_destinations",
        ),
        (
            start_url.clone(),
            r#"{"destinations":[{"key_id":"gone-000000"}]}"#,
            404,
            "destination_missing",
        ),
    ] {
        let (st, v) = call("POST", url, Some(body)).await;
        assert_eq!(
            (st, v["reason"].as_str()),
            (status, Some(code)),
            "{body}: {v}"
        );
        assert!(
            v["error"].as_str().is_some_and(|m| !m.is_empty()),
            "{body}: {v}"
        );
    }
    // A saved site: then it depends on this computer (ffmpeg there or not), and no session runs.
    let (_, v) = call(
        "POST",
        d,
        Some(r#"{"preset":"youtube","key":"aaaa-bbbb-cccc"}"#),
    )
    .await;
    let id = v["id"].as_str().unwrap().to_string();
    let body = serde_json::json!({"destinations": [{"key_id": id}]}).to_string();
    let (st, v) = call("POST", start_url, Some(&body)).await;
    match v["reason"].as_str() {
        Some("ffmpeg_missing") => {
            assert_eq!(st, 412, "{v}");
            assert!(v["ffmpeg"]["supported"].is_boolean(), "{v}");
        }
        Some("no_session") => assert_eq!(st, 409, "{v}"),
        other => panic!("{other:?}: {v}"),
    }
    assert!(golive_dest::store().unwrap().remove(&id));
    // Stop with nothing running is fine.
    let (st, v) = call("POST", format!("{base}/api/stream/stop"), None).await;
    assert_eq!((st, &v["ok"]), (200, &serde_json::json!(true)), "{v}");
}

#[test]
fn what_fails_on_this_computer_is_not_a_bad_request() {
    assert_eq!(error_status("not_found"), StatusCode::NOT_FOUND);
    assert_eq!(error_status("disk"), StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(error_status("store"), StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(error_status("unsupported"), StatusCode::NOT_IMPLEMENTED);
    assert_eq!(error_status("key_invalid"), StatusCode::BAD_REQUEST);
}

// ---- One site of several failing ----

#[test]
fn a_site_that_fails_right_after_a_start_gets_one_more_try() {
    let early = Duration::from_secs(3);
    let mut fails = 0;
    // A closed connection right after the start: a refused key, most likely. One more try.
    assert_eq!(
        slave_failed(Some(Failure::Dropped), 1.0, early, &mut fails, 0),
        (Failure::Rejected, false)
    );
    assert_eq!(fails, 1);
    assert_eq!(
        slave_failed(Some(Failure::Dropped), 1.0, early, &mut fails, 1),
        (Failure::Rejected, true)
    );
    // Said outright: out at once.
    let mut fails = 0;
    assert_eq!(
        slave_failed(Some(Failure::Rejected), 90.0, early, &mut fails, 0),
        (Failure::Rejected, true)
    );
    assert_eq!(
        slave_failed(Some(Failure::Codec), 1.0, early, &mut fails, 0),
        (Failure::Codec, true)
    );
    // Can't be reached, twice in a row right after a start: out, under its own name.
    let mut fails = 0;
    assert_eq!(
        slave_failed(Some(Failure::Unreachable), 0.0, early, &mut fails, 0),
        (Failure::Unreachable, false)
    );
    assert_eq!(
        slave_failed(Some(Failure::Unreachable), 0.0, early, &mut fails, 1),
        (Failure::Unreachable, true)
    );
    // A site that has been streaming: a drop, let back in, and the count starts over.
    let long = Duration::from_secs(600);
    let mut fails = 1;
    assert_eq!(
        slave_failed(Some(Failure::Dropped), 600.0, long, &mut fails, 1),
        (Failure::Dropped, false)
    );
    assert_eq!(fails, 0);
    assert_eq!(
        slave_failed(None, 600.0, long, &mut fails, 2),
        (Failure::Dropped, false)
    );
    // …until it has been let back in enough times.
    assert_eq!(
        slave_failed(Some(Failure::Dropped), 600.0, long, &mut fails, MAX_REJOINS),
        (Failure::Dropped, true)
    );
}

// ---- The run loop, with a pretend ffmpeg ----

#[cfg(unix)]
mod pretend {
    use super::*;

    /// A progress report as `-progress pipe:1` writes it.
    const PROGRESS: &str = r#"printf 'frame=120\nfps=60\nbitrate=6000.0kbits/s\nout_time_us=2000000\ndrop_frames=0\ndup_frames=0\nspeed=1.0x\nprogress=continue\n'"#;

    fn fake_ffmpeg(dir: &Path, script: &str) -> FfmpegCmd {
        use std::os::unix::fs::PermissionsExt;
        let program = dir.join("fake-ffmpeg");
        std::fs::write(&program, format!("#!/bin/sh\n{script}\n")).unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        FfmpegCmd {
            program,
            lib_dir: None,
        }
    }

    fn quick() -> Timing {
        Timing {
            stop_grace: Duration::from_millis(300),
            rejoin_after: Duration::from_millis(600),
            ..Timing::default()
        }
    }

    fn one_site() -> Vec<Dest> {
        vec![dest(9, "nokey123", "A")]
    }

    /// A site that takes whatever publishes to it (the pretend ffmpeg never writes to its
    /// relay, so nothing reaches it).
    async fn site() -> native::test_server::Server {
        native::test_server::start(native::test_server::Opts::default(), None).await
    }

    fn lines(p: &Path) -> usize {
        std::fs::read_to_string(p)
            .map(|t| t.lines().count())
            .unwrap_or(0)
    }

    fn pretend_session() -> TestSession {
        TestSession::start("10.0.77.1", StreamConfig::default())
    }

    /// Ended, and no run in the way of the next test.
    async fn end(r: &Run, s: &TestSession) {
        r.request_stop();
        wait_for(r, 10, "ended", |v| {
            v["phase"] == "ended" || v["phase"] == "failed"
        })
        .await;
        s.end();
    }

    /// Stopping while ffmpeg finishes says so, and a start during it is refused: that ffmpeg
    /// still holds the site's key.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_stop_says_stopping_until_ffmpeg_has_gone() {
        let _turn = crate::rp_live::LIVE_TEST_LOCK.lock().await;
        let dir = tmp_dir("golive-stopping");
        let s = pretend_session();
        // Never reads its input and never ends on its own.
        let ff = fake_ffmpeg(&dir, "exec sleep 300");
        // A grace long enough that the checks below run while it is still stopping, however
        // slow the machine (the diagnostics call can take a few hundred ms on a busy Mac).
        let slow_stop = Timing {
            stop_grace: Duration::from_secs(3),
            ..quick()
        };
        let r = start_run_with(one_site(), 160, ff.clone(), slow_stop).unwrap();
        wait_for(&r, 5, "started", |v| v["phase"] == "starting").await;
        assert!(
            start_run_with(one_site(), 160, ff.clone(), quick()).is_none(),
            "a second run at once: the first would go on with nothing to stop it"
        );
        tokio::time::sleep(Duration::from_millis(200)).await;
        r.request_stop();
        assert_eq!(r.status()["phase"], "stopping");
        assert!(diag_summary()["run"]["phase"] == "stopping");
        assert!(start_run_with(one_site(), 160, ff.clone(), quick()).is_none());
        r.wait_finished(STOP_WAIT).await;
        assert_eq!(r.status()["phase"], "ended");
        // Now it can start again.
        let r2 = start_run_with(one_site(), 160, ff, quick()).unwrap();
        assert!(Arc::ptr_eq(&current().unwrap(), &r2));
        end(&r2, &s).await;
    }

    /// The session ends with ffmpeg stuck on a dead upload: it is stopped, and the run waits for
    /// Play instead of showing LIVE for as long as the system keeps the connection.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_session_ending_under_a_stuck_upload_does_not_hang_the_run() {
        let _turn = crate::rp_live::LIVE_TEST_LOCK.lock().await;
        let dir = tmp_dir("golive-stuck");
        let s = pretend_session();
        let ff = fake_ffmpeg(&dir, &format!("{PROGRESS}\nexec sleep 300"));
        let r = start_run_with(one_site(), 160, ff, quick()).unwrap();
        wait_for(&r, 5, "live", |v| v["phase"] == "live").await;
        s.end();
        wait_for(&r, 6, "waiting for Play", |v| {
            v["phase"] == "waiting_for_play"
        })
        .await;
        r.request_stop();
        wait_for(&r, 5, "ended", |v| v["phase"] == "ended").await;
    }

    /// One of two sites closes the connection right after every start (a wrong key): it gets one
    /// more try, shows the refused-key hint, and then stays out. The other is never cut again.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_refused_site_among_several_is_not_let_back_in_forever() {
        let _turn = crate::rp_live::LIVE_TEST_LOCK.lock().await;
        let dir = tmp_dir("golive-tee");
        let s = pretend_session();
        let starts = dir.join("starts");
        let ff = fake_ffmpeg(
            &dir,
            &format!(
                "echo x >> '{}'\n\
                 echo '[tee @ 0x1] Slave muxer #1 failed: Broken pipe, continuing with 1/2 slaves.' >&2\n\
                 {PROGRESS}\nexec sleep 300",
                starts.display()
            ),
        );
        let (a, b) = (site().await, site().await);
        let r = start_run_with(
            vec![dest(a.port, "keyA1234", "A"), dest(b.port, "keyB1234", "B")],
            160,
            ff,
            quick(),
        )
        .unwrap();
        wait_for(&r, 5, "B out for now", |v| {
            v["destinations"][1]["state"] == "retrying"
        })
        .await;
        assert_eq!(r.status()["destinations"][1]["error"]["code"], "rejected");
        wait_for(&r, 8, "B out for good", |v| {
            v["destinations"][1]["state"] == "failed"
        })
        .await;
        let st = r.status();
        assert_eq!(st["destinations"][1]["error"]["code"], "rejected");
        assert_eq!(st["destinations"][0]["state"], "live", "{st}");
        assert_eq!(st["phase"], "live", "{st}");
        assert_eq!(lines(&starts), 2, "one restart, not five");
        // Longer than a rejoin: nothing restarts any more.
        tokio::time::sleep(Duration::from_millis(1500)).await;
        assert_eq!(lines(&starts), 2);
        assert!(!r.status().to_string().contains("keyB1234"));
        end(&r, &s).await;
    }

    /// Skips add up over the ffmpegs of a run: each new one counts from zero.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn upload_skips_are_a_total_over_restarts() {
        let _turn = crate::rp_live::LIVE_TEST_LOCK.lock().await;
        let dir = tmp_dir("golive-skips");
        let s = pretend_session();
        s.feed()
            .video_header(&[0, 0, 0, 1, 0x67, 9, 0, 0, 0, 1, 0x68, 9]);
        // Takes nothing, so the feed's queue for it fills; goes away after a moment.
        let ff = fake_ffmpeg(&dir, "sleep 1.6\nexit 1");
        let r = start_run_with(one_site(), 160, ff, quick()).unwrap();
        // Keyframes: each one that finds the queue full is a skip.
        let flood = |s: &TestSession, from: u16| {
            for i in 0..1000u16 {
                let au = [0, 0, 0, 1, 0x65, (i & 0xff) as u8];
                s.feed()
                    .video(&au, from.wrapping_add(i), true, Instant::now());
            }
        };
        let readers = |s: &TestSession| {
            s.feed().status()["consumers"].as_u64().unwrap_or(0)
                + s.feed().status()["go_live"].as_u64().unwrap_or(0)
        };
        for _ in 0..50 {
            if readers(&s) > 0 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        flood(&s, 0);
        wait_for(&r, 5, "skips", |v| v["upload_skips"].as_u64() > Some(0)).await;
        let first = r.status()["upload_skips"].as_u64().unwrap();
        // It went, the backoff passed, and the next one is reading.
        wait_for(&r, 6, "a restart", |v| v["reconnects"].as_u64() == Some(1)).await;
        for _ in 0..80 {
            if readers(&s) > 0 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        flood(&s, 1000);
        wait_for(&r, 5, "more skips", |v| {
            v["upload_skips"].as_u64() > Some(first + first / 2)
        })
        .await;
        end(&r, &s).await;
    }
}

// ---- Without ffmpeg (golive_native/: its own tests run the stream itself) ----

static NATIVE: Mutex<Option<Arc<dyn native::audio::AudioCodecs>>> = Mutex::new(None);

/// The pipeline a test below pretends this engine has (a phone's, with the pretend codecs).
pub(super) fn native_override() -> Option<Arc<dyn native::audio::AudioCodecs>> {
    NATIVE.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// The pretend phone pipeline until dropped (a failing test included).
struct NativeOn;

impl NativeOn {
    fn new() -> Self {
        *NATIVE.lock().unwrap_or_else(|e| e.into_inner()) =
            Some(Arc::new(native::audio::fake::FakeCodecs {
                fail_open: false,
            }));
        NativeOn
    }
}

impl Drop for NativeOn {
    fn drop(&mut self) {
        *NATIVE.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

#[tokio::test]
async fn without_ffmpeg_the_status_says_so_and_srt_is_refused() {
    let _turn = crate::rp_live::LIVE_TEST_LOCK.lock().await;
    let _native = NativeOn::new();
    let base = serve().await;
    let (st, v) = call("GET", format!("{base}/api/stream/status"), None).await;
    assert_eq!(
        (st, &v["pipeline"]),
        (200, &serde_json::json!("native")),
        "{v}"
    );

    let d = format!("{base}/api/stream/destinations");
    let start_url = format!("{base}/api/stream/start");
    let (_, v) = call(
        "POST",
        d.clone(),
        Some(r#"{"preset":"custom","url":"srt://127.0.0.1:9000","label":"My SRT"}"#),
    )
    .await;
    let srt = v["id"].as_str().expect("added").to_string();
    let (_, v) = call(
        "POST",
        d,
        Some(r#"{"preset":"custom","url":"rtmp://127.0.0.1:1/live","key":"abcd1234"}"#),
    )
    .await;
    let rtmp = v["id"].as_str().expect("added").to_string();

    let body = serde_json::json!({"destinations": [{"key_id": srt}]}).to_string();
    let (st, v) = call("POST", start_url.clone(), Some(&body)).await;
    assert_eq!(
        (st, v["reason"].as_str()),
        (409, Some("srt_unsupported")),
        "{v}"
    );
    assert!(v["error"].as_str().unwrap().contains("My SRT"), "{v}");

    // RTMP needs no ffmpeg here: it gets as far as the missing session.
    let body = serde_json::json!({"destinations": [{"key_id": rtmp}]}).to_string();
    let (st, v) = call("POST", start_url, Some(&body)).await;
    assert_eq!((st, v["reason"].as_str()), (409, Some("no_session")), "{v}");

    let store = golive_dest::store().unwrap();
    assert!(store.remove(&srt));
    assert!(store.remove(&rtmp));
}

// ---- Stream keys and ffmpeg's command line ----

/// Stand-ins for a key, a custom address with a password and a query, and an SRT address.
const ARGV_KEY: &str = "live_argv-key-0001";
const ARGV_CUSTOM: &str =
    "rtmps://streamer:pass-word-9@ingest.example.net:4443/app/custom-name-77?auth=tok-en-55";

fn argv_dests() -> Vec<Dest> {
    let custom = golive_dest::Secret {
        url: ARGV_CUSTOM.into(),
        ..Default::default()
    };
    vec![
        Dest {
            id: "twitch-1".into(),
            label: "Twitch".into(),
            preset: golive_dest::preset("twitch").unwrap(),
            out: Output {
                url: format!("rtmps://ingest.global-contribute.live-video.net/app/{ARGV_KEY}"),
                format: "flv",
            },
            secrets: vec![ARGV_KEY.to_string()],
            bandwidth_test: false,
        },
        Dest {
            id: "custom-1".into(),
            label: "Mine".into(),
            preset: golive_dest::preset("custom").unwrap(),
            out: Output {
                url: ARGV_CUSTOM.into(),
                format: "flv",
            },
            secrets: custom.sensitive(),
            bandwidth_test: false,
        },
    ]
}

fn argv_session() -> SessionInfo {
    SessionInfo {
        host: "10.0.77.9".into(),
        codec: "h264",
        width: 1920,
        height: 1080,
        fps: 60,
        bitrate_kbps: 10_000,
    }
}

/// Everything another user of this computer can read of the ffmpeg process: its arguments
/// (and, for good measure, the environment the engine sets for it).
fn visible(cmd: &tokio::process::Command) -> String {
    let c = cmd.as_std();
    let mut v: Vec<String> = c
        .get_args()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    for (k, val) in c.get_envs() {
        v.push(format!(
            "{}={}",
            k.to_string_lossy(),
            val.map(|x| x.to_string_lossy().into_owned())
                .unwrap_or_default()
        ));
    }
    v.join("\n")
}

/// No part of a site's address or key is in the command ffmpeg is started with: one site or
/// several (the tee muxer), over a private socket or a loopback port. ffmpeg gets the relay's
/// socket instead.
#[tokio::test]
async fn ffmpegs_command_line_never_holds_a_site_or_its_key() {
    let hidden = [
        ARGV_KEY,
        "pass-word-9",
        "streamer",
        "custom-name-77",
        "tok-en-55",
        "ingest.example.net",
        "live-video.net",
        "rtmp",
    ];
    for unix in [true, false] {
        for n in [1usize, 2] {
            let dests: Vec<Dest> = argv_dests().into_iter().rev().take(n).collect();
            let r = Run::new(dests, 160, ffmpeg().into(), Timing::default());
            let idx: Vec<usize> = (0..n).collect();
            let (cmd, relays, outs, _place) =
                ffmpeg_command(&r, &argv_session(), &idx, &ffmpeg(), unix).unwrap();
            let seen = visible(&cmd);
            for h in hidden {
                assert!(!seen.contains(h), "{h} is in ffmpeg's command: {seen}");
            }
            for s in r.secrets() {
                assert!(
                    !seen.contains(&s),
                    "a secret is in ffmpeg's command: {seen}"
                );
            }
            // Each site has a relay, and ffmpeg writes to it.
            assert_eq!(relays.iter().flatten().count(), n);
            for (o, relay) in outs.iter().zip(relays.iter().flatten()) {
                assert_eq!(o.url, relay.url);
                assert!(seen.contains(&o.url), "{seen}");
                let local = if unix && cfg!(unix) {
                    "unix:"
                } else {
                    "tcp://127.0.0.1:"
                };
                assert!(o.url.starts_with(local), "{}", o.url);
            }
        }
    }
}

/// The same from the other side: what the started process itself was given (a pretend ffmpeg
/// that writes its arguments and environment down), and what the run then shows and logs.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_started_ffmpeg_was_given_no_key_and_nothing_shows_one() {
    use std::os::unix::fs::PermissionsExt;
    let _turn = crate::rp_live::LIVE_TEST_LOCK.lock().await;
    let dir = tmp_dir("golive-argv");
    let s = TestSession::start("10.0.77.1", StreamConfig::default());
    let seen = dir.join("seen");
    let program = dir.join("fake-ffmpeg");
    // It also prints what a real ffmpeg would if it had been given the address: the log and
    // the status must scrub it.
    std::fs::write(
        &program,
        format!(
            "#!/bin/sh\n{{ for a in \"$@\"; do echo \"arg: $a\"; done; env; }} > '{}'\n\
             echo '[rtmp @ 0x1] [error] Cannot open connection {ARGV_CUSTOM}' >&2\n\
             echo '[flv @ 0x2] [error] publishing to app/{ARGV_KEY} failed' >&2\n\
             exec sleep 300\n",
            seen.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    let ff = FfmpegCmd {
        program,
        lib_dir: None,
    };
    let timing = Timing {
        stop_grace: Duration::from_millis(300),
        ..Timing::default()
    };
    let r = start_run_with(argv_dests(), 160, ff, timing).unwrap();
    wait_for(&r, 10, "ffmpeg's log", |v| {
        v["log"].as_array().is_some_and(|l| l.len() >= 2)
    })
    .await;
    let given = std::fs::read_to_string(&seen).unwrap();
    assert!(given.contains("arg: -f"), "{given}");
    let status = r.status().to_string();
    let diag = diag_summary().to_string();
    assert!(status.contains("Cannot open connection ••••"), "{status}");
    for (what, text) in [
        ("ffmpeg's arguments and environment", &given),
        ("the status", &status),
        ("the diagnostics", &diag),
    ] {
        for h in [ARGV_KEY, "pass-word-9", "custom-name-77", "tok-en-55"] {
            assert!(!text.contains(h), "{h} is in {what}: {text}");
        }
    }
    r.request_stop();
    wait_for(&r, 10, "ended", |v| {
        v["phase"] == "ended" || v["phase"] == "failed"
    })
    .await;
    s.end();
    let _ = std::fs::remove_dir_all(&dir);
}
