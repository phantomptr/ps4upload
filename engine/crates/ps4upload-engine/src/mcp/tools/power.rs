//! Temperatures and power: `hw_temps`, `power_control`.

use serde_json::json;

use super::route::route;
use super::{console, object, Kind, ToolDef};

pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "hw_temps",
            title: "PS4 temperatures",
            description: "The PS4's CPU and SoC temperatures in Celsius (null when it does not \
                          say).",
            kind: Kind::Read,
            schema: object(json!({ "console": console() }), &["console"]),
            run: route!(path: "/api/ps4/temps", done: "The PS4's temperatures."),
        },
        ToolDef {
            name: "power_control",
            title: "Rest, reboot or power off a PS4",
            description: "Puts a PS4 into rest mode, reboots it or turns it off. Whatever runs \
                          stops; a reboot or power off also ends the jailbreak, so GoldHEN must \
                          be loaded again by hand. Confirm with the user first.",
            kind: Kind::Destructive { idempotent: false },
            schema: object(
                json!({
                    "console": console(),
                    "op": {
                        "type": "string",
                        "enum": ["rest", "reboot", "off"],
                        "description": "rest, reboot or off.",
                    },
                }),
                &["console", "op"],
            ),
            run: route!(method: "POST", path: "/api/ps4/power", done: "Done: the PS4 does as asked."),
        },
    ]
}
