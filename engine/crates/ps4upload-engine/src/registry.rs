//! The PS4's registry, read only (`reg.read`, method 208): read keys or ranges, take a snapshot of
//! a user's block and the system settings, and see what changed since (after changing a setting
//! on the PS4, to find which key holds it). Nothing here writes a registry key. Secrets come back
//! only as a hash: the helper redacts them before they leave the PS4.
//!
//! The request is the helper's compact list, `<type>[<size>]:<key>[+<count>[/<step>]]` items
//! joined by commas; one call reads at most 8192 keys in about 8 s and says where to go on
//! (`next`), so the engine asks again with `skip` until it is done.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use ps4upload_ava1::gen;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::{api_err, ava1_err, AppState};

/// The first user slot's block, the distance between two, and how many there are.
pub const USER_BASE: u32 = 0x0780_0000;
pub const USER_STRIDE: u32 = 0x1_0000;
pub const USER_SLOTS: u32 = 16;
/// Keys one helper call may probe (its own cap).
const CALL_MAX_PROBES: u32 = 8192;
/// A sweep's keys per item.
const SWEEP_PART: u32 = 0x1000;
/// One call's time on the PS4, and how long the engine waits for it.
const CALL_BUDGET_MS: u64 = 8000;
const CALL_WAIT: Duration = Duration::from_secs(15);
/// A whole read's limits.
const MAX_PROBES: u64 = 300_000;
const MAX_TIME: Duration = Duration::from_secs(180);
/// Snapshots kept in memory.
const MAX_SNAPSHOTS: usize = 16;

/// How a key is read: `i` an int, `s` a string, `b` binary of `size` bytes, `a` whichever it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Item {
    pub kind: char,
    pub size: u16,
    pub key: u32,
    pub count: u32,
    pub step: u32,
}

impl Item {
    pub fn token(&self) -> String {
        let mut s = self.kind.to_string();
        if self.size > 0 {
            s.push_str(&self.size.to_string());
        }
        s.push_str(&format!(":0x{:x}", self.key));
        if self.count > 1 {
            s.push_str(&format!("+{}", self.count));
            if self.step != 1 {
                s.push_str(&format!("/0x{:x}", self.step));
            }
        }
        s
    }

    pub fn check(&self) -> Result<(), String> {
        if !matches!(self.kind, 'i' | 's' | 'b' | 'a') {
            return Err("kind is int, str, bin or auto".into());
        }
        if self.count == 0 || self.step == 0 || self.count > CALL_MAX_PROBES {
            return Err(format!(
                "a range holds 1 to {CALL_MAX_PROBES} keys, at least 1 apart"
            ));
        }
        let last = u64::from(self.key) + u64::from(self.count - 1) * u64::from(self.step);
        if last > u64::from(u32::MAX) {
            return Err("the range runs past 0xFFFFFFFF".into());
        }
        if (self.kind == 'b' && (self.size == 0 || self.size > 2048)) || self.size > 2048 {
            return Err("a binary key needs a size of 1 to 2048 bytes".into());
        }
        Ok(())
    }
}

/// A key as `123`, `"0x07800100"` or `"123"`.
pub fn key_of(v: &Value) -> Option<u32> {
    match v {
        Value::Number(n) => u32::try_from(n.as_u64()?).ok(),
        Value::String(s) => {
            let s = s.trim();
            match s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
                Some(h) => u32::from_str_radix(h, 16).ok(),
                None => s.parse().ok(),
            }
        }
        _ => None,
    }
}

fn kind_of(k: Option<&str>) -> Option<char> {
    Some(match k.unwrap_or("auto") {
        "int" => 'i',
        "str" => 's',
        "bin" => 'b',
        "auto" => 'a',
        _ => return None,
    })
}

/// The first key of user slot `slot` (1..=16) plus `offset`.
pub fn user_key(slot: u32, offset: u32) -> u32 {
    USER_BASE + (slot.clamp(1, USER_SLOTS) - 1) * USER_STRIDE + offset
}

/// What a snapshot reads: the user slots' whole blocks and, with `global`, the system and
/// accessibility settings (0x02 and 0x09 categories, 0x100 apart, as on the PS5).
pub fn plan_items(slots: &[u32], global: bool) -> Vec<Item> {
    let mut items = Vec::new();
    for &slot in slots {
        for part in 0..(USER_STRIDE / SWEEP_PART) {
            items.push(Item {
                kind: 'a',
                size: 0,
                key: user_key(slot, part * SWEEP_PART),
                count: SWEEP_PART,
                step: 1,
            });
        }
    }
    if global {
        for cat in [0x02u32, 0x09] {
            for part in 0..(0x1_0000 / SWEEP_PART) {
                items.push(Item {
                    kind: 'a',
                    size: 0,
                    key: (cat << 24) + part * SWEEP_PART * 0x100,
                    count: SWEEP_PART,
                    step: 0x100,
                });
            }
        }
    }
    items
}

