use super::*;

fn dir(name: &str) -> PathBuf {
    let d = crate::test_tmp::temp_path(format!("ps4upload-alerts-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

fn kept(name: &str) -> Alerts {
    Alerts::load(Some(&dir(name)))
}

fn input(v: Value) -> Input {
    serde_json::from_value(v).unwrap()
}

fn ntfy(url: &str) -> Input {
    input(json!({ "kind": "ntfy", "name": "Phone", "url": url }))
}

fn news(what: What, name: &str, why: &str) -> News {
    News {
        what,
        name: name.into(),
        console: "192.0.2.5".into(),
        why: why.into(),
    }
}

/// One HTTP exchange on this computer: the request as it came, answered with `status`.
fn server(statuses: &'static [u16]) -> (String, mpsc::Receiver<String>) {
    use std::io::{Read, Write};
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let at = l.local_addr().unwrap();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for status in statuses {
            let Ok((mut c, _)) = l.accept() else { return };
            let mut got = Vec::new();
            let mut b = [0u8; 4096];
            loop {
                let n = c.read(&mut b).unwrap_or(0);
                got.extend_from_slice(&b[..n]);
                let text = String::from_utf8_lossy(&got).into_owned();
                let whole = text.split_once("\r\n\r\n").is_some_and(|(h, body)| {
                    h.lines()
                        .find_map(|l| {
                            l.to_ascii_lowercase()
                                .strip_prefix("content-length: ")
                                .and_then(|n| n.parse::<usize>().ok())
                        })
                        .is_some_and(|n| body.len() >= n)
                });
                if n == 0 || whole {
                    break;
                }
            }
            let _ = write!(
                c,
                "HTTP/1.1 {status} X\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"
            );
            let _ = tx.send(String::from_utf8_lossy(&got).into_owned());
        }
    });
    (format!("http://{at}"), rx)
}

#[test]
fn where_it_goes_is_kept_encrypted_and_never_shown() {
    let d = dir("sealed");
    let s = Alerts::load(Some(&d));
    let hook = "https://discord.com/api/webhooks/123/very-secret-part";
    let t = s
        .put(
            None,
            &input(json!({ "kind": "discord", "name": "Den", "url": hook })),
        )
        .unwrap();
    assert!(!t.to_string().contains("secret-part"), "{t}");
    assert!(!json!(s.list()).to_string().contains("secret-part"));
    let raw = std::fs::read_to_string(d.join(FILE)).unwrap();
    assert!(!raw.contains("secret-part"), "{raw}");
    // Read back by the next start.
    let again = Alerts::load(Some(&d));
    assert_eq!(again.lock().targets[0].1.url, hook);
    let id = t["id"].as_str().unwrap();
    assert!(again.remove(id).is_ok());
    assert_eq!(again.remove(id).unwrap_err().0, "not_found");
}

#[test]
fn a_wrong_address_is_refused_with_its_reason() {
    let s = kept("refused");
    let why = |v: Value| s.put(None, &input(v)).unwrap_err().0;
    assert_eq!(why(json!({ "url": "https://ntfy.sh/x" })), "kind");
    assert_eq!(
        why(json!({ "kind": "ntfy", "url": "ntfy.sh/topic" })),
        "url"
    );
    assert_eq!(
        why(json!({ "kind": "ntfy", "url": "https://ntfy.sh" })),
        "ntfy"
    );
    assert_eq!(
        why(json!({ "kind": "webhook", "url": "file:///etc/passwd" })),
        "url"
    );
    assert_eq!(
        why(json!({ "kind": "webhook", "url": "http://me:pw@host/x" })),
        "url"
    );
    assert_eq!(
        why(
            json!({ "kind": "discord", "url": "https://discord.com.evil.example/api/webhooks/1/x" })
        ),
        "discord"
    );
    assert_eq!(
        why(json!({ "kind": "telegram", "token": "nope", "chat": "1" })),
        "token"
    );
    let token = format!("123456:{}", "a".repeat(35));
    assert_eq!(
        why(json!({ "kind": "telegram", "token": token, "chat": "a b" })),
        "chat"
    );
    assert!(s
        .put(
            None,
            &input(json!({ "kind": "telegram", "token": token, "chat": "-100123" }))
        )
        .is_ok());
    assert_eq!(s.list().len(), 1, "a refused one is not kept");
}

#[test]
fn one_switch_changes_nothing_else() {
    let s = kept("change");
    let t = s.put(None, &ntfy("https://ntfy.sh/my-topic")).unwrap();
    let id = t["id"].as_str().unwrap();
    s.put(
        Some(id),
        &input(json!({ "quiet": { "from_min": 1320, "to_min": 420 } })),
    )
    .unwrap();
    let off = s
        .put(Some(id), &input(json!({ "enabled": false })))
        .unwrap();
    assert_eq!(
        (off["enabled"].as_bool(), off["name"].as_str()),
        (Some(false), Some("Phone"))
    );
    assert_eq!(off["quiet"]["from_min"], 1320, "left out: kept");
    assert_eq!(s.lock().targets[0].1.url, "https://ntfy.sh/my-topic");
    let no_quiet = s.put(Some(id), &input(json!({ "quiet": null }))).unwrap();
    assert!(no_quiet.get("quiet").is_none());
    assert_eq!(
        s.put(Some("gone"), &Input::default()).unwrap_err().0,
        "not_found"
    );
}

#[test]
fn only_what_was_ticked_and_not_at_night() {
    let s = kept("due");
    s.put(
        None,
        &input(json!({
            "kind": "ntfy", "url": "https://ntfy.sh/t",
            "events": ["install_failed", "too_hot"],
            "quiet": { "from_min": 1320, "to_min": 420, "utc_offset_min": -480 },
        })),
    )
    .unwrap();
    let list = s.lock().targets.clone();
    let n = |w| news(w, "Game", "");
    // 2026-12-22 20:00 UTC is noon there; 08:00 UTC is midnight there.
    let (noon, midnight) = (1_797_969_600, 1_797_926_400);
    assert_eq!(due(&list, &n(What::InstallFailed), "Den", noon).len(), 1);
    assert_eq!(due(&list, &n(What::InstallDone), "Den", noon).len(), 0);
    assert_eq!(
        due(&list, &n(What::InstallFailed), "Den", midnight).len(),
        0
    );
    assert_eq!(
        due(&list, &n(What::TooHot), "Den", midnight).len(),
        1,
        "heat cannot wait"
    );
}

#[test]
fn the_message_uses_the_persons_words_and_leaks_no_address() {
    let mut t: Target = serde_json::from_value(json!({
        "id": "a", "kind": "ntfy", "name": "", "enabled": true, "events": []
    }))
    .unwrap();
    let why =
        plain_reason("could not write /data/games/x.pkg on 192.168.1.20:9130 (disk full)\nmore");
    assert_eq!(why, "could not write on (disk full)");
    assert_eq!(
        plain_reason("GET https://me:secret@nas.home/x.pkg?key=1 answered 403"),
        "GET answered 403"
    );
    let n = news(What::TransferFailed, "{why}", &why);
    assert_eq!(
        message(&t, &n, "Den"),
        "{why} did not reach Den. could not write on (disk full)"
    );
    t.texts.insert(
        "transfer_failed".into(),
        "{ps4}: {name} kam nicht an {x}".into(),
    );
    assert_eq!(message(&t, &n, ""), "the PS4: {why} kam nicht an {x}");
}

#[test]
fn each_service_gets_its_own_form() {
    let t = |kind| Target {
        id: "a".into(),
        kind,
        name: String::new(),
        enabled: true,
        events: vec![],
        texts: BTreeMap::new(),
        quiet: None,
    };
    let s = Secret {
        url: "https://push.example/base/topic".into(),
        token: "tk".into(),
        chat: "42".into(),
    };
    let (url, headers, body) = request(&t(Kind::Ntfy), &s, "hi", What::TooHot);
    assert_eq!(
        (url.as_str(), body["topic"].as_str()),
        ("https://push.example/base/", Some("topic"))
    );
    assert_eq!(headers, [("authorization", "Bearer tk".to_string())]);
    assert_eq!(body["priority"], 4);
    let (_, _, body) = request(&t(Kind::Discord), &s, "@everyone", What::InstallDone);
    assert_eq!(
        body["allowed_mentions"]["parse"],
        json!([]),
        "a file name pings nobody"
    );
    let (url, _, body) = request(&t(Kind::Telegram), &s, "hi", What::InstallDone);
    assert_eq!(url, "https://api.telegram.org/bottk/sendMessage");
    assert_eq!(body["chat_id"], "42");
    let (_, _, body) = request(&t(Kind::Webhook), &s, "hi", What::InstallFailed);
    assert_eq!(
        (body["event"].as_str(), body["failed"].as_bool()),
        (Some("install_failed"), Some(true))
    );
}

#[test]
fn a_message_really_arrives_and_a_refusal_says_whether_to_try_again() {
    let (base, got) = server(&[200, 503, 404]);
    let post: Post = (
        format!("{base}/"),
        vec![],
        json!({ "topic": "t", "message": "Fertig: Spiel ✓" }),
    );
    assert_eq!(send(&post), Ok(()));
    let req = got.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(req.starts_with("POST / HTTP/1.1"), "{req}");
    assert!(req.contains("Fertig: Spiel ✓"), "{req}");
    assert!(send(&post).unwrap_err().again, "busy: later");
    let e = send(&post).unwrap_err();
    assert!(!e.again && !e.why.contains("127.0.0.1"), "{e:?}");
}

#[test]
fn a_flood_stops_and_starts_again_later() {
    let mut f = Flood::default();
    let t0 = Instant::now();
    for _ in 1..FLOOD_MAX {
        assert_eq!(f.take("a", t0), Room::Yes);
    }
    assert_eq!(f.take("a", t0), Room::Last);
    assert_eq!(f.take("a", t0), Room::No);
    assert_eq!(f.take("b", t0), Room::Yes, "another target has its own");
    assert_eq!(f.take("a", t0 + FLOOD_WINDOW), Room::Yes);
}

#[test]
fn quiet_hours_stay_the_persons_when_the_clocks_change() {
    // Saved in winter (UTC-8), 22:00 to 8:00 in Los Angeles.
    let q = |zone: &str| Quiet {
        from_min: 22 * 60,
        to_min: 8 * 60,
        utc_offset_min: -480,
        zone: zone.into(),
    };
    let at = |s: &str| s.parse::<jiff::Timestamp>().unwrap().as_second();
    let la = q("America/Los_Angeles");
    assert!(la.now(at("2026-12-22T15:59:00Z")) && !la.now(at("2026-12-22T16:00:00Z")));
    // Summer: 8:00 there is 15:00 UTC.
    assert!(la.now(at("2026-07-01T14:59:00Z")) && !la.now(at("2026-07-01T15:00:00Z")));
    // Without a name (or an unknown one), the minutes as before.
    for z in ["", "Mars/Base"] {
        assert!(q(z).now(at("2026-07-01T15:30:00Z")), "{z}");
    }
}

#[test]
fn a_reason_names_nothing_of_the_persons() {
    for (why, said) in [
        (
            "cannot read /home/me/My Games/x.pkg: denied",
            "cannot read denied",
        ),
        (r"cannot read C:\Users\me\x.pkg", "cannot read"),
        ("refused from 2001:db8::7: closed", "refused from closed"),
        ("mail me@example.org for 2/3 of it", "mail for 2/3 of it"),
    ] {
        let got = plain_reason(why);
        assert!(!got.contains("me") || got.starts_with("mail"), "{got}");
        assert!(!got.contains("x.pkg"), "{got}");
        if !why.contains("My Games") {
            assert_eq!(got, said);
        }
    }
}

#[test]
fn a_token_never_follows_to_another_server() {
    let s = kept("moved");
    let t = s
        .put(
            None,
            &input(json!({"kind": "ntfy", "url": "https://push.home/a", "token": "tk"})),
        )
        .unwrap();
    let id = t["id"].as_str().unwrap();
    let token = || s.lock().targets[0].1.token.clone();
    let url = |u: &str| s.put(Some(id), &input(json!({ "url": u }))).unwrap();
    url("https://PUSH.home/other-topic");
    assert_eq!(token(), "tk", "the same server");
    url("http://push.home/a");
    assert_eq!(token(), "", "not in the clear");
    s.put(Some(id), &input(json!({"token": "tk2"}))).unwrap();
    url("http://elsewhere.example/a");
    assert_eq!(token(), "");
    // Nothing that would break out of the header it goes in.
    let bad = s.put(Some(id), &input(json!({"token": "a\r\nx: y"})));
    assert_eq!(bad.unwrap_err().0, "access_token");
}

#[test]
fn nothing_is_written_or_sent_before_someone_sets_it_up() {
    let d = dir("quiet");
    let a = Arc::new(Alerts::load(Some(&d)));
    a.tell(What::InstallDone, "192.0.2.5", "Game", "");
    assert!(a.tx.get().is_none(), "no thread");
    assert!(!d.exists(), "no key, no file");
    // No data folder at all: told so, and no crash.
    let none = Arc::new(Alerts::default());
    none.tell(What::TooHot, "", "", "");
    assert_eq!(
        none.put(None, &ntfy("https://ntfy.sh/x")).unwrap_err().0,
        "disk"
    );
}

#[test]
fn only_this_user_may_read_the_files_and_a_lost_key_loses_no_file() {
    let d = dir("modes");
    let a = Alerts::load(Some(&d));
    a.put(None, &ntfy("https://ntfy.sh/x")).unwrap();
    #[cfg(unix)]
    for f in [FILE, KEY_FILE] {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(d.join(f)).unwrap().permissions().mode();
        assert_eq!(mode & 0o077, 0, "{f}");
    }
    // A damaged key is never replaced: that would lose every address.
    std::fs::write(d.join(KEY_FILE), b"short").unwrap();
    let b = Alerts::load(Some(&d));
    assert!(b.list().is_empty());
    assert_eq!(
        b.put(None, &ntfy("https://ntfy.sh/y")).unwrap_err().0,
        "disk"
    );
    assert_eq!(std::fs::read(d.join(KEY_FILE)).unwrap(), b"short");
}

#[test]
fn a_redirect_is_not_followed() {
    use std::io::{Read, Write};
    let (away, got) = server(&[200]);
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let at = l.local_addr().unwrap();
    std::thread::spawn(move || {
        let (mut c, _) = l.accept().unwrap();
        let _ = c.read(&mut [0u8; 4096]);
        let _ = write!(
            c,
            "HTTP/1.1 307 X\r\nlocation: {away}/\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"
        );
    });
    let post: Post = (
        format!("http://{at}/"),
        vec![("authorization", "Bearer tk".into())],
        json!({}),
    );
    assert!(send(&post).is_err());
    assert!(got.recv_timeout(Duration::from_millis(300)).is_err());
}

#[test]
fn telling_never_waits_for_a_service_that_hangs() {
    // Takes the connection and never answers.
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/hook", l.local_addr().unwrap());
    let a = Arc::new(kept("hangs"));
    a.put(None, &input(json!({"kind": "webhook", "url": url})))
        .unwrap();
    let t0 = Instant::now();
    for _ in 0..WAITING_MAX * 3 {
        a.tell(What::InstallDone, "192.0.2.5", "Game", "");
    }
    assert!(t0.elapsed() < Duration::from_secs(2), "{:?}", t0.elapsed());
}

#[test]
fn what_was_said_to_run_hot_is_known_after_a_restart() {
    let d = dir("hot");
    let a = Alerts::load(Some(&d));
    a.put(None, &ntfy("https://ntfy.sh/x")).unwrap();
    a.note_hot("192.0.2.5", true);
    let b = Alerts::load(Some(&d));
    assert!(b.said_hot("192.0.2.5") && b.list().len() == 1);
    b.note_hot("192.0.2.5", false);
    assert!(!Alerts::load(Some(&d)).said_hot("192.0.2.5"));
}
