use super::mqtt::{Got, Inbox};
use super::*;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::mpsc;

fn ps4(state: &'static str) -> Seen {
    Seen {
        id: "d4f7d5".into(),
        name: "Living room".into(),
        state,
        game: String::new(),
        cpu: Some(61),
        soc: None,
        firmware: "9.00".into(),
    }
}

fn settings(control: bool) -> Settings {
    Settings {
        enabled: true,
        host: "127.0.0.1".into(),
        client: "abc".into(),
        user: "ha".into(),
        control,
        ..Settings::default()
    }
}

#[test]
fn packets_are_what_the_standard_says() {
    let hello = mqtt::connect(&mqtt::Hello {
        client: "c",
        user: "u",
        password: "p",
        will: ("t", "off"),
        keep_alive: 120,
    });
    assert_eq!(
        hello,
        [
            &[0x10, 27][..],
            &[0, 4],
            b"MQTT",
            &[4, 0xE6, 0, 120],
            &[0, 1, b'c', 0, 1, b't', 0, 3],
            b"off",
            &[0, 1, b'u', 0, 1, b'p'],
        ]
        .concat()
    );
    // A password without a user may not be sent.
    let anonymous = mqtt::connect(&mqtt::Hello {
        client: "c",
        user: "",
        password: "p",
        will: ("t", "off"),
        keep_alive: 1,
    });
    assert_eq!(anonymous[9], 0x26);
    // A length past 127 takes two bytes.
    let long = mqtt::publish_kept("a", &"x".repeat(200));
    assert_eq!(&long[..6], &[0x31, 203, 1, 0, 1, b'a']);
    assert_eq!(long.len(), 3 + 203);
    assert_eq!(mqtt::subscribe("a"), [0x82, 6, 0, 1, 0, 1, b'a', 0]);
}

#[test]
fn a_message_is_read_however_it_is_cut_and_a_stranger_is_told_apart() {
    let bytes = [
        mqtt::publish_kept("a/b", "wake"),
        vec![0xD0, 0],
        vec![0x20, 2, 0, 5],
    ]
    .concat();
    let mut inbox = Inbox::default();
    let mut got = Vec::new();
    for b in bytes {
        inbox.fill(&mut &[b][..]).unwrap();
        while let Some(g) = inbox.next().unwrap() {
            got.push(g);
        }
    }
    let kept = Got::Message {
        topic: "a/b".into(),
        body: "wake".into(),
        kept: true,
    };
    assert_eq!(got, [kept, Got::Other, Got::Welcome(5)]);
    let mut web = Inbox::default();
    web.fill(&mut &[0x48, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF][..])
        .unwrap();
    assert!(web.next().is_err());
    let mut huge = Inbox::default();
    huge.fill(&mut &[0x30, 0xFF, 0xFF, 0xFF, 0x7F][..]).unwrap();
    assert!(huge.next().is_err());
    // A message cut short inside its own length is nothing, not a crash.
    let mut torn = Inbox::default();
    torn.fill(&mut &[0x30, 2, 0, 9][..]).unwrap();
    assert_eq!(torn.next().unwrap(), Some(Got::Other));
}

#[test]
fn only_a_fresh_ask_for_one_ps4_counts() {
    let t = command_topic("d4f7d5");
    assert_eq!(
        ask_of(&t, "rest", false),
        Some(("d4f7d5".into(), Ask::Rest))
    );
    assert_eq!(
        ask_of(&t, " wake ", false),
        Some(("d4f7d5".into(), Ask::Wake))
    );
    assert_eq!(ask_of(&t, "rest", true), None, "kept from earlier");
    assert_eq!(ask_of(&t, "restart", false), None);
    assert_eq!(ask_of("ps4upload/ps4_a/b/command", "rest", false), None);
    assert_eq!(ask_of("ps4upload/ps4_/command", "rest", false), None);
}

