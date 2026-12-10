//! The PS4's local users: `users_list`, `profile_activate`, `profile_restore`,
//! `profile_backups`, `profile_set_local_username`, `profile_apply_avatar`,
//! `profile_avatar_backups`, `profile_avatar_restore`, `user_delete`.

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
                    "user_id": whole(
                        "The user's id (from users_list). Give it: another user in that slot \
                         now is then refused, with nothing changed.",
                    ),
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
        ToolDef {
            name: "profile_set_local_username",
            title: "Rename a PS4 user",
            description: "Renames a local user on the PS4 (1 to 16 printable ASCII characters); \
                          the name is read back after. slot and user_id come from users_list \
                          (a slot that holds someone else now is refused). A PS4 without the \
                          call answers not_available. Changes the PS4's users: confirm with the \
                          user first.",
            kind: Kind::Destructive { idempotent: true },
            schema: object(
                json!({
                    "console": console(),
                    "slot": whole("The user's slot, 1 to 16 (from users_list)."),
                    "user_id": whole("The user's id (from users_list)."),
                    "name": text("The new name."),
                }),
                &["console", "slot", "user_id", "name"],
            ),
            run: route!(method: "POST", path: "/api/ps4/users/rename", done: "The user is renamed."),
        },
        ToolDef {
            name: "profile_apply_avatar",
            title: "Set a PS4 user's picture",
            description: "Makes a user's picture from an image (PNG or JPEG, base64): the same \
                          files the PS4 keeps for that user, at the same sizes, after a copy of \
                          the files there now is kept on this computer (profile_avatar_restore \
                          puts them back). Shows after a restart. Changes the PS4's system data: \
                          confirm with the user first.",
            kind: Kind::Destructive { idempotent: false },
            schema: object(
                json!({
                    "console": console(),
                    "user_id": whole("The user's id (from users_list)."),
                    "image_base64": text("The picture, PNG or JPEG, base64."),
                    "mode": text("\"fit\" keeps the whole picture; else its middle square."),
                    "name": text("The user's name (for a new picture set)."),
                }),
                &["console", "user_id", "image_base64"],
            ),
            run: route!(method: "POST", path: "/api/ps4/users/avatar", done: "The picture is in place."),
        },
        ToolDef {
            name: "profile_avatar_backups",
            title: "A PS4's picture backups",
            description:
                "The copies profile_apply_avatar kept of users' picture files, newest first.",
            kind: Kind::Read,
            schema: object(json!({ "console": console() }), &["console"]),
            run: route!(path: "/api/ps4/users/avatar/backups", done: "The picture backups."),
        },
        ToolDef {
            name: "profile_avatar_restore",
            title: "Undo a PS4 user's picture",
            description: "Puts a user's picture files back from a profile_avatar_backups copy, \
                          and removes the ones it did not have. Changes the PS4's system data: \
                          confirm with the user first.",
            kind: Kind::Destructive { idempotent: true },
            schema: object(
                json!({
                    "console": console(),
                    "backup": text("The backup's name from profile_avatar_backups."),
                }),
                &["console", "backup"],
            ),
            run: route!(method: "POST", path: "/api/ps4/users/avatar/restore", done: "The old picture is back."),
        },
        ToolDef {
            name: "user_delete",
            title: "Delete a PS4 user",
            description: "Removes a local user AND their saves from the PS4; it cannot be undone. \
                          Off unless the owner turned it on in the app (Settings › Experimental). \
                          Never the user in front or one signed in. Back the PS4 up first \
                          (console_backup_start). Confirm with the user first, naming the user.",
            kind: Kind::Destructive { idempotent: false },
            schema: object(
                json!({
                    "console": console(),
                    "slot": whole("The user's slot, 1 to 16 (from users_list)."),
                    "user_id": whole("The user's id (from users_list)."),
                }),
                &["console", "slot", "user_id"],
            ),
            run: route!(method: "POST", path: "/api/ps4/users/delete", done: "The user is deleted."),
        },
    ]
}
