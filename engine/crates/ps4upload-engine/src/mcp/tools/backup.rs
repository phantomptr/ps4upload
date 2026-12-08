//! A console backup before a reset and the missing-games report: `console_backup_start`,
//! `console_backup_status`, `console_backup_cancel`, `games_missing`.

use serde_json::json;

use super::route::{route, text};
use super::{console, object, Kind, ToolDef};

pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "console_backup_start",
            title: "Back up a PS4 before a reset",
            description: "Copies a PS4's saves (every user), its users and their account keys, \
                          its settings from the registry (secrets only as a hash), the home \
                          screen's databases and the users' system folders to this computer, \
                          with a RESTORE.md checklist. Only reads on the PS4. Runs as a job: \
                          follow it with console_backup_status.",
            kind: Kind::Write { idempotent: false },
            schema: object(
                json!({
                    "console": console(),
                    "dest": text("A folder on the engine's computer; default its data folder."),
                }),
                &["console"],
            ),
            run: route!(method: "POST", path: "/api/ps4/backup", done: "The backup runs."),
        },
        ToolDef {
            name: "console_backup_status",
            title: "How a PS4 backup stands",
            description: "A console backup's state, step, files and bytes so far, its folder, \
                          and what was left out.",
            kind: Kind::Read,
            schema: object(
                json!({ "console": console(), "id": text("The backup's id.") }),
                &["console", "id"],
            ),
            run: route!(path: "/api/ps4/backup/{id}", done: "The backup's status."),
        },
        ToolDef {
            name: "console_backup_cancel",
            title: "Stop a PS4 backup",
            description: "Stops a running console backup after the file it is copying.",
            kind: Kind::Write { idempotent: true },
            schema: object(
                json!({ "console": console(), "id": text("The backup's id.") }),
                &["console", "id"],
            ),
            run: route!(method: "POST", path: "/api/ps4/backup/{id}/cancel", done: "The backup stops."),
        },
        ToolDef {
            name: "games_missing",
            title: "Games missing from a PS4's home screen",
            description: "Game folders on the PS4's drives whose title the home screen does not \
                          list (after Rebuild Database, for example). Read only: nothing is \
                          written back.",
            kind: Kind::Read,
            schema: object(json!({ "console": console() }), &["console"]),
            run: route!(path: "/api/ps4/games/missing", done: "The games missing from the home screen."),
        },
    ]
}
