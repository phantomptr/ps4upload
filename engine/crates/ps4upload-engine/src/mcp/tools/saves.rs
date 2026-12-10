//! Save data: `saves_list`, `saves_backup`, `saves_restore`, and the automatic backups:
//! `saves_backups_list`, `saves_auto_backup`, `saves_auto_backup_set`, `saves_auto_backup_run`.

use serde_json::json;

use super::route::{flag, route, text, whole};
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
        ToolDef {
            name: "saves_backups_list",
            title: "Save backups on this computer",
            description: "The save backups in the engine's backup folder, newest first: automatic \
                          ones (`auto`), ones made by hand, and the copies made before a restore \
                          (`before_restore`), each with its `folder` (what saves_restore takes), \
                          the PS4 it came from and its users. Nothing here touches a PS4.",
            kind: Kind::Read,
            schema: object(
                json!({ "title_id": text("Only this game's backups, like CUSA07211.") }),
                &[],
            ),
            run: route!(path: "/api/ps4/saves/backups", done: "The save backups."),
        },
        ToolDef {
            name: "saves_auto_backup",
            title: "Automatic save backups",
            description:
                "Whether the engine backs up changed saves by itself, how often, how many \
                          versions it keeps, into which folder, for which PS4s, and how the last \
                          pass for each PS4 went. Nothing here touches a PS4.",
            kind: Kind::Read,
            schema: object(json!({}), &[]),
            run: route!(path: "/api/ps4/saves/auto", done: "The automatic save backups."),
        },
        ToolDef {
            name: "saves_auto_backup_set",
            title: "Set up automatic save backups",
            description: "Changes the automatic save backups. Fields left out stay as they are. \
                          Old automatic versions past `keep` are removed from the backup folder at \
                          the next backup of that game; backups made by hand are never removed.",
            kind: Kind::Destructive { idempotent: true },
            schema: object(
                json!({
                    "enabled": flag("Back up changed saves by themselves."),
                    "dir": text("A folder on the engine's computer; empty for the engine's own."),
                    "keep": whole("Automatic versions kept of each game's saves, 1 to 50."),
                    "interval_minutes": whole("Minutes between passes, 15 to 10080."),
                    "when_seen": flag("Also back up when a PS4 comes back on the network."),
                    "add_console": text("A PS4 to back up: its address."),
                    "remove_console": text("A PS4 to stop backing up: its address."),
                }),
                &[],
            ),
            run: route!(method: "POST", path: "/api/ps4/saves/auto", done: "Settings saved."),
        },
        ToolDef {
            name: "saves_auto_backup_run",
            title: "Back up changed saves now",
            description: "Runs a pass of the automatic backups for one PS4 now: every game whose \
                          saves changed since its last backup is copied to the backup folder. \
                          Read-only on the PS4. saves_auto_backup shows how it went.",
            kind: Kind::Write { idempotent: false },
            schema: object(json!({ "console": console() }), &["console"]),
            run: route!(method: "POST", path: "/api/ps4/saves/auto/run", done: "Backup started."),
        },
        ToolDef {
            name: "saves_server_list",
            title: "Save backups on the server",
            description: "One game's save backups on the server automatic backups also go to, \
                          newest first (`configured` is false when none is chosen). \
                          saves_server_fetch copies one here.",
            kind: Kind::Read,
            schema: object(
                json!({ "title_id": text("The game's title id, like CUSA12345.") }),
                &["title_id"],
            ),
            run: route!(path: "/api/ps4/saves/server", done: "The backups on the server."),
        },
        ToolDef {
            name: "saves_server_fetch",
            title: "Copy a save backup from the server",
            description: "Copies one backup of saves_server_list to the engine's computer. \
                          Nothing on a PS4 changes: saves_restore puts its `folder` back.",
            kind: Kind::Write { idempotent: false },
            schema: object(
                json!({
                    "title_id": text("The game's title id."),
                    "version": text("The backup's `version`."),
                    "from_ps4": text("The backup's `console`: the PS4 it was made of."),
                }),
                &["title_id", "version", "from_ps4"],
            ),
            run: |ctx, args| {
                Box::pin(async move {
                    let body = json!({
                        "title_id": args.text("title_id"),
                        "version": args.text("version"),
                        "console": args.text("from_ps4"),
                    });
                    let answer = ctx.post("/api/ps4/saves/server/fetch", &body).await?;
                    Ok(super::ToolOutput::ok(
                        "Copied: saves_restore puts it back.",
                        answer,
                    ))
                })
            },
        },
    ]
}
