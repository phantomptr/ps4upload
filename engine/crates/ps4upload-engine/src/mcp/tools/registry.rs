//! The PS4's registry, read only: `registry_read`, `registry_snapshot`, `registry_snapshots`,
//! `registry_diff`.

use serde_json::json;

use super::route::{flag, route, text};
use super::{console, object, Kind, ToolDef};

pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "registry_read",
            title: "Read PS4 registry keys",
            description:
                "Reads registry keys on the PS4 (read only): `keys` as numbers or \"0x...\" \
                          hex, or `ranges` [{start, count, step, kind: int|str|bin|auto, size}]. \
                          Secrets (passwords, account ids, keys) come back only as a hash.",
            kind: Kind::Read,
            schema: object(
                json!({
                    "console": console(),
                    "keys": { "type": "array", "items": { "type": ["string", "integer"] }, "description": "Keys, like \"0x07800100\"." },
                    "ranges": { "type": "array", "items": { "type": "object" }, "description": "Key ranges: {start, count, step?, kind?, size?}." },
                    "misses": flag("Also say what the PS4 answered for keys that do not exist."),
                }),
                &["console"],
            ),
            run: route!(method: "POST", path: "/api/ps4/registry/read", done: "The keys read."),
        },
        ToolDef {
            name: "registry_snapshot",
            title: "Snapshot a PS4's registry",
            description: "Reads the signed-in user's whole settings block (or the user `slots` \
                          named, 1-16) and the system settings, and keeps it in the engine as \
                          `name` to diff against later. Read only on the PS4; takes a while.",
            kind: Kind::Write { idempotent: true },
            schema: object(
                json!({
                    "console": console(),
                    "name": text("The snapshot's name (default \"default\")."),
                    "slots": { "type": "array", "items": { "type": "integer", "minimum": 1, "maximum": 16 }, "description": "User slots; default the user in front." },
                    "global": flag("Also the system settings (default true)."),
                }),
                &["console"],
            ),
            run: route!(method: "POST", path: "/api/ps4/registry/snapshot", done: "The snapshot is kept."),
        },
        ToolDef {
            name: "registry_snapshots",
            title: "Registry snapshots kept",
            description: "The registry snapshots the engine keeps (in memory, the last 16).",
            kind: Kind::Read,
            schema: object(json!({ "console": console() }), &["console"]),
            run: route!(path: "/api/ps4/registry/snapshots", done: "The snapshots kept."),
        },
        ToolDef {
            name: "registry_diff",
            title: "What changed in a PS4's registry",
            description: "Reads the PS4 again the way snapshot `name` was taken (or uses snapshot \
                          `against`) and lists the keys added, removed or changed: change a \
                          setting on the PS4 between the two to find its key. Read only.",
            kind: Kind::Read,
            schema: object(
                json!({
                    "console": console(),
                    "name": text("The snapshot to compare with (default \"default\")."),
                    "against": text("Another snapshot instead of reading the PS4 now."),
                    "update": flag("Keep the new read as `name` afterwards."),
                }),
                &["console"],
            ),
            run: route!(method: "POST", path: "/api/ps4/registry/diff", done: "What changed."),
        },
    ]
}
