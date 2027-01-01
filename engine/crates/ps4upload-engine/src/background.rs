//! What this engine is working on now, for a phone app that has to keep running for it: the phone
//! shell (client/src-tauri/src/bg_activity.rs) links the engine in and asks every second. Not a
//! route: a client has `GET /api/jobs`.

use serde_json::Value;

use crate::{queue, AppState};

/// One piece of work that runs now.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Job {
    pub id: String,
    /// `upload`, `install` or `job` (anything else).
    pub kind: &'static str,
    /// What it is about, for a person ("" when there is no name).
    pub label: String,
    pub done: u64,
    /// 0 when it is not known.
    pub total: u64,
}

/// Everything running now. Work that only waits (a queue whose PS4 is off) is not here: it would
/// keep a phone awake for nothing.
pub fn jobs(st: &AppState) -> Vec<Job> {
    let mut out: Vec<Job> = crate::jobs::local_rows(st, None)
        .iter()
        .filter_map(job_of_row)
        .collect();
    // The queue's uploads are transfers, above; its installs are nowhere else.
    out.extend(st.queue.items().iter().filter_map(job_of_item));
    if st.schedules.any_running() {
        out.push(Job {
            id: "schedule".into(),
            kind: "job",
            ..Job::default()
        });
    }
    if let Some(name) = crate::join::self_play::playing() {
        out.push(Job {
            id: "self-play".into(),
            kind: "job",
            label: name,
            ..Job::default()
        });
    }
    // Friends play in a room held here: a phone put to sleep would freeze their game.
    if crate::join::together_open() {
        out.push(Job {
            id: "room".into(),
            kind: "job",
            ..Job::default()
        });
    }
    for (id, label) in st.payload_waits.working() {
        out.push(Job {
            id,
            kind: "job",
            label,
            ..Job::default()
        });
    }
    for (id, label, done, total) in st.archive_links.working() {
        out.push(Job {
            id: format!("links:{id}"),
            kind: "job",
            label,
            done,
            total,
        });
    }
    for b in st.fpkg.list() {
        let v = b.status();
        if v["state"] == "running" {
            out.push(Job {
                id: format!("build:{}", v["id"].as_str().unwrap_or_default()),
                kind: "job",
                label: v["title"].as_str().unwrap_or_default().to_string(),
                done: v["done"].as_u64().unwrap_or(0),
                total: v["total"].as_u64().unwrap_or(0),
            });
        }
    }
    out
}

/// A row of `GET /api/jobs` that runs now.
fn job_of_row(row: &Value) -> Option<Job> {
    if row["state"] != "running" {
        return None;
    }
    // Below: most of the time one only waits.
    if row["source"] == "payload" {
        return None;
    }
    let transfer = row["source"] == "transfer";
    let detail = &row["detail"];
    // A copy from another PS4 is a transfer too, but not an upload from this device.
    let upload = transfer && detail["from_addr"].is_null();
    Some(Job {
        id: row["id"].as_str().unwrap_or_default().to_string(),
        kind: if upload { "upload" } else { "job" },
        label: if transfer {
            file_name(detail["src"].as_str().unwrap_or_default())
        } else {
            String::new()
        },
        // A folder walk counts files, not bytes.
        done: if transfer || row["source"] == "share" {
            row["done"].as_u64().unwrap_or(0)
        } else {
            0
        },
        total: if transfer || row["source"] == "share" {
            row["total"].as_u64().unwrap_or(0)
        } else {
            0
        },
    })
}

fn job_of_item(i: &queue::Item) -> Option<Job> {
    if i.status != queue::Status::Running || i.kind != queue::Kind::Install {
        return None;
    }
    let n = |key: &str| {
        i.progress
            .as_ref()
            .and_then(|p| p[key].as_u64())
            .unwrap_or(0)
    };
    Some(Job {
        id: format!("queue:{}", i.id),
        kind: "install",
        label: i.label.clone(),
        done: n("transferred"),
        total: n("length"),
    })
}

fn file_name(path: &str) -> String {
    path.trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or_default()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_running_upload_counts_and_one_that_waits_or_ended_does_not() {
        let row = |state: &str| {
            json!({"id": "transfer:t1", "source": "transfer", "kind": "upload", "state": state,
                   "done": 5, "total": 10, "detail": {"src": "/games/My Game/", "from_addr": null}})
        };
        assert_eq!(
            job_of_row(&row("running")),
            Some(Job {
                id: "transfer:t1".into(),
                kind: "upload",
                label: "My Game".into(),
                done: 5,
                total: 10
            })
        );
        for s in ["queued", "paused", "done", "failed", "cancelled"] {
            assert_eq!(job_of_row(&row(s)), None, "{s}");
        }
    }

    #[test]
    fn a_copy_between_ps4s_and_a_folder_walk_are_jobs() {
        let copy = json!({"id": "transfer:t2", "source": "transfer", "state": "running", "done": 1,
                          "total": 2, "detail": {"src": "/data/x.pkg", "from_addr": "192.168.1.9"}});
        assert_eq!(job_of_row(&copy).unwrap().kind, "job");
        let scan = json!({"id": "scan:1", "source": "scan", "state": "running", "done": 900, "total": null});
        let j = job_of_row(&scan).unwrap();
        assert_eq!(
            (j.kind, j.done, j.total, j.label.as_str()),
            ("job", 0, 0, "")
        );
    }

    #[test]
    fn a_windows_or_unix_path_gives_its_last_part() {
        assert_eq!(file_name("C:\\games\\a.pkg"), "a.pkg");
        assert_eq!(file_name("/games/folder/"), "folder");
        assert_eq!(file_name("x"), "x");
    }
}
