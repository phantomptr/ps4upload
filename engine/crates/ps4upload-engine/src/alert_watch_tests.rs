use super::*;
use serde_json::json;

fn transfer(id: &str, state: State) -> View {
    View {
        id: id.into(),
        addr: "192.0.2.5".into(),
        src: "/pc/games/Game.bin".into(),
        dest: "/data".into(),
        state,
        bytes_done: 0,
        bytes_total: 0,
        files_done: 0,
        files_total: 0,
        speed_bps: 0,
        bytes_sent: 0,
        written_bps: 0,
        bottleneck: None,
        error: (state == State::Failed).then(|| "the disk is full".into()),
        reason: None,
        placed: None,
        paused_by: None,
        send_now: false,
        stalled: false,
        stalled_s: 0,
        job_id: String::new(),
        archive: None,
        from_addr: None,
        changed_count: 0,
        changed_files: Vec::new(),
        damaged_blocks: 0,
        files_restarted: 0,
    }
}

fn item(id: &str, kind: &str, status: &str, src: &str) -> Item {
    serde_json::from_value(json!({
        "id": id, "console": "192.0.2.5", "addr": "192.0.2.5", "kind": kind, "label": "A Game",
        "status": status, "request": {"src": src}, "added_at_ms": 1, "started_at_ms": 5,
        "error": (status == "failed").then_some("no room"),
    }))
    .unwrap()
}

fn run(id: &str, state: &str, src: &str) -> Run {
    Run {
        id: id.into(),
        addr: "192.0.2.5".into(),
        src: src.into(),
        state: state.into(),
        started_at_ms: 9,
        ..Run::default()
    }
}

fn lists() -> Lists {
    Lists {
        transfers: vec![],
        queued: HashSet::new(),
        comes_back: HashSet::new(),
        queue: vec![],
        runs: vec![],
    }
}

fn whats(t: &[Told]) -> Vec<(What, &str)> {
    t.iter().map(|t| (t.what, t.name.as_str())).collect()
}

const S: fn(u64) -> Duration = Duration::from_secs;

#[test]
fn what_had_ended_before_a_restart_is_old_news_and_an_end_is_told_once() {
    let t0 = Instant::now();
    let mut e = Ends::default();
    let mut l = lists();
    // As an engine that starts again finds them.
    l.transfers = vec![
        transfer("t1", State::Failed),
        transfer("t2", State::Running),
    ];
    l.queue = vec![item("q1", "install", "failed", "/pc/a.pkg")];
    l.runs = vec![run("r1", "running", "/pc/b.pkg")];
    assert!(e.look(&l, t0).is_empty());
    assert!(e.look(&l, t0 + S(60)).is_empty());
    l.transfers[1] = transfer("t2", State::Failed);
    l.runs[0].state = "done".into();
    assert_eq!(
        whats(&e.look(&l, t0 + S(61))),
        [(What::InstallDone, "b.pkg")]
    );
    let told = e.look(&l, t0 + S(64));
    assert_eq!(whats(&told), [(What::TransferFailed, "Game.bin")]);
    assert_eq!(told[0].why, "the disk is full");
    for n in 65..200 {
        assert!(e.look(&l, t0 + S(n)).is_empty());
    }
    // Sent again by hand, and failed again: that is another end.
    l.transfers[1] = transfer("t2", State::Running);
    e.look(&l, t0 + S(300));
    l.transfers[1] = transfer("t2", State::Failed);
    e.look(&l, t0 + S(301));
    assert_eq!(e.look(&l, t0 + S(304)).len(), 1);
}

#[test]
fn one_that_starts_and_ends_between_two_looks_is_told_too() {
    let t0 = Instant::now();
    let mut e = Ends::default();
    e.look(&lists(), t0);
    let mut l = lists();
    l.runs = vec![run("r1", "failed", "/pc/b.pkg")];
    l.runs[0].error = Some("the PS4 refused it".into());
    let told = e.look(&l, t0 + S(1));
    assert_eq!(whats(&told), [(What::InstallFailed, "b.pkg")]);
}

