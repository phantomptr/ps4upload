//! Copies from one PS4 to another that other devices started (Activity › Tasks: "Sends from other
//! devices"), so a copy started on a phone can be taken over or resumed from here.
//!
//! The engine that runs a copy (`console_copy`) keeps a small record of it in a document the
//! receiving PS4's helper keeps for every device that uses it (`sends`, the helper's shared
//! documents: payload/src/mesh.c): who drives it, its job id, both ends and how far it got. The
//! record also holds a lease: the engine whose lease is fresh drives the copy. Its bytes always go
//! through the device that drives it, so a copy another device runs can be taken over but not
//! watched.
//!
//! * `GET /api/transfers/remote?addr=` → `{supported, sends: [...]}`: the copies into that PS4,
//!   each classed for this engine: `mine` (running here), `running_elsewhere`, `paused` or
//!   `interrupted` (its device stopped, or it failed).
//! * Taking one over or resuming it is `POST /api/ps4/fs/copy-to` with its `job_id` and
//!   `adopt: "take"`: a copy another device still runs is ended on the PS4 first, then this engine
//!   claims the record and goes on from what the PS4 already holds.
//!
//! The device that gave a copy up finds the record claimed by another device: its own copy ends
//! failed with `taken_over` and never goes on by itself. Lease times are the devices' wall clocks;
//! a few seconds between them only shifts when a stopped device's copy reads as interrupted.
//! Not tested on a PS4 yet.

use std::collections::BTreeMap;
use std::time::Duration;

use axum::extract::{Query, State};
use axum::response::{IntoResponse, Response};
use axum::Json;
use ps4upload_ava1::gen;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::transfers::{State as TState, View};
use crate::{missing_addr, need_addr, AppState};

/// The helper's document that holds the records.
pub const DOC: &str = "sends";
/// A lease not refreshed for this long has lapsed: its device stopped or lost the PS4.
pub const LEASE_MS: u64 = 45_000;
/// How often the driving engine refreshes its records.
pub const REFRESH: Duration = Duration::from_secs(15);
/// Records not updated for this long go when the document is next written.
pub const KEEP_MS: u64 = 7 * 24 * 3600 * 1000;
/// Records kept at most (the document has a size limit on the PS4).
const MAX_RECORDS: usize = 64;

pub const RUNNING: &str = "running";
pub const PAUSED: &str = "paused";
pub const FAILED: &str = "failed";

/// One copy, as the receiving PS4 keeps it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    /// The upload job's id (32 hex digits), the transfer's `job_id`.
    pub tx_id: String,
    /// The PS4 it is read from and the one it goes to, as the driving device names them.
    pub from: String,
    pub to: String,
    pub src: String,
    pub dest: String,
    /// The driving engine's key (hex) and its device name.
    pub owner: String,
    pub owner_name: String,
    /// `running`, `paused` or `failed`.
    pub state: String,
    pub lease_until_ms: u64,
    #[serde(default)]
    pub bytes_done: u64,
    #[serde(default)]
    pub bytes_total: u64,
    pub updated_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// The document: the records by job id.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Doc {
    #[serde(default)]
    pub sends: BTreeMap<String, Record>,
}

/// How a record looks to this engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Class {
    Mine,
    RunningElsewhere,
    Paused,
    Interrupted,
}

pub fn classify(r: &Record, me: &str, now_ms: u64, running_here: bool) -> Class {
    if r.owner == me && running_here {
        return Class::Mine;
    }
    match r.state.as_str() {
        RUNNING if r.owner != me && r.lease_until_ms > now_ms => Class::RunningElsewhere,
        PAUSED => Class::Paused,
        _ => Class::Interrupted,
    }
}

/// What this engine's copy should say in its record, or None when the record should go.
pub fn wanted(v: &View) -> Option<(&'static str, Option<String>)> {
    match v.state {
        TState::Queued | TState::Running => Some((RUNNING, None)),
        TState::Paused => Some((PAUSED, None)),
        TState::Failed if v.reason == Some(TAKEN_OVER) => None,
        TState::Failed => Some((FAILED, v.error.clone())),
        TState::Done | TState::Cancelled => None,
    }
}

/// Why this engine's copy ended: another device took it over.
pub const TAKEN_OVER: &str = "taken_over";