/// What a whole read found.
#[derive(Debug, Default, Clone)]
pub struct ReadResult {
    pub entries: BTreeMap<u32, Value>,
    pub probed: u64,
    pub elapsed_ms: u64,
    pub misses: Option<Value>,
    pub complete: bool,
}

/// The items as the helper's calls: several items per call while they fit its probe cap.
fn batches(items: &[Item]) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur: Vec<String> = Vec::new();
    let mut n = 0u32;
    for it in items {
        if n + it.count > CALL_MAX_PROBES || cur.len() >= 200 {
            out.push(cur.join(","));
            cur.clear();
            n = 0;
        }
        cur.push(it.token());
        n += it.count;
    }
    if !cur.is_empty() {
        out.push(cur.join(","));
    }
    out
}

/// Reads `items` through as many helper calls as it takes.
async fn read(
    st: &AppState,
    addr: Option<String>,
    items: &[Item],
    misses: bool,
) -> Result<ReadResult, Box<Response>> {
    let (c, addr) = crate::api::client_and_addr_pub(st, addr)?;
    let started = Instant::now();
    let mut res = ReadResult {
        complete: true,
        ..Default::default()
    };
    'outer: for q in batches(items) {
        let mut skip: i64 = 0;
        loop {
            if res.probed >= MAX_PROBES || started.elapsed() >= MAX_TIME {
                res.complete = false;
                break 'outer;
            }
            let body =
                json!({ "q": q, "skip": skip, "budget_ms": CALL_BUDGET_MS, "misses": misses });
            let reply = c
                .call(
                    &addr,
                    gen::METHOD_REG_READ,
                    body.to_string().as_bytes(),
                    CALL_WAIT,
                )
                .await
                .map_err(|e| Box::new(ava1_err(&e)))?;
            let v: Value = serde_json::from_slice(&reply).map_err(|_| {
                Box::new(api_err(
                    StatusCode::BAD_GATEWAY,
                    "unsupported",
                    "the helper's answer was not readable",
                ))
            })?;
            if v.get("ok") != Some(&Value::Bool(true)) {
                let err = v.get("err").and_then(Value::as_str).unwrap_or("refused");
                return Err(Box::new(match err {
                    "bad_request" | "too_many" => api_err(
                        StatusCode::BAD_REQUEST,
                        "bad_request",
                        "the helper did not take that list of keys",
                    ),
                    _ => api_err(
                        StatusCode::BAD_GATEWAY,
                        "unsupported",
                        format!("the helper could not read the registry ({err})"),
                    ),
                }));
            }
            res.probed += v.get("probed").and_then(Value::as_u64).unwrap_or(0);
            for e in v
                .get("entries")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                if let Some(k) = e.get("key").and_then(key_of) {
                    let mut e = e.clone();
                    e["key_hex"] = json!(format!("0x{k:08x}"));
                    res.entries.insert(k, e);
                }
            }
            if misses {
                if let Some(m) = v.get("miss") {
                    res.misses = Some(m.clone());
                }
            }
            match v.get("next").and_then(Value::as_i64) {
                Some(n) if n > skip => skip = n,
                _ => break,
            }
        }
    }
    res.elapsed_ms = started.elapsed().as_millis() as u64;
    Ok(res)
}

/// [`read`] for the other modules (the console backup): the items, no misses.
pub(crate) async fn read_items(
    st: &AppState,
    addr: &str,
    items: &[Item],
) -> Result<ReadResult, Box<Response>> {
    read(st, Some(addr.to_string()), items, false).await
}

#[derive(Deserialize)]
pub struct RangeReq {
    pub start: Value,
    #[serde(default = "one")]
    pub count: u32,
    #[serde(default = "one")]
    pub step: u32,
    /// int, str, bin or auto (default).
    pub kind: Option<String>,
    #[serde(default)]
    pub size: u16,
}

fn one() -> u32 {
    1
}

