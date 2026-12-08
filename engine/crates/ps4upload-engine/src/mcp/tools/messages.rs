//! Messages on the PS4's screen: `notifications_send`, `notifications_list`,
//! `notifications_clear`.

use serde_json::json;

use super::route::{route, text, whole};
use super::{console, object, Kind, ToolDef};

pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "notifications_send",
            title: "Show a message on a PS4's screen",
            description: "Shows a notification on the PS4's screen (the toast in its corner), at \
                          most 120 characters. Whoever is in front of the TV sees it.",
            kind: Kind::Write { idempotent: false },
            schema: object(
                json!({
                    "console": console(),
                    "text": text("What the PS4 shows (1 to 120 characters)."),
                }),
                &["console", "text"],
            ),
            run: route!(method: "POST", path: "/api/ps4/toast", done: "The PS4 shows the message."),
        },
        ToolDef {
            name: "notifications_list",
            title: "Notifications the helper showed",
            description: "The notifications the helper showed on the PS4 since it started (the \
                          last 32, oldest first): pairing codes, its own start, install ends, \
                          messages sent. The PS4's own notifications are not read.",
            kind: Kind::Read,
            schema: object(
                json!({
                    "console": console(),
                    "since_seq": whole("Only those after this number (a list's next_seq)."),
                }),
                &["console"],
            ),
            run: route!(path: "/api/ps4/notif/list", done: "The helper's notifications."),
        },
        ToolDef {
            name: "notifications_clear",
            title: "Clear the helper's notifications",
            description: "Empties the helper's list of the notifications it showed. What is on \
                          the PS4's screen stays.",
            kind: Kind::Write { idempotent: true },
            schema: object(json!({ "console": console() }), &["console"]),
            run: route!(method: "POST", path: "/api/ps4/notif/clear", done: "The list is empty."),
        },
    ]
}