pub fn now_ms() -> u64 {
    crate::logs::now_ms()
}

/// This engine's key (hex), as the records name their owner; empty without one.
pub fn me(st: &AppState) -> String {
    st.client
        .as_ref()
        .map(|c| ava1::hex::encode(&c.public_key()))
        .unwrap_or_default()
}

/// Brings `doc`'s records of this engine's copies into `to` up to date. Returns the copies another
/// device has claimed (their transfer ids and that device's name), and whether `doc` changed.
pub fn reconcile(
    doc: &mut Doc,
    mine: &[&View],
    me: &str,
    name: &str,
    now: u64,
) -> (Vec<(String, String)>, bool) {
    let before = doc.clone();
    let mut claimed = Vec::new();
    for v in mine {
        let Some(from) = v.from_addr.clone() else {
            continue;
        };
        match doc.sends.get(&v.job_id) {
            Some(r) if r.owner != me => {
                if v.reason != Some(TAKEN_OVER) {
                    claimed.push((v.id.clone(), r.owner_name.clone()));
                }
                continue;
            }
            _ => {}
        }
        match wanted(v) {
            None => {
                doc.sends.remove(&v.job_id);
            }
            Some((state, error)) => {
                let lease = if state == RUNNING { now + LEASE_MS } else { 0 };
                doc.sends.insert(
                    v.job_id.clone(),
                    Record {
                        tx_id: v.job_id.clone(),
                        from,
                        to: v.addr.clone(),
                        src: v.src.clone(),
                        dest: v.dest.clone(),
                        owner: me.to_string(),
                        owner_name: name.to_string(),
                        state: state.to_string(),
                        lease_until_ms: lease,
                        bytes_done: v.bytes_done,
                        bytes_total: v.bytes_total,
                        updated_ms: now,
                        error,
                    },
                );
            }
        }
    }
    doc.sends
        .retain(|_, r| now.saturating_sub(r.updated_ms) < KEEP_MS);
    while doc.sends.len() > MAX_RECORDS {
        let oldest = doc
            .sends
            .iter()
            .min_by_key(|(_, r)| r.updated_ms)
            .map(|(k, _)| k.clone());
        match oldest {
            Some(k) => doc.sends.remove(&k),
            None => break,
        };
    }
    let changed = *doc != before;
    (claimed, changed)
}

fn fail_text(f: crate::mesh_api::Fail) -> String {
    match f {
        crate::mesh_api::Fail::Ava1(e) => ps4upload_ava1::classify(&e).message,
        crate::mesh_api::Fail::Said(t) => format!("the PS4 said no: {t}"),
    }
}

/// The document on the PS4 at `addr` and its revision; None for a helper without documents.
async fn read(st: &AppState, addr: &str) -> Result<Option<(u64, Doc)>, String> {
    let v = match crate::mesh_api::call(st, addr, gen::METHOD_MESH_DOC_GET, json!({ "name": DOC }))
        .await
    {
        Ok(Some(v)) => v,
        Ok(None) => return Ok(None),
        Err(e) => return Err(fail_text(e)),
    };
    let rev = v.get("rev").and_then(Value::as_u64).unwrap_or(0);
    let doc = match v.get("doc") {
        Some(d) if d.is_object() => serde_json::from_value(d.clone()).unwrap_or_default(),
        _ => Doc::default(),
    };
    Ok(Some((rev, doc)))
}

/// Read, change, write against the revision read; again when another device wrote in between.
pub(crate) async fn update<T>(
    st: &AppState,
    addr: &str,
    mut f: impl FnMut(&mut Doc) -> (T, bool),
) -> Result<Option<T>, String> {
    for _ in 0..5 {
        let Some((rev, mut doc)) = read(st, addr).await? else {
            return Ok(None);
        };
        let (out, changed) = f(&mut doc);
        if !changed {
            return Ok(Some(out));
        }
        let body = json!({ "name": DOC, "base": rev, "doc": doc });
        match crate::mesh_api::call(st, addr, gen::METHOD_MESH_DOC_PUT, body).await {
            Ok(Some(r)) if r.get("saved").and_then(Value::as_bool) == Some(true) => {
                return Ok(Some(out))
            }
            Ok(Some(_)) => continue,
            Ok(None) => return Ok(None),
            Err(e) => return Err(fail_text(e)),
        }
    }
    Err("the PS4's list of copies kept changing".into())
}

