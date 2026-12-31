//! Remove PS4Upload from a PS4, as the sibling app's "Remove from this console": what the helper
//! keeps there goes, then the helper stops.
//!
//! `POST /api/ps4/remove-helper {addr, keep_np_backup?}` → `{ok, removed:[paths], kept:[paths],
//! failed:[{path, why}]}`. Everything in `/data/ps4upload` is deleted one entry at a time (logs,
//! the speed-test file, temporary packages and avatars, and the old start log beside it), except:
//!
//! - `ava`, the helper's pairing keys: the helper never deletes its own trust store (path_policy);
//!   it is a few small files. The PS4's Tailscale keys, in there too, are the exception: it is
//!   signed out first (not while it is reached through Tailscale itself). Delete `/data/ps4upload` over FTP to remove it too.
//! - `np-backup`, the PlayStation Network sign-in backup, unless `keep_np_backup` is false: it is
//!   the only copy of what offline sign-in changed.
//! - `backups`, the snapshots made in Files: the person's own files. Delete them there.
//!
//! Nothing outside `/data/ps4upload` is touched: never GoldHEN's folders, games, saves or other
//! payloads. The helper is stopped at the end; send it again from Connection to use PS4Upload on
//! this PS4. Not tried on a PS4 yet.

use std::time::{Duration, Instant};

use axum::extract::State;
use axum::response::{IntoResponse, Response};
use axum::Json;
use ps4upload_ava1::gen;
use serde::Deserialize;
use serde_json::json;

use crate::{ava1_err, missing_addr, need_addr, no_client, AppState};

pub const ROOT: &str = "/data/ps4upload";
/// The helper's start and stop log.
const START_LOG: &str = "/data/ps4upload/startup.log";
/// The start log the helper writes beside its folder when it cannot make it.
pub const FALLBACK_LOG: &str = "/data/ps4upload_startup.log";
/// The trust store: never deleted (the helper refuses it).
pub const KEYS: &str = "ava";
pub const NP_BACKUP: &str = "np-backup";
/// Files' snapshots (payload/src/backup.c): the person's own copies, never removed with the app.
pub const SNAPSHOTS: &str = "backups";
/// How long one delete job may take.
const JOB_WAIT: Duration = Duration::from_secs(120);

#[derive(Deserialize)]
pub struct Body {
    #[serde(alias = "host", alias = "console")]
    addr: Option<String>,
    keep_np_backup: Option<bool>,
}

/// Which entries of the helper's folder go, and which stay.
pub fn plan(names: &[String], keep_np_backup: bool) -> (Vec<String>, Vec<String>) {
    let mut gone = Vec::new();
    let mut kept = Vec::new();
    for n in names {
        let keep = n == KEYS || n == SNAPSHOTS || (keep_np_backup && n == NP_BACKUP);
        let path = format!("{ROOT}/{n}");
        if keep {
            kept.push(path);
        } else if !n.is_empty() && n != "." && n != ".." && !n.contains('/') {
            gone.push(path);
        }
    }
    (gone, kept)
}

/// Looks at a delete job in a row the PS4 may miss before the delete counts as failed.
const MISSES: u32 = 5;

