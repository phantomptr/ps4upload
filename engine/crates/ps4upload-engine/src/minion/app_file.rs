//! The address of these pages on the PS4: a one-line file, `/data/ps4upload-minion/url.txt`,
//! written through the helper. The PS4Upload Minion app (apps/minion) opens it when the helper's
//! own Minion (port 9133) does not answer, and the helper's pages link to it for what only this
//! computer has.
//!
//! * Minion turned on, or its PS4 or address changed: the address is written on that PS4 (and the
//!   file goes from a PS4 Minion no longer names).
//! * Minion turned off: the file goes, so the app says to turn Minion on instead of opening a
//!   page that is not there.
//! * The PS4 may be off or without the helper when that happens: the last result is kept
//!   ([`AppFile`], `app_file` in `GET /api/settings/minion`), and a failed or missing write is
//!   tried again when the settings are read (at most every [`RETRY`]) and when the engine starts.
//!
//! The folder is the app's own, outside the helper's protected ones (payload/src/path_policy.c
//! lets the helper write anywhere under /data but its own folders). Nothing here touches the
//! PS4's app database: the app is installed like any package.

use std::time::{Duration, Instant};

use ps4upload_ava1::{gen, Client};
use serde_json::{json, Value};

/// The app's folder on the PS4.
pub const DIR: &str = "/data/ps4upload-minion";
/// The address file: the address and a newline.
pub const FILE: &str = "/data/ps4upload-minion/url.txt";
/// The least time between two tries of a write that failed.
pub const RETRY: Duration = Duration::from_secs(30);

/// One change on a PS4.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Step {
    Write { console: String, url: String },
    Remove { console: String },
}

/// What to change after Minion went from `before` (the PS4 it was on for, None when off) to
/// `after` (the PS4 it is on for and its address, None when off or the address is not known).
pub(crate) fn plan(before: Option<&str>, after: Option<(&str, &str)>) -> Vec<Step> {
    let mut steps = Vec::new();
    if let Some(b) = before.map(str::trim).filter(|b| !b.is_empty()) {
        if after.map(|(c, _)| c.trim()) != Some(b) {
            steps.push(Step::Remove {
                console: b.to_string(),
            });
        }
    }
    if let Some((c, u)) = after {
        steps.push(Step::Write {
            console: c.trim().to_string(),
            url: u.trim().to_string(),
        });
    }
    steps
}

/// Writes `url` as the app's address on `console`.
pub(crate) async fn write(c: &Client, console: &str, url: &str) -> Result<(), String> {
    // The folder first: fs.write makes no folders. One that is there already is fine; a real
    // failure shows in the write.
    let _ = c.fs_mkdir(console, DIR).await;
    c.fs_write(console, FILE, format!("{url}\n").as_bytes(), false)
        .await
        .map_err(|e| e.to_string())
}

