//! Temperatures, the fan and power: `hw_temps`, `hw_fan_threshold`, `power_control`.

use serde_json::json;

use super::route::{route, whole};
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
            name: "hw_fan_threshold",
            title: "Set a PS4's fan threshold",
            description:
                "Sets the temperature (60 to 79 C; 79 is the PS4's own) at which the PS4's \
                          fan speeds up: lower is louder and cooler. The engine saves it and sets \
                          it again after the PS4 restarts. It changes how the hardware behaves: \
                          confirm with the user first.",
            kind: Kind::Destructive { idempotent: true },
            schema: object(
                json!({
                    "console": console(),
                    "celsius": whole("The threshold, 60 to 79."),
                }),
                &["console", "celsius"],
            ),
            run: route!(method: "POST", path: "/api/ps4/fan", done: "The fan threshold is set."),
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
