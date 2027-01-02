//! A backup of a PS4 before a reset, to this computer: every user's saves (in the layout Saves ›
//! Restore reads), the users' system folders, the home screen's databases, the local users and
//! their account keys, and the users' and system settings from the registry (secrets only as a
//! hash), with a restore checklist. Only reads on the PS4: nothing there is written, and the
//! restore is the person's own steps (the checklist), never a blind write back.
//!
//! `POST /api/ps4/backup` starts it as a job in the engine; `GET /api/ps4/backup/{id}` follows it;
//! `POST /api/ps4/backup/{id}/cancel` stops it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use axum::extract::{Path as UrlPath, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use ps4upload_ava1::{gen, Client};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::folder_zip::waiting;
use crate::saves::COPY_WAITS;
use crate::{api_err, AppState};

/// System files and folders copied as they are (read with the unsafe-read flag; never written).
const SYSTEM_FILES: &[&str] = &[
    "/system_data/priv/mms/app.db",
    "/system_data/priv/mms/addcont.db",
    "/system_data/priv/mms/av_content_bg.db",
];
const SYSTEM_DIRS: &[&str] = &["/system_data/priv/home", "/user/settings"];
/// A copied system folder holds at most this much (it is small; anything bigger is left out).
const SYSTEM_DIR_MAX: u64 = 512 << 20;

#[derive(Debug, Clone, Default)]
struct Job {
    addr: String,
    state: &'static str,
    step: &'static str,
    files: u64,
    bytes: u64,
    /// Games whose saves were gone through, of how many (0 until they are listed).
    games_done: usize,
    games: usize,
    folder: String,
    error: Option<String>,
    skipped: Vec<String>,
    /// Games whose saves are not in it, by title ID (in `skipped` too).
    saves_missing: Vec<String>,
    /// When it ended: kept [`KEEP_FINISHED`] after that.
    ended: Option<std::time::Instant>,
}

impl Job {
    /// Whether it runs now, on the PS4 at `host` (its address with a port or without).
    fn runs_on(&self, host: &str) -> bool {
        self.state == "running"
            && ps4upload_ava1::client::host_of(&self.addr).eq_ignore_ascii_case(host)
    }
}

/// How long a backup that ended can still be asked about.
const KEEP_FINISHED: std::time::Duration = std::time::Duration::from_secs(60 * 60);

/// Forgets the backups that ended more than `keep` ago.
fn prune(m: &mut HashMap<String, (Job, Arc<AtomicBool>)>, keep: std::time::Duration) {
    m.retain(|_, (j, _)| j.ended.is_none_or(|at| at.elapsed() < keep));
}

type Jobs = Mutex<HashMap<String, (Job, Arc<AtomicBool>)>>;

fn jobs() -> &'static Jobs {
    static J: OnceLock<Jobs> = OnceLock::new();
    J.get_or_init(Mutex::default)
}

/// Whether a backup of the PS4 `addr` runs now.
pub fn running_on(addr: &str) -> bool {
    let host = ps4upload_ava1::client::host_of(addr);
    jobs()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .values()
        .any(|(j, _)| j.runs_on(&host))
}

/// Whether a backup of any PS4 runs now.
pub fn any_running() -> bool {
    jobs()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .values()
        .any(|(j, _)| j.state == "running")
}

fn view(id: &str, j: &Job) -> Value {
    json!({
        "id": id,
        "addr": j.addr,
        "state": j.state,
        "step": j.step,
        "files": j.files,
        "bytes": j.bytes,
        "games_done": j.games_done,
        "games": j.games,
        "folder": j.folder,
        "error": j.error,
        "skipped": j.skipped,
        "saves_missing": j.saves_missing,
    })
}

fn update(id: &str, f: impl FnOnce(&mut Job)) {
    if let Some((j, _)) = jobs().lock().unwrap_or_else(|e| e.into_inner()).get_mut(id) {
        f(j);
    }
}

