//! A stand-in PS4 helper for tests: an in-process AVA1 node on 127.0.0.1 whose "PS4" is a
//! scratch folder (`<scratch>/console` is the console's `/`). It answers `node.status`,
//! `node.shutdown`, `fs.list/stat/mkdir/rename/read/freespace`, `job.run` DELETE,
//! `job.list/status/cancel`, a few text methods (`proc.list/kill`, `net.ports`, ...), and takes uploads through AVA1's real data plane (the crate's
//! `FolderHost`, with resume and journals), so transfers run end to end. Built only for tests
//! (`cfg(test)` or the `test-node` feature).
//!
//! Like the real helper it refuses the trust store (`/data/ps4upload/ava`) and a move between
//! drives: anything under `/mnt/usb0` counts as another drive.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};

use ava1::conn::Frame;
use ava1::host::FolderHost;
use ava1::keys::Identity;
use ava1::peers::PeerStore;
use ava1::router::{JobHost, JobLink};
use ava1::server::{self, RpcHandler, ServerCtx};
use ava1::session::RpcReply;
use ava1::wire::{FrameMessage, Message};

use crate::client::Client;
use crate::gen;

#[path = "../../../test-support/test_tmp.rs"]
mod test_tmp;

/// The node's name and the version its `node.status` reports.
pub const NODE_NAME: &str = "test-ps4";
pub const NODE_VERSION: &str = "0.1.0-test";
/// A delete of a path ending in this name runs until it is cancelled (for the jobs tests).
pub const SLOW_DELETE: &str = "slow";
/// A copy to a path with this name stays running until it is cancelled.
pub const SLOW_COPY: &str = "slow-copy";

#[derive(Clone, Debug)]
struct FakeJob {
    id: [u8; 16],
    state: u8,
    files: u32,
    cause: Option<String>,
    /// The operation's answer (`Status.result`).
    result: Option<Vec<u8>>,
    /// A copy or move: the helper forgets a cancelled one.
    copy: bool,
}

/// A stand-in user's account keys: (account id, NP/env, login_flag).
type AccountKeys = (Option<String>, Option<String>, Option<i64>);

#[derive(Default)]
struct NodeState {
    jobs: Vec<FakeJob>,
    /// Paths the drive can't read any more ([`TestNode::damage`]).
    damaged: std::collections::HashSet<String>,
    /// The snapshots kept on it: (name, time, files).
    snapshots: Vec<(String, i64, u64)>,
    /// Processes `proc.kill` stopped.
    killed: Vec<i64>,
    /// What `toast.send` showed, numbered from 1 (`notif.list`); `cleared` of them are gone.
    toasts: Vec<String>,
    cleared: usize,
    /// `reg.read`s answered (the stand-in's 0x07800200 value changes with each).
    reg_reads: u64,
    /// The fan threshold `hw.fan_threshold` holds, and how many sets it took.
    fan: Option<i64>,
    fan_sets: u64,
    /// Account state per user slot 1 and 2 (slot 2 starts activated): (account id, env, flag).
    accounts: Option<[AccountKeys; 2]>,
    /// The offline sign-in's backup on the stand-in PS4 (slot 2 is the foreground user).
    np_backup: bool,
    /// Users `user.delete` removed, and avatar applies.
    deleted_users: u64,
    avatar_applies: u64,
    /// The device another install's lock belongs to (`mesh.lock`): its name.
    installing: Option<String>,
    /// It keeps a list of devices (a helper from 0.0.9).
    devices: bool,
    /// What the other device in that list does; None: it uploads.
    activity: Option<serde_json::Value>,
    /// The `power.control` ops it took ([`TestNode::power_calls`]).
    power_calls: Vec<String>,
    /// What `rp.request` and `rp.cancel` were asked.
    rp_calls: Vec<serde_json::Value>,
    /// What `rp.status` says of pairing with no number to type.
    rp_auto_pair: bool,
    /// The online ID of slot 2.
    online_id: String,
    /// Methods it refuses: how many times more, and with which code ([`TestNode::refuse`]).
    refused: std::collections::HashMap<u16, (usize, u16)>,
    /// What runs there, as `node.status` says it in its caps; None, a helper that does not say.
    busy: Option<serde_json::Value>,
    /// The game in front (`cheats.status`), the `cheats.toggle` bodies it took, and how it refuses.
    game: Option<String>,
    cheat_calls: Vec<serde_json::Value>,
    cheat_refusal: Option<String>,
    /// The `mesh.device` and `mesh.settings` bodies it took.
    mesh_calls: Vec<serde_json::Value>,
    /// Minion on the PS4 (`minion.tile`): (enabled, lan, lang); None, a helper from before it.
    minion: Option<(bool, bool, String)>,
    /// The packages its installer was given by link ([`TestNode::take_link_installs`]); None, it
    /// takes none.
    link_installs: Option<Vec<serde_json::Value>>,
    /// The install that ran out of space (task 9) was taken off its installer's list.
    full_install_gone: bool,
    /// The drives `fs.volumes` lists; none, it does not know the method.
    drives: Vec<String>,
    /// Room on its drives; None, the usual.
    usable: Option<u64>,
    /// Its clock against this computer's, in seconds; None, the usual 5 minutes ahead.
    clock_ahead: Option<i64>,
    /// How many jobs it keeps before a new one is refused (as the helper's table of 32); one that
    /// ended goes when its state was asked for. None, any number.
    job_room: Option<usize>,
}

/// The stand-in PS4's processes: (pid, name, kind, protected).
const PROCS: &[(i64, &str, &str, Option<&str>)] = &[
    (1, "init", "system", Some("kernel")),
    (50, "SceShellUI", "system", Some("system")),
    (80, "eboot.bin", "app", None),
    (99, "ps4upload.elf", "payload", Some("helper")),
];

/// A text method's JSON body.
fn text_body(body: &[u8]) -> serde_json::Value {
    serde_json::from_slice(body).unwrap_or(serde_json::Value::Null)
}

fn text(v: serde_json::Value) -> RpcReply {
    ok(v.to_string().into_bytes())
}

/// The text methods the stand-in answers (proc.*, net.ports, ...), or None for another method.
/// Copies a file or folder tree (the stand-in's `job.copy`).
fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    if from.is_dir() {
        std::fs::create_dir_all(to)?;
        for e in std::fs::read_dir(from)? {
            let e = e?;
            copy_tree(&e.path(), &to.join(e.file_name()))?;
        }
        Ok(())
    } else {
        if let Some(d) = to.parent() {
            std::fs::create_dir_all(d)?;
        }
        std::fs::copy(from, to).map(|_| ())
    }
}

/// `job.run` ARCHIVE_EXTRACT on the stand-in: the zip unpacked at once with the zip crate, a name
/// that leaves the folder refusing the whole archive (as the helper does).
fn extract_job(r: &gen::JobRun, root: &Path, state: &Mutex<NodeState>) -> RpcReply {
    let args: serde_json::Value = serde_json::from_slice(&r.args).unwrap_or_default();
    let (Some(zp), Some(dp)) = (args["path"].as_str(), args["dest"].as_str()) else {
        return err(gen::ERR_PROTOCOL, "zip_bad_request");
    };
    let mut job = FakeJob {
        id: r.job_id,
        state: 1,
        files: 0,
        cause: None,
        result: None,
        copy: false,
    };
    let result = (|| -> Result<u32, String> {
        let zl = local(root, zp).ok_or("zip_path_not_allowed")?;
        let dl = local(root, dp)
            .filter(|_| !protected(dp))
            .ok_or("zip_path_not_allowed")?;
        let f = std::fs::File::open(zl).map_err(|e| format!("zip_open_failed: {e}"))?;
        let mut z = zip::ZipArchive::new(f).map_err(|_| "zip_not_a_zip".to_string())?;
        for i in 0..z.len() {
            let e = z.by_index(i).map_err(|e| e.to_string())?;
            if e.enclosed_name().is_none() {
                return Err(format!(
                    "zip_unsupported_name: {}",
                    e.name().unwrap_or_default()
                ));
            }
        }
        let mut n = 0;
        for i in 0..z.len() {
            let mut e = z.by_index(i).map_err(|e| e.to_string())?;
            let to = dl.join(e.enclosed_name().unwrap());
            if e.is_dir() {
                std::fs::create_dir_all(&to).map_err(|e| e.to_string())?;
                continue;
            }
            if to.exists() && args["overwrite"] != "1" {
                return Err(format!("zip_exists: {}", e.name().unwrap_or_default()));
            }
            std::fs::create_dir_all(to.parent().unwrap()).map_err(|e| e.to_string())?;
            let mut out = std::fs::File::create(&to).map_err(|e| e.to_string())?;
            std::io::copy(&mut e, &mut out).map_err(|e| e.to_string())?;
            n += 1;
        }
        Ok(n)
    })();
    match result {
        Ok(n) => job.files = n,
        Err(e) => {
            job.state = 2;
            job.cause = Some(e);
        }
    }
    let reply = gen::Status {
        job_id: job.id,
        state: Some(job.state),
        ..Default::default()
    };
    state.lock().unwrap().jobs.push(job);
    ok(reply.to_bytes().unwrap())
}

