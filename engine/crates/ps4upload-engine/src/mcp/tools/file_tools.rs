//! Copy, move, permissions, small files and unpacking on the PS4: `files_copy`, `files_move`,
//! `files_chmod`, `files_write`, `files_extract`. A copy (and a move to another drive) is a job: `jobs_wait`
//! follows it and `jobs_cancel` stops it.

use serde_json::json;

use super::route::{flag, route, text};
use super::{console, object, Kind, ToolDef};

pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "files_copy",
            title: "Copy on a PS4",
            description:
                "Copies a file or folder to a new path on the PS4 itself (`to` is the new \
                          path, not the folder it goes into), as a job: the answer's `job` is \
                          followed with jobs_wait. With overwrite, files of the same name there \
                          are replaced: confirm with the user first.",
            kind: Kind::Destructive { idempotent: false },
            schema: object(
                json!({
                    "console": console(),
                    "from": text("The file or folder on the PS4."),
                    "to": text("Its new path on the PS4."),
                    "overwrite": flag("Replace files that are already there."),
                }),
                &["console", "from", "to"],
            ),
            run: route!(method: "POST", path: "/api/ps4/fs/copy", done: "The copy runs as a job."),
        },
        ToolDef {
            name: "files_move",
            title: "Move on a PS4",
            description: "Moves a file or folder to a new path on the PS4. On one drive it is a \
                          rename, done at once; to another drive it is a job (copy, then each \
                          file deleted from the first drive once its copy is safe) followed with \
                          jobs_wait. The old path is gone afterwards: confirm with the user first.",
            kind: Kind::Destructive { idempotent: false },
            schema: object(
                json!({
                    "console": console(),
                    "from": text("The file or folder on the PS4."),
                    "to": text("Its new path on the PS4."),
                    "overwrite": flag("Replace files that are already there."),
                }),
                &["console", "from", "to"],
            ),
            run: route!(method: "POST", path: "/api/ps4/fs/move", done: "Moved, or the move runs as a job."),
        },
        ToolDef {
            name: "files_chmod",
            title: "Change permissions on a PS4",
            description: "Sets one file's or folder's permission bits on the PS4 (octal, like 755 \
                          or 644); what is inside a folder is not changed.",
            kind: Kind::Write { idempotent: true },
            schema: object(
                json!({
                    "console": console(),
                    "path": text("The file or folder on the PS4."),
                    "mode": text("Octal permission digits, like 755 or 644."),
                }),
                &["console", "path", "mode"],
            ),
            run: route!(method: "POST", path: "/api/ps4/fs/chmod", done: "The permissions are set."),
        },
        ToolDef {
            name: "files_write",
            title: "Write a small text file on a PS4",
            description: "Writes a text file (at most 1 MiB) on the PS4. Without overwrite an \
                          existing file is left alone (`exists`); with it the file is replaced: \
                          confirm with the user first.",
            kind: Kind::Destructive { idempotent: true },
            schema: object(
                json!({
                    "console": console(),
                    "path": text("The file's path on the PS4."),
                    "text": text("The file's text."),
                    "overwrite": flag("Replace the file if it is there."),
                }),
                &["console", "path", "text"],
            ),
            run: route!(method: "POST", path: "/api/ps4/fs/write", done: "The file is written."),
        },
        ToolDef {
            name: "files_extract",
            title: "Unpack a .zip on a PS4",
            description: "Unpacks a .zip already on the PS4 into a folder there (made when missing), \
                          as a job followed with jobs_wait. Every name, the files already there and \
                          the free space are checked before anything is written; with overwrite, \
                          files of the same name are replaced: confirm with the user first.",
            kind: Kind::Destructive { idempotent: false },
            schema: object(
                json!({
                    "console": console(),
                    "path": text("The .zip on the PS4."),
                    "dest": text("The folder it unpacks into."),
                    "overwrite": flag("Replace files that are already there."),
                }),
                &["console", "path", "dest"],
            ),
            run: route!(method: "POST", path: "/api/ps4/fs/extract", done: "The unpacking runs as a job."),
        },
    ]
}