#[derive(Deserialize)]
pub struct StartBody {
    #[serde(alias = "host", alias = "console")]
    pub addr: Option<String>,
    /// A folder on this computer; default `<data folder>/console-backups`.
    pub dest: Option<String>,
}

/// `POST /api/ps4/backup {addr, dest?}` → the job's status with its `id` (202). Another backup
/// of this PS4 running: 409 `busy`.
pub async fn start(State(st): State<AppState>, Json(b): Json<StartBody>) -> Response {
    let Some(addr) = crate::need_addr(b.addr) else {
        return api_err(StatusCode::BAD_REQUEST, "bad_request", "addr is the PS4");
    };
    let Some(c) = st.client.clone() else {
        return crate::no_client();
    };
    let base = match b.dest.filter(|d| !d.trim().is_empty()) {
        Some(d) => PathBuf::from(d.trim()),
        None => match st.data_dir.clone() {
            Some(d) => d.join("console-backups"),
            None => {
                return api_err(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "internal",
                    "no data folder: name a folder (dest) for the backup",
                )
            }
        },
    };
    let safe: String = addr
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let folder = base.join(safe).join(crate::saves::chrono_like_stamp());
    let id = ava1::hex::encode(&ava1::keys::random_bytes::<8>().unwrap_or([7; 8]));
    let cancel = Arc::new(AtomicBool::new(false));
    {
        let mut m = jobs().lock().unwrap_or_else(|e| e.into_inner());
        prune(&mut m, KEEP_FINISHED);
        let host = ps4upload_ava1::client::host_of(&addr);
        if m.values().any(|(j, _)| j.runs_on(&host)) {
            return api_err(
                StatusCode::CONFLICT,
                "busy",
                "a backup of this PS4 is already running",
            );
        }
        let job = Job {
            addr: addr.clone(),
            state: "running",
            step: "users",
            folder: folder.display().to_string(),
            ..Job::default()
        };
        m.insert(id.clone(), (job, cancel.clone()));
    }
    ps4upload_core::clog!(
        Info,
        "backup",
        "console backup of {addr} into {}",
        folder.display()
    );
    let (st2, id2) = (st.clone(), id.clone());
    tokio::spawn(async move {
        let r = run_or_cancel(&st2, &c, &addr, &folder, &id2, &cancel).await;
        update(&id2, |j| {
            match r {
                Ok(()) => j.state = "done",
                Err(e) if cancel.load(Ordering::Relaxed) => {
                    j.state = "cancelled";
                    j.error = Some(e);
                }
                Err(e) => {
                    j.state = "failed";
                    j.error = Some(e);
                }
            }
            j.ended = Some(std::time::Instant::now());
        });
    });
    let m = jobs().lock().unwrap_or_else(|e| e.into_inner());
    let (j, _) = &m[&id];
    (StatusCode::ACCEPTED, Json(view(&id, j))).into_response()
}

/// [`run`], ended at once by a cancel, in the middle of a file too: all it does on the PS4 is read.
async fn run_or_cancel(
    st: &AppState,
    c: &Client,
    addr: &str,
    folder: &Path,
    id: &str,
    cancel: &AtomicBool,
) -> Result<(), String> {
    tokio::select! {
        r = run(st, c, addr, folder, id, cancel) => r,
        () = cancelled(cancel) => Err("cancelled".to_string()),
    }
}

