//! Save data: `saves_list`, `saves_backup`, `saves_restore`.

use serde_json::json;

use super::route::{route, text};
use super::{console, object, Kind, ToolDef};

pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "saves_list",
            title: "List save data",
            description: "The save data on a PS4, by user and title, with each save's size.",
            kind: Kind::Read,
            schema: object(json!({ "console": console() }), &["console"]),
            run: route!(path: "/api/ps4/saves", done: "The PS4's save data."),
        },
        ToolDef {
            name: "saves_backup",
            title: "Back up a game's saves",
            description: "Copies every save of one title from a PS4 to the engine's computer, \
                          into a new dated folder (nothing is replaced). The PS4 is only read.",
            kind: Kind::Write { idempotent: false },
            schema: object(
                json!({
                    "console": console(),
                    "title_id": text("The title, like CUSA07211 (saves_list)."),
                    "dest": text(
                        "A folder on the engine's computer to put the backup in. Left out, the \
                         engine's own save-backups folder.",
                    ),
                }),
                &["console", "title_id"],
            ),
            run: route!(method: "POST", path: "/api/ps4/saves/backup", done: "Saves backed up."),
        },
        ToolDef {
            name: "saves_restore",
            title: "Restore a game's saves",
            description: "Puts a backup's saves back on a PS4, over the saves it has of that \
                          title now. It backs up what the PS4 has first (`safety_backup`), \
                          restores only for users who already have saves of the title, and is \
                          refused while a game runs. Confirm with the user first: the PS4's \
                          current saves are replaced.",
            kind: Kind::Destructive { idempotent: false },
            schema: object(
                json!({
                    "console": console(),
                    "title_id": text("The title, like CUSA07211."),
                    "folder": text(
                        "The backup folder on the engine's computer (what saves_backup \
                         answered as `folder`).",
                    ),
                }),
                &["console", "title_id", "folder"],
            ),
            run: route!(
                method: "POST",
                path: "/api/ps4/saves/restore",
                done: "Restoring: the uploads in `transfers` carry the saves (transfers_wait)."
            ),
        },
    ]
}