#[test]
fn an_upload_or_install_of_the_queue_is_one_message_not_two() {
    let t0 = Instant::now();
    let mut e = Ends::default();
    e.look(&lists(), t0);
    let mut l = lists();
    // The transfer fails before the queue has said that it is its own.
    l.transfers = vec![transfer("t1", State::Failed)];
    l.queue = vec![item("q1", "upload", "running", "/pc/games/Game.bin")];
    assert!(e.look(&l, t0 + S(1)).is_empty());
    l.queued.insert("t1".into());
    l.queue = vec![item("q1", "upload", "failed", "/pc/games/Game.bin")];
    assert_eq!(
        whats(&e.look(&l, t0 + S(2))),
        [(What::TransferFailed, "A Game")]
    );
    assert!(e.look(&l, t0 + S(30)).is_empty());
    // The queue's install says done while its run still looks for the game's folder: the run
    // speaks, with the queue's name for it.
    let mut l = lists();
    l.queue = vec![item("q2", "install", "done", "/pc/a.pkg")];
    l.runs = vec![run("r1", "running", "/pc/a.pkg")];
    assert!(e.look(&l, t0 + S(40)).is_empty());
    l.runs[0].state = "failed".into();
    assert_eq!(
        whats(&e.look(&l, t0 + S(41))),
        [(What::InstallFailed, "A Game")]
    );
    // One that never got as far as a run is the queue's to tell.
    l.queue
        .push(item("q3", "install", "failed", "/pc/gone.pkg"));
    let told = e.look(&l, t0 + S(42));
    assert_eq!(whats(&told), [(What::InstallFailed, "A Game")]);
    assert_eq!(told[0].why, "no room");
}

#[test]
fn what_someone_stopped_and_what_goes_on_by_itself_is_no_news() {
    let t0 = Instant::now();
    let mut e = Ends::default();
    e.look(&lists(), t0);
    let mut l = lists();
    l.transfers = vec![
        transfer("t1", State::Cancelled),
        transfer("t2", State::Paused),
    ];
    let mut half = transfer("t3", State::Failed);
    half.reason = Some(crate::transfers::OTHER_HALF);
    l.transfers.push(half);
    l.queue = vec![
        item("q1", "upload", "cancelled", "/a"),
        item("q2", "upload", "interrupted", "/b"),
    ];
    l.runs = vec![run("r1", "failed", "/pc/a.pkg")];
    l.runs[0].reason = Some("cancelled".into());
    e.look(&l, t0 + S(1));
    assert!(e.look(&l, t0 + S(60)).is_empty());
    // Its PS4 went away: told only when it stays away.
    let mut l = lists();
    l.transfers = vec![transfer("t4", State::Failed)];
    l.comes_back.insert("t4".into());
    e.look(&l, t0 + S(100));
    assert!(e.look(&l, t0 + S(500)).is_empty());
    assert_eq!(e.look(&l, t0 + S(701)).len(), 1);
    assert!(e.look(&l, t0 + S(2000)).is_empty());
}

#[test]
fn a_saves_files_are_one_message_that_names_the_game() {
    let t0 = Instant::now();
    let mut e = Ends::default();
    e.look(&lists(), t0);
    let mut l = lists();
    for n in 0..6 {
        let mut t = transfer(&format!("t{n}"), State::Failed);
        t.dest = "/user/home/10000001/savedata/CUSA00001".into();
        l.transfers.push(t);
    }
    e.look(&l, t0 + S(1));
    assert_eq!(
        whats(&e.look(&l, t0 + S(4))),
        [(What::TransferFailed, "CUSA00001")]
    );
}

#[test]
fn a_links_key_is_not_part_of_the_name() {
    let t0 = Instant::now();
    let mut e = Ends::default();
    e.look(&lists(), t0);
    let mut l = lists();
    l.runs = vec![run(
        "r1",
        "done",
        "https://nas.example/g/Game.pkg?key=s3cret#x",
    )];
    assert_eq!(
        whats(&e.look(&l, t0 + S(1))),
        [(What::InstallDone, "Game.pkg")]
    );
}

#[test]
fn heat_is_said_once_until_it_cools_and_never_for_a_spike() {
    let mut h = Heat::default();
    let said: Vec<bool> = [
        90, 91, 70, 90, 90, 90, 95, 85, 90, 90, 90, 0, 79, 89, 89, 89,
    ]
    .into_iter()
    .map(|c| h.take(c))
    .collect();
    let at: Vec<usize> = (0..said.len()).filter(|i| said[*i]).collect();
    assert_eq!(
        at,
        [5, 15],
        "at the third in a row, and again only after it cooled"
    );
    // Said before the engine started again: not again until it cools.
    let mut h = Heat { hot: 0, said: true };
    assert!([90, 90, 90, 90].iter().all(|c| !h.take(*c)));
}
