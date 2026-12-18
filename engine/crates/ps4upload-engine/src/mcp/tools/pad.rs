//! Pressing buttons on a PS4 without Remote Play: `console_pad`, `console_pad_release`. The routes
//! are in `console_pad.rs`.

use serde_json::{json, Value};

use super::route::{flag, route, whole};
use super::{console, object, Kind, ToolDef};

const BUTTONS: [&str; 18] = [
    "cross", "circle", "square", "triangle", "up", "down", "left", "right", "l1", "r1", "l2", "r2",
    "l3", "r3", "options", "share", "touchpad", "ps",
];

fn stick(which: &str) -> Value {
    json!({
        "type": "array",
        "items": { "type": "number", "minimum": -1, "maximum": 1 },
        "minItems": 2,
        "maxItems": 2,
        "description": format!("{which} stick as [x, y], each -1 to 1 (right and down are positive)."),
    })
}

fn trigger(which: &str) -> Value {
    json!({
        "type": "number",
        "minimum": 0,
        "maximum": 1,
        "description": format!("The {which} trigger, 0 to 1."),
    })
}

fn step_fields() -> Value {
    json!({
        "buttons": {
            "type": "array",
            "items": { "type": "string", "enum": BUTTONS },
            "description": "The buttons to hold.",
        },
        "left": stick("The left"),
        "right": stick("The right"),
        "l2": trigger("left"),
        "r2": trigger("right"),
        "duration_ms": {
            "type": "integer",
            "minimum": 1,
            "maximum": 5000,
            "description": "How long to hold it, in ms. Default 100.",
        },
    })
}

fn pad_schema() -> Value {
    let mut props = step_fields();
    let extra = json!({
        "console": console(),
        "steps": {
            "type": "array",
            "maxItems": 64,
            "items": { "type": "object", "properties": step_fields(), "additionalProperties": false },
            "description": "A press sequence instead of the single press above: each step is held \
                            for its time, then everything is let go for `gap_ms`. At most 64 \
                            steps and 60 s in all.",
        },
        "gap_ms": whole("Between two steps, nothing held, in ms. Default 100."),
        "user": whole(
            "The PS4 user the controller is for, by user id (users_list). Only with `bind`.",
        ),
        "bind": flag(
            "Seat the controller in `user` at once. Without it the PS4 asks who is using the \
             controller at its first press, and that press does nothing else. When the seat \
             cannot be made, the controller is made unseated and `bound` says false.",
        ),
        "keep_s": whole(
            "Keep the controller this many seconds after the last press, so the next one uses the \
             same controller. Default 15, at most 90.",
        ),
    });
    if let (Some(p), Some(e)) = (props.as_object_mut(), extra.as_object()) {
        for (k, v) in e {
            p.insert(k.clone(), v.clone());
        }
    }
    object(props, &["console"])
}

pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "console_pad",
            title: "Press buttons on the PS4",
            description: "Holds buttons, sticks and triggers on a virtual controller on the PS4 \
                          for a short time, then lets go, with no Remote Play session. One \
                          press, or `steps` for a sequence. The controller is one of the guest \
                          places (players 2-4) and is removed `keep_s` after the last press. It \
                          needs a helper with Play Together controllers (`unsupported` says it \
                          is older). It answers when the input is sent: look at the screen to see \
                          the result.",
            kind: Kind::Destructive { idempotent: false },
            schema: pad_schema(),
            run: route!(
                method: "POST",
                path: "/api/ps4/pad/press",
                done: "Sent. That says the input was sent, not what the PS4 did with it.",
            ),
        },
        ToolDef {
            name: "console_pad_release",
            title: "Remove the virtual controller",
            description: "Removes the virtual controller console_pad holds on a PS4 now, instead \
                          of after its keep time.",
            kind: Kind::Write { idempotent: true },
            schema: object(json!({ "console": console() }), &["console"]),
            run: route!(
                method: "POST",
                path: "/api/ps4/pad/release",
                done: "No virtual controller is held on that PS4 now.",
            ),
        },
    ]
}
