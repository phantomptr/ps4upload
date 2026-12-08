//! Games on a PS4: `games_list`, `games_running`. Launching and closing a game are left to
//! api_request on purpose: neither is safe on a PS4 yet (API.md).

use serde_json::json;

use super::route::{flag, route};
use super::{console, object, Kind, ToolDef};

pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "games_list",
            title: "List installed games",
            description: "The games and apps installed on a PS4, newest install first: title id, \
                          name, version, size, where it is installed and its add-ons.",
            kind: Kind::Read,
            schema: object(
                json!({
                    "console": console(),
                    "refresh": flag("Read the PS4's list again even if it looks unchanged."),
                }),
                &["console"],
            ),
            run: route!(path: "/api/ps4/games", done: "The installed games."),
        },
        ToolDef {
            name: "games_running",
            title: "Is a game running",
            description: "Whether a game or app runs on a PS4 now.",
            kind: Kind::Read,
            schema: object(json!({ "console": console() }), &["console"]),
            run: route!(path: "/api/ps4/apps/running", done: "What runs on the PS4."),
        },
    ]
}
