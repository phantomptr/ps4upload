//! How long each game was played, hour by hour: `GET /api/ps4/play-history`,
//! `POST /api/ps4/play-history/total` and `POST /api/ps4/play-history/reset`.
//!
//! Nothing this project knows of on a PS4 says how long a game was played, so the engine counts it
//! from what it sees anyway: every answer to "what runs on this PS4" that passes through it (an
//! open app asks once a minute, the automatic save backups about as often). Nothing more is asked
//! of the PS4 for this, so time nobody looked at is not in it, and the app says so.
//!
//! - A game gets the time between two looks that both saw it, and none when they are further apart
//!   than [`MAX_GAP`]: nobody was looking.
//! - The looks of every window and device go into one line per PS4, and each adds only the time
//!   since the one before it, whoever's that was. So two of them never count the same minute twice.
//! - The time between looks comes from a clock that only runs forward. The computer's date only
//!   says which hour it goes to: a date that is changed moves nothing already counted, and adds
//!   nothing.
//!
//! - A game's whole time can be set by hand: what was played before anyone counted. What is counted
//!   from then on is added to it. The hours stay as they were counted, so a time set by hand is
//!   never play of this year.
//!
//! Kept per PS4 (its own id, not its address) in `play-history.json` in the data folder.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use axum::extract::{Query, State};
use axum::response::{IntoResponse, Response};
use axum::Json;
use ps4upload_ava1::Client;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::{missing_addr, need_addr, AppState};

pub const FILE: &str = "play-history.json";
/// Looks further apart than this say nothing about the time between them.
const MAX_GAP: Duration = Duration::from_secs(150);
/// Time counted and not in the file yet, at most (a game that comes or goes writes it at once).
const UNSAVED_MS: u64 = 50_000;
const HOUR: u64 = 3600;
/// The hours answered one by one: the last 32 days.
const HOURS_SHOWN: u32 = 32 * 24;
/// 2026-12-01: a date before this is a clock that was never set (a small computer without a
/// battery starts in 1970).
const CLOCK_SET: u64 = 1_796_083_200;
/// The longest time that can be set by hand.
const TOTAL_MAX: u64 = 100_000 * HOUR;

/// Milliseconds by game.
type Played = BTreeMap<String, u64>;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Title {
    name: String,
    /// An app (a video service, say), not a game.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    app: bool,
}

/// A game's whole time as the user set it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Chosen {
    secs: u64,
    /// What was counted by then: only what came after is added.
    counted_ms: u64,
}

/// One PS4's.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Console {
    /// The games' names, kept for when one is not installed any more.
    #[serde(default)]
    titles: BTreeMap<String, Title>,
    /// Hour (since 1970, UTC) → what was played in it.
    #[serde(default)]
    hours: BTreeMap<u32, Played>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    chosen: BTreeMap<String, Chosen>,
}

impl Console {
    fn counted_ms(&self, title_id: &str) -> u64 {
        let of = self.hours.values().filter_map(|p| p.get(title_id));
        of.fold(0, |sum, ms| sum.saturating_add(*ms))
    }

