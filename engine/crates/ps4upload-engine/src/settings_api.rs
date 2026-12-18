//! The app's settings with names and types, on every platform.
//!
//! `/api/shared/prefs` (shared_prefs.rs, client lib/sharedPrefs.ts) keeps them as the page does:
//! each as the raw string it stores, with the time it changed. The desktop and phone apps mirror
//! theirs into it too, so this is the one place a script can read what the app is set to do and
//! change it, whichever app is in use.
//!
//! * `GET /api/settings`: `{rev, settings: {name: value}, set: [names set explicitly], schema}`.
//! * `PATCH /api/settings` `{settings: {name: value}}`: all of it or nothing (400 names what is
//!   wrong; 413 when the stored settings would pass the shared document's size limit; 503 when
//!   the engine has nowhere to save them). `null` goes back to the default. A later change wins
//!   per setting, as between browsers; an open app applies it on its next look (within a minute,
//!   or when its window gets focus).
//!
//! Settings with their own routes (the upload speed limit, automatic save backups, Collection,
//! the devices on a PS4, the log level) are there, not here. Theme, language and other per-device
//! taste stay on the device.

use std::collections::BTreeMap;

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::{json, Map, Value};

use crate::shared_prefs::{self, SharedPref, SharedPrefs, UpdateError, MAX_BYTES};
use crate::{api_err, AppState};

/// How a setting is written in storage.
#[derive(Clone, Copy, Debug)]
enum Kind {
    /// A switch and its two stored spellings; anything else stored reads as the default.
    Flag {
        on: &'static str,
        off: &'static str,
    },
    Number {
        min: f64,
        max: f64,
        integer: bool,
    },
    Choice(&'static [&'static str]),
    Text,
    /// A JSON document in the string (per-console maps and lists).
    Doc,
}