#[derive(Deserialize)]
pub struct ReadReq {
    #[serde(alias = "host", alias = "console")]
    pub addr: Option<String>,
    #[serde(default)]
    pub keys: Vec<Value>,
    #[serde(default)]
    pub ranges: Vec<RangeReq>,
    /// Also say what the PS4 answered for keys that do not exist.
    #[serde(default)]
    pub misses: bool,
}

fn bad(msg: impl Into<String>) -> Response {
    api_err(StatusCode::BAD_REQUEST, "bad_request", msg)
}

/// `POST /api/ps4/registry/read {addr, keys?:["0x07800100", ...], ranges?:[{start, count, step?,
/// kind?: "int"|"str"|"bin"|"auto", size?}], misses?}` → `{entries:[{key, key_hex, type, value |
/// size+hex | redacted+size (nothing of the value)}], probed, found, elapsed_ms, complete, miss?}`. Read only.
pub async fn read_route(State(st): State<AppState>, Json(b): Json<ReadReq>) -> Response {
    let mut items = Vec::new();
    for k in &b.keys {
        let Some(key) = key_of(k) else {
            return bad("a key is a number or 0x-prefixed hex");
        };
        items.push(Item {
            kind: 'a',
            size: 0,
            key,
            count: 1,
            step: 1,
        });
    }
    for r in &b.ranges {
        let (Some(key), Some(kind)) = (key_of(&r.start), kind_of(r.kind.as_deref())) else {
            return bad("a range has a start key and a kind of int, str, bin or auto");
        };
        items.push(Item {
            kind,
            size: r.size,
            key,
            count: r.count,
            step: r.step,
        });
    }
    if items.is_empty() {
        return bad("name keys or ranges to read");
    }
    if let Some(e) = items.iter().find_map(|i| i.check().err()) {
        return bad(e);
    }
    if items.iter().map(|i| u64::from(i.count)).sum::<u64>() > MAX_PROBES {
        return bad(format!("at most {MAX_PROBES} keys in one read"));
    }
    match read(&st, b.addr, &items, b.misses).await {
        Ok(r) => Json(json!({
            "found": r.entries.len(),
            "entries": r.entries.into_values().collect::<Vec<_>>(),
            "probed": r.probed,
            "elapsed_ms": r.elapsed_ms,
            "complete": r.complete,
            "miss": r.misses,
        }))
        .into_response(),
        Err(r) => *r,
    }
}

/// A read kept to diff against later.
#[derive(Debug, Clone)]
pub struct Snapshot {
    pub slots: Vec<u32>,
    pub global: bool,
    pub taken_unix_ms: u64,
    pub entries: BTreeMap<u32, Value>,
    pub probed: u64,
    pub elapsed_ms: u64,
    pub complete: bool,
}

fn snapshots() -> &'static Mutex<HashMap<(String, String), Snapshot>> {
    static S: OnceLock<Mutex<HashMap<(String, String), Snapshot>>> = OnceLock::new();
    S.get_or_init(Mutex::default)
}

fn keep(addr: &str, name: &str, snap: Snapshot) {
    let mut m = snapshots().lock().unwrap_or_else(|e| e.into_inner());
    m.insert((addr.to_string(), name.to_string()), snap);
    while m.len() > MAX_SNAPSHOTS {
        let oldest = m
            .iter()
            .min_by_key(|(_, s)| s.taken_unix_ms)
            .map(|(k, _)| k.clone());
        match oldest {
            Some(k) => m.remove(&k),
            None => break,
        };
    }
}

fn kept(addr: &str, name: &str) -> Option<Snapshot> {
    snapshots()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&(addr.to_string(), name.to_string()))
        .cloned()
}