/// Returns once `flag` is set.
async fn cancelled(flag: &AtomicBool) {
    while !flag.load(Ordering::Relaxed) {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
}

/// `GET /api/ps4/backup/{id}` → `{id, addr, state: "running"|"done"|"failed"|"cancelled", step,
/// files, bytes, games_done, games, folder, error, skipped, saves_missing}`;
/// `saves_missing`: the title IDs of the games whose saves are not in the backup.
pub async fn status(UrlPath(id): UrlPath<String>) -> Response {
    let m = jobs().lock().unwrap_or_else(|e| e.into_inner());
    match m.get(&id) {
        Some((j, _)) => Json(view(&id, j)).into_response(),
        None => api_err(StatusCode::NOT_FOUND, "not_found", "no such backup"),
    }
}

/// `POST /api/ps4/backup/{id}/cancel` → the status; the backup stops right away.
pub async fn cancel(UrlPath(id): UrlPath<String>) -> Response {
    let m = jobs().lock().unwrap_or_else(|e| e.into_inner());
    match m.get(&id) {
        Some((j, c)) => {
            c.store(true, Ordering::Relaxed);
            Json(view(&id, j)).into_response()
        }
        None => api_err(StatusCode::NOT_FOUND, "not_found", "no such backup"),
    }
}

fn mkdirs(p: &Path) -> Result<(), String> {
    std::fs::create_dir_all(p).map_err(|e| format!("{}: {e}", p.display()))
}

/// Copies one PS4 file into `to` (read only on the PS4), as it was at one moment.
async fn copy(c: &Client, addr: &str, from: &str, to: &Path) -> Result<u64, String> {
    if let Some(d) = to.parent() {
        mkdirs(d)?;
    }
    let _ = std::fs::remove_file(to);
    let copied = crate::saves::copy_file(c, addr, from, to, false, None).await;
    if copied.is_err() {
        // Half a file in the backup would look like the whole one.
        let _ = std::fs::remove_file(to);
    }
    Ok(copied?.unwrap_or(0))
}

/// Every file below `root` on the PS4 (no links followed), with sizes; None past `max` bytes.
async fn tree(
    c: &Client,
    addr: &str,
    root: &str,
    max: u64,
) -> Result<Option<Vec<(String, u64)>>, String> {
    let mut out = Vec::new();
    let mut total = 0u64;
    let mut todo = vec![root.to_string()];
    while let Some(dir) = todo.pop() {
        let mut offset = 0u32;
        loop {
            let (r, _) = waiting(COPY_WAITS, || c.fs_list(addr, &dir, offset, 500))
                .await
                .map_err(|e| format!("{dir}: {e}"))?;
            offset += r.entries.len() as u32;
            for e in r.entries {
                let p = format!("{dir}/{}", e.name);
                if e.kind == gen::ENTRY_DIR {
                    todo.push(p);
                } else if matches!(e.kind, gen::ENTRY_FILE | gen::ENTRY_UNKNOWN) {
                    // (One the PS4 can't look at fails when it is read, and is named then.)
                    total += e.size;
                    if total > max {
                        return Ok(None);
                    }
                    out.push((p, e.size));
                }
            }
            if r.more == 0 {
                break;
            }
        }
    }
    Ok(Some(out))
}

/// The local path of PS4 path `p` below `base` (absolute names kept, made relative); an error for
/// one with a name this computer would read as a path of its own.
fn local_of(base: &Path, p: &str) -> Result<PathBuf, String> {
    let mut at = base.to_path_buf();
    for name in p.split('/').filter(|n| !n.is_empty()) {
        at = crate::sources::path::local_join(&at, name).map_err(|e| e.to_string())?;
    }
    Ok(at)
}

/// Copies PS4 file `from` to its place below `base`.
async fn copy_to(c: &Client, addr: &str, from: &str, base: &Path) -> Result<u64, String> {
    copy(c, addr, from, &local_of(base, from)?).await
}

async fn run(
    st: &AppState,
    c: &Client,
    addr: &str,
    folder: &Path,
    id: &str,
    cancel: &AtomicBool,
) -> Result<(), String> {
    let stop = || {
        if cancel.load(Ordering::Relaxed) {
            Err("cancelled".to_string())
        } else {
            Ok(())
        }
    };
    mkdirs(folder)?;
    let mut manifest = json!({ "console": addr, "created": crate::saves::chrono_like_stamp(), "engine": crate::VERSION });

    // 1. The local users and their account keys (read only). After a reset nothing else says
    // them: asked for twice, and said when they are not in it.
    let mut users = None;
    for _ in 0..2 {
        let to = Some(addr.to_string());
        users = crate::api::text_call_value(st, to, gen::METHOD_USER_LIST, json!({}))
            .await
            .ok()
            .filter(|u| u["users"].as_array().is_some_and(|l| !l.is_empty()));
        if users.is_some() {
            break;
        }
    }
    if users.is_none() {
        update(id, |j| {
            j.skipped
                .push("users and their account IDs (the PS4 did not say them)".into())
        });
    }
    let slots: Vec<u32> = users
        .as_ref()
        .and_then(|u| u["users"].as_array())
        .map(|l| {
            l.iter()
                .filter_map(|u| u["slot"].as_u64())
                .map(|s| s as u32)
                .collect()
        })
        .unwrap_or_default();
    ps4upload_fpkg::durable::write(
        folder.join("users.json"),
        serde_json::to_vec_pretty(&users.clone().unwrap_or(Value::Null)).unwrap_or_default(),
    )
    .map_err(|e| e.to_string())?;
    manifest["users"] = users.unwrap_or(Value::Null);

    // 2. The users' and system settings from the registry (secrets as a hash only).
    update(id, |j| j.step = "registry");
    stop()?;
    match crate::registry::read_items(st, addr, &crate::registry::plan_items(&slots, true)).await {
        Ok(r) => {
            let entries: Vec<&Value> = r.entries.values().collect();
            ps4upload_fpkg::durable::write(
                folder.join("registry.json"),
                serde_json::to_vec_pretty(
                    &json!({ "slots": slots, "complete": r.complete, "entries": entries }),
                )
                .unwrap_or_default(),
            )
            .map_err(|e| e.to_string())?;
            if !r.complete {
                update(id, |j| {
                    j.skipped
                        .push("registry (part of it could not be read)".into())
                });
            }
        }
        Err(_) => update(id, |j| {
            j.skipped
                .push("registry (this helper cannot read it)".into())
        }),
    }

    // 3. Saves, in the layout Saves › Restore reads: saves/<title>/<stamp>/<user>/.
    update(id, |j| j.step = "saves");
    let stamp = crate::saves::chrono_like_stamp();
    let (titles, _) = waiting(COPY_WAITS, || crate::saves::collect_all(c, addr))
        .await
        .map_err(|e| format!("saves: {e}"))?;
    let mut by_title: HashMap<String, Vec<crate::saves::TitleSaves>> = HashMap::new();
    for t in titles {
        by_title.entry(t.title_id.clone()).or_default().push(t);
    }
    update(id, |j| j.games = by_title.len());
    let mut held = Vec::new();
    for (n, (tid, ts)) in by_title.iter().enumerate() {
        stop()?;
        update(id, |j| j.games_done = n);
        let dir = folder.join("saves").join(tid).join(&stamp);
        match crate::saves::backup_titles(c, addr, tid, ts, &dir, &stamp).await {
            Ok((f, b)) => {
                held.push(tid);
                update(id, |j| {
                    j.files += u64::from(f);
                    j.bytes += b;
                });
            }
            // One game's saves that cannot be copied do not cost the others theirs: it is said
            // at the end. A PS4 that is gone stops the backup.
            Err((_, _, m)) => {
                if c.fs_list(addr, crate::saves::HOME, 0, 1).await.is_err() {
                    return Err(m);
                }
                ps4upload_core::clog!(Warn, "backup", "saves of {tid} on {addr}: {m}");
                update(id, |j| {
                    j.skipped.push(format!("saves of {tid}"));
                    j.saves_missing.push(tid.clone());
                });
            }
        }
    }

    // 4. The home screen's databases and the users' system folders, as they are.
    update(id, |j| j.step = "system");
    for f in SYSTEM_FILES {
        stop()?;
        match copy_to(c, addr, f, &folder.join("system")).await {
            Ok(n) => update(id, |j| {
                j.files += 1;
                j.bytes += n;
            }),
            Err(_) => update(id, |j| j.skipped.push((*f).to_string())),
        }
    }
    for d in SYSTEM_DIRS {
        stop()?;
        match tree(c, addr, d, SYSTEM_DIR_MAX).await {
            Ok(Some(files)) => {
                for (p, _) in files {
                    stop()?;
                    match copy_to(c, addr, &p, &folder.join("system")).await {
                        Ok(n) => update(id, |j| {
                            j.files += 1;
                            j.bytes += n;
                        }),
                        Err(_) => update(id, |j| j.skipped.push(p.clone())),
                    }
                }
            }
            _ => update(id, |j| j.skipped.push((*d).to_string())),
        }
    }

    // 5. What it holds, and the restore checklist.
    let (skipped, saves_missing) = jobs()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(id)
        .map(|(j, _)| (j.skipped.clone(), j.saves_missing.clone()))
        .unwrap_or_default();
    manifest["skipped"] = json!(skipped);
    manifest["saves_missing"] = json!(saves_missing);
    manifest["saves_titles"] = json!(held);
    ps4upload_fpkg::durable::write(
        folder.join("backup.json"),
        serde_json::to_vec_pretty(&manifest).unwrap_or_default(),
    )
    .map_err(|e| e.to_string())?;
    ps4upload_fpkg::durable::write(folder.join("RESTORE.md"), checklist(&manifest))
        .map_err(|e| e.to_string())?;
    update(id, |j| j.step = "done");
    Ok(())
}

/// The restore checklist written next to the backup: the person's own steps, nothing automatic.
pub fn checklist(manifest: &Value) -> String {
    let mut users = String::new();
    for u in manifest["users"]["users"].as_array().into_iter().flatten() {
        let name = u["name"].as_str().unwrap_or("?");
        let id = u["state"]["account_id"].as_str().unwrap_or("none");
        users.push_str(&format!(
            "   - {name} (slot {}): account ID {id}\n",
            u["slot"]
        ));
    }
    if users.is_empty() {
        users.push_str("   - (the users could not be read)\n");
    }
    let missing: Vec<&str> = manifest["saves_missing"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let missing = if missing.is_empty() {
        String::new()
    } else {
        format!(
            "**Not in this backup: the saves of {}.** Before you reset the PS4, close all games on it\n\
             and make the backup again.\n\n",
            missing.join(", ")
        )
    };
    format!(
        "# Restoring this PS4 after a reset\n\n\
         {missing}\
         This backup only holds copies. Nothing is written back to the PS4 by itself: follow these\n\
         steps by hand, in order.\n\n\
         1. Set up the PS4 again and create the same local users, in the same order:\n{users}\n\
         2. Run the jailbreak and GoldHEN again, then send the helper from the app (Home).\n\
         3. If a user was activated offline before, open Users in the app and activate it again\n   \
            with the same account ID (listed above), so its saves and Remote Play keep working.\n   \
            The restore finds the user by it.\n\
         4. Install your games again (Install, or Library).\n\
         5. For each game, start it once so the user has a save folder, close it, then use Saves ›\n   \
            Restore with the folder `saves/<title>` of this backup. Saves only go back to the same PS4.\n\
         6. `system/` holds the home screen's databases, the users' system folders and settings as\n   \
            they were: they are for reference and for a bug report. Do not copy them back onto the\n   \
            PS4 by hand.\n\n\
         Made by PS4Upload {} on {}.\n",
        manifest["engine"].as_str().unwrap_or(""),
        manifest["created"].as_str().unwrap_or("")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ps4_path_stays_in_the_backups_folder() {
        let base = Path::new("backup");
        assert_eq!(
            local_of(base, "/system_data/priv/app.db").unwrap(),
            base.join("system_data").join("priv").join("app.db")
        );
        assert!(local_of(base, "/user/../../x").is_err());
    }

    /// A backup made before a reset says it when the users' account IDs are not in it.
    #[tokio::test(flavor = "multi_thread")]
    async fn users_that_could_not_be_read_are_said() {
        let node = ps4upload_ava1::test_node::TestNode::start().await;
        node.put("/user/home/10000001/a.txt", b"x".to_vec());
        let st = crate::tests::state(Some(node.client.clone()));
        let backup = |id: &'static str, refusals: usize| {
            let (st, c, node) = (st.clone(), node.client.clone(), &node);
            let folder = node.scratch().join(id);
            async move {
                node.refuse(gen::METHOD_USER_LIST, refusals, gen::ERR_BUSY);
                let job = Job {
                    state: "running",
                    ..Job::default()
                };
                let all = || jobs().lock().unwrap();
                all().insert(id.into(), (job, Arc::default()));
                run(&st, &c, "127.0.0.1", &folder, id, &AtomicBool::new(false))
                    .await
                    .unwrap();
                let (j, _) = all().remove(id).unwrap();
                j.skipped.iter().any(|s| s.starts_with("users"))
            }
        };
        assert!(!backup("cb-fine", 0).await);
        assert!(!backup("cb-once", 1).await, "it is asked again");
        assert!(backup("cb-never", 9).await);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn one_ps4_is_backed_up_once_however_its_address_is_written() {
        let node = ps4upload_ava1::test_node::TestNode::start().await;
        let st = crate::tests::state(Some(node.client.clone()));
        let job = Job {
            addr: "127.0.0.77:9130".into(),
            state: "running",
            ..Job::default()
        };
        let id = "cb-address";
        jobs()
            .lock()
            .unwrap()
            .insert(id.into(), (job, Arc::default()));
        let ask = StartBody {
            addr: Some("127.0.0.77".into()),
            dest: Some(node.scratch().join("b").display().to_string()),
        };
        let r = start(State(st), Json(ask)).await;
        jobs().lock().unwrap().remove(id);
        assert_eq!(r.status(), StatusCode::CONFLICT);
    }

    #[tokio::test]
    async fn a_cancel_does_not_wait_for_what_is_being_copied() {
        let flag = Arc::new(AtomicBool::new(false));
        let f = flag.clone();
        let job = tokio::spawn(async move {
            tokio::select! {
                () = std::future::pending::<()>() => "copied",
                () = cancelled(&f) => "cancelled",
            }
        });
        flag.store(true, Ordering::Relaxed);
        assert_eq!(job.await.unwrap(), "cancelled");
    }

    #[test]
    fn backups_that_ended_long_ago_are_forgotten() {
        let job = |ended: Option<u64>| {
            let j = Job {
                ended: ended.and_then(|ago| {
                    std::time::Instant::now().checked_sub(std::time::Duration::from_secs(ago))
                }),
                ..Job::default()
            };
            (j, Arc::new(AtomicBool::new(false)))
        };
        let mut m = HashMap::new();
        m.insert("running".to_string(), job(None));
        m.insert("recent".to_string(), job(Some(5)));
        m.insert("old".to_string(), job(Some(7200)));
        prune(&mut m, KEEP_FINISHED);
        let mut left: Vec<_> = m.keys().cloned().collect();
        left.sort();
        assert_eq!(left, ["recent", "running"]);
    }
    #[test]
    fn the_checklist_names_the_users_and_their_ids() {
        let m = serde_json::json!({
            "engine": "0.0.2",
            "created": "20261208-120000",
            "users": { "users": [{ "slot": 1, "name": "Player", "state": { "account_id": "0123456789abcdef" } }] },
        });
        let t = super::checklist(&m);
        assert!(
            t.contains("Player (slot 1): account ID 0123456789abcdef"),
            "{t}"
        );
        assert!(t.contains("Nothing is written back to the PS4 by itself"));
        assert!(!t.contains("Not in this backup"), "{t}");
        let mut m = m;
        m["saves_missing"] = serde_json::json!(["CUSA00001", "CUSA00002"]);
        let t = super::checklist(&m);
        assert!(
            t.contains("**Not in this backup: the saves of CUSA00001, CUSA00002.**"),
            "{t}"
        );
    }
}
