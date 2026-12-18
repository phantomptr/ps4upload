//! The engine itself and the logs: `engine_version`, `engine_events_recent`, `logs_recent`,
//! `logs_helper`, `logs_level_get`, `logs_level_set`.

use serde_json::{json, Value};

use super::route::{route, whole};
use super::{console, object, Args, Kind, ToolCtx, ToolDef, ToolOutput, ToolResult};

const DEFAULT_EVENT_MINUTES: u64 = 60;
const DEFAULT_EVENTS: u64 = 200;
const MAX_EVENTS: u64 = crate::event_journal::READ_MAX as u64;

pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "engine_version",
            title: "Engine version",
            description: "The PS4Upload engine's version, and whether the helper for the PS4 is \
                          built into it.",
            kind: Kind::Read,
            schema: object(json!({}), &[]),
            run: route!(path: "/api/version", done: "The engine's version."),
        },
        ToolDef {
            name: "engine_events_recent",
            title: "Recent engine events",
            description: "What the engine recorded lately, newest last: transfers, the queue, \
                          installs, jobs, notifications and changes made through the API. The \
                          first place to look when something went wrong and nobody saw it.",
            kind: Kind::Read,
            schema: object(
                json!({
                    "minutes": {
                        "type": "integer",
                        "minimum": 1,
                        "description": "How far back to look. Default 60.",
                    },
                    "limit": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": MAX_EVENTS,
                        "description": "At most this many, the newest ones. Default 200.",
                    },
                    "cat": {
                        "type": "string",
                        "description": "Only these categories, separated by commas: transfers, \
                                        queue, install, jobs, notification, audit.",
                    },
                }),
                &[],
            ),
            run: |ctx, args| Box::pin(events(ctx, args)),
        },
        ToolDef {
            name: "logs_recent",
            title: "Engine log",
            description: "The engine's own latest log lines, oldest first: what it did with each \
                          PS4 and what went wrong.",
            kind: Kind::Read,
            schema: object(
                json!({ "limit": whole("How many lines, newest kept. Default 200.") }),
                &[],
            ),
            run: route!(path: "/api/logs/recent", done: "The engine's latest log lines."),
        },
        ToolDef {
            name: "logs_helper",
            title: "Helper log on a PS4",
            description: "The end of one of the PS4Upload helper's logs on a PS4 (in \
                          /data/ps4upload): `startup`, `stderr` (the default) or `events`.",
            kind: Kind::Read,
            schema: object(
                json!({
                    "console": console(),
                    "file": {
                        "type": "string",
                        "enum": ["startup", "stderr", "events"],
                        "description": "Which log. Default stderr.",
                    },
                    "tail": whole("At most this many bytes from its end. Default 65536, at most 1048576."),
                }),
                &["console"],
            ),
            run: route!(path: "/api/ps4/logs", done: "The end of the helper's log."),
        },
        ToolDef {
            name: "logs_level_get",
            title: "Helper log levels",
            description: "How much the helper on a PS4 writes to its log now: its level (1 error \
                          to 5 trace, 3 info by default), per-category levels, and how long a \
                          raised level still lasts.",
            kind: Kind::Read,
            schema: object(json!({ "console": console() }), &["console"]),
            run: route!(path: "/api/ps4/log-level", done: "The helper's log levels."),
        },
        ToolDef {
            name: "logs_level_set",
            title: "Set helper log levels",
            description:
                "Makes the helper on a PS4 write more (or less) to its log. A level above \
                          info ends after `until_s` seconds (at most a day), then everything is \
                          back at info.",
            kind: Kind::Write { idempotent: true },
            schema: object(
                json!({
                    "console": console(),
                    "level": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": 5,
                        "description": "1 error, 2 warn, 3 info, 4 debug, 5 trace.",
                    },
                    "cats": {
                        "type": "object",
                        "description": "A level per category, like {\"transfer\": 5}. Categories: \
                                        general, api, connection, helper, pairing, transfer, \
                                        install, cleanup, files, games, ui.",
                    },
                    "until_s": whole("How long a level above info lasts, in seconds."),
                }),
                &["console"],
            ),
            run: route!(method: "POST", path: "/api/ps4/log-level", done: "Log levels set."),
        },
    ]
}

async fn events(ctx: ToolCtx, args: Args) -> ToolResult {
    let minutes = args
        .number("minutes")
        .unwrap_or(DEFAULT_EVENT_MINUTES)
        .max(1);
    let since = crate::logs::now_ms().saturating_sub(minutes.saturating_mul(60_000));
    let limit = args
        .number("limit")
        .unwrap_or(DEFAULT_EVENTS)
        .clamp(1, MAX_EVENTS);
    let mut query = vec![("since", since.to_string()), ("limit", limit.to_string())];
    if let Some(cat) = args.text("cat") {
        query.push(("kinds", cat.to_string()));
    }
    let answer = ctx.get("/api/event-journal", &query).await?;
    let count = answer
        .get("lines")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    let summary = if answer.get("enabled") == Some(&Value::Bool(false)) {
        "The engine keeps no event record: it has no data folder.".to_string()
    } else {
        format!("{count} event(s) from the last {minutes} minute(s).")
    };
    Ok(ToolOutput::ok(summary, answer))
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_categories_named_are_the_api_guides() {
        let guide = crate::mcp::resources::API_GUIDE;
        for category in ["general", "transfer", "install", "games", "ui"] {
            assert!(guide.contains(category), "{category}");
        }
    }
}