#[test]
fn home_assistant_is_told_what_it_needs() {
    let all = discovery(&ps4("on"), &settings(true));
    let topics: Vec<&str> = all.iter().map(|(t, _)| t.as_str()).collect();
    assert_eq!(
        topics,
        [
            "homeassistant/sensor/ps4_d4f7d5/state/config",
            "homeassistant/sensor/ps4_d4f7d5/game/config",
            "homeassistant/sensor/ps4_d4f7d5/cpu/config",
            "homeassistant/sensor/ps4_d4f7d5/soc/config",
            "homeassistant/button/ps4_d4f7d5/wake/config",
            "homeassistant/button/ps4_d4f7d5/rest/config",
        ]
    );
    let cpu: Value = serde_json::from_str(&all[2].1).unwrap();
    assert_eq!(cpu["value_template"], "{{ value_json.cpu }}");
    assert_eq!(cpu["unit_of_measurement"], "°C");
    assert_eq!(cpu["availability_topic"], "ps4upload/abc/status");
    assert_eq!(cpu["device"]["name"], "Living room");
    assert_eq!(cpu["device"]["sw_version"], "9.00");
    let rest: Value = serde_json::from_str(&all[5].1).unwrap();
    assert_eq!(
        (&rest["command_topic"], &rest["payload_press"]),
        (&json!(command_topic("d4f7d5")), &json!("rest"))
    );
    // Not allowed to: the buttons are taken away, the rest stays.
    let readonly = discovery(&ps4("on"), &settings(false));
    assert!(readonly[4].1.is_empty() && readonly[5].1.is_empty() && !readonly[3].1.is_empty());
    let body: Value = serde_json::from_str(&state_body(&ps4("on"))).unwrap();
    assert_eq!(
        body,
        json!({"state": "on", "game": "", "cpu": 61, "soc": null})
    );
}

#[test]
fn settings_are_checked_and_the_password_is_sealed() {
    let key = [7u8; 32];
    let patch = |v: Value| serde_json::from_value::<Patch>(v).unwrap();
    let s = Settings::default();
    assert_eq!(
        apply(&s, patch(json!({"enabled": true})), &key)
            .unwrap_err()
            .0,
        "host"
    );
    assert_eq!(
        apply(&s, patch(json!({"host": "a b"})), &key)
            .unwrap_err()
            .0,
        "host"
    );
    assert_eq!(
        apply(&s, patch(json!({"port": 0})), &key).unwrap_err().0,
        "port"
    );
    let n = apply(
        &s,
        patch(json!({"enabled": true, "host": " mqtt://192.168.1.20/ ", "password": "hunter2"})),
        &key,
    )
    .unwrap();
    assert_eq!(
        (n.host.as_str(), n.port, n.control),
        ("192.168.1.20", 1883, false)
    );
    assert!(!n.password.contains("hunter2") && n.client.len() == 10);
    let same = apply(&n, patch(json!({"user": "me"})), &key).unwrap();
    assert_eq!((&same.password, &same.client), (&n.password, &n.client));
    assert!(apply(&n, patch(json!({"password": ""})), &key)
        .unwrap()
        .password
        .is_empty());
}

#[test]
fn a_password_is_never_sent_to_another_broker() {
    let key = [7u8; 32];
    let patch = |v: Value| serde_json::from_value::<Patch>(v).unwrap();
    let s = apply(
        &Settings::default(),
        patch(json!({"host": "nas.home", "user": "ha", "password": "hunter2"})),
        &key,
    )
    .unwrap();
    let with = |v: Value| apply(&s, patch(v), &key).unwrap();
    assert!(!with(json!({"host": "NAS.home", "port": 1884}))
        .password
        .is_empty());
    assert!(with(json!({"host": "elsewhere.example"}))
        .password
        .is_empty());
    assert!(!with(json!({"host": "10.0.0.2", "password": "new"}))
        .password
        .is_empty());
}

