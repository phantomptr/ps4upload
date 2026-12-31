//! What takes space on a PS4 (`disk_usage_start`, `disk_usage_status`, `disk_usage_cancel`), and
//! leftovers to remove (`cleanup_scan`, `cleanup_scan_status`, `cleanup_cancel`,
//! `cleanup_apply`).

use serde_json::{json, Value};

use super::route::{route, text};
use super::{console, object, Kind, ToolDef};

fn scan_id() -> Value {
    text("The walk's id, from disk_usage_start.")
}

fn cleanup_id() -> Value {
    text("The scan's id, from cleanup_scan.")
}

pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "disk_usage_start",
            title: "Size the folders of a PS4 folder",
            description: "Starts walking a PS4 folder (/user for the PS4's storage, /data, \
                          /mnt/usb0, ...) to add up the size of every folder below it, in the \
                          background. Answers with its `id`: follow it with disk_usage_status. \
                          One walk per PS4: another running answers `busy` with its id. The PS4 \
                          is only read.",
            kind: Kind::Read,
            schema: object(
                json!({
                    "console": console(),
                    "path": text("The PS4 folder to size, like /user or /mnt/usb0."),
                }),
                &["console", "path"],
            ),
            run: route!(
                method: "POST",
                path: "/api/ps4/disk-usage",
                done: "Walk started: disk_usage_status follows it."
            ),
        },
        ToolDef {
            name: "disk_usage_status",
            title: "How a disk usage walk stands",
            description: "Progress of a disk usage walk (folders and files read, bytes so far) \
                          and, once `state` is done or cancelled, `tree`: every folder with its \
                          total size, its largest sub-folders and files, largest first. Call \
                          again while `state` is running.",
            kind: Kind::Read,
            schema: object(json!({ "id": scan_id() }), &["id"]),
            run: route!(path: "/api/ps4/disk-usage/{id}", done: "The walk's status."),
        },
        ToolDef {
            name: "disk_usage_cancel",
            title: "Stop a disk usage walk",
            description: "Stops a disk usage walk; what it read so far comes back as a partial \
                          `tree`.",
            kind: Kind::Write { idempotent: true },
            schema: object(json!({ "id": scan_id() }), &["id"]),
            run: route!(
                method: "POST",
                path: "/api/ps4/disk-usage/{id}/cancel",
                done: "Asked the walk to stop."
            ),
        },
        ToolDef {
            name: "cleanup_scan",
            title: "Look for leftovers on a PS4",
            description: "Starts looking through the PS4's data folder (/data) for leftovers \
                          that can go: .pkg files (installing copies the game, so the file is \
                          not needed afterwards), unfinished uploads (.ava-part) and empty \
                          folders. Answers with its `id`: follow it with cleanup_scan_status. \
                          The PS4 is only read.",
            kind: Kind::Read,
            schema: object(json!({ "console": console() }), &["console"]),
            run: route!(
                method: "POST",
                path: "/api/ps4/cleanup/scan",
                done: "Scan started: cleanup_scan_status follows it."
            ),
        },
        ToolDef {
            name: "cleanup_scan_status",
            title: "How a cleanup scan stands",
            description: "Progress of a cleanup scan and, once `state` is done, `items`: each \
                          leftover's path, kind (package, partial, empty_folder), size, time and, \
                          where that is certain, its game's `title_id`; and `total_bytes`. Call again while `state` is running.",
            kind: Kind::Read,
            schema: object(json!({ "id": cleanup_id() }), &["id"]),
            run: route!(path: "/api/ps4/cleanup/scan/{id}", done: "The scan's status."),
        },
        ToolDef {
            name: "cleanup_cancel",
            title: "Stop a cleanup scan",
            description: "Stops a cleanup scan; the leftovers it found so far come back.",
            kind: Kind::Write { idempotent: true },
            schema: object(json!({ "id": cleanup_id() }), &["id"]),
            run: route!(
                method: "POST",
                path: "/api/ps4/cleanup/scan/{id}/cancel",
                done: "Asked the scan to stop."
            ),
        },
        ToolDef {
            name: "cleanup_apply",
            title: "Delete leftovers on a PS4",
            description: "Deletes the given leftovers (paths from cleanup_scan_status) from the \
                          PS4: one delete job each (`jobs`, follow with jobs_wait). Only paths \
                          inside /data are taken, never the helper's own folder; any other is \
                          `refused`. Confirm with the user first: deleted files are gone.",
            kind: Kind::Destructive { idempotent: false },
            schema: object(
                json!({
                    "console": console(),
                    "paths": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "The leftovers to delete, as cleanup_scan_status lists them.",
                    },
                }),
                &["console", "paths"],
            ),
            run: route!(
                method: "POST",
                path: "/api/ps4/cleanup/delete",
                done: "Deleting: jobs_wait follows each job."
            ),
        },
    ]
}
