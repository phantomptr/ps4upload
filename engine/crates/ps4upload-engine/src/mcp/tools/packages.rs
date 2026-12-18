//! Making PS4 packages on the engine's computer: `pkg_inspect`, `pkg_build`, `pkg_build_status`,
//! `pkg_builds_list`, `pkg_build_cancel`.

use serde_json::{json, Value};

use super::route::{flag, route, text};
use super::{object, Kind, ToolDef};

fn build_id() -> Value {
    text("The build's id, from pkg_build.")
}

/// The fields `pkg_inspect` and `pkg_build` share.
fn what() -> Value {
    json!({
        "source": text(
            "The game: a folder with sce_sys/param.sfo, or a PS4 fake package (.pkg), on the \
             computer the engine runs on. Full path.",
        ),
        "update": text(
            "A PS4 update (a .pkg or a folder) to merge into the game, so the package is the game \
             at the update's version. Full path.",
        ),
        "whole_game": flag(
            "The source is a whole game whose param.sfo says update (dumped with its update \
             installed): make it a package of the game at that version.",
        ),
        "output_dir": text("Where the package goes. Default: the source's own folder."),
        "work_dir": text(
            "Optional: a folder (full path) on a fast drive where the build is written and read \
             back; only the finished result then goes to output_dir. Empty: everything happens \
             in output_dir.",
        ),
        "name": text(
            "The package's file name without .pkg. Default: <CONTENT_ID>-A<APP_VER>-V<VERSION>.",
        ),
    })
}

pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "pkg_inspect",
            title: "Check a game before making a package",
            description: "What a game folder or PS4 package on the engine's computer is (game, \
                          update or add-on, title, version), and whether a PS4 package can be \
                          made of it: `can_build`, else `why` and `why_code` (needs_game: an \
                          update needs its game; licence, addon, update_package, not_a_game). \
                          With `update`, `merge` says what the update changes (`replaced`, \
                          `added`, the versions). Also the package's `output`, its `estimate` \
                          in bytes and the `free` space there. Changes nothing.",
            kind: Kind::Read,
            schema: object(what(), &["source"]),
            run: route!(
                method: "POST",
                path: "/api/fpkg/inspect",
                done: "What the source is, and what a package of it would be."
            ),
        },
        ToolDef {
            name: "pkg_build",
            title: "Make a PS4 package",
            description: "Makes a PS4 fake package (.pkg) the PS4's installer takes from a game \
                          folder or PS4 package on the engine's computer, with `update` merged \
                          in when given, and writes it to `output_dir`. It runs in the \
                          background: answers with the build's `id`, which pkg_build_status \
                          follows. The package is read back in full before it gets its name; \
                          a file already there is never replaced (`exists`, unless `keep_both`), \
                          too little room is refused (`no_space`), one build at a time (`busy`). \
                          Needs about as much free space as the game's files. Run pkg_inspect \
                          first and tell the user where the file goes and how big it is.",
            kind: Kind::Write { idempotent: false },
            schema: {
                let mut fields = what();
                fields["keep_both"] = flag(
                    "When a file of that name is there, name the new one ` (2)` instead of \
                     refusing.",
                );
                fields["make"] = json!({
                    "type": "string",
                    "enum": ["pkg", "folder"],
                    "description": "`pkg` (the default), or `folder`: a package's files \
                                    written out as a game folder.",
                });
                fields["gentle"] = flag("Use about half of the computer's cores, at low priority.");
                object(fields, &["source"])
            },
            run: route!(
                method: "POST",
                path: "/api/fpkg/build",
                done: "Making the package: pkg_build_status follows it."
            ),
        },
        ToolDef {
            name: "pkg_build_status",
            title: "How a package build stands",
            description: "A package build's `state` (running, done, failed, cancelled), its \
                          `stage` (write, hash, verify), `progress` from 0 to 1, the `output` \
                          path and, once done, its `size`; `error` when it failed. Call again \
                          while `state` is running.",
            kind: Kind::Read,
            schema: object(json!({ "id": build_id() }), &["id"]),
            run: route!(path: "/api/fpkg/builds/{id}", done: "The build's status."),
        },
        ToolDef {
            name: "pkg_builds_list",
            title: "List package builds",
            description: "Every package build the engine knows of since it started, newest \
                          first, each as pkg_build_status answers it.",
            kind: Kind::Read,
            schema: object(json!({}), &[]),
            run: route!(path: "/api/fpkg/builds", done: "The package builds."),
        },
        ToolDef {
            name: "pkg_build_cancel",
            title: "Stop a package build",
            description: "Stops a running package build; its unfinished file is removed. A \
                          finished package is left as it is.",
            kind: Kind::Write { idempotent: true },
            schema: object(json!({ "id": build_id() }), &["id"]),
            run: route!(
                method: "POST",
                path: "/api/fpkg/builds/{id}/cancel",
                done: "Asked the build to stop."
            ),
        },
    ]
}