#[derive(Clone, Copy, Debug)]
enum Default_ {
    Bool(bool),
    Num(f64),
    Str(&'static str),
    Null,
}

impl Default_ {
    fn value(self) -> Value {
        match self {
            Default_::Bool(b) => b.into(),
            Default_::Num(n) => json_number(n),
            Default_::Str(s) => s.into(),
            Default_::Null => Value::Null,
        }
    }
}

struct Setting {
    name: &'static str,
    key: &'static str,
    kind: Kind,
    default: Default_,
    description: &'static str,
}

const TRUE_FALSE: Kind = Kind::Flag {
    on: "true",
    off: "false",
};
const ONE_ZERO: Kind = Kind::Flag { on: "1", off: "0" };

/// Every id of `SHARED` in client lib/sharedPrefs.ts (sharedPrefs.test.ts checks it).
const SETTINGS: &[Setting] = &[
    Setting {
        name: "sidebar_pinned",
        key: "nav.pinned",
        kind: Kind::Doc,
        default: Default_::Null,
        description: "The sidebar's pinned screens: a list of routes.",
    },
    Setting {
        name: "sidebar_hidden",
        key: "nav.hidden",
        kind: Kind::Doc,
        default: Default_::Null,
        description: "The sidebar's hidden screens: a list of routes.",
    },
    Setting {
        name: "games_hidden",
        key: "games.hidden",
        kind: Kind::Doc,
        default: Default_::Null,
        description: "Title IDs hidden from the Games grid.",
    },
    Setting {
        name: "sidebar_closed_sections",
        key: "nav.closed",
        kind: Kind::Doc,
        default: Default_::Null,
        description: "The sidebar's folded sections.",
    },
    Setting {
        name: "start_folder",
        key: "files.start",
        kind: Kind::Text,
        default: Default_::Str(""),
        description: "The PS4 folder Files opens in. Empty: the last one.",
    },
    Setting {
        name: "saved_folders",
        key: "files.folders",
        kind: Kind::Doc,
        default: Default_::Null,
        description: "The PS4 folders saved in Files: a list of paths.",
    },
    Setting {
        name: "library_folders",
        key: "library.folders",
        kind: Kind::Doc,
        default: Default_::Null,
        description: "The game folders on the engine's computer (Games looks in them).",
    },
    Setting {
        name: "rename_pattern",
        key: "library.rename_pattern",
        kind: Kind::Text,
        default: Default_::Str(""),
        description: "The pattern Rename in Games starts with. Empty: the first.",
    },
    Setting {
        name: "payload_playlist",
        key: "payloads.playlist",
        kind: Kind::Doc,
        default: Default_::Null,
        description: "The payload playlist of 0.0.15 and before.",
    },
    Setting {
        name: "payload_playlists",
        key: "payloads.playlists",
        kind: Kind::Doc,
        default: Default_::Null,
        description: "The payload playlists and the one that runs on connect.",
    },
    Setting {
        name: "payloads",
        key: "payloads",
        kind: Kind::Doc,
        default: Default_::Null,
        description: "The payloads sent lately and each PS4's loader port.",
    },
    Setting {
        name: "console_settings",
        key: "consoles.settings",
        kind: Kind::Doc,
        default: Default_::Null,
        description: "Each PS4's own settings, by its address: rest mode, bringing it up.",
    },
    Setting {
        name: "rest_after_jobs",
        key: "power.rest_after_jobs",
        kind: TRUE_FALSE,
        default: Default_::Bool(false),
        description: "Put a PS4 in rest mode when its uploads and installs end: one with no choice of its own in console_settings.",
    },
    Setting {
        name: "keep_ps4_awake_mode",
        key: "power.keep_ps4_awake",
        kind: Kind::Choice(&["off", "transfers", "always"]),
        default: Default_::Str("off"),
        description: "When to keep a PS4 from resting by itself: one with no choice of its own in console_settings.",
    },
    Setting {
        name: "save_path",
        key: "saves.folder",
        kind: Kind::Text,
        default: Default_::Str(""),
        description: "The folder on the computer Saves last backed up to.",
    },
    Setting {
        name: "notif_prune_days",
        key: "notifications.keep_days",
        kind: Kind::Number {
            min: 0.0,
            max: 365.0,
            integer: true,
        },
        default: Default_::Num(30.0),
        description: "Days to keep notifications. 0 keeps them for good.",
    },
    Setting {
        name: "package_output_dir",
        key: "package.output_dir",
        kind: Kind::Text,
        default: Default_::Str(""),
        description: "Make package's output folder. Empty: beside the source.",
    },
    Setting {
        name: "package_work_dir",
        key: "package.work_dir",
        kind: Kind::Text,
        default: Default_::Str(""),
        description: "Where Make package builds and checks before the result goes to the output folder; empty builds in the output folder.",
    },
    Setting {
        name: "package_keep_both",
        key: "package.keep_both",
        kind: ONE_ZERO,
        default: Default_::Bool(false),
        description: "Make package keeps a package already there, beside the new.",
    },
    Setting {
        name: "package_gentle",
        key: "package.gentle",
        kind: ONE_ZERO,
        default: Default_::Bool(false),
        description: "Make package goes easy on the computer.",
    },
    Setting {
        name: "always_overwrite",
        key: "uploads.always_overwrite",
        kind: TRUE_FALSE,
        default: Default_::Bool(false),
        description: "Uploads replace what has the same name in the PS4 folder without asking.",
    },
    Setting {
        name: "show_file_list",
        key: "uploads.show_files",
        kind: TRUE_FALSE,
        default: Default_::Bool(true),
        description: "Show an upload's files under its progress bar.",
    },
    Setting {
        name: "system_file_read",
        key: "files.system_read",
        kind: TRUE_FALSE,
        default: Default_::Bool(false),
        description: "Files may download the PS4's system files too (reading only).",
    },
];

fn json_number(n: f64) -> Value {
    if n.fract() == 0.0 && n.abs() < 9e15 {
        Value::from(n as i64)
    } else {
        Value::from(n)
    }
}

/// A stored string as its value; what cannot be read is the default, as the app itself treats it.
fn decode(s: &Setting, raw: Option<&str>) -> Value {
    let Some(raw) = raw else {
        return s.default.value();
    };
    match s.kind {
        Kind::Flag { on, off } => {
            if raw == on {
                true.into()
            } else if raw == off {
                false.into()
            } else {
                s.default.value()
            }
        }
        Kind::Number { min, max, integer } => match raw.trim().parse::<f64>() {
            Ok(n) if n.is_finite() && n >= min && n <= max && (!integer || n.fract() == 0.0) => {
                json_number(n)
            }
            _ => s.default.value(),
        },
        Kind::Choice(all) => {
            if all.contains(&raw) {
                raw.into()
            } else {
                s.default.value()
            }
        }
        Kind::Text => raw.into(),
        Kind::Doc => serde_json::from_str(raw).unwrap_or_else(|_| s.default.value()),
    }
}

/// A value as the string the app stores (None: back to the default), or what is wrong with it.
fn encode(s: &Setting, v: &Value) -> Result<Option<String>, String> {
    if v.is_null() {
        return Ok(None);
    }
    let bad = |want: &str| format!("{} must be {want}", s.name);
    match s.kind {
        Kind::Flag { on, off } => {
            let b = v.as_bool().ok_or_else(|| bad("true or false"))?;
            Ok(Some(if b { on } else { off }.to_string()))
        }
        Kind::Number { min, max, integer } => {
            let n = v.as_f64().ok_or_else(|| bad("a number"))?;
            if !n.is_finite() || n < min || n > max || (integer && n.fract() != 0.0) {
                return Err(bad(&format!(
                    "{}from {min} to {max}",
                    if integer { "a whole number " } else { "" }
                )));
            }
            Ok(Some(json_number(n).to_string()))
        }
        Kind::Choice(all) => match v.as_str() {
            Some(c) if all.contains(&c) => Ok(Some(c.to_string())),
            _ => Err(bad(&format!("one of {}", all.join(", ")))),
        },
        Kind::Text => v
            .as_str()
            .map(|t| Some(t.to_string()))
            .ok_or_else(|| bad("text")),
        Kind::Doc => {
            if v.is_object() || v.is_array() {
                Ok(Some(v.to_string()))
            } else {
                Err(bad("a JSON object or list"))
            }
        }
    }
}

fn typed(keys: &BTreeMap<String, SharedPref>) -> (Map<String, Value>, Vec<&'static str>) {
    let mut out = Map::new();
    let mut set = Vec::new();
    for s in SETTINGS {
        let raw = keys.get(s.key).and_then(|e| e.v.as_deref());
        if raw.is_some() {
            set.push(s.name);
        }
        out.insert(s.name.to_string(), decode(s, raw));
    }
    (out, set)
}

/// One setting's description in the JSON Schema dialect.
fn describe(s: &Setting) -> Value {
    let mut o = json!({
        "description": s.description,
        "default": s.default.value(),
        "x-stored-as": s.key,
    });
    match s.kind {
        Kind::Flag { .. } => o["type"] = "boolean".into(),
        Kind::Number { min, max, integer } => {
            o["type"] = if integer { "integer" } else { "number" }.into();
            o["minimum"] = json_number(min);
            o["maximum"] = json_number(max);
        }
        Kind::Choice(all) => {
            o["type"] = "string".into();
            o["enum"] = json!(all);
        }
        Kind::Text => o["type"] = "string".into(),
        Kind::Doc => o["type"] = json!(["object", "array", "null"]),
    }
    o
}

fn schema() -> Value {
    let mut props = Map::new();
    for s in SETTINGS {
        props.insert(s.name.to_string(), describe(s));
    }
    json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "title": "PS4Upload settings",
        "type": "object",
        "properties": props,
        "additionalProperties": false,
    })
}

