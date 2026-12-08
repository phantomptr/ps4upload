//! The PS4's local users: `users_list`, `profile_activate`, `profile_restore`,
//! `profile_backups`.

use serde_json::json;

use super::route::{flag, route, text, whole};
use super::{console, object, Kind, ToolDef};

pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "users_list",
            title: "A PS4's local users",
            description: "The PS4's local users (registry slots 1-16): name, user id, account id, \
                          and whether each is activated (has an account id and NP/env \"np\").",
            kind: Kind::Read,
            schema: object(json!({ "console": console() }), &["console"]),
            run: route!(path: "/api/ps4/users", done: "The PS4's users."),
        },
        ToolDef {
            name: "profile_activate",
            title: "Activate a PS4 user offline",
            description: "Offline activation of one local user: writes its account id (random \
                          unless given), NP/env \"np\" and login_flag 6 in the PS4's registry, as \
                          the PS4's offline activators do; Remote Play then works without PSN. \
                          A backup of the old values is kept first (profile_restore puts it \
                          back). A user that already has an account id (maybe a PSN account) is \
                          left alone unless replace. A restart of the PS4 may be needed. Changes \
                          the PS4's system data: confirm with the user first.",
            kind: Kind::Destructive { idempotent: false },
            schema: object(
                json!({
                    "console": console(),
                    "slot": whole("The user's slot, 1 to 16 (from users_list)."),
                    "account_id": text("16 hex digits; a random one when left out."),
                    "replace": flag("Write over an account id the user already has."),
                }),
                &["console", "slot"],
            ),
            run: route!(method: "POST", path: "/api/ps4/users/activate", done: "The user is activated."),
        },
        ToolDef {
            name: "profile_restore",
            title: "Undo a PS4 user activation",
            description: "Puts back a user's account keys from a backup profile_activate kept \
                          (profile_backups lists them). Changes the PS4's system data: confirm \
                          with the user first.",
            kind: Kind::Destructive { idempotent: true },
            schema: object(
                json!({
                    "console": console(),
                    "backup": text("The backup's name from profile_backups."),
                }),
                &["console", "backup"],
            ),
            run: route!(method: "POST", path: "/api/ps4/users/restore", done: "The old values are back."),
        },
        ToolDef {
            name: "profile_backups",
            title: "A PS4's account backups",
            description: "The backups profile_activate kept before each change, newest first.",
            kind: Kind::Read,
            schema: object(json!({ "console": console() }), &["console"]),
            run: route!(path: "/api/ps4/users/backups", done: "The account backups."),
        },
    ]
}
