//! Deleting one copy that is on a saved server (`remote://<id>/<path>`): a package file in a
//! watched folder there, for good (a server has no trash), and only while nothing reads it or
//! waits to. [`Why::code`] says why one stayed; the app words it.

use std::path::Path;

use crate::sources::{path, pool, RemoteError};
use crate::AppState;

/// Why a copy stayed, with the words behind it (English, for the log).
#[derive(Debug, Clone, PartialEq)]
pub struct Stayed {
    pub code: &'static str,
    pub why: String,
}

fn stayed(code: &'static str, why: impl Into<String>) -> Stayed {
    Stayed {
        code,
        why: why.into(),
    }
}

/// What a server's refusal comes to: `read_only`, `gone`, `offline` or `other`.
pub(super) fn refusal(e: &RemoteError) -> Stayed {
    let text = e.to_string();
    let t = text.to_ascii_lowercase();
    let denied = [
        "permission denied",
        "access denied",
        "access_denied",
        "not permitted",
        "not allowed",
        "write protect",
        "write_protect",
        "forbidden",
        "read-only",
        "read only",
        "http 401",
        "http 403",
        "http 405",
        "http 501",
    ]
    .iter()
    .any(|w| t.contains(w));
    let code = match e {
        RemoteError::NotFound(_) => "gone",
        RemoteError::Unsupported(_) => "read_only",
        RemoteError::Cloud {
            code: "read_only", ..
        } => "read_only",
        // Its sign-in is over, or its limit is reached: neither is about this file.
        RemoteError::Cloud { .. } => "other",
        _ if denied => "read_only",
        RemoteError::Unreachable(_) => "offline",
        _ => "other",
    };
    stayed(code, text)
}

/// `file` is inside one of the watched folders on the same server.
pub(super) fn watched(file: &path::RemotePath, folders: &[String]) -> bool {
    folders.iter().filter_map(|f| path::parse(f).ok()).any(|d| {
        let root = d.path.trim_end_matches('/');
        d.connection_id == file.connection_id
            && file
                .path
                .strip_prefix(root)
                .is_some_and(|rest| rest.starts_with('/') && rest.len() > 1)
    })
}

/// What jobs read now, or wait to: what the PS4 installs from, what is being sent, checked or made
/// into a package, and what is in the queue. Taken once for a list of copies.
pub(crate) struct InUse {
    st: AppState,
    served: Vec<String>,
    builds: Vec<String>,
    queued: Vec<String>,
    /// What they send: a copy can be in a folder on its way.
    folders: Vec<String>,
}

impl InUse {
    pub(crate) fn now(st: &AppState) -> InUse {
        let items = st.queue.items();
        let queued = || items.iter().filter(|i| i.status.active());
        InUse {
            st: st.clone(),
            served: st.pkg_host.sources_in_use(crate::pkg_rename::IN_USE_FOR),
            builds: st
                .fpkg
                .list()
                .iter()
                .map(|b| b.status())
                .filter(|v| v["state"] == "running")
                .flat_map(|v| ["source", "update"].map(|k| v[k].as_str().map(str::to_string)))
                .flatten()
                .collect(),
            folders: queued()
                .filter_map(|i| i.request["src"].as_str().map(str::to_string))
                .collect(),
            queued: queued().map(|i| i.request.to_string()).collect(),
        }
    }

    pub(crate) fn has(&self, listed: &str) -> bool {
        // The path itself, or one inside it (a whole game folder), in a queue item's request.
        let quoted = serde_json::Value::from(listed).to_string();
        let open = quoted.trim_end_matches('"');
        let names = [quoted.clone(), format!("{open}/"), format!("{open}\\\\")];
        self.served
            .iter()
            .any(|s| Path::new(s) == Path::new(listed))
            || super::check::running_on(listed)
            || self.st.transfers.reads(listed)
            || self.builds.iter().any(|s| Path::new(s).starts_with(listed))
            || self
                .folders
                .iter()
                .any(|s| Path::new(listed).starts_with(s))
            || self
                .queued
                .iter()
                .any(|r| names.iter().any(|n| r.contains(n)))
    }
}

