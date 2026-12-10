//! Background walks of a PS4 folder (disk usage, the cleanup scan): each has an id the app polls
//! for its progress and, at the end, its result. One walk per console at a time: a second start
//! for the same kind and folder joins the running one (another tab, a retried request); anything
//! else is refused with 409 `busy` and the running walk's `id`. A walk nobody has asked about
//! for [`UNWATCHED`] stops (a closed browser tab never cancels), and a finished one is kept for
//! [`KEEP_FINISHED`].

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::json;

use crate::walk::Progress;

pub const UNWATCHED: Duration = Duration::from_secs(60);
const KEEP_FINISHED: Duration = Duration::from_secs(10 * 60);

/// How a walk ended: its result (the name it goes under in the status, and its JSON text), and
/// why it stopped early, if it did.
pub struct Done {
    pub key: &'static str,
    pub json: String,
    pub partial: Option<&'static str>,
}

struct Finished {
    result: Result<Done, String>,
    took: Duration,
    at: Instant,
}

pub struct Scan {
    pub id: String,
    pub kind: &'static str,
    pub addr: String,
    pub path: String,
    started: Instant,
    pub progress: Progress,
    cancel: AtomicBool,
    last_seen: Mutex<Instant>,
    finished: Mutex<Option<Finished>>,
}

impl Scan {
    /// Told to stop, or nobody asked about it for a while.
    pub fn should_stop(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
            || self
                .last_seen
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .elapsed()
                >= UNWATCHED
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    fn running(&self) -> bool {
        self.finished
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_none()
    }

    pub fn finish(&self, result: Result<Done, String>) {
        *self.finished.lock().unwrap_or_else(|e| e.into_inner()) = Some(Finished {
            result,
            took: self.started.elapsed(),
            at: Instant::now(),
        });
    }

    /// `{id, kind, addr, path, state, dirs_scanned, files, bytes, skipped, error?}` without the
    /// result, and without counting as someone asking about it (the event feed's watcher).
    pub fn summary(&self) -> serde_json::Value {
        let p = &self.progress;
        let fin = self.finished.lock().unwrap_or_else(|e| e.into_inner());
        let (state, error) = match &*fin {
            None => ("running", None),
            Some(f) => match &f.result {
                Err(e) => ("failed", Some(e.clone())),
                Ok(done) if done.partial == Some("cancelled") => ("cancelled", None),
                Ok(_) => ("done", None),
            },
        };
        json!({
            "id": self.id,
            "kind": self.kind,
            "addr": self.addr,
            "path": self.path,
            "state": state,
            "dirs_scanned": p.dirs.load(Ordering::Relaxed),
            "files": p.files.load(Ordering::Relaxed),
            "bytes": p.bytes.load(Ordering::Relaxed),
            "skipped": p.skipped.load(Ordering::Relaxed),
            "error": error,
        })
    }

    /// `{id, kind, path, state: running|done|cancelled|failed, dirs_scanned, files, bytes,
    /// skipped, elapsed_ms, partial?, error?}` and, once done, the result under its name.
    pub fn status(&self) -> Response {
        *self.last_seen.lock().unwrap_or_else(|e| e.into_inner()) = Instant::now();
        let p = &self.progress;
        let mut v = json!({
            "id": self.id,
            "kind": self.kind,
            "path": self.path,
            "dirs_scanned": p.dirs.load(Ordering::Relaxed),
            "files": p.files.load(Ordering::Relaxed),
            "bytes": p.bytes.load(Ordering::Relaxed),
            "skipped": p.skipped.load(Ordering::Relaxed),
        });
        let mut result = None;
        let (state, elapsed) = match &*self.finished.lock().unwrap_or_else(|e| e.into_inner()) {
            None => ("running", self.started.elapsed()),
            Some(f) => match &f.result {
                Err(e) => {
                    v["error"] = e.clone().into();
                    ("failed", f.took)
                }
                Ok(done) => {
                    if let Some(p) = done.partial {
                        v["partial"] = p.into();
                    }
                    result = Some((done.key, done.json.clone()));
                    let state = if done.partial == Some("cancelled") {
                        "cancelled"
                    } else {
                        "done"
                    };
                    (state, f.took)
                }
            },
        };
        v["state"] = state.into();
        v["elapsed_ms"] = (elapsed.as_millis() as u64).into();
        let mut body = v.to_string();
        if let Some((key, text)) = result {
            // `v` is an object: its closing brace makes way for the result, put in as it is.
            body.pop();
            body.push_str(&format!(",\"{key}\":{text}}}"));
        }
        ([(header::CONTENT_TYPE, "application/json")], body).into_response()
    }
}

/// The walks this engine knows of.
#[derive(Default)]
pub struct Scans {
    by_id: Mutex<HashMap<String, Arc<Scan>>>,
    seq: AtomicU64,
}

impl Scans {
    fn prune(map: &mut HashMap<String, Arc<Scan>>) {
        map.retain(|_, s| {
            s.finished
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .as_ref()
                .is_none_or(|f| f.at.elapsed() < KEEP_FINISHED)
        });
    }