#[test]
fn a_known_ps4_and_the_settings_outlive_a_restart() {
    let d = crate::test_tmp::temp_path(format!("ps4upload-ha-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let ha = HomeAssistant::load(Some(&d));
    assert!(!d.exists(), "nothing is written before it is set up");
    ha.change(
        serde_json::from_value(json!({"host": "nas.home", "user": "ha", "password": "s3cret"}))
            .unwrap(),
    )
    .unwrap();
    let known = Known {
        id: "d4f7d5".into(),
        heard: true,
        ..Known::default()
    };
    ha.note(BTreeMap::from([("10.0.0.5".to_string(), known.clone())]));
    let raw = std::fs::read_to_string(d.join(FILE)).unwrap();
    assert!(!raw.contains("s3cret"), "{raw}");
    assert!(!ha.view().to_string().contains("s3cret"));
    #[cfg(unix)]
    for f in [FILE, KEY_FILE] {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(d.join(f)).unwrap().permissions().mode();
        assert_eq!(mode & 0o077, 0, "{f}");
    }
    let again = HomeAssistant::load(Some(&d));
    let set = again.lock().settings.clone();
    assert_eq!(again.password(&set).unwrap(), "s3cret");
    assert_eq!(again.lock().ps4s["10.0.0.5"], known);
    assert!(!set.enabled && !set.control, "off until switched on");
}

// ── how a PS4 is told ───────────────────────────────────────────────────

fn look(power: Power, code: Option<u16>) -> Look {
    Look {
        power,
        ddp: code.map(|code| ps4upload_core::ddp::DdpStatus {
            code,
            host_id: "AA:BB01".into(),
            host_name: "PS4-1".into(),
            system_version: "09008031".into(),
            running_app_name: if code == 200 { "A Game" } else { "" }.into(),
            ..Default::default()
        }),
        cpu: (power == Power::On).then_some(60),
        soc: None,
    }
}

/// The state and game told after each look, `None` when it is not told of.
fn states(known: &mut Known, looks: &[Look], own: &str) -> Vec<Option<(&'static str, String)>> {
    let mut last = Default::default();
    looks
        .iter()
        .map(|l| {
            let title = if l.power == Power::On && l.ddp.is_none() {
                "CUSA00001"
            } else {
                ""
            };
            let own = (!own.is_empty()).then(|| own.to_string());
            after(l, known, &mut last, None, own, title.into()).map(|s| (s.state, s.game))
        })
        .collect()
}

#[test]
fn on_rest_and_off_are_told_and_one_lost_answer_is_not_off() {
    let (on, rest) = (look(Power::On, Some(200)), look(Power::Rest, Some(620)));
    let gone = look(Power::Silent, None);
    let mut k = Known::default();
    let looks = [
        on.clone(),
        gone.clone(),
        rest,
        gone.clone(),
        gone.clone(),
        gone,
        on,
    ];
    let got: Vec<_> = states(&mut k, &looks, "")
        .into_iter()
        .map(|s| s.unwrap())
        .collect();
    let names: Vec<_> = got.iter().map(|s| s.0).collect();
    assert_eq!(names, ["on", "on", "rest", "rest", "rest", "off", "on"]);
    assert_eq!((got[0].1.as_str(), got[2].1.as_str()), ("A Game", ""));
    assert_eq!((k.id.as_str(), k.firmware.as_str()), ("aabb01", "9.00"));
}

#[test]
fn a_ps4_whose_discovery_never_answers_is_unknown_when_silent_never_off() {
    let up = look(Power::On, None);
    let gone = look(Power::Silent, None);
    let mut k = Known::default();
    let mut looks = vec![up; 4];
    looks.extend(vec![gone; 6]);
    let got = states(&mut k, &looks, "helper-id");
    assert_eq!(&got[..2], [None, None], "its discovery may only be slow");
    assert_eq!(got[2], Some(("on", "CUSA00001".into())));
    let last: Vec<_> = got[4..].iter().map(|s| s.as_ref().unwrap().0).collect();
    assert_eq!(
        last,
        ["on", "on", "unknown", "unknown", "unknown", "unknown"]
    );
    // Never met at all: nothing to call it by.
    let mut k = Known::default();
    let never = states(&mut k, &vec![look(Power::Silent, None); 5], "");
    assert!(never.iter().all(Option::is_none));
}

#[test]
fn after_a_restart_silence_is_unknown_first_and_a_moved_engine_unlearns() {
    let heard = Known {
        id: "aabb01".into(),
        heard: true,
        ..Known::default()
    };
    let gone = look(Power::Silent, None);
    let of = |k: &mut Known, l: &[Look]| -> Vec<&'static str> {
        states(k, l, "x")
            .into_iter()
            .map(|s| s.unwrap().0)
            .collect()
    };
    let mut k = heard.clone();
    assert_eq!(
        of(&mut k, &vec![gone.clone(); 3]),
        ["unknown", "unknown", "off"]
    );
    // Its helper answers and its discovery does not get through any more.
    let mut k = heard;
    let mut looks = vec![look(Power::On, None); 4];
    looks.extend(vec![gone; 5]);
    let got = of(&mut k, &looks);
    assert_eq!(got.last(), Some(&"unknown"), "{got:?}");
    assert_eq!(k.id, "aabb01", "the same PS4 there");
}

// ── a whole connection, with a broker of our own ────────────────────────

struct Script {
    looks: Vec<Vec<Seen>>,
    asked: mpsc::Sender<(String, Ask)>,
    /// Ends when something arrives here: whether it is switched off.
    end: mpsc::Receiver<bool>,
    pace: (Duration, u16),
}

impl Around for Script {
    fn pace(&self) -> (Duration, u16) {
        self.pace
    }
    fn look(&mut self) -> Vec<Seen> {
        if self.looks.len() > 1 {
            self.looks.remove(0)
        } else {
            self.looks[0].clone()
        }
    }
    fn asked(&mut self, id: &str, ask: Ask) {
        let _ = self.asked.send((id.into(), ask));
    }
    fn over(&mut self) -> Option<bool> {
        self.end.try_recv().ok()
    }
}

/// Reads what the engine says until `until` is among it: topic and body.
fn hear(
    s: &mut TcpStream,
    inbox: &mut Inbox,
    until: impl Fn(&str, &str) -> bool,
) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let end = Instant::now() + Duration::from_secs(20);
    while Instant::now() < end {
        while let Some(g) = inbox.next().unwrap() {
            if let Got::Message { topic, body, .. } = g {
                let last = until(&topic, &body);
                out.push((topic, body));
                if last {
                    return out;
                }
            }
        }
        assert!(inbox.fill(s).unwrap(), "hung up early: {out:?}");
    }
    panic!("not heard: {out:?}");
}

