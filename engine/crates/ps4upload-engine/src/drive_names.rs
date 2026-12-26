//! Names for a PS4's drives: "Games SSD", "Backup HDD".
//!
//! A name is filed under the drive's own id (`drive_id` in `GET /api/ps4/volumes`, worked out by
//! the helper from the drive: payload/src/drive_id.h), not under where it is mounted: /mnt/usb0
//! and /mnt/usb1 swap when two drives are plugged in in another order, and the name has to follow
//! the drive, to another PS4 too. The PS4's own storage ("internal") is named per PS4.
//!
//! A name is only shown on a drive the list tells apart: no id (an older helper, a drive that could
//! not be read) or an id two mounted drives share (a copied drive) shows the path alone, never
//! another drive's name.
//!
//! A drive with no id can still be named: the engine then puts a small file, [`MARKER`], at its
//! top holding a new random id, and files the name under that. That is the only write, and only
//! when the user names the drive.
//!
//! Kept in `<data>/drive-names.json`. Not tested on a PS4 yet.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::Mutex;

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use ps4upload_ava1::{gen, Client};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::{api_err, ava1_err, missing_addr, need_addr, no_client, AppState};

/// The longest name kept, in characters.
pub const NAME_MAX: usize = 40;
/// The most names kept.
const NAMES_MAX: usize = 500;
pub const FILE: &str = "drive-names.json";
/// The file at the top of a drive with no id of its own (the helper's `DRIVE_ID_MARKER_NAME`).
pub const MARKER: &str = ".ps4upload-drive-id";

type Names = BTreeMap<String, String>;

/// One change at a time.
static CHANGING: Mutex<()> = Mutex::new(());

fn load(dir: Option<&Path>) -> Names {
    dir.and_then(|d| {
        crate::settings_store::read_or_aside::<Value>(
            &d.join(FILE),
            &crate::settings_store::DRIVE_NAMES,
        )
    })
    .and_then(|v| serde_json::from_value(v["names"].clone()).ok())
    .unwrap_or_default()
}

fn store(dir: &Path, names: &Names) -> std::io::Result<()> {
    let body = serde_json::to_vec(&json!({ "names": names }))?;
    crate::settings_store::write(&dir.join(FILE), &crate::settings_store::DRIVE_NAMES, &body)
}

/// Where a drive's name is filed: its id, or for a PS4's own storage the id with the PS4.
fn key_of(addr: &str, drive_id: &str) -> Option<String> {
    let id = drive_id.trim();
    if id.is_empty() || id.len() > 64 || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    {
        return None;
    }
    if id == "internal" {
        let host = ps4upload_ava1::client::host_of(addr).to_ascii_lowercase();
        return Some(format!("internal@{host}"));
    }
    Some(id.to_ascii_lowercase())
}

/// Whether the own storage of the PS4 at `addr` has a name. (A drive's name goes by the drive.)
pub(crate) fn has(dir: &Path, addr: &str) -> bool {
    key_of(addr, "internal").is_some_and(|k| load(Some(dir)).contains_key(&k))
}

/// The PS4 at `from` is at `to` now: the name of its own storage goes along (console_move.rs).
pub(crate) fn move_console(dir: &Path, from: &str, to: &str) -> std::io::Result<()> {
    let _one = CHANGING.lock().unwrap_or_else(|e| e.into_inner());
    let mut names = load(Some(dir));
    let (Some(was), Some(now)) = (key_of(from, "internal"), key_of(to, "internal")) else {
        return Ok(());
    };
    let Some(name) = names.remove(&was) else {
        return Ok(());
    };
    names.insert(now, name);
    store(dir, &names)
}

/// The name as kept: trimmed, no control characters, single spaces, at most [`NAME_MAX`]
/// characters. Empty: no name.
fn clean_name(raw: &str) -> String {
    let plain: String = raw
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let one = plain.split_whitespace().collect::<Vec<_>>().join(" ");
    one.chars()
        .take(NAME_MAX)
        .collect::<String>()
        .trim_end()
        .to_string()
}

