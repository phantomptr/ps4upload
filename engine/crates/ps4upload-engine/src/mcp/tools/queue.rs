//! The engine's queue for a PS4: `queue_list`, `queue_add`, `queue_pause`, `queue_resume`,
//! `queue_remove`, `queue_move`, `queue_wait`. Every client of this engine sees the same queue.

use std::time::Duration;

use serde_json::{json, Value};
use tokio::time::Instant;

use super::route::{flag, route, text, whole};
use super::{console, object, Args, Kind, ToolCtx, ToolDef, ToolOutput, ToolResult};
use crate::mcp::encode_component;

/// How often `queue_wait` looks.
const POLL_EVERY: Duration = Duration::from_secs(2);
const MAX_WAIT_S: u64 = 600;
/// A client with a 60 s limit on a tool call must get an answer from a call with no `timeout_s`.
const DEFAULT_WAIT_S: u64 = 30;

fn item_id() -> Value {
    text("The item's id, from queue_add or queue_list.")
}

pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "queue_list",
            title: "See the queue",
            description: "The engine's queue: `items` in order with each one's status (queued, \
                          running, paused, done, failed, cancelled, interrupted), `code` saying \
                          why it ended (already_installed, install_failed, ...), and for each PS4 \
                          whether it runs or what it waits for (`waiting_for`: other_work, \
                          console, settle). Leave `console` out for every PS4.",
            kind: Kind::Read,
            schema: object(
                json!({ "console": text("Only this PS4's queue: its address.") }),
                &[],
            ),
            run: route!(path: "/api/queue", done: "The queue."),
        },
        ToolDef {
            name: "queue_add",
            title: "Add to the queue",
            description: "Adds an upload, an archive or an install to a PS4's queue. It runs in its turn, one \
                          at a time, after anything else using that PS4 ends, and the queue \
                          survives an engine restart. `kind` upload: `request` {src, dest} (a \
                          file or folder on the engine's computer, a PS4 folder); an upload \
                          replaces files of the same names, so confirm first if some may be \
                          there. `kind` archive: `request` {archive, dest, password?, excludes?} \
                          (a .zip, .7z, .rar or tar on the engine's computer, extracted into the \
                          PS4 folder on the way; `excludes`: patterns of files to leave out, as \
                          for upload_archive; a password stays in memory only). `kind` install: `request` \
                          {src} (a .pkg on the engine's computer, a remote:// package on a saved \
                          source, or an http(s) link) or {path} (a .pkg on the PS4). A failed \
                          item is not retried by itself.",
            kind: Kind::Destructive { idempotent: false },
            schema: object(
                json!({
                    "console": console(),
                    "kind": {
                        "type": "string",
                        "enum": ["upload", "archive", "install"],
                        "description": "What to run.",
                    },
                    "request": {
                        "type": "object",
                        "description": "upload: {src, dest}; archive: {archive, dest, \
                                        password?, excludes?}; install: {src} or {path}.",
                    },
                    "label": text("A name to show for it. Left out, the file's name."),
                    "position": whole(
                        "Its place among the PS4's waiting items, from 0. Left out, the end.",
                    ),
                }),
                &["console", "kind", "request"],
            ),
            run: route!(method: "POST", path: "/api/queue", done: "Added to the queue."),
        },
        ToolDef {
            name: "queue_pause",
            title: "Pause a queue item",
            description: "A waiting item is skipped until resumed. A running upload stops, keeps \
                          what landed and says paused a moment later. A running install cannot \
                          pause.",
            kind: Kind::Write { idempotent: true },
            schema: object(json!({ "id": item_id() }), &["id"]),
            run: route!(method: "POST", path: "/api/queue/{id}/pause", done: "Paused."),
        },
        ToolDef {
            name: "queue_resume",
            title: "Resume a queue item",
            description: "Puts a paused, failed, cancelled or interrupted item back in line: an \
                          upload picks up what already landed, an install runs again from the \
                          start. After `interrupted` on an install, check the PS4 first: it may \
                          have gone on by itself. `reinstall: true` on an install that ended \
                          already_installed uninstalls that game first (its saves stay): confirm \
                          with the user before that. `over: true` there installs a backport over \
                          that game instead, uninstalling nothing; the PS4 can still refuse.",
            kind: Kind::Destructive { idempotent: false },
            schema: object(
                json!({
                    "id": item_id(),
                    "reinstall": flag(
                        "Uninstall the game the PS4 already has, then install again.",
                    ),
                    "over": flag("Install over the game the PS4 already has (a backport)."),
                }),
                &["id"],
            ),
            run: route!(method: "POST", path: "/api/queue/{id}/resume", done: "Back in line."),
        },
        ToolDef {
            name: "queue_remove",
            title: "Remove a queue item",
            description: "Removes an item that is not running. A running upload needs \
                          `cancel: true`, which stops it; what landed stays on the PS4. A \
                          running install cannot be removed.",
            kind: Kind::Write { idempotent: false },
            schema: object(
                json!({
                    "id": item_id(),
                    "cancel": flag("Also stop it if it is running."),
                }),
                &["id"],
            ),
            run: route!(method: "POST", path: "/api/queue/{id}/remove", done: "Removed."),
        },
        ToolDef {
            name: "queue_move",
            title: "Move a queue item",
            description: "Gives a waiting item a new place among its PS4's waiting items.",
            kind: Kind::Write { idempotent: true },
            schema: object(
                json!({
                    "id": item_id(),
                    "position": whole("The new place, from 0. Past the end means the end."),
                }),
                &["id", "position"],
            ),
            run: route!(method: "POST", path: "/api/queue/{id}/move", done: "Moved."),
        },
        ToolDef {
            name: "queue_wait",
            title: "Wait for a queue item",
            description: "Waits until an item has ended or paused, or for `timeout_s`, and \
                          answers with how it stands. `finished: false` means it still waits or \
                          runs: call again.",
            kind: Kind::Read,
            schema: object(
                json!({
                    "id": item_id(),
                    "timeout_s": {
                        "type": "integer",
                        "minimum": 0,
                        "maximum": MAX_WAIT_S,
                        "description": "Longest to wait, in seconds. Default 30. Keep it under \
                                        your client's limit on a tool call.",
                    },
                }),
                &["id"],
            ),
            run: |ctx, args| Box::pin(wait(ctx, args)),
        },
    ]
}

