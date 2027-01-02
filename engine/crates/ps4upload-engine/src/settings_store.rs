//! The engine's settings files: a schema version, migrations, a copy before each migration, and
//! writes that never leave half a file.
//!
//! A file is one JSON object. Its version is under [`VERSION_KEY`]; a file without one is version
//! 0. Reading a file older than this build runs the missing migrations in order (each a pure
//! function on the object, appended to its file's list and never changed afterwards), keeps the
//! file as it was in `<file>.v<N>.bak` (made once, never overwritten), and writes the result back.
//! Every write goes to a temporary file in the same folder, is flushed to the disk, and is renamed
//! over the old one: a crash or a full disk leaves the old file whole.
//!
//! The modules keep their own types: [`read`] gives them the object's bytes without the version,
//! [`write`] takes their bytes and adds it.
//!
//! Also the settings backup: `GET /api/settings/backup` (the files below in one JSON document)
//! and `POST /api/settings/restore` (writes them back). The owner's switches (what AI assistants
//! may do, experimental features, Minion) are never in it: they are the owner's to set in the app.

use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Map, Value};

use crate::{api_err, AppState};

/// The top-level key of a file's schema version.
pub const VERSION_KEY: &str = "schema_version";

/// One step: turns a file of version `index` (its place in [`Spec::migrations`]) into
/// `index + 1`.
pub struct Migration {
    /// What it changes, for the log.
    pub what: &'static str,
    pub run: fn(&mut Map<String, Value>),
}

/// A settings file's history.
pub struct Spec {
    /// What the file holds, for messages.
    pub what: &'static str,
    pub migrations: &'static [Migration],
}

impl Spec {
    /// The version this build writes.
    pub fn current(&self) -> u32 {
        self.migrations.len() as u32
    }
}

fn no_change(_: &mut Map<String, Value>) {}

/// The first step every file has: from no version to version 1, nothing else changes.
pub const V1: Migration = Migration {
    what: "the file carries its schema version",
    run: no_change,
};

pub static TRANSFER_SETTINGS: Spec = Spec {
    what: "upload settings",
    migrations: &[V1],
};
pub static EXPERIMENTAL: Spec = Spec {
    what: "experimental switches",
    migrations: &[V1],
};
pub static FAN: Spec = Spec {
    what: "fan thresholds",
    migrations: &[V1],
};
pub static SAVES_AUTO: Spec = Spec {
    what: "automatic save backups",
    migrations: &[V1],
};
pub static CHEATS_ON: Spec = Spec {
    what: "cheats that are on",
    migrations: &[V1],
};
pub static AGENT_ACCESS: Spec = Spec {
    what: "AI assistant access",
    migrations: &[V1],
};
pub static MINION: Spec = Spec {
    what: "Minion settings",
    migrations: &[V1],
};
pub static DRIVE_NAMES: Spec = Spec {
    what: "drive names",
    migrations: &[V1],
};
pub static COLLECTION: Spec = Spec {
    what: "collection settings",
    migrations: &[V1],
};

/// A file's object at the version this build writes, and whether a migration ran.
pub fn migrate(
    spec: &Spec,
    mut map: Map<String, Value>,
) -> Result<(Map<String, Value>, u32, bool), String> {
    let version = match map.remove(VERSION_KEY) {
        None => 0,
        Some(v) => v
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .ok_or_else(|| format!("{VERSION_KEY} is not a number"))?,
    };
    let current = spec.current();
    if version >= current {
        // The same, or written by a newer build: kept as it is.
        return Ok((map, version, false));
    }
    for m in &spec.migrations[version as usize..] {
        (m.run)(&mut map);
    }
    Ok((map, current, true))
}

fn bak_path(path: &Path, version: u32) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".v{version}.bak"));
    path.with_file_name(name)
}

/// Writes `bytes` to `path` through a temporary file in the same folder, flushed, then renamed.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    write_through(path, bytes, false)
}

/// [`write_atomic`] for a file that only this user may read.
pub fn write_atomic_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    write_through(path, bytes, true)
}