/// Removes the app's address from `console` (a delete job on the PS4; a file that is not there
/// is no error).
pub(crate) async fn remove(c: &Client, console: &str) -> Result<(), String> {
    let args = json!({ "path": FILE }).to_string();
    c.job_run(console, gen::JOB_OP_DELETE, args.as_bytes())
        .await
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// The last thing done with the file, as the app shows it.
#[derive(Debug, Default, Clone)]
pub(crate) struct AppFile {
    /// What is wanted now: `(console, url)`, None when Minion is off.
    pub want: Option<(String, String)>,
    /// `pending`, `written`, `removed` or `failed`; "" before anything was tried.
    pub state: &'static str,
    /// What went wrong (the helper's words).
    pub error: String,
    /// When it was last tried.
    pub tried: Option<Instant>,
}

impl AppFile {
    pub fn json(&self) -> Value {
        if self.state.is_empty() {
            return Value::Null;
        }
        let mut v = json!({ "state": self.state, "path": FILE });
        if !self.error.is_empty() {
            v["error"] = self.error.clone().into();
        }
        v
    }

    /// Whether the wanted address should be written (again) now.
    pub fn due(&self, want: &Option<(String, String)>, now: Instant) -> bool {
        if want.is_none() {
            return false;
        }
        if &self.want != want {
            return true;
        }
        match self.state {
            "written" | "pending" => false,
            _ => self.tried.is_none_or(|t| now.duration_since(t) >= RETRY),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use ps4upload_ava1::test_node::TestNode;

    use super::*;
    use crate::minion::{Minion, MinionSettings};

    fn w(c: &str, u: &str) -> Step {
        Step::Write {
            console: c.into(),
            url: u.into(),
        }
    }

    fn r(c: &str) -> Step {
        Step::Remove { console: c.into() }
    }

    const URL: &str = "http://192.168.1.10:19310/minion";

    #[test]
    fn the_plan_follows_the_switch() {
        // On: written. Off: removed. Another PS4: removed there, written on the new one.
        assert_eq!(
            plan(None, Some(("10.0.0.5", URL))),
            vec![w("10.0.0.5", URL)]
        );
        assert_eq!(plan(Some("10.0.0.5"), None), vec![r("10.0.0.5")]);
        assert_eq!(
            plan(Some("10.0.0.5"), Some(("10.0.0.6", URL))),
            vec![r("10.0.0.5"), w("10.0.0.6", URL)]
        );
        // The same PS4: written again, nothing removed.
        assert_eq!(
            plan(Some(" 10.0.0.5 "), Some(("10.0.0.5", URL))),
            vec![w("10.0.0.5", URL)]
        );
        assert!(plan(None, None).is_empty());
        assert!(plan(Some(""), None).is_empty());
    }

    #[test]
    fn a_write_is_due_once_and_again_after_a_failure() {
        let now = Instant::now();
        let want = Some(("10.0.0.5".to_string(), URL.to_string()));
        let mut f = AppFile::default();
        assert!(!f.due(&None, now), "off: nothing to write");
        assert!(f.due(&want, now), "never written");
        f.want = want.clone();
        f.state = "written";
        f.tried = Some(now);
        assert!(!f.due(&want, now + RETRY * 3), "written: not again");
        let moved = Some((
            "10.0.0.5".to_string(),
            "http://192.168.1.11:19310/minion".to_string(),
        ));
        assert!(f.due(&moved, now), "a new address is written at once");
        f.state = "failed";
        assert!(
            !f.due(&want, now + Duration::from_secs(5)),
            "not again at once"
        );
        assert!(f.due(&want, now + RETRY), "tried again after a while");
        f.state = "pending";
        assert!(!f.due(&want, now + RETRY * 3), "one write at a time");
        assert_eq!(AppFile::default().json(), Value::Null);
        f.state = "failed";
        f.error = "unreachable".into();
        assert_eq!(f.json()["error"], "unreachable");
        assert_eq!(f.json()["path"], FILE);
    }

    #[tokio::test]
    async fn the_address_is_written_and_removed_through_the_helper() {
        let node = TestNode::start().await;
        let ps4 = node.console();
        write(&node.client, &ps4, URL).await.unwrap();
        assert_eq!(node.file(FILE), Some(format!("{URL}\n").into_bytes()));
        // A new address replaces the old one.
        write(&node.client, &ps4, "http://10.0.0.2:19313/minion")
            .await
            .unwrap();
        assert_eq!(
            node.file(FILE),
            Some(b"http://10.0.0.2:19313/minion\n".to_vec())
        );
        remove(&node.client, &ps4).await.unwrap();
        assert_eq!(node.file(FILE), None);
        // Nothing there: no error.
        remove(&node.client, &ps4).await.unwrap();
    }

    async fn settled(m: &Minion) -> Value {
        for _ in 0..500 {
            let v = m.app_file_json();
            if v["state"] != "pending" {
                return v;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("the address file never settled");
    }

    #[tokio::test]
    async fn minion_on_writes_the_file_and_off_removes_it() {
        let node = TestNode::start().await;
        let ps4 = node.console();
        let m = Arc::new(Minion::load(None));
        m.attach_client(Some(node.client.clone()));
        // A self-hosted engine on every address: the address is this computer's toward the PS4.
        m.set_main_addr("0.0.0.0:19310".parse().unwrap());
        m.set(MinionSettings {
            enabled: true,
            console: ps4.clone(),
            ..Default::default()
        })
        .unwrap();
        m.sync_app_file(None);
        let v = settled(&m).await;
        assert_eq!(v["state"], "written", "{v}");
        let url = m.url().unwrap();
        assert_eq!(node.file(FILE), Some(format!("{url}\n").into_bytes()));
        // Read again: written already, nothing more happens.
        m.sync_app_file(None);
        assert_eq!(m.app_file_json()["state"], "written");
        // Off: the file goes.
        m.set(MinionSettings::default()).unwrap();
        m.sync_app_file(Some(ps4.clone()));
        let v = settled(&m).await;
        assert_eq!(v["state"], "removed", "{v}");
        assert_eq!(node.file(FILE), None);
    }

    #[tokio::test]
    async fn a_ps4_that_does_not_answer_is_a_failed_write() {
        let node = TestNode::start().await;
        // A port nothing listens on.
        let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = free.local_addr().unwrap().port();
        drop(free);
        let m = Arc::new(Minion::load(None));
        m.attach_client(Some(Arc::new(node.client_through(port))));
        m.set_main_addr("0.0.0.0:19310".parse().unwrap());
        m.set(MinionSettings {
            enabled: true,
            console: node.console(),
            ..Default::default()
        })
        .unwrap();
        m.sync_app_file(None);
        let v = settled(&m).await;
        assert_eq!(v["state"], "failed", "{v}");
        assert!(v["error"].as_str().is_some_and(|e| !e.is_empty()), "{v}");
    }
}
