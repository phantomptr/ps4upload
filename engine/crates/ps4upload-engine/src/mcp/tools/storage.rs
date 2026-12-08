//! What takes space on a PS4: `disk_usage_start`, `disk_usage_status`, `disk_usage_cancel`.

use serde_json::{json, Value};

use super::route::{route, text};
use super::{console, object, Kind, ToolDef};

fn scan_id() -> Value {
    text("The walk's id, from disk_usage_start.")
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
    ]
}