    /// A new walk of `path` on `addr`, or the answer to give instead: the running walk's status
    /// when it is the same, 409 `busy` when another walk runs on that console.
    pub fn start(
        &self,
        kind: &'static str,
        addr: &str,
        path: &str,
    ) -> Result<Arc<Scan>, Box<Response>> {
        let mut map = self.by_id.lock().unwrap_or_else(|e| e.into_inner());
        Self::prune(&mut map);
        if let Some(running) = map
            .values()
            .find(|s| s.addr == addr && s.running() && !s.should_stop())
        {
            if running.kind == kind && running.path == path {
                return Err(Box::new(running.status()));
            }
            return Err(Box::new(
                (
                    StatusCode::CONFLICT,
                    Json(json!({
                        "error": format!(
                            "this PS4 is already being scanned ({}, {}): wait for it or cancel it",
                            running.kind, running.path
                        ),
                        "reason": "busy",
                        "id": running.id,
                        "kind": running.kind,
                        "path": running.path,
                    })),
                )
                    .into_response(),
            ));
        }
        let n = self.seq.fetch_add(1, Ordering::Relaxed);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0);
        let scan = Arc::new(Scan {
            id: format!("{nanos:016x}{n:04x}"),
            kind,
            addr: addr.to_string(),
            path: path.to_string(),
            started: Instant::now(),
            progress: Progress::default(),
            cancel: AtomicBool::new(false),
            last_seen: Mutex::new(Instant::now()),
            finished: Mutex::new(None),
        });
        map.insert(scan.id.clone(), scan.clone());
        Ok(scan)
    }

    /// Every walk still kept.
    pub fn all(&self) -> Vec<Arc<Scan>> {
        let mut map = self.by_id.lock().unwrap_or_else(|e| e.into_inner());
        Self::prune(&mut map);
        map.values().cloned().collect()
    }

    /// The walk `id` of this kind.
    pub fn find(&self, kind: &str, id: &str) -> Option<Arc<Scan>> {
        let mut map = self.by_id.lock().unwrap_or_else(|e| e.into_inner());
        Self::prune(&mut map);
        map.get(id).filter(|s| s.kind == kind).cloned()
    }
}

/// No walk by that id: it ended a while ago, the engine restarted, or it never was.
pub fn unknown() -> Response {
    crate::api_err(
        StatusCode::NOT_FOUND,
        "not_found",
        "no such scan: it ended a while ago, or the engine was restarted",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_walk_per_console() {
        let scans = Scans::default();
        let a = scans.start("disk_usage", "1.2.3.4", "/data").unwrap();
        // The same walk again: joined.
        let Err(joined) = scans.start("disk_usage", "1.2.3.4", "/data") else {
            panic!("a second start joins");
        };
        assert_eq!(joined.status(), StatusCode::OK);
        // Another on the same console: busy.
        let Err(busy) = scans.start("cleanup", "1.2.3.4", "/data") else {
            panic!("another walk is busy");
        };
        assert_eq!(busy.status(), StatusCode::CONFLICT);
        // Another console: fine.
        assert!(scans.start("disk_usage", "5.6.7.8", "/data").is_ok());
        assert!(scans.find("disk_usage", &a.id).is_some());
        assert!(scans.find("cleanup", &a.id).is_none());
        // Once it ends, the console is free.
        a.finish(Ok(Done {
            key: "tree",
            json: "{}".into(),
            partial: None,
        }));
        assert!(scans.start("cleanup", "1.2.3.4", "/data").is_ok());
        // A cancelled walk no longer holds the console either.
        let c = scans.start("disk_usage", "9.9.9.9", "/user").unwrap();
        c.cancel();
        assert!(c.should_stop());
        assert!(scans.start("disk_usage", "9.9.9.9", "/data").is_ok());
    }
}