/// A snapshot's name: 1-64 letters, digits, `-`, `_` or `.` ("default" when none).
pub fn snapshot_name(n: Option<&str>) -> Option<String> {
    let n = n.unwrap_or("default").trim();
    (!n.is_empty()
        && n.len() <= 64
        && n.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-' || b == b'.'))
    .then(|| n.to_string())
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn summary(name: &str, s: &Snapshot) -> Value {
    json!({
        "name": name,
        "slots": s.slots,
        "global": s.global,
        "keys": s.entries.len(),
        "probed": s.probed,
        "elapsed_ms": s.elapsed_ms,
        "complete": s.complete,
        "taken_unix_ms": s.taken_unix_ms,
    })
}

#[derive(Deserialize)]
pub struct SnapshotReq {
    #[serde(alias = "host", alias = "console")]
    pub addr: Option<String>,
    pub name: Option<String>,
    /// User slots 1-16; default: the signed-in user in front (the helper's Remote Play check
    /// finds its slot).
    pub slots: Option<Vec<u32>>,
    /// Also the system and accessibility settings (default true).
    pub global: Option<bool>,
}

async fn take(
    st: &AppState,
    addr: &str,
    slots: Vec<u32>,
    global: bool,
) -> Result<Snapshot, Box<Response>> {
    let r = read(
        st,
        Some(addr.to_string()),
        &plan_items(&slots, global),
        false,
    )
    .await?;
    Ok(Snapshot {
        slots,
        global,
        taken_unix_ms: now_ms(),
        entries: r.entries,
        probed: r.probed,
        elapsed_ms: r.elapsed_ms,
        complete: r.complete,
    })
}

/// `POST /api/ps4/registry/snapshot {addr, name?, slots?:[1], global?}` → `{name, slots, global,
/// keys, probed, elapsed_ms, complete, taken_unix_ms}`: reads the users' whole blocks (and the
/// system settings) and keeps it in the engine's memory as `name` (the last 16 are kept). It takes
/// a while: tens of thousands of keys. Nobody signed in and no slots named: 409 `no_user`.
pub async fn snapshot_route(State(st): State<AppState>, Json(b): Json<SnapshotReq>) -> Response {
    let Some(addr) = crate::need_addr(b.addr.clone()) else {
        return bad("addr is the PS4");
    };
    let Some(name) = snapshot_name(b.name.as_deref()) else {
        return bad("a snapshot name is 1-64 letters, digits, '-', '_' or '.'");
    };
    let slots = match b.slots {
        Some(s) if !s.is_empty() && s.iter().all(|x| (1..=USER_SLOTS).contains(x)) => {
            let mut s = s;
            s.sort_unstable();
            s.dedup();
            s
        }
        Some(_) => return bad("user slots are 1 to 16"),
        None => {
            let v = match crate::api::text_call_value(
                &st,
                Some(addr.clone()),
                gen::METHOD_RP_READINESS,
                json!({}),
            )
            .await
            {
                Ok(v) => v,
                Err(r) => return *r,
            };
            match v.get("slot").and_then(Value::as_i64) {
                Some(s) if (1..=i64::from(USER_SLOTS)).contains(&s) => vec![s as u32],
                _ => {
                    return api_err(
                        StatusCode::CONFLICT,
                        "no_user",
                        "nobody is signed in in front of the PS4: name the user slots",
                    )
                }
            }
        }
    };
    let global = b.global.unwrap_or(true);
    match take(&st, &addr, slots, global).await {
        Ok(snap) => {
            let body = summary(&name, &snap);
            keep(&addr, &name, snap);
            Json(body).into_response()
        }
        Err(r) => *r,
    }
}

/// One key that differs between two snapshots.
pub fn diff(before: &Snapshot, after: &Snapshot) -> Vec<Value> {
    let keys: std::collections::BTreeSet<u32> = before
        .entries
        .keys()
        .chain(after.entries.keys())
        .copied()
        .collect();
    let mut out = Vec::new();
    for k in keys {
        let (b, a) = (before.entries.get(&k), after.entries.get(&k));
        let change = match (b, a) {
            (Some(b), Some(a)) if b == a => continue,
            (Some(_), Some(_)) => "changed",
            (None, Some(_)) => "added",
            (Some(_), None) => "removed",
            (None, None) => continue,
        };
        out.push(json!({
            "key": k,
            "key_hex": format!("0x{k:08x}"),
            "change": change,
            "before": b,
            "after": a,
        }));
    }
    out
}

#[derive(Deserialize)]
pub struct DiffReq {
    #[serde(alias = "host", alias = "console")]
    pub addr: Option<String>,
    pub name: Option<String>,
    /// Diff against this other snapshot instead of reading the PS4 now.
    pub against: Option<String>,
    /// Keep the new read as `name`, so the next diff starts from here.
    #[serde(default)]
    pub update: bool,
}

/// `POST /api/ps4/registry/diff {addr, name?, against?, update?}` → `{name, before_unix_ms,
/// after_unix_ms, keys_before, keys_after, count, changes:[{key, key_hex, change: "added"|
/// "removed"|"changed", before, after}]}`: the PS4 read again the same way (or another kept
/// snapshot) against `name`. No such snapshot: 404 `not_found`.
pub async fn diff_route(State(st): State<AppState>, Json(b): Json<DiffReq>) -> Response {
    let Some(addr) = crate::need_addr(b.addr.clone()) else {
        return bad("addr is the PS4");
    };
    let Some(name) = snapshot_name(b.name.as_deref()) else {
        return bad("a snapshot name is 1-64 letters, digits, '-', '_' or '.'");
    };
    let Some(before) = kept(&addr, &name) else {
        return api_err(
            StatusCode::NOT_FOUND,
            "not_found",
            format!("no snapshot {name:?} of this PS4: take one first"),
        );
    };
    let after = match &b.against {
        Some(other) => {
            let Some(other) = snapshot_name(Some(other)) else {
                return bad("a snapshot name is 1-64 letters, digits, '-', '_' or '.'");
            };
            match kept(&addr, &other) {
                Some(s) => s,
                None => {
                    return api_err(
                        StatusCode::NOT_FOUND,
                        "not_found",
                        format!("no snapshot {other:?} of this PS4"),
                    )
                }
            }
        }
        None => match take(&st, &addr, before.slots.clone(), before.global).await {
            Ok(s) => s,
            Err(r) => return *r,
        },
    };
    let changes = diff(&before, &after);
    let body = json!({
        "name": name,
        "before_unix_ms": before.taken_unix_ms,
        "after_unix_ms": after.taken_unix_ms,
        "keys_before": before.entries.len(),
        "keys_after": after.entries.len(),
        "count": changes.len(),
        "changes": changes,
    });
    if b.update && b.against.is_none() {
        keep(&addr, &name, after);
    }
    Json(body).into_response()
}

#[derive(Deserialize)]
pub struct ListQuery {
    #[serde(alias = "host", alias = "console")]
    pub addr: Option<String>,
}

/// `GET /api/ps4/registry/snapshots?addr=` → `{snapshots:[{addr, name, slots, global, keys,
/// probed, elapsed_ms, complete, taken_unix_ms}]}`, oldest first (all PS4s without `addr`).
pub async fn snapshots_route(Query(q): Query<ListQuery>) -> Response {
    let want = crate::given_addr(q.addr);
    let m = snapshots().lock().unwrap_or_else(|e| e.into_inner());
    let mut list: Vec<Value> = m
        .iter()
        .filter(|((addr, _), _)| want.as_deref().is_none_or(|w| w == addr))
        .map(|((addr, name), s)| {
            let mut v = summary(name, s);
            v["addr"] = json!(addr);
            v
        })
        .collect();
    list.sort_by_key(|v| v["taken_unix_ms"].as_u64().unwrap_or(0));
    Json(json!({ "snapshots": list })).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn items_and_keys() {
        let it = Item {
            kind: 'a',
            size: 0,
            key: 0x0780_0000,
            count: 0x1000,
            step: 1,
        };
        assert_eq!(it.token(), "a:0x7800000+4096");
        let it2 = Item {
            kind: 'b',
            size: 8,
            key: 0x0780_0400,
            count: 16,
            step: 0x10000,
        };
        assert_eq!(it2.token(), "b8:0x7800400+16/0x10000");
        assert!(it2.check().is_ok());
        assert!(Item { size: 0, ..it2 }.check().is_err());
        assert!(Item { count: 9000, ..it }.check().is_err());
        assert_eq!(key_of(&json!("0x07800100")), Some(0x0780_0100));
        assert_eq!(key_of(&json!(42)), Some(42));
        assert_eq!(key_of(&json!("zz")), None);
        assert_eq!(user_key(2, 0x100), 0x0781_0100);
        // one user block and the two settings sweeps: 16 + 32 items, 8192 keys a call
        let plan = plan_items(&[1], true);
        assert_eq!(plan.len(), 48);
        assert_eq!(batches(&plan).len(), 24);
        assert_eq!(snapshot_name(None).as_deref(), Some("default"));
        assert_eq!(snapshot_name(Some("a b")), None);
    }

    #[test]
    fn diffs_say_what_changed() {
        let snap = |e: Vec<(u32, Value)>| Snapshot {
            slots: vec![1],
            global: false,
            taken_unix_ms: 0,
            entries: e.into_iter().collect(),
            probed: 0,
            elapsed_ms: 0,
            complete: true,
        };
        let a = snap(vec![(1, json!({"value": 1})), (2, json!({"value": 2}))]);
        let b = snap(vec![(2, json!({"value": 3})), (3, json!({"value": 4}))]);
        let d = diff(&a, &b);
        let kinds: Vec<_> = d.iter().map(|c| c["change"].as_str().unwrap()).collect();
        assert_eq!(kinds, ["removed", "changed", "added"]);
    }
}