    /// The whole time of a game, in seconds: as counted, or as set and what was counted since.
    fn total_secs(&self, title_id: &str) -> u64 {
        let counted = self.counted_ms(title_id);
        match self.chosen.get(title_id) {
            Some(c) => c.secs + counted.saturating_sub(c.counted_ms) / 1000,
            None => counted / 1000,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Kept {
    /// By the PS4's own id.
    #[serde(default)]
    consoles: BTreeMap<String, Console>,
    /// Address → the PS4 that last answered there.
    #[serde(default)]
    at: BTreeMap<String, String>,
}

/// The last look at a PS4, whoever's it was.
struct Look {
    at: Instant,
    titles: BTreeSet<String>,
}

#[derive(Default)]
struct Inner {
    kept: Kept,
    looks: HashMap<String, Look>,
    unsaved_ms: u64,
}

#[derive(Default)]
pub struct PlayHistory {
    file: Option<PathBuf>,
    inner: Mutex<Inner>,
    /// Held while the file is written, so an older state never lands after a newer one.
    saving: Mutex<()>,
}

/// What a [`PlayHistory::look`] sees.
struct Seen<'a> {
    host: &'a str,
    ps4: &'a str,
    titles: &'a BTreeSet<String>,
    /// The computer's date (Unix seconds).
    date: u64,
}

impl PlayHistory {
    pub fn from_data_dir(dir: Option<&Path>) -> PlayHistory {
        let file = dir.map(|d| d.join(FILE));
        let kept = file
            .as_deref()
            .and_then(crate::settings_store::read_kept_or_aside::<Kept>)
            .unwrap_or_default();
        PlayHistory {
            file,
            inner: Mutex::new(Inner {
                kept,
                ..Inner::default()
            }),
            saving: Mutex::default(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Counts one look at a PS4, made `at`. True when the file is to be written.
    fn look(&self, seen: &Seen, at: Instant) -> bool {
        let mut inner = self.lock();
        let before = inner.looks.get(seen.ps4);
        // One that was waiting for its turn here is older than the last: it says nothing new.
        if before.is_some_and(|b| b.at > at) {
            return false;
        }
        let gap = before.map(|b| at.duration_since(b.at));
        let both: Vec<String> = match (before, gap) {
            (Some(b), Some(gap)) if gap <= MAX_GAP => {
                b.titles.intersection(seen.titles).cloned().collect()
            }
            _ => Vec::new(),
        };
        let changed = before.is_some_and(|b| b.titles != *seen.titles);
        inner.looks.insert(
            seen.ps4.to_string(),
            Look {
                at,
                titles: seen.titles.clone(),
            },
        );
        let moved = inner.kept.at.get(seen.host).map(String::as_str) != Some(seen.ps4);
        if moved {
            inner
                .kept
                .at
                .insert(seen.host.to_string(), seen.ps4.to_string());
        }
        let ms = gap.map_or(0, |g| g.as_millis() as u64);
        if ms > 0 && !both.is_empty() {
            let console = inner.kept.consoles.entry(seen.ps4.to_string()).or_default();
            let hour = if seen.date >= CLOCK_SET {
                (seen.date / HOUR) as u32
            } else {
                // The clock is not set: with the last hour that is known.
                let last = console.hours.keys().next_back();
                last.copied().unwrap_or((CLOCK_SET / HOUR) as u32)
            };
            let played = console.hours.entry(hour).or_default();
            for t in both {
                let was = played.entry(t).or_default();
                *was = was.saturating_add(ms);
            }
            inner.unsaved_ms += ms;
        }
        let due = inner.unsaved_ms >= UNSAVED_MS || (changed && inner.unsaved_ms > 0) || moved;
        if due {
            inner.unsaved_ms = 0;
        }
        due
    }

    /// Keeps the names of the games counted on `ps4` that `find` knows.
    fn name(&self, ps4: &str, find: impl Fn(&str) -> Option<(String, bool)>) {
        let mut inner = self.lock();
        let Some(c) = inner.kept.consoles.get_mut(ps4) else {
            return;
        };
        let ids: BTreeSet<&String> = c.hours.values().flat_map(|p| p.keys()).collect();
        let new: Vec<(String, Title)> = ids
            .into_iter()
            .filter(|id| !c.titles.contains_key(*id))
            .filter_map(|id| {
                let (name, app) = find(id)?;
                Some((id.clone(), Title { name, app }))
            })
            .collect();
        c.titles.extend(new);
    }

    fn save(&self) {
        if let Err(e) = self.try_save() {
            ps4upload_core::clog!(Warn, "play", "cannot save {FILE}: {e}");
        }
    }

    fn try_save(&self) -> std::io::Result<()> {
        let Some(f) = &self.file else { return Ok(()) };
        let _saving = self.saving.lock().unwrap_or_else(|e| e.into_inner());
        let bytes = serde_json::to_vec(&self.lock().kept).map_err(std::io::Error::other)?;
        crate::settings_store::write_atomic(f, &bytes)
    }

    /// How long `title_id` was played on `ps4`, as far as it was counted or as it was set; None
    /// under a minute.
    pub(crate) fn total_secs(&self, ps4: &str, title_id: &str) -> Option<u64> {
        let inner = self.lock();
        let c = inner.kept.consoles.get(ps4)?;
        Some(c.total_secs(title_id)).filter(|s| *s >= 60)
    }

    /// The PS4 last seen at `host`; None when none was. One nothing was counted on yet is empty.
    fn of_host(&self, host: &str) -> Option<Console> {
        let inner = self.lock();
        let ps4 = inner.kept.at.get(host)?;
        Some(inner.kept.consoles.get(ps4).cloned().unwrap_or_default())
    }

    /// Sets the whole time of a game on the PS4 at `host`; None: what was counted. False when that
    /// PS4 was never looked at, so it is not known which one it is.
    fn choose(
        &self,
        host: &str,
        title_id: &str,
        secs: Option<u64>,
        title: Option<Title>,
    ) -> std::io::Result<bool> {
        {
            let mut inner = self.lock();
            let Some(ps4) = inner.kept.at.get(host).cloned() else {
                return Ok(false);
            };
            let c = inner.kept.consoles.entry(ps4).or_default();
            match secs {
                Some(secs) => {
                    let counted_ms = c.counted_ms(title_id);
                    let set = Chosen { secs, counted_ms };
                    c.chosen.insert(title_id.to_string(), set);
                    if let Some(t) = title {
                        c.titles.entry(title_id.to_string()).or_insert(t);
                    }
                }
                None => {
                    c.chosen.remove(title_id);
                }
            }
        }
        self.try_save().map(|()| true)
    }

    fn forget(&self, host: &str) -> std::io::Result<()> {
        {
            let mut inner = self.lock();
            if let Some(ps4) = inner.kept.at.get(host).cloned() {
                inner.kept.consoles.remove(&ps4);
            }
        }
        self.try_save()
    }
}

fn host_key(addr: &str) -> String {
    ps4upload_ava1::client::host_of(addr).to_ascii_lowercase()
}

/// Counts a look at the PS4 at `addr`, which runs `titles` now. Never fails, and never holds up
/// the answer it is taken from: the file is written apart.
pub(crate) async fn seen(st: &AppState, c: &Client, addr: &str, titles: &BTreeSet<String>) {
    // Just used for the answer, so it is there already.
    let Ok(session) = c.session(addr).await else {
        return;
    };
    let ps4 = crate::saves_auto::ps4_id(&session.peer_key());
    let look = Seen {
        host: &host_key(addr),
        ps4: &ps4,
        titles,
        date: crate::logs::now_ms() / 1000,
    };
    if st.play.look(&look, Instant::now()) {
        st.play.name(&ps4, |id| st.games.name_of(addr, id));
        let play = Arc::clone(&st.play);
        tokio::task::spawn_blocking(move || play.save());
    }
}

/// What was played from the hour of `from` up to that of `to` (Unix seconds), by game.
fn between(c: &Console, from: Option<u64>, to: Option<u64>) -> Played {
    let hour = |s: u64| u32::try_from(s / HOUR).unwrap_or(u32::MAX);
    let (from, to) = (from.map_or(0, hour), to.map_or(u32::MAX, hour));
    let mut out = Played::new();
    for (_, played) in c.hours.iter().filter(|(h, _)| (from..to).contains(*h)) {
        for (id, ms) in played {
            let was = out.entry(id.clone()).or_default();
            *was = was.saturating_add(*ms);
        }
    }
    out
}

#[derive(Deserialize)]
pub struct HistoryQuery {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    /// The start of the time asked about (Unix seconds); left out: from the beginning.
    from: Option<u64>,
    /// Its end; left out: until now.
    to: Option<u64>,
    /// The hours of all the time asked about, not of the last 32 days.
    #[serde(default)]
    every_hour: bool,
}

/// `GET /api/ps4/play-history?addr=[&from=&to=][&every_hour=true]` → `{titles:[{title_id, name, secs, total_secs,
/// chosen}], kept, since, hours:[{at, secs:{<title id>: secs}}]}`: how long each game was played on
/// that PS4 while PS4Upload was looking, in the time asked about (Unix seconds, whole hours; left
/// out: all of it). `total_secs` is the game's whole time whatever was asked about: as counted, or
/// as `POST /api/ps4/play-history/total` set it (`chosen`) with what was counted since; a game that
/// was only set has `secs` 0. `kept`: this PS4 is known, so a time can be set.
/// `since` is the first hour anything was counted (null: nothing yet), `hours` the last 32 days
/// hour by hour, whatever was asked about; with `every_hour=true` those of the time asked about. `name` is null when it is not known. Apps that are not
/// games are left out. Kept on this computer: the PS4 is not asked, and can be off.
pub async fn get(State(st): State<AppState>, Query(q): Query<HistoryQuery>) -> Response {
    let Some(addr) = need_addr(q.addr) else {
        return missing_addr();
    };
    let seen = st.play.of_host(&host_key(&addr));
    let kept = seen.is_some();
    let c = seen.unwrap_or_default();
    let known = |id: &str| {
        c.titles.get(id).cloned().or_else(|| {
            let (name, app) = st.games.name_of(&addr, id)?;
            Some(Title { name, app })
        })
    };
    let mut played = between(&c, q.from, q.to);
    for id in c.chosen.keys() {
        played.entry(id.clone()).or_default();
    }
    let titles: Vec<_> = played
        .into_iter()
        .map(|(id, ms)| (known(&id), id, ms))
        .filter(|(t, _, _)| !t.as_ref().is_some_and(|t| t.app))
        .map(|(t, id, ms)| {
            json!({
                "total_secs": c.total_secs(&id),
                "chosen": c.chosen.contains_key(&id),
                "title_id": id,
                "name": t.map(|t| t.name),
                "secs": ms / 1000,
            })
        })
        .collect();
    let now = u32::try_from(crate::logs::now_ms() / 1000 / HOUR).unwrap_or(u32::MAX);
    let hour = |s: u64| u32::try_from(s / HOUR).unwrap_or(u32::MAX);
    let asked = if q.every_hour {
        q.from.map_or(0, hour)..q.to.map_or(u32::MAX, hour)
    } else {
        now.saturating_sub(HOURS_SHOWN)..now.saturating_add(1)
    };
    let hours: Vec<_> = c
        .hours
        .iter()
        .filter(|(h, _)| asked.contains(*h))
        .map(|(h, played)| {
            let secs: BTreeMap<&String, u64> = played
                .iter()
                .filter(|(id, _)| !known(id).is_some_and(|t| t.app))
                .map(|(id, ms)| (id, ms / 1000))
                .collect();
            json!({ "at": u64::from(*h) * HOUR, "secs": secs })
        })
        .collect();
    let since = c.hours.keys().next().map(|h| u64::from(*h) * HOUR);
    Json(json!({ "titles": titles, "kept": kept, "since": since, "hours": hours })).into_response()
}

#[derive(Deserialize)]
pub struct TotalBody {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    #[serde(default)]
    title_id: String,
    /// The game's whole time; null: what was counted.
    secs: Option<u64>,
}

/// `POST /api/ps4/play-history/total {addr, title_id, secs}` → `{title_id, total_secs, chosen}`:
/// sets how long a game was played on that PS4 altogether, for what was played before PS4Upload
/// counted; what is counted from now on is added. `secs` null: what was counted again. 409
/// `not_seen`: this engine never saw what runs on that PS4. Nothing on the PS4 changes.
pub async fn set_total(State(st): State<AppState>, Json(b): Json<TotalBody>) -> Response {
    use axum::http::StatusCode;
    let Some(addr) = need_addr(b.addr) else {
        return missing_addr();
    };
    let id = b.title_id;
    if !crate::games::title_id_ok(&id) || b.secs.is_some_and(|s| s > TOTAL_MAX) {
        return crate::api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "a title ID like CUSA00001, and at most 100,000 hours",
        );
    }
    let title = st.games.name_of(&addr, &id);
    let title = title.map(|(name, app)| Title { name, app });
    let play = Arc::clone(&st.play);
    let done = tokio::task::spawn_blocking(move || {
        let host = host_key(&addr);
        let known = play.choose(&host, &id, b.secs, title)?;
        let c = play.of_host(&host).filter(|_| known);
        Ok::<_, std::io::Error>(c.map(|c| {
            json!({
                "total_secs": c.total_secs(&id),
                "chosen": c.chosen.contains_key(&id),
                "title_id": id,
            })
        }))
    })
    .await;
    match done.map_err(std::io::Error::other).and_then(|r| r) {
        Ok(Some(v)) => Json(v).into_response(),
        Ok(None) => crate::api_err(
            StatusCode::CONFLICT,
            "not_seen",
            "this PS4 was not seen yet: connect to it first",
        ),
        Err(e) => crate::api_err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            format!("{FILE}: {e}"),
        ),
    }
}

#[derive(Deserialize)]
pub struct ResetBody {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
}

/// `POST /api/ps4/play-history/reset {addr}` → `{ok:true}`: forgets how long the games on that PS4
/// were played, also what was set by hand. Nothing on the PS4 changes.
pub async fn reset(State(st): State<AppState>, Json(b): Json<ResetBody>) -> Response {
    let Some(addr) = need_addr(b.addr) else {
        return missing_addr();
    };
    let play = Arc::clone(&st.play);
    let done = tokio::task::spawn_blocking(move || play.forget(&host_key(&addr))).await;
    match done {
        Ok(Ok(())) => Json(json!({ "ok": true })).into_response(),
        Ok(Err(e)) => crate::api_err(
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            format!("{FILE}: {e}"),
        ),
        Err(e) => crate::api_err(
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            e.to_string(),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2027-01-01, 00:00 UTC.
    const NEW_YEAR: u64 = 1_798_761_600;

    /// Looks at one PS4 (`ps4`, at 10.0.0.2), `secs` after `start`.
    struct Watch<'a> {
        of: &'a PlayHistory,
        start: Instant,
        date: u64,
    }

    impl Watch<'_> {
        fn at(&self, secs: u64, titles: &[&str]) -> bool {
            self.dated(secs, self.date + secs, titles)
        }
        fn dated(&self, secs: u64, date: u64, titles: &[&str]) -> bool {
            let titles: BTreeSet<String> = titles.iter().map(|t| t.to_string()).collect();
            let look = Seen {
                host: "10.0.0.2",
                ps4: "ps4",
                titles: &titles,
                date,
            };
            self.of.look(&look, self.start + Duration::from_secs(secs))
        }
    }

    fn watch(of: &PlayHistory) -> Watch<'_> {
        Watch {
            of,
            start: Instant::now(),
            date: NEW_YEAR + 7200,
        }
    }

    fn all(h: &PlayHistory) -> Played {
        between(&h.of_host("10.0.0.2").unwrap_or_default(), None, None)
    }

    #[test]
    fn a_game_gets_the_time_between_two_looks_that_saw_it() {
        let h = PlayHistory::default();
        let w = watch(&h);
        w.at(0, &[]);
        w.at(60, &["CUSA00001"]);
        assert!(all(&h).is_empty(), "when it started is not known");
        w.at(120, &["CUSA00001"]);
        w.at(180, &["CUSA00001"]);
        w.at(240, &["CUSA00002"]);
        w.at(300, &["CUSA00002"]);
        assert_eq!(
            all(&h),
            Played::from([("CUSA00001".into(), 120_000), ("CUSA00002".into(), 60_000)])
        );
        assert_eq!(h.total_secs("ps4", "CUSA00001"), Some(120));
        assert_eq!(h.total_secs("ps4", "CUSA00009"), None);
        assert_eq!(h.total_secs("other", "CUSA00001"), None);
    }

    #[test]
    fn two_windows_and_a_phone_never_count_the_same_minute_twice() {
        let h = PlayHistory::default();
        let w = watch(&h);
        for s in 0..=600 {
            // One window looks every minute, a second one 7 seconds later, and a phone and the
            // automatic backups at the very same moment as the first.
            if s % 60 == 0 {
                (0..3).for_each(|_| {
                    w.at(s, &["CUSA00001"]);
                });
            }
            if s % 60 == 7 {
                w.at(s, &["CUSA00001"]);
            }
        }
        assert_eq!(all(&h)["CUSA00001"], 600_000);
        // A look that waited for its turn: older than the last, and nothing.
        w.at(30, &["CUSA00001"]);
        w.at(601, &["CUSA00001"]);
        assert_eq!(all(&h)["CUSA00001"], 601_000);
    }

    #[test]
    fn time_nobody_looked_at_is_not_counted() {
        let h = PlayHistory::default();
        let w = watch(&h);
        w.at(0, &["CUSA00001"]);
        // The computer slept.
        w.at(8 * 3600, &["CUSA00001"]);
        assert!(all(&h).is_empty());
        w.at(8 * 3600 + 60, &["CUSA00001"]);
        assert_eq!(all(&h)["CUSA00001"], 60_000);
    }

    #[test]
    fn a_clock_that_changes_adds_and_loses_nothing() {
        let h = PlayHistory::default();
        let w = watch(&h);
        let day = 24 * 3600;
        let dates = [
            NEW_YEAR + 7200,
            NEW_YEAR + 7260,
            // Set forward a day, back two, never set at all, and right again.
            NEW_YEAR + 7320 + day,
            NEW_YEAR + 7380 - day,
            500,
            NEW_YEAR + 7500,
        ];
        for (i, date) in dates.iter().enumerate() {
            w.dated(i as u64 * 60, *date, &["CUSA00001"]);
        }
        assert_eq!(all(&h)["CUSA00001"], 300_000);
        let c = h.of_host("10.0.0.2").unwrap();
        assert!(
            c.hours.keys().all(|h| u64::from(*h) * HOUR >= CLOCK_SET),
            "nothing goes to 1970: {:?}",
            c.hours.keys()
        );
    }

    #[test]
    fn a_year_ends_where_the_next_begins() {
        let h = PlayHistory::default();
        let w = Watch {
            of: &h,
            start: Instant::now(),
            date: NEW_YEAR - 120,
        };
        for m in 0..=5 {
            w.at(m * 60, &["CUSA00001"]);
        }
        let c = h.of_host("10.0.0.2").unwrap();
        let of = |from, to| between(&c, from, to).get("CUSA00001").copied().unwrap_or(0);
        assert_eq!(of(None, Some(NEW_YEAR)), 60_000);
        assert_eq!(of(Some(NEW_YEAR), None), 240_000);
        assert_eq!(of(None, None), 300_000);
        assert_eq!(of(Some(u64::MAX), None), 0);
    }

    #[test]
    fn it_survives_a_restart_and_the_time_between_is_not_counted() {
        let dir = crate::test_tmp::temp_path(format!("ps4up-played-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        {
            let h = PlayHistory::from_data_dir(Some(&dir));
            let w = watch(&h);
            w.at(0, &["CUSA00001"]);
            assert!(w.at(60, &["CUSA00001"]), "a minute is written");
            h.name("ps4", |id| Some((format!("Game {id}"), false)));
            h.save();
        }
        let h = PlayHistory::from_data_dir(Some(&dir));
        assert_eq!(all(&h)["CUSA00001"], 60_000);
        let w = watch(&h);
        w.at(0, &["CUSA00001"]);
        assert_eq!(all(&h)["CUSA00001"], 60_000);
        w.at(60, &["CUSA00001"]);
        assert_eq!(all(&h)["CUSA00001"], 120_000);
        let c = h.of_host("10.0.0.2").unwrap();
        assert_eq!(c.titles["CUSA00001"].name, "Game CUSA00001");
        // Forgotten, on the disk too.
        h.forget("10.0.0.2").unwrap();
        assert!(all(&PlayHistory::from_data_dir(Some(&dir))).is_empty());
        // A damaged file starts afresh, and is kept aside.
        std::fs::write(dir.join(FILE), "{\"consoles\":").unwrap();
        assert!(all(&PlayHistory::from_data_dir(Some(&dir))).is_empty());
        assert!(dir.join(format!("{FILE}.bad")).is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_time_set_by_hand_grows_with_what_is_counted_after_it() {
        let dir = crate::test_tmp::temp_path(format!("ps4up-chosen-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let h = PlayHistory::from_data_dir(Some(&dir));
        let (id, never) = ("CUSA00001", "CUSA00002");
        // Nobody looked at that PS4 yet: it is not known which one it is.
        assert!(!h.choose("10.0.0.2", id, Some(5), None).unwrap());
        let w = watch(&h);
        w.at(0, &[id]);
        w.at(120, &[id]);
        assert!(h.choose("10.0.0.2", id, Some(360_000), None).unwrap());
        assert_eq!(h.total_secs("ps4", id), Some(360_000));
        w.at(180, &[id]);
        assert_eq!(h.total_secs("ps4", id), Some(360_060));
        // Less than was counted, and a game that was never seen running.
        h.choose("10.0.0.2", id, Some(60), None).unwrap();
        h.choose("10.0.0.2", never, Some(7200), None).unwrap();
        w.at(240, &[id]);
        h.save();
        let h = PlayHistory::from_data_dir(Some(&dir));
        assert_eq!(h.total_secs("ps4", id), Some(120));
        assert_eq!(h.total_secs("ps4", never), Some(7200));
        // The hours are what was counted: nothing set by hand is in them.
        assert_eq!(all(&h), Played::from([(id.into(), 240_000)]));
        h.choose("10.0.0.2", id, None, None).unwrap();
        assert_eq!(h.total_secs("ps4", id), Some(240));
        h.forget("10.0.0.2").unwrap();
        assert_eq!(h.total_secs("ps4", never), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_ps4_keeps_its_time_when_its_address_changes() {
        let h = PlayHistory::default();
        let start = Instant::now();
        let titles = BTreeSet::from(["CUSA00001".to_string()]);
        let look = |host: &str, ps4: &str, secs: u64| {
            let seen = Seen {
                host,
                ps4,
                titles: &titles,
                date: NEW_YEAR + secs,
            };
            h.look(&seen, start + Duration::from_secs(secs));
        };
        look("10.0.0.2", "one", 0);
        look("10.0.0.2", "one", 60);
        look("10.0.0.7", "one", 120);
        // Another PS4 has the old address now.
        look("10.0.0.2", "two", 125);
        look("10.0.0.2", "two", 155);
        let of = |host: &str| between(&h.of_host(host).unwrap(), None, None)["CUSA00001"];
        assert_eq!((of("10.0.0.7"), of("10.0.0.2")), (120_000, 30_000));
    }

    #[tokio::test]
    async fn an_app_is_no_game_and_a_removed_game_keeps_its_name() {
        let mut st = crate::tests::state(None);
        st.play = Arc::new(PlayHistory::default());
        let w = watch(&st.play);
        let date = crate::logs::now_ms() / 1000;
        for s in [0, 60, 120] {
            w.dated(s, date, &["CUSA00001", "CUSA00002", "CUSA00003"]);
        }
        st.play.name("ps4", |id| match id {
            "CUSA00001" => Some(("The Game".into(), false)),
            "CUSA00002" => Some(("Films".into(), true)),
            _ => None,
        });
        let q = HistoryQuery {
            addr: Some("10.0.0.2".into()),
            from: None,
            to: None,
            every_hour: false,
        };
        let answer = |q| {
            let st = st.clone();
            async move {
                let r = get(State(st), Query(q)).await;
                let b = axum::body::to_bytes(r.into_body(), 1 << 20).await.unwrap();
                serde_json::from_slice::<serde_json::Value>(&b).unwrap()
            }
        };
        let v = answer(q).await;
        assert_eq!(
            v["titles"],
            json!([
                {"title_id": "CUSA00001", "name": "The Game", "secs": 120, "total_secs": 120, "chosen": false},
                {"title_id": "CUSA00003", "name": null, "secs": 120, "total_secs": 120, "chosen": false},
            ])
        );
        let secs = json!({"CUSA00001": 120, "CUSA00003": 120});
        assert_eq!(v["hours"][0]["secs"], secs);
        // A year has every hour of it, and none of the one after.
        let old = (date / HOUR) as u32 - 100 * 24;
        {
            let mut inner = st.play.lock();
            let c = inner.kept.consoles.get_mut("ps4").unwrap();
            let hour = Played::from([("CUSA00001".into(), 60_000), ("CUSA00002".into(), 60_000)]);
            c.hours.insert(old, hour);
        }
        let ask = |to, every_hour| HistoryQuery {
            addr: Some("10.0.0.2".into()),
            from: Some(u64::from(old) * HOUR),
            to,
            every_hour,
        };
        let count = |v: &serde_json::Value| v["hours"].as_array().unwrap().len();
        let recent = count(&answer(ask(None, false)).await);
        assert_eq!(count(&answer(ask(None, true)).await), recent + 1);
        let v = answer(ask(Some(date - 24 * HOUR), true)).await;
        assert_eq!(
            v["hours"],
            json!([{ "at": u64::from(old) * HOUR, "secs": { "CUSA00001": 60 } }])
        );
    }
}