/// [`InUse`] for one copy.
pub(super) fn in_use(st: &AppState, listed: &str) -> bool {
    InUse::now(st).has(listed)
}

/// Deletes the copy `listed` and says how big it was.
pub async fn remove(st: &AppState, listed: &str, folders: &[String]) -> Result<u64, Stayed> {
    let p = path::parse(listed).map_err(|e| stayed("other", e.to_string()))?;
    if !p.path.to_ascii_lowercase().ends_with(".pkg") {
        return Err(stayed("other", "it is not a package file"));
    }
    if !watched(&p, folders) {
        return Err(stayed("other", "it is not inside a watched folder"));
    }
    if in_use(st, listed) {
        return Err(stayed("in_use", "a job uses it, or waits to"));
    }
    let r = pool::global().map_err(|e| refusal(&e))?;
    let (store, id) = (&r.store, p.connection_id.as_str());
    let entry = r
        .pool
        .with_fs(store, id, |fs| {
            let at = p.path.clone();
            async move { fs.stat(&at).await }
        })
        .await
        .map_err(|e| refusal(&e))?;
    if entry.is_dir {
        return Err(stayed("other", "it is not a file"));
    }
    let asked = r
        .pool
        .with_fs(store, id, |fs| {
            let at = p.path.clone();
            async move { fs.remove_file(&at).await }
        })
        .await;
    let Err(e) = asked else {
        return Ok(entry.size);
    };
    // "Not found" is how some servers refuse (FTP has one answer for both), and how a delete
    // asked twice ends when the connection dropped before the first answer: looked at again.
    if matches!(e, RemoteError::NotFound(_)) {
        let again = r
            .pool
            .with_fs(store, id, |fs| {
                let at = p.path.clone();
                async move { fs.stat(&at).await }
            })
            .await;
        return match again {
            Err(RemoteError::NotFound(_)) => Ok(entry.size),
            Err(e) => Err(refusal(&e)),
            Ok(_) => Err(stayed("read_only", e.to_string())),
        };
    }
    Err(match e {
        // It let the file be looked at a moment ago: it is the delete it refuses.
        RemoteError::Auth(_) => stayed("read_only", e.to_string()),
        e => refusal(&e),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_is_told_from_a_server_that_is_off() {
        let io = |s: &str| refusal(&RemoteError::Io(s.into())).code;
        assert_eq!(
            io("SMB permission denied: STATUS_ACCESS_DENIED"),
            "read_only"
        );
        assert_eq!(io("nas: DELETE /x.pkg returned HTTP 403"), "read_only");
        assert_eq!(io("the disk broke"), "other");
        assert_eq!(
            refusal(&RemoteError::Unsupported("no deleting here".into())).code,
            "read_only"
        );
        assert_eq!(
            refusal(&RemoteError::Unreachable("nas".into())).code,
            "offline"
        );
    }

    #[test]
    fn a_cloud_drive_is_read_only_and_its_sign_in_is_another_matter() {
        use crate::sources::cloud::{read_only, Service};
        assert_eq!(refusal(&read_only(Service::Google)).code, "read_only");
        let over = RemoteError::Cloud {
            code: "signed_out",
            text: "not allowed any more".into(),
        };
        assert_eq!(refusal(&over).code, "other");
    }

    #[test]
    fn only_a_file_in_a_watched_folder_of_the_same_server() {
        let ok = |f: &str, dir: &str| watched(&path::parse(f).unwrap(), &[dir.to_string()]);
        assert!(ok("remote://nas-1/games/a/x.pkg", "remote://nas-1/games"));
        assert!(ok("remote://nas-1/x.pkg", "remote://nas-1/"));
        assert!(!ok("remote://nas-1/games2/x.pkg", "remote://nas-1/games"));
        assert!(!ok("remote://nas-2/games/x.pkg", "remote://nas-1/games"));
        assert!(!ok("remote://nas-1/games/x.pkg", "/games"));
    }
}