fn answer(doc: &SharedPrefs) -> Value {
    let (settings, set) = typed(&doc.keys);
    json!({ "rev": doc.rev, "settings": settings, "set": set })
}

fn failed(e: impl std::fmt::Display) -> Response {
    api_err(
        StatusCode::INTERNAL_SERVER_ERROR,
        "save_failed",
        e.to_string(),
    )
}

/// `GET /api/settings` — `{rev, settings: {name: value}, set: [names set on purpose], schema}`:
/// the app's settings, by name.
pub async fn get(State(st): State<AppState>) -> Response {
    let Some(dir) = st.data_dir else {
        return shared_prefs::no_folder();
    };
    match tokio::task::spawn_blocking(move || shared_prefs::read(&dir)).await {
        Ok(Ok(doc)) => {
            let mut v = answer(&doc);
            v["schema"] = schema();
            Json(v).into_response()
        }
        Ok(Err(e)) => failed(e),
        Err(e) => failed(e),
    }
}

#[derive(serde::Deserialize)]
pub struct SettingsPatch {
    /// Each setting's name and new value; null: back to the default.
    settings: Map<String, Value>,
}

/// Each change as (storage key, stored string); or what is wrong, naming every bad setting.
fn plan_patch(changes: &Map<String, Value>) -> Result<Vec<(&'static str, Option<String>)>, Value> {
    let mut plan = Vec::with_capacity(changes.len());
    let mut wrong = Map::new();
    for (name, v) in changes {
        match SETTINGS.iter().find(|s| s.name == name) {
            None => {
                wrong.insert(name.clone(), "there is no such setting".into());
            }
            Some(s) => match encode(s, v) {
                Ok(raw) => plan.push((s.key, raw)),
                Err(m) => {
                    wrong.insert(name.clone(), m.into());
                }
            },
        }
    }
    if wrong.is_empty() {
        Ok(plan)
    } else {
        Err(json!({
            "error": "some settings could not be changed; nothing was changed",
            "reason": "bad_settings",
            "code": "bad_settings",
            "settings": wrong,
        }))
    }
}