#[test]
fn it_says_hello_tells_the_state_takes_an_ask_and_tidies_up_when_switched_off() {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut set = settings(true);
    set.port = l.local_addr().unwrap().port();
    let (asked, asks) = mpsc::channel();
    let (end, ended) = mpsc::channel();
    let engine = std::thread::spawn(move || {
        let mut around = Script {
            looks: vec![vec![ps4("on")]],
            asked,
            end: ended,
            pace: (LOOK_EVERY, KEEP_ALIVE_SECS),
        };
        session(&set, "secret", &mut around)
    });
    let (mut s, _) = l.accept().unwrap();
    s.set_read_timeout(Some(Duration::from_millis(200)))
        .unwrap();
    let mut first = [0u8; 256];
    let n = s.read(&mut first).unwrap();
    let hello = String::from_utf8_lossy(&first[..n]).into_owned();
    assert!(hello.contains("ps4upload-abc") && hello.contains("secret"));
    s.write_all(&[0x20, 2, 0, 0]).unwrap();
    let mut inbox = Inbox::default();
    let state = state_topic("d4f7d5");
    let said = hear(&mut s, &mut inbox, |t, _| t == state);
    assert_eq!(said[0], ("ps4upload/abc/status".into(), "online".into()));
    assert_eq!(said.len(), 1 + 6 + 1);
    assert!(said[7].1.contains("\"state\":\"on\""));
    // The broker hands on a press of the button (fresh, so not marked as kept).
    let mut press = mqtt::publish_kept(&command_topic("d4f7d5"), "rest");
    press[0] = 0x30;
    s.write_all(&press).unwrap();
    assert_eq!(
        asks.recv_timeout(Duration::from_secs(10)).unwrap(),
        ("d4f7d5".into(), Ask::Rest)
    );
    end.send(true).unwrap();
    let bye = hear(&mut s, &mut inbox, |_, b| b == "offline");
    let gone = bye
        .iter()
        .filter(|(t, b)| t.starts_with("homeassistant/") && b.is_empty());
    assert_eq!(gone.count(), 6);
    assert_eq!(engine.join().unwrap(), Ok(()));
}