/// One look at this engine's copies: their records written, and the ones another device took over
/// ended here.
pub async fn tend_once(st: &AppState) {
    let me = me(st);
    if me.is_empty() {
        return;
    }
    let name = crate::mesh_api::device_name();
    let all = st.transfers.list();
    let mut by_to: BTreeMap<String, Vec<&View>> = BTreeMap::new();
    for v in all.iter().filter(|v| v.from_addr.is_some()) {
        by_to.entry(v.addr.clone()).or_default().push(v);
    }
    for (to, mine) in by_to {
        let now = now_ms();
        let r = update(st, &to, |doc| {
            let (claimed, changed) = reconcile(doc, &mine, &me, &name, now);
            (claimed, changed)
        })
        .await;
        match r {
            Ok(Some(claimed)) => {
                for (id, by) in claimed {
                    if !st.transfers.taken_over(&id, &by) {
                        // Still running here: the other device ended it on the PS4, and it stops
                        // by itself; it is marked once it has.
                        let _ = st.transfers.pause(&id);
                    }
                }
            }
            Ok(None) => {}
            Err(e) => ps4upload_core::clog!(Debug, "transfer", "copy records on {to}: {e}"),
        }
    }
}

/// Keeps this engine's records fresh from now on.
pub fn start(st: AppState) {
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(REFRESH).await;
            tend_once(&st).await;
        }
    });
}

#[derive(Deserialize)]
pub struct ListQuery {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
}

/// `GET /api/transfers/remote?addr=` → `{supported, sends}`: the copies into the PS4 at `addr`
/// that some device started, each with its `class` for this engine (`mine`, `running_elsewhere`,
/// `paused`, `interrupted`), `can_take_over` and `can_watch` (always false: a copy's bytes go
/// through the device that runs it). `supported` false: a helper without shared documents.
pub async fn list(State(st): State<AppState>, Query(q): Query<ListQuery>) -> Response {
    let Some(addr) = need_addr(q.addr) else {
        return missing_addr();
    };
    let me = me(&st);
    let here: Vec<String> = st
        .transfers
        .list()
        .into_iter()
        .filter(|v| matches!(v.state, TState::Queued | TState::Running))
        .map(|v| v.job_id)
        .collect();
    match read(&st, &addr).await {
        Ok(None) => Json(json!({ "supported": false, "sends": [] })).into_response(),
        Ok(Some((_, doc))) => {
            let now = now_ms();
            let sends: Vec<Value> = doc
                .sends
                .values()
                .filter(|r| now.saturating_sub(r.updated_ms) < KEEP_MS)
                .map(|r| {
                    let class = classify(r, &me, now, here.contains(&r.tx_id));
                    json!({
                        "tx_id": r.tx_id,
                        "from": r.from,
                        "to": r.to,
                        "src": r.src,
                        "dest": r.dest,
                        "owner_name": r.owner_name,
                        "mine": r.owner == me,
                        "class": class,
                        "state": r.state,
                        "bytes_done": r.bytes_done,
                        "bytes_total": r.bytes_total,
                        "updated_ms": r.updated_ms,
                        "error": r.error,
                        "live_route": "relay",
                        "can_watch": false,
                        "can_take_over": class != Class::Mine,
                    })
                })
                .collect();
            Json(json!({ "supported": true, "sends": sends })).into_response()
        }
        Err(e) => crate::api_err(axum::http::StatusCode::BAD_GATEWAY, "unreachable", e),
    }
}