/// Puts each drive's name (`drive_name`) on the helper's list of them.
fn put_names(names: &Names, addr: &str, list: &mut Value) {
    let Some(vols) = list.get_mut("volumes").and_then(Value::as_array_mut) else {
        return;
    };
    let key = |v: &Value| key_of(addr, v["drive_id"].as_str().unwrap_or(""));
    let mut seen: HashMap<String, usize> = HashMap::new();
    for v in vols.iter() {
        if let Some(k) = key(v) {
            *seen.entry(k).or_default() += 1;
        }
    }
    for v in vols.iter_mut() {
        // The PS4's own storage may be listed under both its paths; any other id twice is two
        // drives that cannot be told apart.
        let name = key(v)
            .filter(|k| seen.get(k) == Some(&1) || k.starts_with("internal@"))
            .and_then(|k| names.get(&k));
        if let Some(n) = name {
            v["drive_name"] = json!(n);
        }
    }
}

/// [`put_names`] with the kept names.
pub fn apply(st: &AppState, addr: &str, list: &mut Value) {
    put_names(&load(st.data_dir.as_deref()), addr, list);
}

/// `/mnt/usbN` or `/mnt/extN`: the only places a marker file is written.
fn is_drive_slot(path: &str) -> bool {
    ["/mnt/usb", "/mnt/ext"].iter().any(|p| {
        path.strip_prefix(p)
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    })
}

/// The id in a marker file: "mark-" and 16 to 32 lowercase hex digits (as the helper reads it).
fn parse_marker(bytes: &[u8]) -> Option<String> {
    let line = std::str::from_utf8(bytes).ok()?.lines().next()?.trim();
    let hex = line.strip_prefix("mark-")?;
    ((16..=32).contains(&hex.len())
        && hex
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)))
    .then(|| line.to_string())
}

fn bad(m: impl Into<String>) -> Box<Response> {
    Box::new(api_err(StatusCode::BAD_REQUEST, "bad_request", m.into()))
}

/// Whether the drive mounted at `path` in the helper's list may be given a marker file: its own
/// id when it has one now (`Some`), or none.
fn may_mark(list: &Value, path: &str) -> Result<Option<String>, String> {
    if !is_drive_slot(path) {
        return Err("only a USB or extended storage drive can be named this way".into());
    }
    let vols = list["volumes"].as_array().cloned().unwrap_or_default();
    let v = vols
        .iter()
        .find(|v| v["path"] == path)
        .ok_or_else(|| format!("{path} is not connected"))?;
    if let Some(id) = v["drive_id"].as_str().filter(|i| !i.trim().is_empty()) {
        return Ok(Some(id.trim().to_string()));
    }
    let why = v["drive_id_why"].as_str().unwrap_or("").trim();
    if why.is_empty() {
        return Err("update the PS4Upload helper on the PS4 to name this drive".into());
    }
    // Only once the helper has looked and found nothing: one still looking may find an id yet.
    if [
        "still looking",
        "no room",
        "not a drive",
        "the drive did not answer",
    ]
    .iter()
    .any(|p| why.starts_with(p))
    {
        return Err(format!(
            "the PS4 has not identified {path} yet ({why}): try again in a moment"
        ));
    }
    if v["writable"] != json!(true) {
        return Err(format!("{path} is read-only, so it can't be named"));
    }
    Ok(None)
}