/// `job.run` BACKUP_SNAPSHOT and BACKUP_RESTORE (payload/src/backup.c), done at once: the list is
/// kept, no file is copied. A restore says one of its files could not be written.
fn snapshot_job(r: &gen::JobRun, root: &Path, state: &Mutex<NodeState>) -> RpcReply {
    let a: serde_json::Value = serde_json::from_slice(&r.args).unwrap_or_default();
    let tag = a["tag"].as_str().unwrap_or_default().to_string();
    let mut job = FakeJob {
        id: r.job_id,
        state: 1,
        files: 0,
        cause: None,
        result: None,
        copy: false,
    };
    let mut st = state.lock().unwrap();
    let mut answer = |files: u64, ts: i64, failed: u64| {
        let v = serde_json::json!({"ok": true, "tag": tag, "timestamp": ts, "files": files,
            "bytes": files * 10, "skipped": 0, "failed": failed});
        job.result = Some(v.to_string().into_bytes());
    };
    let missing = if r.op == gen::JOB_OP_BACKUP_SNAPSHOT {
        match a["path"].as_str().and_then(|p| local(root, p)) {
            Some(l) if l.exists() => {
                let ts = 1_700_000_000 + st.snapshots.len() as i64;
                st.snapshots.push((tag.clone(), ts, 3));
                answer(3, ts, 0);
                None
            }
            _ => Some("backup_nothing_copied"),
        }
    } else {
        let ts = a["timestamp"].as_i64().unwrap_or(0);
        if st.snapshots.iter().any(|(t, x, _)| *t == tag && *x == ts) {
            answer(2, ts, 1);
            None
        } else {
            Some("backup_not_found")
        }
    };
    if let Some(why) = missing {
        job.state = 2;
        job.cause = Some(why.into());
    }
    let reply = gen::Status {
        job_id: job.id,
        state: Some(job.state),
        ..Default::default()
    };
    st.jobs.push(job);
    ok(reply.to_bytes().unwrap())
}