/// Each change stamped later than what it replaces, so it wins over the last change here even
/// with a browser's clock a little ahead.
fn apply_patch(
    keys: &mut BTreeMap<String, SharedPref>,
    plan: Vec<(&'static str, Option<String>)>,
    now: u64,
) {
    for (key, v) in plan {
        let at = keys.get(key).map_or(now, |was| now.max(was.at + 1));
        keys.insert(key.to_string(), SharedPref { v, at });
    }
}

/// `PATCH /api/settings {settings: {name: value}}` — `{rev, settings, set}`. All of it or nothing:
/// 400 `bad_settings` names what is wrong.
pub async fn patch(State(st): State<AppState>, Json(body): Json<SettingsPatch>) -> Response {
    let Some(dir) = st.data_dir else {
        return shared_prefs::no_folder();
    };
    let plan = match plan_patch(&body.settings) {
        Ok(p) => p,
        Err(v) => return (StatusCode::BAD_REQUEST, Json(v)).into_response(),
    };
    let now = crate::logs::now_ms();
    let done = tokio::task::spawn_blocking(move || {
        shared_prefs::update(&dir, |keys| apply_patch(keys, plan, now))
    })
    .await;
    match done {
        Ok(Ok(doc)) => Json(answer(&doc)).into_response(),
        Ok(Err(UpdateError::TooLarge(size))) => api_err(
            StatusCode::PAYLOAD_TOO_LARGE,
            "too_large",
            format!(
                "the settings would be {size} bytes ({MAX_BYTES} at most); nothing was changed"
            ),
        ),
        Ok(Err(UpdateError::Failed(e))) => failed(e),
        Err(e) => failed(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setting(name: &str) -> &'static Setting {
        SETTINGS.iter().find(|s| s.name == name).unwrap()
    }

    /// What the app itself reads from each stored spelling.
    #[test]
    fn stored_strings_read_the_way_the_app_reads_them() {
        let s = setting("rest_after_jobs");
        assert_eq!(decode(s, None), json!(false));
        assert_eq!(decode(s, Some("true")), json!(true));
        assert_eq!(decode(s, Some("garbage")), json!(false));
        assert_eq!(decode(setting("package_gentle"), Some("1")), json!(true));
        assert_eq!(decode(setting("notif_prune_days"), Some("7")), json!(7));
        assert_eq!(decode(setting("notif_prune_days"), Some("x")), json!(30));
        assert_eq!(
            decode(setting("keep_ps4_awake_mode"), Some("nope")),
            json!("off")
        );
        assert_eq!(
            decode(setting("sidebar_pinned"), Some("[\"/files\"]")),
            json!(["/files"])
        );
        assert_eq!(decode(setting("sidebar_pinned"), Some("{bad")), Value::Null);
    }

    #[test]
    fn values_are_stored_in_the_apps_own_spelling() {
        let e = |n: &str, v: Value| encode(setting(n), &v).unwrap();
        assert_eq!(e("rest_after_jobs", json!(true)).unwrap(), "true");
        assert_eq!(e("package_keep_both", json!(false)).unwrap(), "0");
        assert_eq!(e("notif_prune_days", json!(50)).unwrap(), "50");
        assert_eq!(e("rest_after_jobs", Value::Null), None);
        // Every value reads back as itself.
        for (n, v) in [
            ("rest_after_jobs", json!(true)),
            ("keep_ps4_awake_mode", json!("always")),
            ("notif_prune_days", json!(0)),
            ("start_folder", json!("/data/pkg")),
            (
                "payloads",
                json!({"recent": [], "ports": {"1.2.3.4": 9090}}),
            ),
        ] {
            let raw = e(n, v.clone()).unwrap();
            assert_eq!(decode(setting(n), Some(&raw)), v, "{n}");
        }
    }

    #[test]
    fn a_patch_is_all_or_nothing_and_says_what_is_wrong() {
        let good = json!({"rest_after_jobs": false, "notif_prune_days": 10});
        assert_eq!(plan_patch(good.as_object().unwrap()).unwrap().len(), 2);
        let bad = json!({
            "rest_after_jobs": "yes",
            "no_such": 1,
            "notif_prune_days": 1.5,
            "keep_ps4_awake_mode": "never",
            "save_path": 3,
            "sidebar_pinned": "x",
            "package_gentle": true,
        });
        let e = plan_patch(bad.as_object().unwrap()).unwrap_err();
        let wrong = e["settings"].as_object().unwrap();
        assert_eq!(wrong.len(), 6, "{e}");
        assert!(!wrong.contains_key("package_gentle"));
    }

    #[test]
    fn a_patched_setting_is_newer_than_what_it_replaces() {
        let pref = |v: &str, at| SharedPref {
            v: Some(v.into()),
            at,
        };
        let mut keys = BTreeMap::from([
            ("power.rest_after_jobs".to_string(), pref("true", 5000)),
            ("from.a.newer.app".to_string(), pref("kept", 1)),
        ]);
        let plan = plan_patch(json!({"rest_after_jobs": false}).as_object().unwrap()).unwrap();
        // A browser's clock ahead of this one's.
        apply_patch(&mut keys, plan, 1000);
        assert_eq!(keys["power.rest_after_jobs"], pref("false", 5001));
        assert_eq!(keys["from.a.newer.app"], pref("kept", 1));
        let plan = plan_patch(json!({"rest_after_jobs": null}).as_object().unwrap()).unwrap();
        apply_patch(&mut keys, plan, 9000);
        assert_eq!(
            keys["power.rest_after_jobs"],
            SharedPref { v: None, at: 9000 }
        );
        let (now, set) = typed(&keys);
        assert_eq!(now["rest_after_jobs"], json!(false), "back to the default");
        assert!(set.is_empty());
    }

    #[test]
    fn every_setting_has_a_unique_name_and_a_schema() {
        let s = schema();
        let props = s["properties"].as_object().unwrap();
        assert_eq!(props.len(), SETTINGS.len());
        for x in SETTINGS {
            assert!(!x.description.is_empty());
            assert!(props[x.name]["type"] != Value::Null, "{}", x.name);
            assert!(!shared_prefs::is_secret(x.key), "{}", x.key);
        }
        let keys: std::collections::HashSet<_> = SETTINGS.iter().map(|s| s.key).collect();
        assert_eq!(keys.len(), SETTINGS.len());
    }
}