/// The id to file a name under for a drive the list gave none: its marker file's, written now
/// when there is none.
async fn mark(c: &Client, addr: &str, path: &str) -> Result<String, Box<Response>> {
    let path = path.trim().trim_end_matches('/');
    let reply = c
        .call(
            addr,
            gen::METHOD_FS_VOLUMES,
            b"{}",
            ps4upload_ava1::CALL_TIMEOUT,
        )
        .await
        .map_err(|e| Box::new(ava1_err(&e)))?;
    let list: Value = serde_json::from_slice(&reply).unwrap_or_default();
    if let Some(id) = may_mark(&list, path).map_err(bad)? {
        return Ok(id);
    }
    let file = format!("{path}/{MARKER}");
    let there = |data: &[u8]| parse_marker(data);
    if let Ok(r) = c.fs_read(addr, &file, 0, 128).await {
        return there(&r.data).ok_or_else(|| bad(format!("{file} is not a file of PS4Upload's")));
    }
    let mut raw = [0u8; 16];
    if getrandom::fill(&mut raw).is_err() {
        return Err(Box::new(api_err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            "no randomness for a new id",
        )));
    }
    let id = format!("mark-{}", ava1::hex::encode(&raw));
    c.fs_write(addr, &file, format!("{id}\n").as_bytes(), true)
        .await
        .map_err(|e| Box::new(ava1_err(&e)))?;
    ps4upload_core::clog!(
        Info,
        "files",
        "{file} written on {addr}, to know the drive by"
    );
    Ok(id)
}

#[derive(Deserialize)]
pub struct NameBody {
    #[serde(alias = "host", alias = "console")]
    pub addr: Option<String>,
    /// The drive's `drive_id`; empty for one without an id, with its `path`.
    #[serde(default)]
    pub drive_id: String,
    /// The name (at most 40 characters); empty: forget it.
    #[serde(default)]
    pub name: String,
    /// Where it is mounted (`/mnt/usb0`), for a drive without an id.
    pub path: Option<String>,
}