/// Runs one delete job on the PS4 and waits for it; the failure in words.
pub(crate) async fn delete(
    c: &ps4upload_ava1::Client,
    addr: &str,
    path: &str,
) -> Result<(), String> {
    let args = json!({ "path": path }).to_string();
    let id = c
        .job_run(addr, gen::JOB_OP_DELETE, args.as_bytes())
        .await
        .map_err(|e| e.to_string())?;
    let until = Instant::now() + JOB_WAIT;
    let mut missed = 0;
    loop {
        match c.job_status(addr, id).await {
            Ok(s) => {
                missed = 0;
                match s.state {
                    Some(1) => return Ok(()),
                    Some(2) => return Err(s.current.unwrap_or_else(|| "the PS4 refused".into())),
                    _ => {}
                }
            }
            // A finished job may be gone from the list already, and so is one of a helper that
            // started again: the path says which.
            Err(ava1::Ava1Error::Refused { code, .. }) if code == gen::ERR_UNKNOWN_JOB => {
                return match c.fs_stat(addr, path).await {
                    Err(e) if crate::is_missing(&e) => Ok(()),
                    Ok(_) => Err("the PS4 lost track of the delete, and it is still there".into()),
                    Err(e) => Err(e.to_string()),
                };
            }
            // No answer says nothing about the delete.
            Err(e) => {
                missed += 1;
                if missed >= MISSES {
                    return Err(e.to_string());
                }
            }
        }
        if Instant::now() > until {
            return Err("still running after two minutes".into());
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
}

/// `POST /api/ps4/remove-helper`
pub async fn remove(State(st): State<AppState>, Json(b): Json<Body>) -> Response {
    let Some(addr) = need_addr(b.addr) else {
        return missing_addr();
    };
    let Some(c) = st.client.clone() else {
        return no_client();
    };
    let names: Vec<String> = match crate::saves::list_dir(&c, &addr, ROOT).await {
        Ok(v) => v.into_iter().map(|(n, _, _)| n).collect(),
        Err(e) => return ava1_err(&e),
    };
    let (gone, kept) = plan(&names, b.keep_np_backup.unwrap_or(true));
    let mut removed = Vec::new();
    let mut failed = Vec::new();
    for p in gone
        .iter()
        .map(String::as_str)
        .chain(std::iter::once(FALLBACK_LOG))
    {
        match delete(&c, &addr, p).await {
            Ok(()) => removed.push(p.to_string()),
            // The old start log is usually not there.
            Err(_) if p == FALLBACK_LOG => {}
            Err(why) => failed.push(json!({ "path": p, "why": why })),
        }
    }
    // nexHEN would start it again at the next boot: its line in payloads.ini and its copy go too
    // (other payloads stay as they are).
    match crate::nexhen::forget_helper(&c, &addr).await {
        Ok(Some(what)) => removed.extend(what),
        Ok(None) => {}
        Err(why) => failed.push(json!({ "path": crate::nexhen::PAYLOADS_INI, "why": why })),
    }
    // The one-file helper in GoldHEN's folder would start it again the same way.
    let one_file = crate::one_file::on_ps4();
    if c.fs_stat(&addr, &one_file).await.is_ok() {
        match delete(&c, &addr, &one_file).await {
            Ok(()) => removed.push(one_file),
            Err(why) => failed.push(json!({ "path": one_file, "why": why })),
        }
    }
    // The PS4 leaves the owner's Tailscale and forgets its keys there (they are in `ava`).
    crate::tailnet_api::sign_out(&c, &addr).await;
    // Last: the helper stops. What was done above may have been noted in a new start log: that goes
    // too, and a helper that stops makes no other (start_trace.h).
    let _ = delete(&c, &addr, START_LOG).await;
    let stopped = c.node_shutdown(&addr).await.is_ok();
    ps4upload_core::clog!(
        Info,
        "payload",
        "removed PS4Upload from {addr}: {} removed, {} kept, {} failed, helper stopped: {stopped}",
        removed.len(),
        kept.len(),
        failed.len()
    );
    Json(json!({
        "ok": failed.is_empty(),
        "removed": removed,
        "kept": kept,
        "failed": failed,
        "helper_stopped": stopped,
    }))
    .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An answer that does not come says nothing about a delete, and a job the PS4 lost track of
    /// is done only when the path is gone.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_delete_nobody_can_follow_is_not_called_done() {
        use ps4upload_ava1::test_node::TestNode;
        let node = TestNode::start().await;
        let c = &node.client;
        let addr = node.console();
        node.put("/data/a.bin", vec![1]);
        node.put("/user/app/CUSA00001/app.pkg", vec![1]);
        node.refuse(gen::METHOD_JOB_STATUS, 1, gen::ERR_BUSY);
        delete(c, &addr, "/data/a.bin").await.unwrap();
        assert!(node.file("/data/a.bin").is_none());
        // The PS4 refuses this one, and says so only when it is asked again.
        let kept = "/data/ps4upload/ava";
        node.put("/data/ps4upload/ava/peers", vec![1]);
        node.refuse(gen::METHOD_JOB_STATUS, 1, gen::ERR_BUSY);
        assert!(delete(c, &addr, kept).await.is_err());
        node.refuse(gen::METHOD_JOB_STATUS, 99, gen::ERR_BUSY);
        node.put("/data/b.bin", vec![1]);
        assert!(delete(c, &addr, "/data/b.bin").await.is_err());
        node.refuse(gen::METHOD_JOB_STATUS, 1, gen::ERR_UNKNOWN_JOB);
        node.put("/data/c.bin", vec![1]);
        delete(c, &addr, "/data/c.bin").await.unwrap();
    }

    #[test]
    fn the_keys_always_stay_and_the_sign_in_backup_unless_asked() {
        // Snapshots are the person's own files.
        assert_eq!(
            plan(&["backups".to_string()], false),
            (vec![], vec!["/data/ps4upload/backups".to_string()])
        );
        let names: Vec<String> = ["ava", "np-backup", "startup.log", "speedtest", ".."]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let (gone, kept) = plan(&names, true);
        assert_eq!(
            gone,
            vec!["/data/ps4upload/startup.log", "/data/ps4upload/speedtest"]
        );
        assert_eq!(
            kept,
            vec!["/data/ps4upload/ava", "/data/ps4upload/np-backup"]
        );
        let (gone, kept) = plan(&names, false);
        assert!(gone.contains(&"/data/ps4upload/np-backup".to_string()));
        assert_eq!(kept, vec!["/data/ps4upload/ava"]);
        // Everything it would delete is something the helper allows.
        for p in plan(&names, false).0 {
            assert!(
                crate::path_policy::may_delete(&p) || crate::path_policy::whole_delete_ok(&p),
                "{p}"
            );
        }
    }
}
