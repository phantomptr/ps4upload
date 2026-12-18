//! Looking after a PS4: `consoles_list`, `power_wake`, `install_history`, `folder_sizes`,
//! `folder_sizes_measure`, `health_scan`, `health_fix`, `health_junk`, `hw_info`.

use serde_json::json;

use super::route::{route, text, whole};
use super::{console, object, Kind, ToolDef};

pub(super) fn tools() -> Vec<ToolDef> {
    let names = |description: &'static str| json!({ "type": "array", "items": { "type": "string" }, "description": description });
    vec![
        ToolDef {
            name: "consoles_list",
            title: "The saved PS4s",
            description: "The PS4s saved in PS4Upload, as its app and web pages show them: their \
                          names and addresses. Use it to tell which PS4 the user means; \
                          consoles_discover looks for PS4s on the network instead. \
                          `default_console` is where an engine call that names no PS4 goes: the \
                          one saved PS4 when exactly one is saved (`default_source` \
                          only_saved_console), else none (`default_source` none: such a call is \
                          refused with missing addr).",
            kind: Kind::Read,
            schema: object(json!({}), &[]),
            run: |ctx, args| Box::pin(super::consoles::saved(ctx, args)),
        },
        ToolDef {
            name: "power_wake",
            title: "Wake a PS4",
            description: "Wakes a PS4 from rest mode. It must be paired for Remote Play in the \
                          app (`not_registered` says it is not). The PS4 does not confirm it: \
                          consoles_status tells, 20 to 40 seconds later.",
            kind: Kind::Write { idempotent: true },
            schema: object(json!({ "console": console() }), &["console"]),
            run: route!(method: "POST", path: "/api/ps4/rp/wake", done: "Wake sent."),
        },
        ToolDef {
            name: "install_history",
            title: "A PS4's installs",
            description: "The installs of a PS4, those running first, then the last ones: each \
                          with its steps, how it ended and why.",
            kind: Kind::Read,
            schema: object(
                json!({ "console": console(), "limit": whole("How many at most.") }),
                &["console"],
            ),
            run: route!(path: "/api/ps4/install/history", done: "The installs."),
        },
        ToolDef {
            name: "folder_sizes",
            title: "Known folder sizes",
            description: "The sizes known of a PS4 folder and of the folders directly in it, \
                          with when each was measured. folder_sizes_measure measures them.",
            kind: Kind::Read,
            schema: object(
                json!({ "console": console(), "dir": text("The PS4 folder, like /user.") }),
                &["console", "dir"],
            ),
            run: route!(path: "/api/ps4/folder-sizes", done: "The sizes known."),
        },
        ToolDef {
            name: "folder_sizes_measure",
            title: "Measure folders",
            description: "Measures these PS4 folders (`paths`), or every folder directly in \
                          `dir`, one at a time in the background: folder_sizes shows them as \
                          they are done. Only reads on the PS4.",
            kind: Kind::Read,
            schema: object(
                json!({
                    "console": console(),
                    "dir": text("The PS4 folder whose folders to measure."),
                    "paths": names("Or the PS4 folders to measure."),
                }),
                &["console"],
            ),
            run: route!(
                method: "POST",
                path: "/api/ps4/folder-sizes/measure",
                done: "Measuring: folder_sizes shows what is done.",
            ),
        },
        ToolDef {
            name: "health_scan",
            title: "Check a PS4's games",
            description: "What is wrong with a PS4's games: broken home screen entries, games \
                          missing from it, updates and add-ons without their game, leftovers. \
                          Each finding has an `id` and, when there is one, a `fix`. Changes \
                          nothing.",
            kind: Kind::Read,
            schema: object(json!({ "console": console() }), &["console"]),
            run: route!(path: "/api/ps4/health/scan", done: "What was found."),
        },
        ToolDef {
            name: "health_fix",
            title: "Fix what the check found",
            description: "Fixes findings of health_scan by their ids: uninstalls a broken entry \
                          or an update without its game, or deletes a leftover. It cannot be \
                          undone: name each one to the user and get their yes first.",
            kind: Kind::Destructive { idempotent: false },
            schema: object(
                json!({ "console": console(), "ids": names("The findings' ids.") }),
                &["console", "ids"],
            ),
            run: route!(method: "POST", path: "/api/ps4/health/fix", done: "How each fix went."),
        },
        ToolDef {
            name: "health_junk",
            title: "Leftover files",
            description: "Files on a PS4 left by uploads and writes that did not finish, in \
                          /data and /data/pkg. Changes nothing.",
            kind: Kind::Read,
            schema: object(json!({ "console": console() }), &["console"]),
            run: route!(path: "/api/ps4/health/junk", done: "The leftovers."),
        },
        ToolDef {
            name: "hw_info",
            title: "A PS4's hardware",
            description: "A PS4's processor, memory, system software and the time since it \
                          started.",
            kind: Kind::Read,
            schema: object(json!({ "console": console() }), &["console"]),
            run: route!(path: "/api/ps4/hw/info", done: "The hardware."),
        },
    ]
}