#[test]
fn a_wrong_password_and_a_broker_that_is_not_there_say_so() {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut set = settings(false);
    set.port = l.local_addr().unwrap().port();
    let (asked, _a) = mpsc::channel();
    let (_e, end) = mpsc::channel();
    let mut around = Script {
        looks: vec![vec![]],
        asked,
        end,
        pace: (LOOK_EVERY, KEEP_ALIVE_SECS),
    };
    let broker = std::thread::spawn(move || {
        let (mut s, _) = l.accept().unwrap();
        let _ = s.read(&mut [0u8; 256]);
        s.write_all(&[0x20, 2, 0, 5]).unwrap();
    });
    let e = session(&set, "", &mut around).unwrap_err();
    assert!(e.contains("user name or password"), "{e}");
    broker.join().unwrap();
    let e = session(&set, "", &mut around).unwrap_err();
    assert!(e.contains("did not answer"), "{e}");
}

#[test]
fn a_ps4_whose_heat_always_changes_keeps_the_connection_and_a_removed_one_goes() {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut set = settings(false);
    set.port = l.local_addr().unwrap().port();
    let (asked, _asks) = mpsc::channel();
    let (end, ended) = mpsc::channel();
    // Another temperature at every look, for well over twice the keep-alive; then it is removed.
    let mut looks: Vec<Vec<Seen>> = (0..7)
        .map(|n| {
            let mut p = ps4("on");
            p.cpu = Some(50 + n);
            vec![p]
        })
        .collect();
    looks.push(vec![]);
    let engine = std::thread::spawn(move || {
        let mut around = Script {
            looks,
            asked,
            end: ended,
            pace: (Duration::from_millis(900), 2),
        };
        session(&set, "", &mut around)
    });
    let (mut s, _) = l.accept().unwrap();
    s.set_read_timeout(Some(Duration::from_millis(100)))
        .unwrap();
    let _ = s.read(&mut [0u8; 256]).unwrap();
    s.write_all(&[0x20, 2, 0, 0]).unwrap();
    let mut inbox = Inbox::default();
    let (mut pings, mut heats, mut gone) = (0, 0, 0);
    let until = Instant::now() + Duration::from_secs(30);
    while gone < 4 && Instant::now() < until {
        while let Some(g) = inbox.next().unwrap() {
            match g {
                Got::Message { topic, body, .. } => {
                    heats += usize::from(topic == state_topic("d4f7d5"));
                    // The buttons (not allowed here) are empty from the start.
                    gone += usize::from(topic.contains("/sensor/") && body.is_empty());
                }
                // Only a ping is answered, as a real broker does.
                _ => {
                    pings += 1;
                    s.write_all(&[0xD0, 0]).unwrap();
                }
            }
        }
        assert!(inbox.fill(&mut s).unwrap(), "it gave up on the broker");
    }
    assert!(
        pings >= 3 && heats >= 7 && gone == 4,
        "{pings} {heats} {gone}"
    );
    end.send(false).unwrap();
    assert_eq!(engine.join().unwrap(), Ok(()));
}