fn write_through(path: &Path, bytes: &[u8], private: bool) -> io::Result<()> {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(
        ".{}.{}.tmp",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let tmp = path.with_file_name(name);
    let written = (|| {
        let mut o = std::fs::OpenOptions::new();
        o.write(true).create(true).truncate(true);
        #[cfg(unix)]
        if private {
            use std::os::unix::fs::OpenOptionsExt;
            o.mode(0o600);
        }
        #[cfg(not(unix))]
        let _ = private;
        let mut f = o.open(&tmp)?;
        f.write_all(bytes)?;
        ps4upload_fpkg::durable::sync_all(&f)?;
        drop(f);
        std::fs::rename(&tmp, path)
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    written
}

/// Puts a file that cannot be read aside as `<file>.bad`, so the settings start fresh, are saved
/// again, and what was in it is not lost. One that is there already stays, as it may be the only
/// copy of what somebody still misses: this one is then `<file>.bad-2`, and so on.
pub fn set_aside(path: &Path, why: &str) {
    let named = |n: u32| {
        let mut name = path.file_name().unwrap_or_default().to_os_string();
        name.push(".bad");
        if n > 1 {
            name.push(format!("-{n}"));
        }
        path.with_file_name(name)
    };
    let bad = (1..)
        .map(named)
        .find(|p| p.symlink_metadata().is_err())
        .unwrap_or_else(|| named(1));
    match std::fs::rename(path, &bad) {
        Ok(()) => ps4upload_core::clog!(
            Warn,
            "settings",
            "{} is damaged ({why}): kept as {}, starting fresh",
            path.display(),
            bad.display()
        ),
        Err(e) => ps4upload_core::clog!(
            Warn,
            "settings",
            "{} is damaged ({why}) and could not be set aside: {e}",
            path.display()
        ),
    }
}

/// A file's list as the entries this build can read, and the others as they are in the file. A
/// newer version can have saved a kind this one does not know: the rest still works, and the
/// module writes the others back with its own, so they are there again after an update.
pub fn split_known<T: serde::de::DeserializeOwned>(
    what: &str,
    list: Vec<Value>,
) -> (Vec<T>, Vec<Value>) {
    let (mut known, mut others) = (Vec::with_capacity(list.len()), Vec::new());
    for v in list {
        match T::deserialize(&v) {
            Ok(t) => known.push(t),
            Err(e) => {
                ps4upload_core::clog!(
                    Warn,
                    "settings",
                    "one of the {what} is not known to this version ({e}): kept as it is"
                );
                others.push(v);
            }
        }
    }
    (known, others)
}

/// A module's own JSON file: `None` when there is none, or when it is damaged (then set aside,
/// [`set_aside`]). Any other reading error, after a few tries (another program can hold it for a
/// moment), is an error: it is not "nothing saved", and saving over it would lose what it holds.
pub fn read_kept<T: serde::de::DeserializeOwned>(path: &Path) -> io::Result<Option<T>> {
    let mut tries = 0;
    let bytes = loop {
        match std::fs::read(path) {
            Ok(b) => break b,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(_) if tries < 4 => {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(40));
            }
            Err(e) => return Err(e),
        }
    };
    match serde_json::from_slice(&bytes) {
        Ok(v) => Ok(Some(v)),
        Err(e) => {
            set_aside(path, &e.to_string());
            Ok(None)
        }
    }
}

/// [`read_kept`] for a file the module then writes whole: one that cannot be read is set aside
/// too, so the next save does not replace it.
pub fn read_kept_or_aside<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    read_kept(path).unwrap_or_else(|e| {
        set_aside(path, &e.to_string());
        None
    })
}

/// [`read_kept_or_aside`] for a file with a history ([`read`]).
pub fn read_or_aside<T: serde::de::DeserializeOwned>(path: &Path, spec: &Spec) -> Option<T> {
    let mut tries = 0;
    let bytes = loop {
        match read(path, spec) {
            Ok(b) => break b,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return None,
            Err(_) if tries < 4 => {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(40));
            }
            Err(e) => {
                set_aside(path, &e.to_string());
                return None;
            }
        }
    };
    serde_json::from_slice(&bytes)
        .map_err(|e| set_aside(path, &e.to_string()))
        .ok()
}

