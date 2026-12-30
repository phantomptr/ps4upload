use super::*;
use std::sync::{Arc, Mutex};

/// A pretend PS4 and engine.
#[derive(Default)]
struct Pretend {
    log: Vec<String>,
    clock: Duration,
    seen: Option<Seen>,
    /// Looks after a wake until its helper answers; None: it never wakes.
    wakes_after: Option<u32>,
    wake_says: Option<No>,
    /// Looks until it has fallen asleep.
    settles_after: u32,
    in_use: Option<(&'static str, String)>,
    /// In use only for this many looks.
    in_use_for: Option<u32>,
    /// It can't be told whether it is in use.
    unsure: bool,
    asked_use: u32,
    /// `(name, how its install ends, its code)`
    files: Vec<(&'static str, &'static str, &'static str)>,
    there: Vec<&'static str>,
    left: Vec<&'static str>,
    rows: Vec<Row>,
    backup_later: u32,
    backup_fails: bool,
    /// Stops the run after this long.
    stop_after: Option<(Duration, Arc<AtomicBool>)>,
    kept: Memory,
}

struct Fake {
    p: Mutex<Pretend>,
    t0: Instant,
}

fn fake(p: Pretend) -> Fake {
    Fake {
        p: Mutex::new(p),
        t0: Instant::now(),
    }
}

/// On, with its helper there.
fn on() -> Pretend {
    Pretend {
        seen: Some(Seen::Helper),
        ..Pretend::default()
    }
}

impl Fake {
    fn p(&self) -> std::sync::MutexGuard<'_, Pretend> {
        self.p.lock().unwrap()
    }

    /// What was done, but for the ticks.
    fn log(&self) -> Vec<String> {
        let all = self.p().log.clone();
        all.into_iter().filter(|l| l != "tick").collect()
    }
}

#[async_trait]
impl World for Fake {
    async fn see(&self) -> Seen {
        let mut p = self.p();
        if p.log.iter().any(|l| l == "wake") {
            if let Some(n) = p.wakes_after {
                p.wakes_after = Some(n.saturating_sub(1));
                if n == 0 {
                    p.seen = Some(Seen::Helper);
                }
            }
        }
        p.seen.unwrap_or(Seen::Rests)
    }
    async fn settled(&self) -> bool {
        let mut p = self.p();
        let done = p.settles_after == 0;
        p.settles_after = p.settles_after.saturating_sub(1);
        if !done {
            p.log.push("falling asleep".into());
        }
        done
    }
    async fn wake(&self) -> Result<(), No> {
        let mut p = self.p();
        p.log.push("wake".into());
        p.wake_says.clone().map_or(Ok(()), Err)
    }
    async fn tick(&self) {
        self.p().log.push("tick".into());
    }
    async fn in_use(&self) -> Result<Option<(&'static str, String)>, String> {
        let mut p = self.p();
        p.asked_use += 1;
        if p.unsure {
            return Err("no answer".into());
        }
        let over = p.in_use_for.is_some_and(|n| p.asked_use > n);
        Ok(p.in_use.clone().filter(|_| !over))
    }
    async fn rest(&self) -> Result<(), No> {
        let mut p = self.p();
        p.log.push("rest".into());
        p.seen = Some(Seen::Rests);
        Ok(())
    }
    async fn packages(&self, _: &str, known: &BTreeSet<String>) -> Result<Found, Ended> {
        let p = self.p();
        Ok(Found {
            take: p
                .files
                .iter()
                .map(|(n, ..)| (PathBuf::from(n), format!("key-{n}")))
                .filter(|(_, k)| !known.contains(k))
                .collect(),
            there: p.there.iter().map(|n| format!("key-{n}")).collect(),
            left: p.left.iter().map(|n| n.to_string()).collect(),
        })
    }
    async fn queue_install(&self, file: &Path) -> Result<String, No> {
        let n = name_of(file);
        if n == "refused.pkg" {
            return Err(No::new("busy", "the queue is full"));
        }
        let mut p = self.p();
        p.log.push(format!("install {n}"));
        p.rows.push(Row {
            id: n.clone(),
            status: "queued".into(),
            label: n.clone(),
            ..Row::default()
        });
        Ok(n)
    }
    async fn queue_resume(&self, id: &str) -> Result<(), No> {
        let mut p = self.p();
        p.log.push(format!("resume {id}"));
        for r in p.rows.iter_mut().filter(|r| r.id == id) {
            r.status = "queued".into();
        }
        Ok(())
    }
    async fn queue_remove(&self, id: &str) {
        let mut p = self.p();
        p.log.push(format!("remove {id}"));
        p.rows.retain(|r| r.id != id);
    }
    fn queue(&self) -> Vec<Row> {
        self.p().rows.clone()
    }
    async fn back_up(&self) -> Saves {
        let mut p = self.p();
        if p.backup_later > 0 {
            p.backup_later -= 1;
            return Saves::Later;
        }
        p.log.push("backup".into());
        Saves::Done(if p.backup_fails {
            bad("backup", "disk full")
        } else {
            good("backed_up", "3")
        })
    }
    async fn scan(&self) -> StepResult {
        self.p().log.push("scan".into());
        good("scanned", "0")
    }
    fn keep(&self, memory: &Memory) {
        self.p().kept = memory.clone();
    }
    async fn sleep(&self, d: Duration) {
        let mut p = self.p();
        p.clock += d;
        // Each wait, the next thing under way ends, and the one behind it starts.
        let ends = p.files.clone();
        if let Some(r) = p.rows.iter_mut().find(|r| r.going()) {
            let (status, code) = ends
                .iter()
                .find(|f| f.0 == r.id)
                .map_or(("done", ""), |f| (f.1, f.2));
            r.error = if status == "failed" { "no space" } else { "" }.into();
            r.status = status.into();
            r.code = code.into();
        }
        if let Some(r) = p.rows.iter_mut().find(|r| r.status == "queued") {
            r.status = "running".into();
        }
        if let Some((after, stop)) = &p.stop_after {
            if p.clock >= *after {
                stop.store(true, Ordering::SeqCst);
            }
        }
    }
    fn now(&self) -> Instant {
        self.t0 + self.p().clock
    }
}

struct Ran {
    steps: Vec<StepResult>,
    memory: Memory,
}

impl Ran {
    fn codes(&self) -> Vec<&str> {
        self.steps.iter().map(|s| s.code.as_str()).collect()
    }
    fn ok(&self) -> bool {
        self.steps.iter().all(|s| s.ok)
    }
}

async fn go_with(f: &Fake, stop: &AtomicBool, memory: Memory, steps: &[Step]) -> Ran {
    let mut job = Job {
        w: f,
        label: "Night",
        stop,
        memory,
    };
    let steps = run_steps(&mut job, steps).await;
    Ran {
        steps,
        memory: job.memory,
    }
}

async fn go(f: &Fake, steps: &[Step]) -> Ran {
    go_with(f, &AtomicBool::new(false), Memory::default(), steps).await
}

fn folder() -> Step {
    Step::InstallFolder {
        path: "/new".into(),
    }
}

fn installed(keys: &[&str]) -> Memory {
    Memory {
        installed: keys.iter().map(|k| k.to_string()).collect(),
        ..Memory::default()
    }
}

#[tokio::test]
async fn a_night_wakes_installs_backs_up_and_rests() {
    let f = fake(Pretend {
        wakes_after: Some(3),
        files: vec![("a.pkg", "done", ""), ("old.pkg", "done", "")],
        rows: vec![Row {
            id: "q1".into(),
            status: "paused".into(),
            ..Row::default()
        }],
        ..Pretend::default()
    });
    let steps = [
        Step::Wake,
        folder(),
        Step::RunQueue,
        Step::BackUpSaves,
        Step::Rest,
        Step::Reminder,
    ];
    let known = installed(&["key-old.pkg"]);
    let r = go_with(&f, &AtomicBool::new(false), known, &steps).await;
    assert!(r.ok());
    assert_eq!(
        r.codes(),
        [
            "awake",
            "installed",
            "installed",
            "backed_up",
            "resting",
            "reminder"
        ]
    );
    assert_eq!(
        r.steps.iter().map(|s| s.step.as_str()).collect::<Vec<_>>(),
        [
            "wake",
            "install_folder",
            "run_queue",
            "back_up_saves",
            "rest",
            "reminder"
        ]
    );
    assert_eq!(
        f.log(),
        ["wake", "install a.pkg", "resume q1", "backup", "rest"]
    );
    // Not installed again tomorrow.
    assert_eq!(r.memory, installed(&["key-a.pkg", "key-old.pkg"]));
    assert_eq!(f.p().kept, r.memory, "and kept as it went");
}

#[tokio::test]
async fn a_ps4_that_does_not_wake_ends_it() {
    let f = fake(Pretend::default());
    let r = go(&f, &[Step::Wake, Step::BackUpSaves, Step::Rest]).await;
    assert_eq!(r.codes(), ["no_wake"]);
    assert_eq!(f.log(), ["wake"], "nothing else was tried");
}

/// A PS4 Pro that was asked to work while it fell asleep needed its power button.
#[tokio::test]
async fn nothing_is_asked_of_a_ps4_that_falls_asleep() {
    // Rest mode: the run ends once it has settled.
    let f = fake(Pretend {
        settles_after: 3,
        ..on()
    });
    let r = go(&f, &[Step::Rest]).await;
    assert_eq!(r.codes(), ["resting"]);
    let asleep = "falling asleep";
    assert_eq!(f.log(), ["rest", asleep, asleep, asleep]);
    // A wake meanwhile would be lost: it is sent after that.
    let f = fake(Pretend {
        settles_after: 2,
        wakes_after: Some(1),
        ..Pretend::default()
    });
    let r = go(&f, &[Step::Wake, Step::CleanupScan]).await;
    assert_eq!(r.codes()[0], "awake");
    assert_eq!(f.log()[..3], [asleep, asleep, "wake"]);
    // Work without a wake is not started on it.
    let f = fake(Pretend {
        settles_after: 2,
        ..Pretend::default()
    });
    assert_eq!(go(&f, &[Step::CleanupScan]).await.codes(), ["no_answer"]);
    // One that never settles does not hold the run for ever, and is not said to rest.
    let f = fake(Pretend {
        settles_after: 10_000,
        ..on()
    });
    let r = go(&f, &[Step::Rest]).await;
    assert_eq!((r.codes(), r.ok()), (vec!["no_rest"], false));
    assert!(r.steps[0].words().contains("still answers after 2 minutes"));
    assert!(f.p().clock <= FALLS_ASLEEP + Duration::from_secs(10));
}

#[tokio::test]
async fn waking_without_a_pairing_says_so_at_once() {
    let f = fake(Pretend {
        wake_says: Some(No::new("not_registered", "pair this PS4 first")),
        wakes_after: Some(1),
        ..Pretend::default()
    });
    let r = go(&f, &[Step::Wake, Step::Rest]).await;
    assert_eq!(r.codes(), ["not_paired"]);
    assert_eq!(f.p().clock, Duration::ZERO);
    assert!(r.steps[0].words().contains("Remote Play is not paired"));
    // Another trouble (the sign-in after it) does not mean that the PS4 did not wake.
    let f = fake(Pretend {
        wake_says: Some(No::new("sign_in_failed", "no session")),
        wakes_after: Some(2),
        ..Pretend::default()
    });
    assert_eq!(go(&f, &[Step::Wake]).await.codes(), ["awake"]);
}

#[tokio::test]
async fn a_ps4_that_is_on_without_its_helper_is_not_woken() {
    let f = fake(Pretend {
        seen: Some(Seen::On),
        ..Pretend::default()
    });
    assert_eq!(go(&f, &[Step::Wake]).await.codes(), ["no_helper"]);
    assert!(f.log().is_empty(), "someone may be using it");
}

#[tokio::test]
async fn nothing_is_put_on_the_line_of_a_ps4_that_does_not_answer() {
    for (seen, code) in [
        (Seen::Silent, "no_answer"),
        (Seen::Rests, "no_answer"),
        (Seen::On, "no_helper"),
    ] {
        let f = fake(Pretend {
            seen: Some(seen),
            files: vec![("a.pkg", "done", "")],
            ..Pretend::default()
        });
        let steps = [
            folder(),
            Step::RunQueue,
            Step::BackUpSaves,
            Step::CleanupScan,
        ];
        let r = go(&f, &steps).await;
        assert_eq!(r.codes(), [code; 4], "{seen:?}");
        assert!(f.log().is_empty(), "{seen:?}");
    }
}

#[tokio::test]
async fn a_failed_install_is_tried_again_and_the_ps4_still_rests() {
    let f = fake(Pretend {
        files: vec![
            ("a.pkg", "failed", ""),
            ("b.pkg", "done", ""),
            ("c.pkg", "failed", "already_installed"),
        ],
        ..on()
    });
    let r = go(&f, &[folder(), Step::Rest]).await;
    assert_eq!(r.codes(), ["some_failed", "resting"]);
    assert_eq!(r.steps[0].detail, "1/2: a.pkg: no space");
    // a.pkg comes again tomorrow; c.pkg is there already, and nothing goes over it.
    assert_eq!(r.memory, installed(&["key-b.pkg", "key-c.pkg"]));
}

#[tokio::test]
async fn what_is_on_the_ps4_is_left_alone_and_remembered() {
    let f = fake(Pretend {
        there: vec!["game.pkg"],
        ..on()
    });
    let r = go(&f, &[folder()]).await;
    assert_eq!((r.codes(), r.ok()), (vec!["nothing_new"], true));
    assert_eq!(r.memory, installed(&["key-game.pkg"]));
    assert!(f.log().is_empty());
}

#[tokio::test]
async fn a_package_left_out_is_named() {
    let f = fake(Pretend {
        left: vec!["big.pkg"],
        ..on()
    });
    let r = go(&f, &[folder()]).await;
    assert_eq!(r.codes(), ["left_out"]);
    assert_eq!(r.steps[0].detail, "big.pkg");
    f.p().files = vec![("a.pkg", "done", "")];
    let r = go(&f, &[folder()]).await;
    assert_eq!(r.codes(), ["installed"]);
    assert_eq!(r.steps[0].figures, Some(json!({ "left_out": "big.pkg" })));
}

#[tokio::test]
async fn a_run_cut_off_by_a_restart_does_not_install_twice() {
    // The engine stopped while these were on its queue: one got installed, one still runs, one
    // failed, and someone paused one. Of two more nobody knows how they ended: the PS4 may have gone
    // on with them, so they are not put on the queue a second time.
    let row = |id: &str, status: &str| Row {
        id: id.into(),
        status: status.into(),
        ..Row::default()
    };
    let f = fake(Pretend {
        files: vec![
            ("a.pkg", "done", ""),
            ("b.pkg", "done", ""),
            ("c.pkg", "done", ""),
            ("d.pkg", "done", ""),
            ("e.pkg", "done", ""),
            ("f.pkg", "done", ""),
        ],
        rows: vec![
            row("1", "done"),
            row("2", "running"),
            row("3", "failed"),
            row("4", "paused"),
            row("5", "interrupted"),
            Row {
                code: "install_lost".into(),
                ..row("6", "failed")
            },
        ],
        ..on()
    });
    let mut memory = Memory::default();
    let on_queue = [
        ("1", "a"),
        ("2", "b"),
        ("3", "c"),
        ("4", "d"),
        ("5", "e"),
        ("6", "f"),
    ];
    for (id, key) in on_queue {
        memory.queued.insert(id.into(), format!("key-{key}.pkg"));
    }
    let r = go_with(&f, &AtomicBool::new(false), memory, &[folder()]).await;
    assert_eq!(
        f.log(),
        ["install c.pkg"],
        "only the one that did not make it"
    );
    assert_eq!(
        r.memory.installed,
        installed(&["key-a.pkg", "key-b.pkg", "key-c.pkg"]).installed
    );
    assert_eq!(
        r.memory.queued.keys().collect::<Vec<_>>(),
        ["4", "5", "6"],
        "the paused one is still theirs, and so are those nobody knows about"
    );
    // The run says that not everything was installed, until someone looks at them.
    assert_eq!(r.codes(), ["some_failed"]);
    // One is resumed and the PS4 has it; the other is taken off the queue, and is tried again.
    {
        let mut p = f.p();
        p.rows.retain(|r| r.id != "6");
        let fifth = p.rows.iter_mut().find(|r| r.id == "5").unwrap();
        (fifth.status, fifth.code) = ("failed".into(), "already_installed".into());
        p.log.clear();
    }
    let r = go_with(&f, &AtomicBool::new(false), r.memory, &[folder()]).await;
    assert_eq!(f.log(), ["install f.pkg"]);
    assert!(r.memory.installed.contains("key-e.pkg") && r.memory.installed.contains("key-f.pkg"));
    assert_eq!(r.memory.queued.len(), 1);
}

#[tokio::test]
async fn what_was_installed_is_remembered_though_the_step_did_not_end_well() {
    // The second one could not be queued: the first is installed all the same.
    let f = fake(Pretend {
        files: vec![("a.pkg", "done", ""), ("refused.pkg", "done", "")],
        ..on()
    });
    let r = go(&f, &[folder()]).await;
    assert_eq!(r.codes(), ["some_failed"]);
    assert_eq!(r.steps[0].reason.as_deref(), Some("busy"));
    assert_eq!(r.memory, installed(&["key-a.pkg"]));
}

#[tokio::test]
async fn stopping_it_ends_before_the_next_step_and_takes_the_rest_off_the_queue() {
    let stop = Arc::new(AtomicBool::new(false));
    let f = fake(Pretend {
        files: vec![
            ("a.pkg", "done", ""),
            ("b.pkg", "done", ""),
            ("c.pkg", "done", ""),
        ],
        stop_after: Some((Duration::from_secs(5), stop.clone())),
        ..on()
    });
    let r = go_with(&f, &stop, Memory::default(), &[folder(), Step::Rest]).await;
    assert_eq!(r.codes(), ["stopped"]);
    // b.pkg installs already: it goes on, and is known to be on its way.
    assert_eq!(
        f.log(),
        [
            "install a.pkg",
            "install b.pkg",
            "install c.pkg",
            "remove c.pkg"
        ]
    );
    assert_eq!(r.memory.installed, installed(&["key-a.pkg"]).installed);
    assert_eq!(r.memory.queued.keys().collect::<Vec<_>>(), ["b.pkg"]);
}

#[tokio::test]
async fn it_never_puts_a_ps4_in_use_in_rest_mode() {
    for code in ["game_open", "friends_playing", "remote_play", "busy"] {
        let f = fake(Pretend {
            in_use: Some((code, "x".into())),
            ..on()
        });
        let r = go(&f, &[Step::Rest]).await;
        assert_eq!((r.codes(), r.ok()), (vec![code], false));
        assert!(f.log().is_empty(), "{code}");
    }
}

#[tokio::test]
async fn rest_waits_for_an_install_to_end_but_not_for_a_game() {
    let f = |code, looks| {
        fake(Pretend {
            in_use: Some((code, String::new())),
            in_use_for: Some(looks),
            ..on()
        })
    };
    let installing = f("busy", 20);
    assert_eq!(go(&installing, &[Step::Rest]).await.codes(), ["resting"]);
    assert_eq!(installing.log(), ["rest"]);
    // The PS4 is told that it is in use meanwhile, or it could go to rest by itself.
    assert!(installing.p().log.iter().any(|l| l == "tick"));
    // Someone plays: they are not waited out.
    let playing = f("game_open", 5);
    assert_eq!(go(&playing, &[Step::Rest]).await.codes(), ["game_open"]);
    assert_eq!(playing.p().asked_use, 1);
}

#[tokio::test]
async fn a_ps4_that_can_not_be_asked_is_left_on() {
    let f = fake(Pretend {
        unsure: true,
        ..on()
    });
    let r = go(&f, &[Step::Rest]).await;
    assert_eq!((r.codes(), r.ok()), (vec!["left_on"], false));
    for (seen, code) in [(Seen::Silent, "no_answer"), (Seen::On, "no_helper")] {
        let f = fake(Pretend {
            seen: Some(seen),
            ..Pretend::default()
        });
        assert_eq!(go(&f, &[Step::Rest]).await.codes(), [code]);
        assert!(f.log().is_empty(), "{seen:?}");
    }
    // Only one that says it rests counts as resting.
    let f = fake(Pretend::default());
    let r = go(&f, &[Step::Rest]).await;
    assert_eq!((r.codes(), r.ok()), (vec!["resting_already"], true));
}

#[tokio::test]
async fn nothing_to_do_is_no_failure() {
    let f = fake(on());
    let r = go(&f, &[Step::Wake, folder(), Step::RunQueue]).await;
    assert_eq!(
        (r.ok(), r.codes()),
        (
            true,
            vec!["awake_already", "nothing_new", "nothing_waiting"]
        )
    );
}

#[tokio::test]
async fn a_busy_ps4_is_backed_up_later_and_never_called_done() {
    let f = |later| {
        fake(Pretend {
            backup_later: later,
            ..on()
        })
    };
    let r = go(&f(4), &[Step::BackUpSaves]).await;
    assert_eq!((r.ok(), r.codes()), (true, vec!["backed_up"]));
    let never = f(u32::MAX);
    let r = go(&never, &[Step::BackUpSaves]).await;
    assert_eq!((r.ok(), r.codes()), (false, vec!["too_long"]));
    assert!(never.log().is_empty());
    let f = fake(Pretend {
        backup_fails: true,
        ..on()
    });
    let r = go(&f, &[Step::BackUpSaves]).await;
    assert_eq!((r.ok(), r.steps[0].words()), (false, "disk full".into()));
}

#[test]
fn every_end_has_words_of_its_own() {
    for code in [
        "awake",
        "awake_already",
        "no_wake",
        "not_paired",
        "no_helper",
        "no_answer",
        "installed",
        "nothing_new",
        "left_out",
        "games_unread",
        "nothing_waiting",
        "some_failed",
        "folder",
        "backed_up",
        "saves_wait",
        "scanned",
        "resting",
        "resting_already",
        "game_open",
        "friends_playing",
        "remote_play",
        "busy",
        "left_on",
        "no_rest",
        "too_long",
        "stopped",
    ] {
        for detail in ["", "x"] {
            let w = good(code, detail).words();
            assert!(w.contains(' ') && w != code, "{code}: {w}");
        }
    }
}

#[test]
fn another_devices_automation_alone_is_not_work() {
    let items = |v: Value| work_in(v.as_array().unwrap());
    assert_eq!(items(json!([])), (false, false));
    assert_eq!(
        items(json!([{"kind": "schedule"}, {"kind": "browsers"}])),
        (false, false)
    );
    assert_eq!(
        items(json!([{"kind": "schedule"}, {"kind": "save_backup"}])),
        (false, true)
    );
    assert_eq!(items(json!([{"kind": "Remote Play"}])), (true, false));
}

// ---- the folder ----

fn game(title: &str, version: &str) -> Game {
    Game {
        title_id: title.into(),
        name: title.into(),
        content_id: String::new(),
        version: version.into(),
        kind: "game".into(),
        category: "gd".into(),
        size: 0,
        installed_at: String::new(),
        location: "internal".into(),
        add_ons: Vec::new(),
    }
}

fn pkg(file: &str, kind: &str, title: &str, version: &str) -> Pkg {
    let package = Package {
        content_id: format!("UP0000-{title}_00-{file}"),
        title_id: title.into(),
        kind: kind.into(),
        version: version.into(),
        content_type: "PS4GD".into(),
        ..Package::default()
    };
    Pkg {
        path: file.into(),
        key: format!("key-{file}"),
        fresh: false,
        read: Ok(package),
    }
}

fn taken(f: &Found) -> Vec<String> {
    f.take.iter().map(|(p, _)| name_of(p)).collect()
}

#[test]
fn nothing_goes_over_a_game_that_is_there() {
    let on_ps4 = [game("CUSA00001", "01.05")];
    let f = choose(
        vec![
            pkg("game.pkg", "game", "CUSA00001", "01.00"),
            pkg("same.pkg", "update", "CUSA00001", "01.05"),
            pkg("older.pkg", "update", "CUSA00001", "01.02"),
            pkg("odd.pkg", "update", "CUSA00001", "?"),
            pkg("newer.pkg", "update", "CUSA00001", "01.09"),
            pkg("extra.pkg", "addon", "CUSA00001", ""),
        ],
        &on_ps4,
    );
    assert_eq!(taken(&f), ["newer.pkg", "extra.pkg"]);
    assert_eq!(f.there, ["key-game.pkg", "key-same.pkg", "key-older.pkg"]);
    assert_eq!(f.left, ["odd.pkg"]);
}

#[test]
fn a_game_comes_before_its_newest_update_and_add_ons() {
    let f = choose(
        vec![
            pkg("a-extra.pkg", "addon", "CUSA00002", ""),
            pkg("b-update.pkg", "update", "CUSA00002", "01.09"),
            pkg("c-update.pkg", "update", "CUSA00002", "01.03"),
            pkg("d-game.pkg", "game", "CUSA00002", "01.00"),
            pkg("e-alone.pkg", "update", "CUSA00003", "01.01"),
        ],
        &[],
    );
    assert_eq!(taken(&f), ["d-game.pkg", "b-update.pkg", "a-extra.pkg"]);
    assert_eq!(f.left, ["e-alone.pkg"], "its game is not there");
}

#[test]
fn a_package_that_is_still_arriving_is_left() {
    let mut fresh = pkg("fresh.pkg", "game", "CUSA00001", "01.00");
    fresh.fresh = true;
    let mut cut = pkg("cut.pkg", "game", "CUSA00002", "01.00");
    if let Ok(p) = &mut cut.read {
        p.incomplete = true;
    }
    let mut unread = pkg("unread.pkg", "game", "CUSA00003", "01.00");
    unread.read = Err("too short".into());
    let mut theme = pkg("theme.pkg", "other", "CUSA00004", "");
    if let Ok(p) = &mut theme.read {
        p.content_type.clear();
    }
    // The update of a game that is not whole yet waits with it.
    let update = pkg("update.pkg", "update", "CUSA00002", "01.01");
    let f = choose(vec![fresh, cut, unread, theme, update], &[]);
    assert_eq!(taken(&f), Vec::<String>::new());
    assert_eq!(
        f.left,
        [
            "fresh.pkg",
            "cut.pkg",
            "unread.pkg",
            "theme.pkg",
            "update.pkg"
        ]
    );
}

/// A later part with no first part beside it is left alone; a package that only has such a name is not.
#[test]
fn a_later_part_alone_in_the_folder_is_not_installed() {
    let d = crate::library::fixture::temp_dir("automation-later");
    std::fs::write(d.join("Game_2.pkg"), vec![7u8; 5000]).unwrap();
    crate::library::fixture::write(&d, "Named_2.pkg", &Default::default());
    let pkgs = list_folder(&d)
        .unwrap()
        .into_iter()
        .map(|files| Pkg {
            key: name_of(&files[0]),
            fresh: false,
            read: crate::library::read_package(&files[0]),
            path: files[0].clone(),
        })
        .collect();
    let found = choose(pkgs, &[]);
    assert_eq!(found.left, ["Game_2.pkg"]);
    assert_eq!(
        found.take.iter().map(|(_, k)| k).collect::<Vec<_>>(),
        ["Named_2.pkg"]
    );
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_folder_lists_whole_packages_and_a_split_one_once() {
    let d = crate::library::fixture::temp_dir("automation-folder");
    std::fs::create_dir_all(d.join("folder.pkg")).unwrap();
    for n in [
        "B.PKG",
        "a.pkg",
        "x.txt",
        ".h.pkg",
        "Split_0.pkg",
        "Split_1.pkg",
        "Split_2.pkg",
        "c.pkg.001",
        "c.pkg.002",
        "d.pkg.002",
    ] {
        std::fs::write(d.join(n), b"x").unwrap();
    }
    let got = list_folder(&d).unwrap();
    let names: Vec<Vec<String>> = got
        .iter()
        .map(|s| s.iter().map(|p| name_of(p)).collect())
        .collect();
    assert_eq!(
        names,
        [
            vec!["B.PKG"],
            vec!["Split_0.pkg", "Split_1.pkg", "Split_2.pkg"],
            vec!["a.pkg"],
            vec!["c.pkg.001", "c.pkg.002"]
        ]
    );
    assert!(list_folder(&d.join("none")).is_err());
    // Written now: still arriving. An hour ago, or by a clock a day ahead: a second look decides.
    let now = SystemTime::now();
    let at = |t: SystemTime| {
        let f = std::fs::File::options().write(true).open(d.join("a.pkg"));
        f.unwrap().set_modified(t).unwrap();
        stamp(&d.join("a.pkg"), now).unwrap().2
    };
    let hour = Duration::from_secs(3600);
    assert!(at(now) && at(now + Duration::from_secs(30)));
    assert!(!at(now - hour) && !at(now + hour * 24));
    let _ = std::fs::remove_dir_all(&d);
}