/// `PUT /api/ps4/drive-name {addr, drive_id, name, path?}` → `{ok:true, drive_id, name}`: names
/// the drive with that id (`drive_id` in `GET /api/ps4/volumes`); an empty `name` forgets it. For a
/// drive without an id send `drive_id` empty and its `path`: a small hidden file is put at the top
/// of the drive, and the name is kept under what it holds.
pub async fn set(State(st): State<AppState>, Json(b): Json<NameBody>) -> Response {
    let Some(addr) = need_addr(b.addr) else {
        return missing_addr();
    };
    let Some(dir) = st.data_dir.clone() else {
        return api_err(
            StatusCode::SERVICE_UNAVAILABLE,
            "internal",
            "the engine has no data folder to keep names in",
        );
    };
    let name = clean_name(&b.name);
    let mut id = b.drive_id.trim().to_string();
    if id.is_empty() && !name.is_empty() {
        if let Some(path) = b.path.as_deref() {
            let Some(c) = st.client.clone() else {
                return no_client();
            };
            id = match mark(&c, &addr, path).await {
                Ok(id) => id,
                Err(r) => return *r,
            };
        }
    }
    let Some(key) = key_of(&addr, &id) else {
        return *bad("this drive can't be told apart from others, so it can't be named");
    };
    let saved = {
        let _one = CHANGING.lock().unwrap_or_else(|e| e.into_inner());
        let mut names = load(Some(&dir));
        if name.is_empty() {
            names.remove(&key);
        } else if !names.contains_key(&key) && names.len() >= NAMES_MAX {
            return *bad(format!("at most {NAMES_MAX} drive names are kept"));
        } else {
            names.insert(key, name.clone());
        }
        store(&dir, &names)
    };
    match saved {
        Ok(()) => Json(json!({ "ok": true, "drive_id": id, "name": name })).into_response(),
        Err(e) => api_err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            format!("the name could not be kept: {e}"),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(vols: &[(&str, &str)]) -> Value {
        let v: Vec<Value> = vols
            .iter()
            .map(|(p, id)| json!({"path": p, "drive_id": id, "writable": true}))
            .collect();
        json!({ "ok": true, "volumes": v })
    }

    fn named(names: &Names, addr: &str, vols: &[(&str, &str)]) -> Vec<Option<String>> {
        let mut l = list(vols);
        put_names(names, addr, &mut l);
        l["volumes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v["drive_name"].as_str().map(String::from))
            .collect()
    }

    #[test]
    fn a_name_follows_the_drive_and_never_lands_on_another() {
        let mut n = Names::new();
        n.insert(
            key_of("ps4", "exfat-1111AAAA-100").unwrap(),
            "Games SSD".into(),
        );
        n.insert(key_of("10.0.0.2", "internal").unwrap(), "Pro".into());
        let g = Some("Games SSD".to_string());
        // Plugged in in another order.
        let a = [
            ("/mnt/usb0", "exfat-1111aaaa-100"),
            ("/mnt/usb1", "ufs-2-2"),
        ];
        assert_eq!(named(&n, "ps4", &a), [g.clone(), None]);
        let b = [
            ("/mnt/usb0", "ufs-2-2"),
            ("/mnt/usb1", "exfat-1111aaaa-100"),
        ];
        assert_eq!(named(&n, "ps4", &b), [None, g]);
        // No id, or one two drives share (a copied drive): no name.
        assert_eq!(named(&n, "ps4", &[("/mnt/usb0", "")]), [None]);
        let twins = [
            ("/mnt/usb0", "exfat-1111aaaa-100"),
            ("/mnt/usb1", "exfat-1111aaaa-100"),
        ];
        assert_eq!(named(&n, "ps4", &twins), [None, None]);
        // The PS4's own storage: that PS4's, under either path.
        let own = [("/user", "internal"), ("/data", "internal")];
        let pro = Some("Pro".to_string());
        assert_eq!(named(&n, "10.0.0.2:9130", &own), [pro.clone(), pro]);
        assert_eq!(named(&n, "10.0.0.3", &own), [None, None]);
        assert!(key_of("ps4", "bad id!").is_none());
    }

    #[test]
    fn names_are_cleaned() {
        assert_eq!(clean_name("  Backup \n HDD\t "), "Backup HDD");
        assert_eq!(clean_name(&"x".repeat(100)).chars().count(), NAME_MAX);
        assert_eq!(clean_name(" \u{7} "), "");
    }

    #[test]
    fn a_marker_goes_only_on_a_drive_the_helper_looked_at_and_could_not_tell() {
        let vol = |path: &str, id: &str, why: &str, w: bool| json!({"volumes": [{"path": path, "drive_id": id, "drive_id_why": why, "writable": w}]});
        let looked = "ident /dev/da1s1: ioctl errno 25; mark: none";
        assert_eq!(
            may_mark(&vol("/mnt/usb0", "", looked, true), "/mnt/usb0"),
            Ok(None)
        );
        // It has an id now: that one.
        assert_eq!(
            may_mark(&vol("/mnt/usb0", "disk-1234", looked, true), "/mnt/usb0"),
            Ok(Some("disk-1234".into()))
        );
        for (l, p) in [
            (vol("/mnt/usb0", "", looked, false), "/mnt/usb0"),
            (
                vol("/mnt/usb0", "", "still looking (over 300 ms)", true),
                "/mnt/usb0",
            ),
            (
                vol("/mnt/usb0", "", "not a drive: nullfs", true),
                "/mnt/usb0",
            ),
            (vol("/mnt/usb0", "", "", true), "/mnt/usb0"), // an older helper
            (vol("/mnt/usb0", "", looked, true), "/mnt/usb1"),
            (vol("/data", "", looked, true), "/data"),
            (vol("/mnt/usb0/x", "", looked, true), "/mnt/usb0/x"),
        ] {
            assert!(may_mark(&l, p).is_err(), "{l} {p}");
        }
    }

    #[test]
    fn marker_files_are_read_as_the_helper_reads_them() {
        assert_eq!(
            parse_marker(b"mark-0123456789abcdef\r\n").as_deref(),
            Some("mark-0123456789abcdef")
        );
        for bad in [
            &b"mark-0123"[..],
            b"mark-0123456789ABCDEF",
            b"hello",
            &[0xff],
        ] {
            assert_eq!(parse_marker(bad), None);
        }
    }

    #[test]
    fn names_are_kept() {
        let dir = crate::test_tmp::temp_path(format!("ps4u-drive-names-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(load(Some(&dir)).is_empty());
        let n = Names::from([("ufs-1-2".to_string(), "Extern".to_string())]);
        store(&dir, &n).unwrap();
        assert_eq!(load(Some(&dir)), n);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
