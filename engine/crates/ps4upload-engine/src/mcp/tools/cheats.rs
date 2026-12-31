//! GoldHEN cheats and patches: `cheats_list`, `cheats_get`, `cheats_toggle`, `cheats_add`,
//! `cheats_remove`.

use serde_json::json;

use super::route::{route, text};
use super::{console, object, Kind, ToolDef};

pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "cheats_list",
            title: "List cheats and patches",
            description: "The installed games on a PS4 that have a GoldHEN cheat or patch file, \
                          and whether each cheat file is for the installed version. GoldHEN's \
                          in-game menu turns them on.",
            kind: Kind::Read,
            schema: object(json!({ "console": console() }), &["console"]),
            run: route!(path: "/api/ps4/cheats", done: "The cheats on the PS4."),
        },
        ToolDef {
            name: "cheats_get",
            title: "List a game's cheats",
            description: "What a game's cheat files on a PS4 hold: each cheat's id, name and \
                          whether it is on. cheats_toggle switches one.",
            kind: Kind::Read,
            schema: object(
                json!({
                    "console": console(),
                    "title_id": text("The game's title id, like CUSA12345."),
                }),
                &["console", "title_id"],
            ),
            run: route!(path: "/api/ps4/cheats/get", done: "The game's cheats."),
        },
        ToolDef {
            name: "cheats_toggle",
            title: "Switch a cheat on or off",
            description: "Switches a cheat in the game running on a PS4, by the id cheats_get \
                          gives. It is refused when another game runs, or the cheat is for \
                          another version. A wrong cheat can crash the game: confirm with the \
                          user first.",
            kind: Kind::Destructive { idempotent: true },
            schema: object(
                json!({
                    "console": console(),
                    "title_id": text("The game's title id, like CUSA12345."),
                    "id": text("The cheat's id, as cheats_get gives it."),
                    "on": { "type": "boolean", "description": "true switches it on, false off." },
                }),
                &["console", "title_id", "id", "on"],
            ),
            run: route!(method: "POST", path: "/api/ps4/cheats/toggle", done: "Switched."),
        },
        ToolDef {
            name: "cheats_add",
            title: "Add a cheat file",
            description: "Uploads a GoldHEN cheat file (.json, .shn or .mc4, named \
                          <TITLE>_<VERSION>.<ext>) from the engine's computer to where GoldHEN \
                          reads it. A name GoldHEN would not read is refused (`bad_name`). \
                          A cheat file of that name already there is replaced: confirm with \
                          the user first. Answers with the upload's `id`: transfers_wait follows it.",
            kind: Kind::Destructive { idempotent: false },
            schema: object(
                json!({
                    "console": console(),
                    "src": text("The cheat file on the engine's computer: its full path."),
                }),
                &["console", "src"],
            ),
            run: route!(method: "POST", path: "/api/ps4/cheats/add", done: "Cheat file queued: transfers_wait follows it."),
        },
        ToolDef {
            name: "cheats_remove",
            title: "Remove a game's cheats",
            description: "Deletes a game's cheat files from a PS4, or only the one named. A patch \
                          (.xml) goes only when named. Refused while one of their cheats is on in \
                          the running game. Confirm with the user first.",
            kind: Kind::Destructive { idempotent: true },
            schema: object(
                json!({
                    "console": console(),
                    "title_id": text("The game's title id, like CUSA12345."),
                    "file": text("Only this file, as cheats_list names it."),
                }),
                &["console", "title_id"],
            ),
            run: route!(method: "POST", path: "/api/ps4/cheats/remove", done: "Removed."),
        },
    ]
}