/// The file's object as JSON bytes, at this build's version and without the version key. A file
/// that is not JSON (cut short, say) is set aside ([`set_aside`]) and reads as missing; JSON that
/// is not an object comes back as it is (its reader decides what to do with it). Errors are
/// reading errors (a missing file is `NotFound`, as `std::fs::read`).
pub fn read(path: &Path, spec: &Spec) -> io::Result<Vec<u8>> {
    let bytes = std::fs::read(path)?;
    let map = match serde_json::from_slice::<Value>(&bytes) {
        Ok(Value::Object(map)) => map,
        Ok(_) => return Ok(bytes),
        Err(e) => {
            set_aside(path, &e.to_string());
            return Err(io::Error::from(io::ErrorKind::NotFound));
        }
    };
    let (map, version, migrated) = match migrate(spec, map) {
        Ok(v) => v,
        Err(e) => {
            ps4upload_core::clog!(Warn, "settings", "{}: {e}", path.display());
            return Ok(bytes);
        }
    };
    if migrated {
        let old = serde_json::from_slice::<Value>(&bytes)
            .ok()
            .and_then(|v| v.get(VERSION_KEY).and_then(Value::as_u64))
            .unwrap_or(0) as u32;
        let bak = bak_path(path, old);
        if !bak.exists() {
            if let Err(e) = std::fs::write(&bak, &bytes) {
                ps4upload_core::clog!(Warn, "settings", "no copy of {}: {e}", path.display());
            }
        }
        let mut with = map.clone();
        with.insert(VERSION_KEY.into(), json!(version));
        match serde_json::to_vec_pretty(&Value::Object(with)) {
            Ok(out) => match write_atomic(path, &out) {
                Ok(()) => ps4upload_core::clog!(
                    Info,
                    "settings",
                    "{} moved from version {old} to {version} ({})",
                    spec.what,
                    path.display()
                ),
                Err(e) => ps4upload_core::clog!(
                    Warn,
                    "settings",
                    "{} could not be written back: {e}",
                    path.display()
                ),
            },
            Err(e) => ps4upload_core::clog!(Warn, "settings", "{}: {e}", path.display()),
        }
    }
    serde_json::to_vec(&Value::Object(map)).map_err(io::Error::other)
}

/// Writes a module's JSON object (`bytes`) with this build's version, atomically. Bytes that are
/// not a JSON object are written as they are.
pub fn write(path: &Path, spec: &Spec, bytes: &[u8]) -> io::Result<()> {
    let out = match serde_json::from_slice::<Value>(bytes) {
        Ok(Value::Object(mut map)) => {
            map.insert(VERSION_KEY.into(), json!(spec.current()));
            serde_json::to_vec_pretty(&Value::Object(map)).map_err(io::Error::other)?
        }
        _ => bytes.to_vec(),
    };
    write_atomic(path, &out)
}

// ── Backup and restore ───────────────────────────────────────────────────────────────────────

/// What a backup holds: the file in the data folder and its history. The owner's switches
/// (agent-access.json, experimental.json, minion.json) and anything with a secret (saved
/// sources, Go live's stream keys) are never in it.
pub fn backed_up() -> Vec<(&'static str, &'static Spec)> {
    vec![
        (crate::transfers::SETTINGS_FILE, &TRANSFER_SETTINGS),
        (crate::fan::FILE, &FAN),
        (crate::saves_auto::FILE, &SAVES_AUTO),
        (crate::collection::SETTINGS_FILE, &COLLECTION),
        (crate::drive_names::FILE, &DRIVE_NAMES),
    ]
}

pub const BACKUP_FORMAT: &str = "ps4upload-settings";

/// `GET /api/settings/backup` — `{format, version, engine, created_at_ms, files:{name: object}}`.
pub async fn backup(State(st): State<AppState>) -> Response {
    let Some(dir) = st.data_dir.clone() else {
        return api_err(
            StatusCode::SERVICE_UNAVAILABLE,
            "internal",
            "the engine has no data folder, so it keeps no settings",
        );
    };
    let mut files = Map::new();
    for (name, spec) in backed_up() {
        if let Ok(bytes) = read(&dir.join(name), spec) {
            if let Ok(v @ Value::Object(_)) = serde_json::from_slice::<Value>(&bytes) {
                let mut v = v;
                v[VERSION_KEY] = json!(spec.current());
                files.insert(name.to_string(), v);
            }
        }
    }
    Json(json!({
        "format": BACKUP_FORMAT,
        "version": 1,
        "engine": crate::VERSION,
        "created_at_ms": crate::logs::now_ms(),
        "files": files,
    }))
    .into_response()
}

#[derive(Deserialize)]
pub struct RestoreBody {
    pub format: Option<String>,
    #[serde(default)]
    pub files: Map<String, Value>,
}

