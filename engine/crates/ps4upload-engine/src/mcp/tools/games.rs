//! Games on a PS4: `games_list`, `games_running`, and the experimental `games_launch` and
//! `games_stop`. Those two refuse (`experimental_off`) unless the owner turned launching games on
//! in the app (Settings › Experimental): a past launch crashed the PS4's shell, and the PS4 then
//! has to be restarted by hand. An agent cannot turn it on (experimental.rs).

use serde_json::json;

use super::route::{flag, route, text};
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
        ToolDef {
            name: "games_launch",
            title: "Launch a game (experimental)",
            description: "Starts an installed game or app. Experimental and off unless the owner \
                          turned it on in the app (Settings › Experimental); otherwise it is \
                          refused with experimental_off. It can crash the PS4, which then has to \
                          be restarted by hand: confirm with the user first, every time. The \
                          answer only means the PS4 took the request; watch games_running.",
            kind: Kind::Destructive { idempotent: false },
            schema: object(
                json!({
                    "console": console(),
                    "title_id": text("The title's id, like CUSA12345 (from games_list)."),
                }),
                &["console", "title_id"],
            ),
            run: route!(
                method: "POST",
                path: "/api/ps4/apps/launch",
                done: "The PS4 took the launch request.",
            ),
        },
        ToolDef {
            name: "games_stop",
            title: "Close the running game (experimental)",
            description: "Closes the game or app running on a PS4, with no chance to save: \
                          unsaved progress is lost. Experimental and off unless the owner turned \
                          it on in the app (Settings › Experimental); otherwise it is refused \
                          with experimental_off. It can crash the PS4, which then has to be \
                          restarted by hand: confirm with the user first, every time.",
            kind: Kind::Destructive { idempotent: true },
            schema: object(json!({ "console": console() }), &["console"]),
            run: route!(
                method: "POST",
                path: "/api/ps4/apps/stop",
                done: "Done: `stopped` says whether something was running.",
            ),
        },
    ]
}