/// `job.copy`, `fs.chmod` and `fs.write` on the stand-in's folder (done at once).
fn handle_files(
    method: u16,
    body: &[u8],
    root: &Path,
    state: &Mutex<NodeState>,
) -> Option<RpcReply> {
    use serde_json::json;
    Some(match method {
        gen::METHOD_JOB_COPY => {
            let Ok(q) = gen::JobCopy::decode(body) else {
                return Some(err(gen::ERR_PROTOCOL, "bad body"));
            };
            let (Some(from), Some(to)) = (local(root, &q.src), local(root, &q.dest)) else {
                return Some(err(gen::ERR_PATH, "cannot read"));
            };
            if protected(&q.src) || protected(&q.dest) {
                return Some(err(gen::ERR_PATH, "cannot write"));
            }
            let mut job = FakeJob {
                id: q.job_id,
                state: 1,
                files: 1,
                cause: None,
                result: None,
                copy: true,
            };
            if to.file_name().is_some_and(|n| n == SLOW_COPY) {
                job.state = 0;
            } else if to.exists() && q.flags & gen::JF_OVERWRITE == 0 {
                job.state = 2;
                job.cause = Some("exists".into());
            } else if let Err(e) = copy_tree(&from, &to) {
                job.state = 2;
                job.cause = Some(e.to_string());
            } else if q.flags & gen::JF_MOVE != 0 {
                let _ = if from.is_dir() {
                    std::fs::remove_dir_all(&from)
                } else {
                    std::fs::remove_file(&from)
                };
            }
            let reply = gen::Status {
                job_id: job.id,
                state: Some(job.state),
                ..Default::default()
            };
            state.lock().unwrap().jobs.push(job);
            ok(reply.to_bytes().unwrap())
        }
        gen::METHOD_FS_CHMOD => {
            let Ok(q) = gen::FsChmod::decode(body) else {
                return Some(err(gen::ERR_PROTOCOL, "bad body"));
            };
            match local(root, &q.path).filter(|_| !protected(&q.path)) {
                None => err(gen::ERR_PATH, "fs_chmod_path_not_allowed"),
                Some(l) if !l.exists() => err(gen::ERR_IO, "fs_chmod_failed_errno_2"),
                Some(_) => ok(Vec::new()),
            }
        }
        gen::METHOD_PROFILE_SET_LOCAL_USERNAME | gen::METHOD_USER_DELETE => {
            // Users 1 and 2 (ids 0x10000001, 0x10000002); user 1 is the one using the PS4.
            let b: serde_json::Value = serde_json::from_slice(body).unwrap_or_default();
            let slot = b["slot"].as_u64().unwrap_or(0);
            if !(1..=2).contains(&slot) {
                return Some(text(
                    json!({ "ok": false, "err": "no_user", "code": "0x00000000" }),
                ));
            }
            if b["user_id"].as_u64() != Some(0x1000_0000 + slot) {
                return Some(text(
                    json!({ "ok": false, "err": "changed", "code": "0x00000000" }),
                ));
            }
            if method == gen::METHOD_USER_DELETE {
                if slot == 1 {
                    return Some(text(
                        json!({ "ok": false, "err": "user_signed_in", "code": "0x00000000" }),
                    ));
                }
                state.lock().unwrap().deleted_users += 1;
                return Some(text(
                    json!({ "ok": true, "slot": 2, "user_id": 0x1000_0002u32, "slot_now_empty": true }),
                ));
            }
            let name = b["name"].as_str().unwrap_or("");
            if name.is_empty() || name.len() > 16 {
                return Some(text(
                    json!({ "ok": false, "err": "bad_request", "code": "0x00000000" }),
                ));
            }
            text(
                json!({ "ok": true, "slot": slot, "user_id": 0x1000_0000 + slot, "before": format!("User{slot}"), "after": name }),
            )
        }
        gen::METHOD_PROFILE_APPLY_AVATAR => {
            // The profile cache and the stage, as folders under the stand-in's root.
            let b: serde_json::Value = serde_json::from_slice(body).unwrap_or_default();
            let uid = b["user_id"].as_u64().unwrap_or(0);
            if uid != 0x1000_0001 && uid != 0x1000_0002 {
                return Some(text(
                    json!({ "ok": false, "err": "no_user", "code": "0x00000000" }),
                ));
            }
            let dir = root.join(format!("system_data/priv/cache/profile/0x{uid:08X}"));
            let stage = root.join(format!("data/ps4upload/avatar-stage/0x{uid:08X}"));
            let names = |d: &Path| -> Vec<(String, u64)> {
                let mut v: Vec<_> = std::fs::read_dir(d)
                    .map(|r| {
                        r.flatten()
                            .filter_map(|e| {
                                Some((e.file_name().into_string().ok()?, e.metadata().ok()?.len()))
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                v.sort();
                v
            };
            match b["op"].as_str() {
                Some("list") => {
                    let files: Vec<_> = names(&dir)
                        .into_iter()
                        .map(|(n, s)| json!({ "name": n, "size": s }))
                        .collect();
                    text(
                        json!({ "ok": true, "user_id": uid, "dir": format!("/system_data/priv/cache/profile/0x{uid:08X}"),
                                 "dir_exists": dir.is_dir(), "files": files }),
                    )
                }
                Some("read") => {
                    let name = b["name"].as_str().unwrap_or("");
                    let off = b["offset"].as_u64().unwrap_or(0) as usize;
                    match std::fs::read(dir.join(name)) {
                        Ok(all) => {
                            let end = (off + 65536).min(all.len());
                            let part = &all[off.min(end)..end];
                            let hex: String = part.iter().map(|x| format!("{x:02x}")).collect();
                            text(
                                json!({ "ok": true, "name": name, "size": all.len(), "offset": off, "hex": hex }),
                            )
                        }
                        Err(_) => {
                            text(json!({ "ok": false, "err": "not_found", "code": "0x00000002" }))
                        }
                    }
                }
                Some("apply") => {
                    let staged = names(&stage);
                    let remove = b["remove"].as_str().unwrap_or("").to_string();
                    if staged.is_empty() && remove.is_empty() {
                        return Some(text(
                            json!({ "ok": false, "err": "no_stage", "code": "0x00000000" }),
                        ));
                    }
                    let _ = std::fs::create_dir_all(&dir);
                    for (n, _) in &staged {
                        let _ = std::fs::rename(stage.join(n), dir.join(n));
                    }
                    let mut removed = 0;
                    for n in remove.split('/').filter(|n| !n.is_empty()) {
                        if std::fs::remove_file(dir.join(n)).is_ok() {
                            removed += 1;
                        }
                    }
                    state.lock().unwrap().avatar_applies += 1;
                    text(
                        json!({ "ok": true, "user_id": uid, "copied": staged.len(), "removed": removed }),
                    )
                }
                _ => text(json!({ "ok": false, "err": "bad_request", "code": "0x00000000" })),
            }
        }
        gen::METHOD_FS_WRITE => {
            let Ok(q) = gen::FsWrite::decode(body) else {
                return Some(err(gen::ERR_PROTOCOL, "bad body"));
            };
            let Some(l) = local(root, &q.path).filter(|_| !protected(&q.path)) else {
                return Some(err(gen::ERR_PATH, "path_unsafe"));
            };
            let tmp = l.with_extension("ps4upload.tmp");
            let mut data = if q.offset == 0 {
                Vec::new()
            } else {
                std::fs::read(&tmp).unwrap_or_default()
            };
            data.truncate(q.offset as usize);
            data.extend_from_slice(&q.data);
            if let Some(d) = l.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            if std::fs::write(&tmp, &data).is_err() {
                return Some(err(gen::ERR_IO, "write_failed"));
            }
            if q.flags & gen::FSW_COMMIT != 0 {
                if q.flags & gen::FSW_CREATE != 0 && l.exists() {
                    let _ = std::fs::remove_file(&tmp);
                    return Some(err(gen::ERR_EXISTS, "exists"));
                }
                if std::fs::rename(&tmp, &l).is_err() {
                    return Some(err(gen::ERR_IO, "rename_failed"));
                }
            }
            ok(Vec::new())
        }
        _ => return None,
    })
}

fn handle_text(method: u16, body: &[u8], state: &Mutex<NodeState>) -> Option<RpcReply> {
    use serde_json::json;
    let b = text_body(body);
    Some(match method {
        gen::METHOD_PROC_LIST => {
            let killed = state.lock().unwrap().killed.clone();
            let procs: Vec<_> = PROCS
                .iter()
                .filter(|p| !killed.contains(&p.0))
                .map(|(pid, name, kind, prot)| {
                    json!({
                        "pid": pid, "ppid": 1, "name": name,
                        "title_id": if *kind == "app" { "CUSA00001" } else { "" },
                        "app_id": 0, "memory_mib": 12.5, "threads": 3, "kind": kind,
                        "is_self": *pid == 99, "protected": prot,
                    })
                })
                .collect();
            text(json!({ "ok": true, "procs": procs, "self": 99, "truncated": false }))
        }
        // As the helper: off unless asked, and only as far as "init" here.
        gen::METHOD_RP_REQUEST => {
            state.lock().unwrap().rp_calls.push(b.clone());
            text(if b["experimental"] != true {
                json!({ "ok": false, "err": "experimental_off", "steps": [] })
            } else if b["stop_after"] == "init" {
                json!({ "ok": true, "account_id": "AAECAwQFBgc=", "steps": [{ "call": "init", "rc": "0x00000000" }] })
            } else {
                json!({ "ok": false, "err": "hung", "steps": [{ "call": "init", "rc": null }] })
            })
        }
        gen::METHOD_RP_STATUS => {
            let can = state.lock().unwrap().rp_auto_pair;
            text(json!({ "ok": true, "auto_pair": can, "libs": [] }))
        }
        gen::METHOD_RP_CANCEL => {
            state.lock().unwrap().rp_calls.push(json!({ "cancel": b }));
            text(json!({ "ok": true }))
        }
        gen::METHOD_CHEATS_STATUS => {
            let game = state.lock().unwrap().game.clone();
            text(json!({
                "ok": true, "supported": true, "why": "", "game_running": game.is_some(),
                "game_title_id": game.as_deref().unwrap_or(""), "game_pid": if game.is_some() { 80 } else { 0 },
            }))
        }
        gen::METHOD_CHEATS_TOGGLE => {
            let mut st = state.lock().unwrap();
            st.cheat_calls.push(b);
            text(match &st.cheat_refusal {
                Some(e) => json!({ "ok": false, "err": e, "at": 1 }),
                None => json!({ "ok": true, "changed": 1 }),
            })
        }
        gen::METHOD_PROC_KILL => {
            let pid = b["pid"].as_i64().unwrap_or(0);
            let mut st = state.lock().unwrap();
            match PROCS
                .iter()
                .find(|p| p.0 == pid && !st.killed.contains(&p.0))
            {
                None => text(json!({ "ok": false, "err": "not_found" })),
                Some((_, name, _, _)) if b["name"].as_str().is_some_and(|n| n != *name) => {
                    text(json!({ "ok": false, "err": "changed", "name": name }))
                }
                Some((_, name, _, Some(why))) => {
                    text(json!({ "ok": false, "err": "protected", "why": why, "name": name }))
                }
                Some((pid, name, _, None)) => {
                    st.killed.push(*pid);
                    text(json!({ "ok": true, "pid": pid, "name": name }))
                }
            }
        }
        gen::METHOD_NET_INTERFACES => text(json!({
            "ok": true,
            "interfaces": [{ "name": "eth0", "up": true, "mtu": 1500, "mac": "00:11:22:33:44:55", "ipv4": "192.0.2.10" }],
        })),
        gen::METHOD_POWER_TELEMETRY => text(json!({
            "ok": true, "status": "partial", "operating_seconds": 7200, "boot_cycles": 12,
            "thermal_alert_flags": null, "power_up_cause": null,
        })),
        gen::METHOD_TIME_SET => text(json!({ "ok": true, "before": 1, "unix": b["unix"] })),
        gen::METHOD_PERIPH_CONTROL if b["action"] == "beep" => {
            text(json!({ "ok": true, "action": "beep" }))
        }
        gen::METHOD_PERIPH_CONTROL => text(json!({ "ok": false, "err": "unavailable" })),
        // The shell: the command back, and `cd`.
        gen::METHOD_SHELL_EXEC => {
            let cmd = b["cmd"].as_str().unwrap_or("");
            let cwd = cmd.strip_prefix("cd ").or(b["cwd"].as_str()).unwrap_or("/");
            text(json!({
                "ok": true, "exit_code": 0, "timed_out": false, "stdout": format!("ran {cmd}\n"),
                "cwd": cwd, "session_id": b["session_id"], "truncated": false,
            }))
        }
        // A real connect from this computer, as the helper's would be from the PS4.
        gen::METHOD_NET_REACH => {
            let host = b["host"].as_str().unwrap_or("");
            let port: u16 = b["port"].as_str().and_then(|p| p.parse().ok()).unwrap_or(0);
            match format!("{host}:{port}").parse::<std::net::SocketAddr>() {
                Err(_) => text(json!({ "ok": false, "err": "bad_address" })),
                Ok(sa) => match std::net::TcpStream::connect_timeout(
                    &sa,
                    std::time::Duration::from_millis(1500),
                ) {
                    Ok(_) => text(json!({ "ok": true, "ms": 1 })),
                    Err(e) => text(json!({
                        "ok": false, "timed_out": false, "errno": e.raw_os_error().unwrap_or(0),
                        "err": "connect failed", "ms": 1
                    })),
                },
            }
        }
        gen::METHOD_NET_PORTS => text(json!({
            "ok": true,
            "ports": [{ "port": 21, "proto": "tcp" }, { "port": 2121, "proto": "tcp" }, { "port": 9130, "proto": "tcp" }, { "port": 9131, "proto": "udp" }],
            "checked": [21, 22, 80, 2121, 9130, 9131],
            "next": -1,
            "elapsed_ms": 12,
        })),
        gen::METHOD_TOAST_SEND => match b["text"].as_str() {
            Some(t) if !t.trim().is_empty() && t.len() <= 240 => {
                state.lock().unwrap().toasts.push(t.to_string());
                text(json!({ "ok": true }))
            }
            _ => text(json!({ "ok": false, "err": "bad_request" })),
        },
        gen::METHOD_NOTIF_LIST => {
            let since = b["since_seq"].as_u64().unwrap_or(0) as usize;
            let st = state.lock().unwrap();
            let list: Vec<_> = st
                .toasts
                .iter()
                .enumerate()
                .skip(st.cleared.max(since))
                .map(|(i, t)| json!({ "seq": i + 1, "time": 1_700_000_000u64 + i as u64, "text": t }))
                .collect();
            text(json!({ "ok": true, "notifications": list, "next_seq": st.toasts.len() }))
        }
        gen::METHOD_NOTIF_CLEAR => {
            let mut st = state.lock().unwrap();
            let removed = st.toasts.len() - st.cleared;
            st.cleared = st.toasts.len();
            text(json!({ "ok": true, "removed": removed }))
        }
        gen::METHOD_REG_READ => {
            // A user block of two keys, the name changing with each read; a 2-page answer for
            // the first call (next = 1), like a helper that ran out of time.
            let q = b["q"].as_str().unwrap_or("");
            if q.is_empty() {
                return Some(text(json!({ "ok": false, "err": "bad_request" })));
            }
            let skip = b["skip"].as_i64().unwrap_or(0);
            let mut st = state.lock().unwrap();
            st.reg_reads += 1;
            let mut entries = Vec::new();
            if q.contains(":0x7800000") || q.contains(":0x7800200") {
                if skip == 0 {
                    entries.push(json!({ "key": 0x0780_0200u32, "type": "str", "value": format!("Player{}", st.reg_reads) }));
                } else {
                    entries.push(
                        json!({ "key": 0x0780_0100u32, "type": "int", "value": 268_435_456 }),
                    );
                    entries.push(json!({ "key": 0x0780_0400u32, "type": "bin", "redacted": true, "size": 8 }));
                }
            }
            let next = if skip == 0 && q.contains(":0x7800000") {
                1
            } else {
                -1
            };
            text(
                json!({ "ok": true, "probed": 4096, "found": entries.len(), "next": next, "elapsed_ms": 5, "entries": entries }),
            )
        }
        gen::METHOD_USER_LIST | gen::METHOD_PROFILE_ACTIVATE => {
            let mut st = state.lock().unwrap();
            let acc = st.accounts.get_or_insert_with(|| {
                [
                    (None, None, None),
                    (Some("1111111111111111".into()), Some("np".into()), Some(6)),
                ]
            });
            let view = |a: &(Option<String>, Option<String>, Option<i64>)| json!({ "account_id": a.0, "np_env": a.1, "login_flag": a.2 });
            if method == gen::METHOD_USER_LIST {
                let users: Vec<_> = acc
                    .iter()
                    .enumerate()
                    .map(|(i, a)| json!({ "slot": i + 1, "user_id": 0x1000_0001 + i, "name": format!("User{}", i + 1),
                                          "state": view(a), "activated": a.0.is_some() && a.1.as_deref() == Some("np") }))
                    .collect();
                return Some(text(json!({ "ok": true, "users": users })));
            }
            let slot = b["slot"].as_u64().unwrap_or(0) as usize;
            if !(1..=2).contains(&slot) {
                return Some(text(
                    json!({ "ok": false, "err": "no_user", "key": "0x07800100", "code": "0x00000000" }),
                ));
            }
            if b["user_id"]
                .as_u64()
                .is_some_and(|u| u != 0x1000_0000 + slot as u64)
            {
                return Some(text(
                    json!({ "ok": false, "err": "changed", "key": "0x07800100", "code": "0x00000000" }),
                ));
            }
            let before = view(&acc[slot - 1]);
            let a = &mut acc[slot - 1];
            match b["op"].as_str() {
                // This id: the PS4 refuses the flag and the id written first cannot be put back.
                Some("activate") if b["account_id"] == "00000000000000ff" => {
                    a.0 = Some("00000000000000ff".into());
                    return Some(text(
                        json!({ "ok": false, "err": "refused", "key": "0x07800800",
                        "code": "0x800d0201", "slot": slot, "user_id": 0x1000_0000 + slot,
                        "before": before, "rolled_back": false }),
                    ));
                }
                Some("activate") => {
                    a.0 = b["account_id"].as_str().map(String::from);
                    a.1 = Some("np".into());
                    a.2 = Some(6);
                }
                Some("restore") => {
                    if let Some(h) = b["account_id"].as_str() {
                        a.0 = Some(h.into());
                    }
                    if let Some(e) = b["np_env"].as_str() {
                        a.1 = Some(e.into());
                    }
                    if let Some(f) = b["login_flag"].as_i64() {
                        a.2 = Some(f);
                    }
                }
                _ => return Some(text(json!({ "ok": false, "err": "bad_request" }))),
            }
            let after = view(a);
            text(
                json!({ "ok": true, "slot": slot, "user_id": 0x1000_0000 + slot, "before": before, "after": after }),
            )
        }
        gen::METHOD_PROFILE_NP_STATE
        | gen::METHOD_PROFILE_NP_BACKUP
        | gen::METHOD_PROFILE_NP_RESTORE => {
            // Slot 2 is the foreground user, activated; slot 1 another user; no other slots.
            let mut st = state.lock().unwrap();
            let slot = b["slot"].as_u64().unwrap_or(0);
            if !(1..=2).contains(&slot) {
                return Some(text(json!({ "ok": false, "err": "no_user" })));
            }
            let uid = 0x1000_0000 + slot;
            match method {
                gen::METHOD_PROFILE_NP_STATE => text(json!({
                    "ok": true, "slot": slot, "user_id": uid, "activated": slot == 2,
                    "signed_in": false,
                    "online_id": if slot == 2 { st.online_id.as_str() } else { "" }, "dob": "", "sub_account": 0,
                    "offline_adult": null, "age": null, "login_flag": 6,
                    "files": { "auth_dat": false, "config_dat": true, "account_dat": false, "token_dat": false },
                    "backup": slot == 2 && st.np_backup, "backup_slot": if slot == 2 && st.np_backup { 2 } else { 0 },
                })),
                gen::METHOD_PROFILE_NP_BACKUP if slot != 2 => {
                    text(json!({ "ok": false, "err": "not_foreground" }))
                }
                gen::METHOD_PROFILE_NP_BACKUP => {
                    let created = !st.np_backup;
                    st.np_backup = true;
                    text(
                        json!({ "ok": true, "slot": 2, "user_id": uid, "created": created,
                                 "text": "ps4upload-np-backup 1\nuid 268435458\nslot 1\n" }),
                    )
                }
                _ if slot != 2 || !st.np_backup => text(json!({ "ok": false, "err": "no_backup" })),
                _ => {
                    st.np_backup = false;
                    text(
                        json!({ "ok": true, "slot": 2, "user_id": uid, "written": 9, "failed": 0, "skipped": 0 }),
                    )
                }
            }
        }
        gen::METHOD_HW_FAN_THRESHOLD => {
            let mut st = state.lock().unwrap();
            match (b["op"].as_str(), b["celsius"].as_i64()) {
                (Some("get"), _) => text(json!({ "ok": true, "celsius": st.fan.unwrap_or(79) })),
                (Some("set"), Some(c)) if (60..=79).contains(&c) => {
                    let before = st.fan.unwrap_or(79);
                    st.fan = Some(c);
                    st.fan_sets += 1;
                    text(json!({ "ok": true, "celsius": c, "before": before, "read_back": c }))
                }
                (Some("set"), Some(_)) => {
                    text(json!({ "ok": false, "err": "out_of_range", "min": 60, "max": 79 }))
                }
                _ => text(json!({ "ok": false, "err": "bad_request" })),
            }
        }
        // A save restore checks this first: a game runs when one is set ([`TestNode::set_game`]).
        gen::METHOD_APP_LIFECYCLE => match b["op"].as_str() {
            Some("running") => {
                let runs = state.lock().unwrap().game.is_some();
                text(json!({ "ok": true, "running": runs, "app_id": u32::from(runs) }))
            }
            Some("stop") => text(json!({ "ok": true, "stopped": false })),
            _ => text(json!({ "ok": false, "err": "bad_request" })),
        },
        gen::METHOD_LOG_SYSLOG => ok(b"<118>kernel: one\n<118>kernel: two\n".to_vec()),
        gen::METHOD_LOG_KLOG => err(gen::ERR_BUSY, "klog_busy"),
        gen::METHOD_TIME_GET => {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            // The stand-in's clock is 5 minutes ahead.
            let ahead = state.lock().unwrap().clock_ahead.unwrap_or(300);
            text(json!({ "ok": true, "unix": now as i64 + ahead, "usec": 0, "uptime_s": 42 }))
        }
        gen::METHOD_RP_READINESS => text(
            json!({ "ok": true, "foreground": 268_435_456, "slot": 1, "account_id": "", "slots": [{ "slot": 1, "user_id": 268_435_456 }] }),
        ),
        // The list of devices (`TestNode::with_devices`).
        gen::METHOD_MESH_HELLO..=gen::METHOD_MESH_SETTINGS if state.lock().unwrap().devices => {
            let mut st = state.lock().unwrap();
            match method {
                gen::METHOD_MESH_STATE => text(json!({"ok": true, "rev": 7, "you": "aa",
                    "devices": [{"id": "bb", "name": "Mac", "online": true,
                                 "activity": st.activity.clone().unwrap_or_else(
                                     || json!([{"kind": "Upload", "title": "A"}]))}],
                    "locks": st.installing.iter().map(|by| json!({"name": "install", "by": "bb",
                        "by_name": by, "label": "Installing x.pkg", "until": 5})).collect::<Vec<_>>()})),
                gen::METHOD_MESH_LOCK => match &st.installing {
                    Some(by) if b["op"] == "take" && b["force"] != true => text(json!({"ok": true,
                        "got": false, "same_device": false, "by": "bb", "by_name": by,
                        "label": "Installing x.pkg", "until": 5})),
                    _ => text(json!({"ok": true, "got": b["op"] == "take", "until": 5})),
                },
                gen::METHOD_MESH_DEVICE if b["id"] == "gone" => {
                    text(json!({"ok": false, "err": "not_found"}))
                }
                _ => {
                    st.mesh_calls.push(b.clone());
                    text(
                        json!({"ok": true, "rev": 8, "settings": {"require_approval": true,
                        "prune_days": 90}}),
                    )
                }
            }
        }
        // This one does not restart.
        gen::METHOD_POWER_CONTROL if b["op"] == "reboot" => {
            text(json!({ "ok": false, "err": "refused", "code": "0x80020001" }))
        }
        gen::METHOD_POWER_CONTROL if matches!(b["op"].as_str(), Some("rest" | "tick")) => {
            let op = b["op"].as_str().unwrap_or("").to_string();
            state.lock().unwrap().power_calls.push(op);
            text(json!({ "ok": true }))
        }
        gen::METHOD_INSTALL_CANCEL => match b["task"].as_i64() {
            Some(7) => text(json!({ "ok": true, "task": 7, "unregistered": true })),
            Some(9) => {
                state.lock().unwrap().full_install_gone = true;
                text(json!({ "ok": true, "task": 9, "unregistered": true }))
            }
            Some(_) => text(json!({ "ok": false, "err": "no_task" })),
            None => text(json!({ "ok": false, "err": "bad_request" })),
        },
        gen::METHOD_BACKUP_LIST => {
            let tag = b["tag"].as_str().unwrap_or("");
            let st = state.lock().unwrap();
            let list: Vec<_> = st
                .snapshots
                .iter()
                .filter(|(t, _, _)| tag.is_empty() || t == tag)
                .map(|(t, ts, n)| json!({"tag": t, "timestamp": ts, "files": n, "bytes": n * 10}))
                .collect();
            text(json!({ "snapshots": list }))
        }
        gen::METHOD_BACKUP_DELETE => {
            let mut st = state.lock().unwrap();
            let had = st.snapshots.len();
            st.snapshots.retain(|(t, ts, _)| {
                b["tag"] != t.as_str() || b["timestamp"].as_i64() != Some(*ts)
            });
            text(if st.snapshots.len() < had {
                json!({ "ok": true })
            } else {
                json!({ "ok": false, "err": "not_found" })
            })
        }
        // Minion on the PS4 (`TestNode::with_minion`), as payload/src/minion_conf.c answers.
        gen::METHOD_MINION_TILE if state.lock().unwrap().minion.is_some() => {
            let mut st = state.lock().unwrap();
            let (mut enabled, mut lan, mut lang) = st.minion.clone().unwrap_or_default();
            if let Some(v) = b.get("enabled") {
                let Some(v) = v.as_bool() else {
                    return Some(text(json!({ "ok": false, "err": "bad_request" })));
                };
                enabled = v;
            }
            if let Some(v) = b.get("lan") {
                let Some(v) = v.as_bool() else {
                    return Some(text(json!({ "ok": false, "err": "bad_request" })));
                };
                lan = v;
            }
            if let Some(v) = b.get("lang") {
                match v.as_str() {
                    Some(l) if l.is_empty() || l.len() <= 7 => lang = l.to_string(),
                    _ => return Some(text(json!({ "ok": false, "err": "bad_request" }))),
                }
            }
            st.minion = Some((enabled, lan, lang.clone()));
            text(
                json!({ "ok": true, "supported": true, "enabled": enabled, "lan": lan,
                         "lang": lang, "port": 9133, "running": enabled,
                         "addrs": ["192.168.1.50"] }),
            )
        }
        gen::METHOD_USB_EJECT => match b["mount_point"].as_str() {
            Some("/mnt/usb0") => text(json!({ "ok": true })),
            Some("/mnt/usb1") => text(json!({ "ok": false, "err": "busy" })),
            _ => text(json!({ "ok": false, "err": "not_mounted" })),
        },
        gen::METHOD_FS_VOLUMES if !state.lock().unwrap().drives.is_empty() => {
            let drives = state.lock().unwrap().drives.clone();
            let list: Vec<_> = drives.iter().map(|d| json!({ "path": d })).collect();
            text(json!({ "ok": true, "volumes": list }))
        }
        gen::METHOD_PKG_INSTALL => match b["op"].as_str() {
            Some("start_url") if state.lock().unwrap().link_installs.is_some() => {
                let reply = json!({ "ok": true, "task": 7, "content_id": b["content_id"] });
                if let Some(l) = &mut state.lock().unwrap().link_installs {
                    l.push(b);
                }
                text(reply)
            }
            // As payload/src/install.c says what cannot be installed.
            Some("start" | "check") if b["path"] == "/data/pkg/none.pkg" => {
                text(json!({ "ok": false, "err": "not_a_package", "errno": 2 }))
            }
            Some("start" | "check") if b["path"] == "/data/pkg/text.pkg" => {
                text(json!({ "ok": false, "err": "not_a_package", "errno": 22 }))
            }
            Some("start" | "check") if b["path"] == "/data/pkg/Set_0.pkg" => {
                text(json!({ "ok": false, "err": "part_missing", "part": "Set_1.pkg" }))
            }
            Some("start" | "check") if b["path"] == "/data/pkg/theme.pkg" => {
                text(json!({ "ok": false, "err": "unsupported_type", "type": 27 }))
            }
            // The drive is full: it fails, and once off the list the PS4 does not know it.
            Some("start") if b["path"] == "/data/pkg/full.pkg" => {
                state.lock().unwrap().full_install_gone = false;
                text(
                    json!({ "ok": true, "task": 9, "content_id": "UP0000-CUSA00002_00-0000000000000000",
                                          "title_id": "CUSA00002", "type": "PS4GD", "size": 10, "patch": false }),
                )
            }
            Some("status") if b["task"] == "9" => {
                text(if state.lock().unwrap().full_install_gone {
                    json!({ "ok": false, "err": "refused", "code": "0x80990016" })
                } else {
                    json!({ "ok": true, "task": 9, "transferred": 4, "length": 10, "error": "0x80990036",
                                           "rest_sec": 0, "preparing": 0, "local_copy": 0 })
                })
            }
            Some("start") => text(
                json!({ "ok": true, "task": 7, "content_id": "UP0000-CUSA00001_00-0000000000000000",
                                          "title_id": "CUSA00001", "type": "PS4GD", "size": 10, "patch": false }),
            ),
            // A helper from before `check`.
            Some("check") if b["path"] == "/data/pkg/before.pkg" => {
                text(json!({ "ok": false, "err": "bad_request" }))
            }
            Some("check") => text(json!({ "ok": true })),
            Some("status") => text(
                json!({ "ok": true, "task": 7, "transferred": 10, "length": 10, "error": "0x00000000",
                                           "rest_sec": 0, "preparing": 100, "local_copy": 100 }),
            ),
            // CUSA00009 stands for the game that runs now.
            Some("uninstall") if b["title_id"] == "CUSA00009" => {
                text(json!({ "ok": false, "err": "game_running" }))
            }
            Some("uninstall") => text(json!({ "ok": true, "title_id": b["title_id"] })),
            Some("probe") => {
                text(json!({ "ok": true, "available": true, "why": "", "addon": true }))
            }
            Some("uninstall_addon") if b["title_id"] == "CUSA00009" => {
                text(json!({ "ok": false, "err": "game_running" }))
            }
            Some("uninstall_addon") if b["label"] == "NOTHERE000000000" => {
                text(json!({ "ok": false, "err": "not_installed" }))
            }
            Some("uninstall_addon") => text(json!({ "ok": true, "title_id": b["title_id"],
                "label": b["label"],
                "path": format!("/user/addcont/{}/{}", b["title_id"].as_str().unwrap_or(""), b["label"].as_str().unwrap_or("")) })),
            _ => text(json!({ "ok": false, "err": "bad_request" })),
        },
        _ => return None,
    })
}

/// Holds `fs.list` replies while closed (TestNode::hold_lists), so a test can look at a walk
/// that is certainly still running. The node's methods run on blocking threads (ava1's server
/// calls them in `spawn_blocking`), so a held list blocks only its own thread.
#[derive(Default)]
struct ListGate {
    held: Mutex<bool>,
    opened: Condvar,
}

impl ListGate {
    fn set(&self, held: bool) {
        *self.held.lock().unwrap_or_else(|e| e.into_inner()) = held;
        if !held {
            self.opened.notify_all();
        }
    }

    fn wait(&self) {
        let mut held = self.held.lock().unwrap_or_else(|e| e.into_inner());
        while *held {
            held = self.opened.wait(held).unwrap_or_else(|e| e.into_inner());
        }
    }
}

/// `fs.list` replies are held until this is dropped (TestNode::hold_lists).
pub struct ListHold(Arc<ListGate>);

impl Drop for ListHold {
    fn drop(&mut self) {
        self.0.set(false);
    }
}

pub struct TestNode {
    pub client: Arc<Client>,
    pub port: u16,
    pub shutdowns: Arc<AtomicU64>,
    /// The node's server context (pairing window, codes).
    pub ctx: Arc<ServerCtx>,
    key: [u8; 32],
    state: Arc<Mutex<NodeState>>,
    lists: Arc<ListGate>,
    root: PathBuf,
    scratch: PathBuf,
    _server: tokio::task::JoinHandle<()>,
}

fn ok(body: Vec<u8>) -> RpcReply {
    RpcReply {
        status: gen::STATUS_OK,
        body,
    }
}

fn err(code: u16, text: &str) -> RpcReply {
    RpcReply {
        status: code,
        body: text.as_bytes().to_vec(),
    }
}

/// A fresh scratch folder under the system temp folder, removed when the node is dropped, and again
/// when the test process ends: an engine still writing its data folder in it can make it anew.
fn scratch() -> PathBuf {
    static N: AtomicU64 = AtomicU64::new(0);
    let p = test_tmp::temp_path(format!(
        "ps4upload-test-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).expect("scratch folder");
    p
}

/// The local path of console path `p` (absolute, no `..`), or None.
fn local(root: &Path, p: &str) -> Option<PathBuf> {
    if !p.starts_with('/') || p.split('/').any(|c| c == "..") {
        return None;
    }
    Some(root.join(p.trim_start_matches('/')))
}

/// The helper's key folders (payload/src/path_policy.c): the trust store, the sign-in backup and
/// PS4Upload Play's folder.
const KEY_FOLDERS: [&str; 3] = [
    "/data/ps4upload/ava",
    "/data/ps4upload/np-backup",
    "/data/ps4upload-play",
];

fn protected(p: &str) -> bool {
    KEY_FOLDERS.iter().any(|k| {
        p.strip_prefix(k)
            .is_some_and(|r| r.is_empty() || r.starts_with('/'))
    })
}

/// The two key folders a delete may take as a whole (never a name inside).
fn whole_delete_ok(p: &str) -> bool {
    p == KEY_FOLDERS[1] || p == KEY_FOLDERS[2]
}

fn drive(p: &str) -> &'static str {
    if p.starts_with("/mnt/usb0/") {
        "usb0"
    } else {
        "internal"
    }
}

fn io_err(prefix: &str, e: &std::io::Error) -> RpcReply {
    err(
        gen::ERR_IO,
        &format!("{prefix}_errno_{}", e.raw_os_error().unwrap_or(5)),
    )
}

fn kind_of(m: &std::fs::Metadata) -> u8 {
    if m.is_dir() {
        gen::ENTRY_DIR
    } else if m.is_file() {
        gen::ENTRY_FILE
    } else if m.file_type().is_symlink() {
        gen::ENTRY_LINK
    } else {
        gen::ENTRY_OTHER
    }
}

fn mtime(m: &std::fs::Metadata) -> u64 {
    m.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// The `"path"` of a `job.run` DELETE's JSON args.
fn delete_path(args: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(args).ok()?;
    let at = text.find("\"path\"")? + 6;
    let rest = text[at..].trim_start().strip_prefix(':')?.trim_start();
    let rest = rest.strip_prefix('"')?;
    Some(rest[..rest.find('"')?].to_string())
}

fn handle(
    method: u16,
    body: &[u8],
    root: &Path,
    state: &Mutex<NodeState>,
    shutdowns: &AtomicU64,
) -> RpcReply {
    if let Some(r) = handle_text(method, body, state) {
        return r;
    }
    if let Some(r) = handle_files(method, body, root, state) {
        return r;
    }
    match method {
        gen::METHOD_NODE_STATUS => {
            let mut caps = serde_json::json!({"platform": "ps4", "fw": "9.00", "data": 1});
            if let Some(busy) = &state.lock().unwrap().busy {
                caps["busy"] = busy.clone();
            }
            ok(gen::NodeStatus {
                version: NODE_VERSION.into(),
                ps5_kernel: "9.00".into(),
                instance_id: 42,
                ucred_elevated: 1,
                caps: Some(caps.to_string()),
                ..Default::default()
            }
            .to_bytes()
            .unwrap())
        }
        gen::METHOD_NODE_SHUTDOWN => {
            shutdowns.fetch_add(1, Ordering::SeqCst);
            ok(Vec::new())
        }
        gen::METHOD_FS_STAT => {
            let Ok(p) = gen::FsPath::decode(body) else {
                return err(gen::ERR_PROTOCOL, "bad body");
            };
            let Some(l) = local(root, &p.path).filter(|_| !protected(&p.path)) else {
                return err(gen::ERR_PATH, "fs_stat_path_denied");
            };
            if state.lock().unwrap().damaged.contains(&p.path) {
                return err(gen::ERR_IO, "fs_stat_errno_5");
            }
            match std::fs::metadata(&l) {
                Ok(m) => ok(gen::FsStat {
                    kind: kind_of(&m),
                    size: if m.is_file() { m.len() } else { 0 },
                    mtime: mtime(&m),
                    mode: 0o777,
                    ..Default::default()
                }
                .to_bytes()
                .unwrap()),
                Err(e) => io_err("fs_stat_failed", &e),
            }
        }
        gen::METHOD_FS_LIST => {
            let Ok(q) = gen::FsList::decode(body) else {
                return err(gen::ERR_PROTOCOL, "bad body");
            };
            let Some(l) = local(root, &q.path).filter(|_| !protected(&q.path)) else {
                return err(gen::ERR_PATH, "fs_list_dir_path_denied");
            };
            let damaged = state.lock().unwrap().damaged.clone();
            if damaged.contains(&q.path) {
                return err(gen::ERR_IO, "fs_list_dir_opendir_errno_5");
            }
            let rd = match std::fs::read_dir(&l) {
                Ok(rd) => rd,
                Err(e) => return io_err("fs_list_dir_opendir", &e),
            };
            let mut all: Vec<_> = rd.filter_map(|e| e.ok()).collect();
            all.sort_by_key(|e| e.file_name());
            let limit = if q.limit == 0 { 256 } else { q.limit as usize };
            let skip = q.offset as usize;
            let entries: Vec<_> = all
                .iter()
                .skip(skip)
                .take(limit)
                .map(|e| {
                    let at = format!("{}/{}", q.path, e.file_name().to_string_lossy());
                    let m = e.metadata().ok().filter(|_| !damaged.contains(&at));
                    gen::FsEntry {
                        name: e.file_name().to_string_lossy().into_owned(),
                        kind: m.as_ref().map(kind_of).unwrap_or(gen::ENTRY_UNKNOWN),
                        size: m.as_ref().filter(|m| m.is_file()).map_or(0, |m| m.len()),
                        mtime: m.as_ref().map(mtime),
                        mode: None,
                    }
                })
                .collect();
            ok(gen::FsListResult {
                total_scanned: (skip + entries.len()) as u32,
                more: u8::from(skip + entries.len() < all.len()),
                entries,
            }
            .to_bytes()
            .unwrap())
        }
        gen::METHOD_FS_MKDIR => {
            let Ok(q) = gen::FsMkdir::decode(body) else {
                return err(gen::ERR_PROTOCOL, "bad body");
            };
            let Some(l) = local(root, &q.path).filter(|_| !protected(&q.path)) else {
                return err(gen::ERR_PATH, "fs_mkdir_path_not_allowed");
            };
            match std::fs::create_dir_all(&l) {
                Ok(()) => ok(Vec::new()),
                Err(e) => io_err("fs_mkdir_failed", &e),
            }
        }
        gen::METHOD_FS_RENAME => {
            let Ok(q) = gen::FsRename::decode(body) else {
                return err(gen::ERR_PROTOCOL, "bad body");
            };
            let (Some(from), Some(to)) = (local(root, &q.from), local(root, &q.to)) else {
                return err(gen::ERR_PATH, "fs_move_path_not_allowed");
            };
            if protected(&q.from) || protected(&q.to) {
                return err(gen::ERR_PATH, "fs_move_path_not_allowed");
            }
            if drive(&q.from) != drive(&q.to) {
                return err(gen::ERR_CROSS_DEVICE, "fs_move_cross_mount");
            }
            if to.symlink_metadata().is_ok() && q.overwrite == 0 {
                return err(gen::ERR_EXISTS, "fs_move_exists");
            }
            match std::fs::rename(&from, &to) {
                Ok(()) => ok(Vec::new()),
                Err(e) => io_err("fs_move_failed", &e),
            }
        }
        gen::METHOD_FS_READ => {
            let Ok(q) = gen::FsRead::decode(body) else {
                return err(gen::ERR_PROTOCOL, "bad body");
            };
            let Some(l) = local(root, &q.path).filter(|_| !protected(&q.path)) else {
                return err(gen::ERR_PATH, "fs_read_path_not_allowed");
            };
            if state.lock().unwrap().damaged.contains(&q.path) {
                return err(gen::ERR_IO, "fs_read_stat_failed_errno_5");
            }
            let all = match std::fs::read(&l) {
                Ok(b) => b,
                Err(e) => return io_err("fs_read_stat_failed", &e),
            };
            let start = (q.offset as usize).min(all.len());
            let end = (start + q.len.min(gen::FS_READ_MAX) as usize).min(all.len());
            ok(gen::FsReadResult {
                data: all[start..end].to_vec(),
                eof: u8::from(end == all.len()),
            }
            .to_bytes()
            .unwrap())
        }
        gen::METHOD_FS_FREESPACE => ok(gen::FsFreeSpace {
            usable: state.lock().unwrap().usable.unwrap_or(900 << 20),
            free: 1000 << 20,
            total: 4000 << 20,
            reserve: 100 << 20,
            dev: 1,
        }
        .to_bytes()
        .unwrap()),
        gen::METHOD_JOB_RUN => {
            let Ok(r) = gen::JobRun::decode(body) else {
                return err(gen::ERR_PROTOCOL, "bad body");
            };
            {
                let st = state.lock().unwrap();
                if st.job_room.is_some_and(|room| st.jobs.len() >= room) {
                    return err(gen::ERR_BUSY, "the job table is full");
                }
            }
            if r.op == gen::JOB_OP_ARCHIVE_EXTRACT {
                return extract_job(&r, root, state);
            }
            if r.op == gen::JOB_OP_BACKUP_SNAPSHOT || r.op == gen::JOB_OP_BACKUP_RESTORE {
                return snapshot_job(&r, root, state);
            }
            if r.op != gen::JOB_OP_DELETE {
                return err(gen::ERR_UNKNOWN_METHOD, "unsupported");
            }
            let Some(path) = delete_path(&r.args) else {
                return err(gen::ERR_PROTOCOL, "fs_delete_missing_path");
            };
            let mut job = FakeJob {
                id: r.job_id,
                state: 1,
                files: 0,
                cause: None,
                result: None,
                copy: false,
            };
            match local(root, &path)
                .filter(|_| (!protected(&path) || whole_delete_ok(&path)) && path != "/data")
            {
                None => {
                    job.state = 2;
                    job.cause = Some("fs_delete_path_not_allowed".into());
                }
                Some(_) if path.ends_with(SLOW_DELETE) => job.state = 0,
                Some(l) => {
                    let gone = if l.is_dir() {
                        std::fs::remove_dir_all(&l)
                    } else {
                        std::fs::remove_file(&l)
                    };
                    match gone {
                        Ok(()) => job.files = 1,
                        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                        Err(e) => {
                            job.state = 2;
                            job.cause = Some(format!("fs_delete_partial: {e}"));
                        }
                    }
                }
            }
            let reply = gen::Status {
                job_id: job.id,
                state: Some(job.state),
                ..Default::default()
            };
            state.lock().unwrap().jobs.push(job);
            ok(reply.to_bytes().unwrap())
        }
        gen::METHOD_JOB_LIST => {
            let jobs = state
                .lock()
                .unwrap()
                .jobs
                .iter()
                .map(|j| gen::JobEntry {
                    job_id: j.id,
                    kind: 4,
                    state: j.state,
                    files_done: j.files,
                    files_total: j.files,
                    bytes_done: 0,
                    bytes_total: 0,
                })
                .collect();
            ok(gen::JobListResult { jobs }.to_bytes().unwrap())
        }
        gen::METHOD_JOB_STATUS | gen::METHOD_JOB_CANCEL => {
            let Ok(r) = gen::JobRef::decode(body) else {
                return err(gen::ERR_PROTOCOL, "bad body");
            };
            let mut st = state.lock().unwrap();
            let Some(j) = st.jobs.iter_mut().find(|j| j.id == r.job_id) else {
                return err(gen::ERR_UNKNOWN_JOB, "unknown job");
            };
            if method == gen::METHOD_JOB_CANCEL {
                if j.copy {
                    // One that is over stays as it is.
                    st.jobs.retain(|j| j.id != r.job_id || j.state != 0);
                } else if j.state == 0 {
                    j.state = 2;
                    j.cause = Some("cancelled".into());
                }
                return ok(Vec::new());
            }
            let status = gen::Status {
                job_id: j.id,
                files_done: j.files,
                files_total: j.files,
                state: Some(j.state),
                current: j.cause.clone(),
                code: (j.state == 2).then_some(gen::ERR_IO),
                result: j.result.clone(),
                ..Default::default()
            };
            if st.job_room.is_some() && status.state != Some(0) {
                st.jobs.retain(|j| j.id != r.job_id);
            }
            ok(status.to_bytes().unwrap())
        }
        _ => err(gen::ERR_UNKNOWN_METHOD, "unknown method"),
    }
}

/// `FolderHost` with the PS4's absolute job roots: `/data/x` is `<console>/data/x`.
struct ConsoleHost(FolderHost);

impl JobHost for ConsoleHost {
    fn accept(&self, link: JobLink, mut first: Frame, peer: [u8; 32]) {
        if first.ty == gen::JobOpen::TYPE {
            if let Ok(mut open) = first.decode::<gen::JobOpen>() {
                if protected(&open.root) {
                    open.root = "../refused".into(); // FolderHost answers ERR_PATH
                } else {
                    open.root = open.root.trim_start_matches('/').to_string();
                }
                if let Ok(b) = open.to_bytes() {
                    first.body = b;
                }
            }
        }
        self.0.accept(link, first, peer)
    }
}

impl TestNode {
    /// Starts the node on 127.0.0.1:0 and a client for it.
    pub async fn start() -> TestNode {
        Self::start_trusting(None).await
    }

    /// A second PS4, and a client both trust: it meets this node as [`TestNode::console`] and the
    /// second as `localhost`.
    pub async fn start_second(&self) -> (TestNode, Arc<Client>) {
        let b = Self::start_trusting(Some(self.client.public_key())).await;
        let both = Client::open(&self.scratch.join("ava")).expect("client identity");
        both.trust(b.key, NODE_NAME).expect("trust the node");
        let both = both.with_port(self.port).with_port_for("localhost", b.port);
        (b, Arc::new(both))
    }

    async fn start_trusting(other: Option<[u8; 32]>) -> TestNode {
        let scratch = scratch();
        let root = scratch.join("console");
        std::fs::create_dir_all(root.join("data")).expect("console folder");
        let client = Client::open(&scratch.join("ava")).expect("client identity");
        let node_id = Identity::generate().expect("node identity");
        let mut node_peers = PeerStore::in_memory();
        node_peers
            .add(client.public_key(), "test engine")
            .expect("trust the engine");
        if let Some(key) = other {
            node_peers.add(key, "test engine").expect("trust it too");
        }
        let key = node_id.public();
        client
            .trust(node_id.public(), NODE_NAME)
            .expect("trust the node");
        let shutdowns = Arc::new(AtomicU64::new(0));
        let state: Arc<Mutex<NodeState>> = Arc::default();
        let lists: Arc<ListGate> = Arc::default();
        let rpc: RpcHandler = {
            let (root, state, shutdowns) = (root.clone(), state.clone(), shutdowns.clone());
            let lists = lists.clone();
            Box::new(move |m, b| {
                if m == gen::METHOD_FS_LIST {
                    lists.wait();
                }
                if let Some((left, code)) = state.lock().unwrap().refused.get_mut(&m) {
                    if *left > 0 {
                        *left -= 1;
                        return err(*code, "stand_in_refused");
                    }
                }
                handle(m, b, &root, &state, &shutdowns)
            })
        };
        let host = Arc::new(ConsoleHost(FolderHost {
            root: root.clone(),
            jobs_dir: scratch.join("node-jobs"),
        }));
        let ctx = Arc::new(
            ServerCtx::new(node_id, NODE_NAME, node_peers, rpc)
                .with_mgmt()
                .with_jobs(host),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind 127.0.0.1");
        let port = listener.local_addr().unwrap().port();
        let server = tokio::spawn(server::serve(listener, ctx.clone()));
        TestNode {
            client: Arc::new(client.with_port(port)),
            key,
            port,
            shutdowns,
            ctx,
            state,
            lists,
            root,
            scratch,
            _server: server,
        }
    }

    /// A client in its own folder that the node does not trust yet (for pairing).
    pub fn stranger(&self, name: &str) -> Client {
        Client::open(&self.scratch.join(name))
            .expect("client identity")
            .with_port(self.port)
    }

    /// The port the node listens on.
    pub fn port(&self) -> u16 {
        self.port
    }

    /// The node's client again, but through `port` (a link a test can cut).
    pub fn client_through(&self, port: u16) -> Client {
        let c = Client::open(&self.scratch.join("ava")).expect("client identity");
        c.trust(self.key, NODE_NAME).expect("trust the node");
        c.with_port(port)
    }

    /// Holds every `fs.list` reply until the returned guard is dropped (a folder walk then stays
    /// running for certain, with no timing). Drop it before waiting for the walk to end.
    pub fn hold_lists(&self) -> ListHold {
        self.lists.set(true);
        ListHold(self.lists.clone())
    }

    /// From now on it keeps a list of devices (a helper from before 0.0.9 does not); `installing`
    /// names the one that holds the install lock.
    pub fn with_devices(&self, installing: Option<&str>) {
        let mut st = self.state.lock().unwrap();
        st.devices = true;
        st.installing = installing.map(String::from);
    }

    /// Its clock against this computer's, in seconds.
    pub fn set_clock_ahead(&self, secs: i64) {
        self.state.lock().unwrap().clock_ahead = Some(secs);
    }

    /// From now on it keeps at most `room` jobs, as the helper does.
    pub fn set_job_room(&self, room: usize) {
        self.state.lock().unwrap().job_room = Some(room);
    }

    /// What the other device in the list does from now on ([`TestNode::with_devices`] is needed too).
    pub fn set_activity(&self, items: serde_json::Value) {
        self.state.lock().unwrap().activity = Some(items);
    }

    /// The `power.control` ops it took (`rest`, `tick`), in order.
    pub fn power_calls(&self) -> Vec<String> {
        self.state.lock().unwrap().power_calls.clone()
    }

    /// From now on it serves Minion on the PS4 (a helper from before does not): on, only for the
    /// PS4's own browser, as a new helper starts.
    pub fn with_minion(&self) {
        self.state.lock().unwrap().minion = Some((true, false, String::new()));
    }

    /// Minion's switches on the stand-in: (enabled, lan, lang).
    pub fn minion(&self) -> Option<(bool, bool, String)> {
        self.state.lock().unwrap().minion.clone()
    }

    /// The jobs that are over are listed no more, as some time after their end.
    pub fn forget_jobs(&self) {
        self.state.lock().unwrap().jobs.retain(|j| j.state == 0);
    }

    /// The next `times` calls of `method` are refused with `code`.
    pub fn refuse(&self, method: u16, times: usize, code: u16) {
        let mut st = self.state.lock().unwrap();
        st.refused.insert(method, (times, code));
    }

    /// What `node.status` says runs there, from now on.
    /// A job that runs on it (a copy, a delete) until [`Self::end_job`].
    pub fn start_job(&self) -> [u8; 16] {
        let mut st = self.state.lock().unwrap();
        let id = [0xA0 + st.jobs.len() as u8; 16];
        st.jobs.push(FakeJob {
            id,
            state: 0,
            files: 1,
            cause: None,
            result: None,
            copy: false,
        });
        id
    }

    pub fn end_job(&self, id: [u8; 16]) {
        for j in &mut self.state.lock().unwrap().jobs {
            if j.id == id {
                j.state = 1;
            }
        }
    }

    /// What is at `path` can't be read any more, as on a failing drive: it is still in its folder's
    /// list, and the PS4 can't say what it is.
    pub fn damage(&self, path: &str) {
        self.state.lock().unwrap().damaged.insert(path.to_string());
    }

    pub fn set_busy(&self, busy: serde_json::Value) {
        self.state.lock().unwrap().busy = Some(busy);
    }

    /// The game in front from now on; None: no game runs.
    pub fn set_game(&self, title: Option<&str>) {
        self.state.lock().unwrap().game = title.map(String::from);
    }

    pub fn set_online_id(&self, id: &str) {
        self.state.lock().unwrap().online_id = id.to_string();
    }

    /// From now on its installer takes packages by link.
    pub fn take_link_installs(&self) {
        self.state.lock().unwrap().link_installs = Some(Vec::new());
    }

    /// The packages its installer was given by link: the `start_url` bodies.
    pub fn link_installs(&self) -> Vec<serde_json::Value> {
        let st = self.state.lock().unwrap();
        st.link_installs.clone().unwrap_or_default()
    }

    /// The drives it has from now on, like `/mnt/usb0`.
    pub fn set_drives(&self, drives: &[&str]) {
        self.state.lock().unwrap().drives = drives.iter().map(|d| d.to_string()).collect();
    }

    /// The room on its drives from now on.
    pub fn set_usable(&self, bytes: u64) {
        self.state.lock().unwrap().usable = Some(bytes);
    }

    pub fn set_rp_auto_pair(&self, can: bool) {
        self.state.lock().unwrap().rp_auto_pair = can;
    }

    pub fn rp_calls(&self) -> Vec<serde_json::Value> {
        self.state.lock().unwrap().rp_calls.clone()
    }

    /// The cheats it was asked to switch, and what it answers from now on.
    pub fn cheat_calls(&self) -> Vec<serde_json::Value> {
        self.state.lock().unwrap().cheat_calls.clone()
    }

    pub fn refuse_cheats(&self, why: Option<&str>) {
        self.state.lock().unwrap().cheat_refusal = why.map(String::from);
    }

    pub fn mesh_calls(&self) -> Vec<serde_json::Value> {
        self.state.lock().unwrap().mesh_calls.clone()
    }

    /// How many fan threshold sets the stand-in took.
    pub fn fan_sets(&self) -> u64 {
        self.state.lock().unwrap().fan_sets
    }

    /// The console address to give the client.
    pub fn console(&self) -> String {
        "127.0.0.1".to_string()
    }

    /// The scratch folder (removed on drop).
    pub fn scratch(&self) -> &Path {
        &self.scratch
    }

    /// Where console path `p` is on this computer.
    pub fn local_path(&self, p: &str) -> PathBuf {
        local(&self.root, p).expect("an absolute console path")
    }

    /// Writes a local file in the scratch folder.
    pub fn local_file(&self, name: &str, body: &[u8]) -> PathBuf {
        let p = self.scratch.join(name);
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d).expect("a local folder");
        }
        std::fs::write(&p, body).expect("write a local file");
        p
    }

    /// A file on the node.
    pub fn file(&self, path: &str) -> Option<Vec<u8>> {
        std::fs::read(self.local_path(path)).ok()
    }

    /// Puts a file on the node (and its folders).
    pub fn put(&self, path: &str, body: Vec<u8>) {
        let p = self.local_path(path);
        std::fs::create_dir_all(p.parent().unwrap()).expect("console folders");
        std::fs::write(p, body).expect("write a console file");
    }
}

impl Drop for TestNode {
    fn drop(&mut self) {
        // A held list would keep its blocking thread, and the test's runtime, from finishing.
        self.lists.set(false);
        self._server.abort();
        let _ = std::fs::remove_dir_all(&self.scratch);
    }
}
