//! Minion's install queue: packages picked on the PS4 install one after another through Stream
//! & install (`POST /api/ps4/install/stream`), each followed with `GET /api/ps4/install/status`
//! until the PS4 has all of it, whether a page is open or not. A package still waiting can be
//! taken off; once the PS4 has started an install it finishes it on its own (the API has no way
//! to stop it). Kept in memory: an engine restart empties it.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use axum::http::Method;
use serde::Serialize;
use serde_json::{json, Value};

use super::html::enc;
use super::{call_json, Minion};

/// Finished rows kept for the pages.
const KEEP_FINISHED: usize = 30;
/// Status calls that may fail in a row before an install counts as lost (as the app's).
const MAX_POLL_FAILURES: u32 = 15;
/// The PS4's codes for "this is already installed" (as the app's).
const ALREADY: &[&str] = &["0x80990088", "0x80990015"];

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Item {
    pub id: u64,
    pub console: String,
    /// What installs: `remote://`, a link, or a .pkg on this computer.
    pub src: String,
    /// The name shown.
    pub name: String,
    /// "waiting", "starting", "installing", "done", "already", "failed", "cancelled".
    pub state: &'static str,
    pub transferred: u64,
    pub length: u64,
    pub error: String,
}

impl Item {
    pub fn finished(&self) -> bool {
        matches!(self.state, "done" | "already" | "failed" | "cancelled")
    }
}

#[derive(Default)]
pub struct Queue {
    items: Mutex<Vec<Item>>,
    next: Mutex<u64>,
    running: AtomicBool,
    wake: tokio::sync::Notify,
}

impl Queue {
    pub fn list(&self) -> Vec<Item> {
        self.items.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn add(&self, console: &str, src: &str, name: &str) -> u64 {
        let id = {
            let mut n = self.next.lock().unwrap_or_else(|e| e.into_inner());
            *n += 1;
            *n
        };
        self.items
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(Item {
                id,
                console: console.to_string(),
                src: src.to_string(),
                name: name.to_string(),
                state: "waiting",
                transferred: 0,
                length: 0,
                error: String::new(),
            });
        self.wake.notify_one();
        id
    }

    /// Takes a waiting package off (true), or does nothing to one already started (false).
    pub fn cancel(&self, id: u64) -> bool {
        let mut items = self.items.lock().unwrap_or_else(|e| e.into_inner());
        match items.iter_mut().find(|i| i.id == id) {
            Some(i) if i.state == "waiting" => {
                i.state = "cancelled";
                true
            }
            _ => false,
        }
    }

    /// Drops the finished rows.
    pub fn clear_finished(&self) {
        self.items
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|i| !i.finished());
    }

    pub(crate) fn update(&self, id: u64, f: impl FnOnce(&mut Item)) {
        let mut items = self.items.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(i) = items.iter_mut().find(|i| i.id == id) {
            f(i);
        }
        // Keep the newest finished rows only.
        let finished = items.iter().filter(|i| i.finished()).count();
        if finished > KEEP_FINISHED {
            let mut drop = finished - KEEP_FINISHED;
            items.retain(|i| {
                if drop > 0 && i.finished() {
                    drop -= 1;
                    false
                } else {
                    true
                }
            });
        }
    }

    fn take_next(&self) -> Option<Item> {
        let mut items = self.items.lock().unwrap_or_else(|e| e.into_inner());
        let i = items.iter_mut().find(|i| i.state == "waiting")?;
        i.state = "starting";
        Some(i.clone())
    }
}

fn num(v: &Value) -> u64 {
    match v {
        Value::Number(n) => n.as_u64().unwrap_or(0),
        Value::String(s) => s.trim().parse().unwrap_or(0),
        _ => 0,
    }
}

fn text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

/// A status error code that means nothing went wrong.
fn ok_code(code: &str) -> bool {
    let c = code
        .trim()
        .trim_start_matches("0x")
        .trim_start_matches("0X");
    c.bytes().all(|b| b == b'0')
}

fn already(code: &str) -> bool {
    let c = code.trim().to_ascii_lowercase();
    ALREADY
        .iter()
        .any(|a| *a == c || a.trim_start_matches("0x") == c)
}

/// Starts the runner once; it waits for packages for as long as the engine runs.
pub fn ensure_runner(m: &Arc<Minion>) {
    if m.queue.running.swap(true, Ordering::SeqCst) {
        return;
    }
    let m = m.clone();
    tokio::spawn(async move {
        loop {
            match m.queue.take_next() {
                Some(item) => run_one(&m, item).await,
                None => m.queue.wake.notified().await,
            }
        }
    });
}

async fn run_one(m: &Minion, item: Item) {
    let Some(api) = m.api() else {
        m.queue.update(item.id, |i| {
            i.state = "failed";
            i.error = "the engine is not ready".into();
        });
        return;
    };
    ps4upload_core::clog!(Info, "minion", "install {} on {}", item.name, item.console);
    let started = call_json(
        &api,
        Method::POST,
        "/api/ps4/install/stream",
        Some(&json!({ "addr": item.console, "src": item.src })),
    )
    .await;
    let task = match started {
        Ok(v) => text(&v["task"]),
        Err(f) => {
            m.queue.update(item.id, |i| {
                if already(&f.code) {
                    i.state = "already";
                } else {
                    i.state = "failed";
                    i.error = f.message.clone();
                }
            });
            return;
        }
    };
    m.queue.update(item.id, |i| i.state = "installing");
    let mut failures = 0;
    loop {
        tokio::time::sleep(m.poll).await;
        let uri = format!(
            "/api/ps4/install/status?addr={}&task={}",
            enc(&item.console),
            enc(&task)
        );
        match call_json(&api, Method::GET, &uri, None).await {
            Ok(v) => {
                failures = 0;
                let (done, total) = (num(&v["transferred"]), num(&v["length"]));
                let code = text(&v["error"]);
                if !code.is_empty() && !ok_code(&code) {
                    m.queue.update(item.id, |i| {
                        i.state = if already(&code) { "already" } else { "failed" };
                        i.error = code.clone();
                    });
                    return;
                }
                let finished = total > 0 && done >= total;
                m.queue.update(item.id, |i| {
                    i.transferred = done;
                    i.length = total;
                    if finished {
                        i.state = "done";
                    }
                });
                if finished {
                    return;
                }
            }
            Err(f) => {
                failures += 1;
                if failures >= MAX_POLL_FAILURES {
                    m.queue.update(item.id, |i| {
                        i.state = "failed";
                        i.error = f.message.clone();
                    });
                    return;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes() {
        assert!(ok_code("0x00000000"));
        assert!(ok_code(""));
        assert!(!ok_code("0x80990088"));
        assert!(already("0x80990088"));
        assert!(already("80990015"));
        assert!(!already("0x80990001"));
        assert_eq!(num(&json!("42")), 42);
        assert_eq!(num(&json!(7)), 7);
    }

    #[test]
    fn waiting_rows_can_be_taken_off_started_ones_cannot() {
        let q = Queue::default();
        let a = q.add("192.168.1.9", "remote://1/a.pkg", "a.pkg");
        let b = q.add("192.168.1.9", "remote://1/b.pkg", "b.pkg");
        assert_eq!(q.take_next().unwrap().id, a);
        assert!(!q.cancel(a));
        assert!(q.cancel(b));
        assert!(q.take_next().is_none());
        q.update(a, |i| i.state = "done");
        q.clear_finished();
        assert!(q.list().is_empty());
    }
}