/// `POST /api/settings/restore` (a backup's document) — `{restored:[names], skipped:[{name,
/// why}], restart:true}`. Each file is migrated as it would be on reading, the one it replaces is
/// kept as `<name>.before-restore.bak`, and the running engine uses them at once.
pub async fn restore(State(st): State<AppState>, Json(b): Json<RestoreBody>) -> Response {
    let Some(dir) = st.data_dir.clone() else {
        return api_err(
            StatusCode::SERVICE_UNAVAILABLE,
            "internal",
            "the engine has no data folder, so it keeps no settings",
        );
    };
    if b.format.as_deref() != Some(BACKUP_FORMAT) {
        return api_err(
            StatusCode::BAD_REQUEST,
            "bad_request",
            format!("not a settings backup (format is not {BACKUP_FORMAT})"),
        );
    }
    let known = backed_up();
    let mut restored = Vec::new();
    let mut skipped = Vec::new();
    for (name, value) in b.files {
        let Some((file, spec)) = known.iter().find(|(n, _)| *n == name) else {
            skipped.push(json!({ "name": name, "why": "not_restorable" }));
            continue;
        };
        let Value::Object(map) = value else {
            skipped.push(json!({ "name": name, "why": "not_an_object" }));
            continue;
        };
        let (map, version, _) = match migrate(spec, map) {
            Ok(v) => v,
            Err(e) => {
                skipped.push(json!({ "name": name, "why": e }));
                continue;
            }
        };
        if version > spec.current() {
            skipped.push(json!({ "name": name, "why": "from_a_newer_engine" }));
            continue;
        }
        let path = dir.join(file);
        if let Ok(old) = std::fs::read(&path) {
            let mut bak = path.file_name().unwrap_or_default().to_os_string();
            bak.push(".before-restore.bak");
            let _ = std::fs::write(path.with_file_name(bak), old);
        }
        let bytes = serde_json::to_vec(&Value::Object(map)).unwrap_or_default();
        match write(&path, spec, &bytes) {
            Ok(()) => {
                // The modules that keep theirs in memory would write the old ones back.
                if *file == crate::saves_auto::FILE {
                    st.saves_auto.restored(&bytes);
                } else if *file == crate::transfers::SETTINGS_FILE {
                    if let Ok(s) = serde_json::from_slice(&bytes) {
                        let _ = st.transfers.set_settings(s);
                    }
                }
                restored.push(json!(name));
            }
            Err(e) => skipped.push(json!({ "name": name, "why": e.to_string() })),
        }
    }
    ps4upload_core::clog!(
        Info,
        "settings",
        "restored {restored:?}, skipped {skipped:?}"
    );
    Json(json!({ "restored": restored, "skipped": skipped, "restart": true })).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(tag: &str) -> PathBuf {
        let d = crate::test_tmp::temp_path(format!(
            "ps4u-settings-{tag}-{}-{}",
            std::process::id(),
            crate::logs::now_ms()
        ));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn rename_a(map: &mut Map<String, Value>) {
        if let Some(v) = map.remove("a") {
            map.insert("b".into(), v);
        }
    }

    static TWO: Spec = Spec {
        what: "test",
        migrations: &[
            V1,
            Migration {
                what: "a is called b",
                run: rename_a,
            },
        ],
    };

    /// Some of what a person set up was renamed into place before it was on the disk (on Windows
    /// more of it): a power cut left an empty file under the name. Whatever gives a file of the data
    /// folder its name goes through this module's writers, or flushes by itself.
    #[test]
    fn what_a_person_set_up_is_on_the_disk_before_it_takes_its_name() {
        for (file, text) in [
            ("folder_sizes.rs", include_str!("folder_sizes.rs")),
            ("golive_dest.rs", include_str!("golive_dest.rs")),
            ("helper_silence.rs", include_str!("helper_silence.rs")),
            ("install_runs.rs", include_str!("install_runs.rs")),
            ("join_friends.rs", include_str!("join_friends.rs")),
            ("join_net/nat.rs", include_str!("join_net/nat.rs")),
            ("join_self.rs", include_str!("join_self.rs")),
            ("mesh_api.rs", include_str!("mesh_api.rs")),
            ("play_app.rs", include_str!("play_app.rs")),
            ("room_env.rs", include_str!("room_env.rs")),
            ("share/mod.rs", include_str!("share/mod.rs")),
            ("tailnet_engine.rs", include_str!("tailnet_engine.rs")),
        ] {
            let code = text.split("\nmod tests {").next().unwrap();
            assert!(code.contains("settings_store::write_atomic"), "{file}");
            assert!(!code.contains("rename(&tmp"), "{file}: a write of its own");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_private_file_is_this_users_only() {
        use std::os::unix::fs::PermissionsExt;
        let dir = crate::test_tmp::temp_path(format!("ps4u-private-{}", std::process::id()));
        let f = dir.join("keys.json");
        write_atomic_private(&f, b"{}").unwrap();
        let mode = std::fs::metadata(&f).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_old_file_is_migrated_once_with_a_copy_kept() {
        let dir = tmp("migrate");
        let f = dir.join("x.json");
        std::fs::write(&f, br#"{"a": 5}"#).unwrap();
        let v: Value = serde_json::from_slice(&read(&f, &TWO).unwrap()).unwrap();
        assert_eq!(v, json!({ "b": 5 }), "the version key is not the module's");
        let on_disk: Value = serde_json::from_slice(&std::fs::read(&f).unwrap()).unwrap();
        assert_eq!(on_disk, json!({ "b": 5, "schema_version": 2 }));
        assert_eq!(
            std::fs::read(dir.join("x.json.v0.bak")).unwrap(),
            br#"{"a": 5}"#
        );
        // Read again: nothing to do, the copy is not written over.
        std::fs::write(dir.join("x.json.v0.bak"), b"kept").unwrap();
        read(&f, &TWO).unwrap();
        assert_eq!(std::fs::read(dir.join("x.json.v0.bak")).unwrap(), b"kept");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_newer_file_is_kept_as_it_is_and_damage_is_left_to_the_reader() {
        let (m, v, moved) = migrate(
            &TWO,
            serde_json::from_str(r#"{"z":1,"schema_version":9}"#).unwrap(),
        )
        .unwrap();
        assert_eq!((v, moved), (9, false));
        assert_eq!(Value::Object(m), json!({ "z": 1 }));
        assert!(migrate(
            &TWO,
            serde_json::from_str(r#"{"schema_version":"x"}"#).unwrap()
        )
        .is_err());
        let dir = tmp("damaged");
        let f = dir.join("y.json");
        // A damaged one is set aside and reads as missing; nothing in it is lost.
        std::fs::write(&f, b"{\"dir\":\"/ba").unwrap();
        assert_eq!(read(&f, &TWO).unwrap_err().kind(), io::ErrorKind::NotFound);
        assert!(!f.exists());
        let mut bad = f.file_name().unwrap().to_os_string();
        bad.push(".bad");
        assert_eq!(
            std::fs::read(f.with_file_name(bad)).unwrap(),
            b"{\"dir\":\"/ba"
        );
        assert_eq!(
            read(&dir.join("none.json"), &TWO).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_write_carries_the_version_and_leaves_no_temporary_file() {
        let dir = tmp("write");
        let f = dir.join("z.json");
        write(&f, &TWO, br#"{"b": 1}"#).unwrap();
        let on_disk: Value = serde_json::from_slice(&std::fs::read(&f).unwrap()).unwrap();
        assert_eq!(on_disk, json!({ "b": 1, "schema_version": 2 }));
        let names: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names.len(), 1, "{names:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn migrations_are_only_ever_added() {
        // Every file's first step is V1; a later build appends, never edits or removes.
        for (_, spec) in backed_up() {
            assert!(spec.current() >= 1);
            assert_eq!(spec.migrations[0].what, V1.what);
        }
        for spec in [&EXPERIMENTAL, &AGENT_ACCESS, &MINION] {
            assert_eq!(spec.migrations[0].what, V1.what);
        }
    }

    #[test]
    fn a_file_that_cannot_be_read_is_never_written_over() {
        let dir = crate::test_tmp::temp_path(format!("ps4u-kept-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("x.json");
        assert_eq!(read_kept::<Value>(&f).unwrap(), None);
        std::fs::write(&f, b"[1]").unwrap();
        assert_eq!(read_kept::<Vec<u8>>(&f).unwrap(), Some(vec![1]));
        // Damaged: set aside, and reads as nothing.
        std::fs::write(&f, b"[1").unwrap();
        assert_eq!(read_kept::<Vec<u8>>(&f).unwrap(), None);
        assert!(!f.exists());
        assert_eq!(std::fs::read(dir.join("x.json.bad")).unwrap(), b"[1");
        // Another one later: both stay.
        std::fs::write(&f, b"[2").unwrap();
        assert_eq!(read_kept::<Vec<u8>>(&f).unwrap(), None);
        assert_eq!(std::fs::read(dir.join("x.json.bad")).unwrap(), b"[1");
        assert_eq!(std::fs::read(dir.join("x.json.bad-2")).unwrap(), b"[2");
        // There, but not readable (a folder stands in for it): an error, not "nothing"; the
        // other form keeps it aside.
        std::fs::remove_file(dir.join("x.json.bad")).unwrap();
        std::fs::create_dir(&f).unwrap();
        assert!(read_kept::<Vec<u8>>(&f).is_err() && f.exists());
        assert_eq!(read_kept_or_aside::<Vec<u8>>(&f), None);
        assert!(!f.exists() && dir.join("x.json.bad").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