/// The item will not move without someone asking.
fn is_settled(item: &Value) -> bool {
    !matches!(
        item.get("status").and_then(Value::as_str),
        Some("queued" | "running")
    )
}

fn describe(id: &str, item: &Value) -> String {
    let field = |name: &str| item.get(name).and_then(Value::as_str);
    let mut line = format!("Item {id}: {}.", field("status").unwrap_or("unknown"));
    if let Some(error) = field("error") {
        line.push(' ');
        line.push_str(error);
    }
    line
}

async fn wait(ctx: ToolCtx, args: Args) -> ToolResult {
    let id = args.required("id")?;
    let path = format!("/api/queue/{}", encode_component(id));
    let limit = Duration::from_secs(
        args.number("timeout_s")
            .unwrap_or(DEFAULT_WAIT_S)
            .min(MAX_WAIT_S),
    );
    let started = Instant::now();
    loop {
        let item = ctx.get(&path, &[]).await?;
        let waited = started.elapsed();
        let finished = is_settled(&item);
        if finished || waited >= limit {
            return Ok(ToolOutput::ok(
                describe(id, &item),
                json!({
                    "id": id,
                    "finished": finished,
                    "waited_s": waited.as_secs(),
                    "item": item,
                }),
            ));
        }
        tokio::time::sleep(POLL_EVERY.min(limit - waited)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_item_reads_in_one_line_and_waits_until_it_settles() {
        let failed = json!({"status": "failed", "error": "no room"});
        assert_eq!(describe("q1", &failed), "Item q1: failed. no room");
        assert!(is_settled(&failed));
        assert!(is_settled(&json!({"status": "paused"})));
        assert!(!is_settled(&json!({"status": "running"})));
        assert!(!is_settled(&json!({"status": "queued"})));
    }
}