/// Before this engine takes up the copy `job_hex` into `to`: a copy another device still runs is
/// ended on the PS4 (and waited for), and the record names this engine. Err: what stops it.
pub(crate) async fn take(st: &AppState, to: &str, job_hex: &str) -> Result<(), String> {
    let me = me(st);
    let Some(c) = st.client.clone() else {
        return Err("no identity".into());
    };
    let Some(job) = crate::transfers::parse_job_id(job_hex) else {
        return Err("job_id is 32 hex digits".into());
    };
    let now = now_ms();
    let existing = read(st, to)
        .await?
        .and_then(|(_, d)| d.sends.get(job_hex).cloned());
    if let Some(r) = &existing {
        if classify(r, &me, now, false) == Class::RunningElsewhere {
            ps4upload_core::clog!(
                Info,
                "transfer",
                "taking over copy {job_hex} from {}",
                r.owner_name
            );
            let _ = c.job_cancel(to, job).await;
            // The PS4 drops a cancelled job a moment after it says so.
            for _ in 0..20 {
                if c.job_status(to, job).await.is_err() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
    }
    let name = crate::mesh_api::device_name();
    update(st, to, |doc| {
        let rec = doc.sends.entry(job_hex.to_string()).or_default();
        let base = existing.clone().unwrap_or_default();
        *rec = Record {
            tx_id: job_hex.to_string(),
            owner: me.clone(),
            owner_name: name.clone(),
            state: RUNNING.into(),
            lease_until_ms: now + LEASE_MS,
            updated_ms: now,
            error: None,
            ..base
        };
        ((), true)
    })
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(owner: &str, state: &str, lease: u64) -> Record {
        Record {
            tx_id: "ab".into(),
            owner: owner.into(),
            owner_name: format!("{owner}'s phone"),
            state: state.into(),
            lease_until_ms: lease,
            updated_ms: 1,
            ..Record::default()
        }
    }

    fn view(id: &str, job: &str, state: TState) -> View {
        let mut v = blank();
        v.id = id.into();
        v.job_id = job.into();
        v.state = state;
        v.addr = "10.0.0.9".into();
        v.from_addr = Some("10.0.0.8".into());
        v.src = "/data/a".into();
        v.dest = "/data".into();
        v
    }

    fn blank() -> View {
        crate::transfers::blank_view()
    }

    #[test]
    fn records_are_classed_for_this_engine() {
        let now = 1000;
        assert_eq!(
            classify(&rec("me", RUNNING, 2000), "me", now, true),
            Class::Mine
        );
        assert_eq!(
            classify(&rec("other", RUNNING, 2000), "me", now, false),
            Class::RunningElsewhere
        );
        // A lease that lapsed: its device stopped.
        assert_eq!(
            classify(&rec("other", RUNNING, 500), "me", now, false),
            Class::Interrupted
        );
        // This engine's own, no longer running here (it restarted).
        assert_eq!(
            classify(&rec("me", RUNNING, 2000), "me", now, false),
            Class::Interrupted
        );
        assert_eq!(
            classify(&rec("other", PAUSED, 0), "me", now, false),
            Class::Paused
        );
        assert_eq!(
            classify(&rec("other", FAILED, 0), "me", now, false),
            Class::Interrupted
        );
    }

    #[test]
    fn this_engines_copies_are_written_and_ended_ones_go() {
        let mut doc = Doc::default();
        let run = view("t1", "j1", TState::Running);
        let paused = view("t2", "j2", TState::Paused);
        let (claimed, changed) = reconcile(&mut doc, &[&run, &paused], "me", "Desk", 10);
        assert!(claimed.is_empty() && changed);
        assert_eq!(doc.sends["j1"].state, RUNNING);
        assert_eq!(doc.sends["j1"].lease_until_ms, 10 + LEASE_MS);
        assert_eq!(doc.sends["j2"].state, PAUSED);
        assert_eq!(doc.sends["j2"].owner_name, "Desk");
        let done = view("t1", "j1", TState::Done);
        let (_, changed) = reconcile(&mut doc, &[&done], "me", "Desk", 20);
        assert!(changed);
        assert!(!doc.sends.contains_key("j1"));
    }

    #[test]
    fn a_copy_another_device_claimed_is_left_to_it() {
        let mut doc = Doc::default();
        doc.sends.insert("j1".into(), rec("other", RUNNING, 5000));
        let mine = view("t1", "j1", TState::Failed);
        let (claimed, changed) = reconcile(&mut doc, &[&mine], "me", "Desk", 10);
        assert_eq!(
            claimed,
            vec![("t1".to_string(), "other's phone".to_string())]
        );
        assert!(!changed);
        assert_eq!(doc.sends["j1"].owner, "other");
    }

    #[test]
    fn old_records_go() {
        let mut doc = Doc::default();
        doc.sends.insert("old".into(), rec("other", PAUSED, 0));
        let (_, changed) = reconcile(&mut doc, &[], "me", "Desk", KEEP_MS + 10);
        assert!(changed);
        assert!(doc.sends.is_empty());
    }
}
