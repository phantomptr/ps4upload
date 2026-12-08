//! Uploads from the engine's computer to a PS4: `upload_file`, `upload_dir`, `transfers_list`,
//! `transfers_wait`, `transfers_cancel`, `transfers_retry`. An upload is a transfer on the engine's
//! queue: it answers at once with its `id`, and `transfers_wait` follows it.

use std::path::Path;
use std::time::Duration;

use serde_json::{json, Value};
use tokio::time::Instant;

use super::route::{route, text};
use super::{console, object, Args, Kind, ToolCtx, ToolDef, ToolOutput, ToolResult};
use crate::mcp::encode_component;

/// How often `transfers_wait` looks.
const POLL_EVERY: Duration = Duration::from_secs(1);
/// Longest `transfers_wait`. Many clients give up on a tool call long before this.
pub(super) const MAX_WAIT_S: u64 = 600;
/// A client with a 60 s limit on a tool call must get an answer from a call with no `timeout_s`.
pub(super) const DEFAULT_WAIT_S: u64 = 30;

/// The states a transfer ends in.
const ENDED: [&str; 3] = ["done", "failed", "cancelled"];

fn transfer_id() -> Value {
    text("The transfer's id, from upload_file, upload_dir or transfers_list.")
}

pub(super) fn timeout_argument() -> Value {
    json!({
        "type": "integer",
        "minimum": 0,
        "maximum": MAX_WAIT_S,
        "description": "Longest to wait, in seconds. Default 30. Keep it under your client's \
                        limit on a tool call.",
    })
}

fn upload_schema(src: &'static str, dest: &'static str) -> Value {
    object(
        json!({
            "console": console(),
            "src": text(src),
            "dest": text(dest),
        }),
        &["console", "src", "dest"],
    )
}

pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "upload_file",
            title: "Upload a file to a PS4",
            description: "Sends one file from the computer the engine runs on into a folder on a \
                          PS4, under its own name. It replaces a file of that name already there, \
                          so check first (files_stat) and confirm with the user if one may be. \
                          Answers with the transfer's `id`: transfers_wait follows it.",
            kind: Kind::Destructive { idempotent: false },
            schema: upload_schema(
                "The file on the engine's computer: its full path.",
                "The folder on the PS4 it goes into, absolute, like /data/pkg.",
            ),
            run: |ctx, args| Box::pin(upload(ctx, args, false)),
        },
        ToolDef {
            name: "upload_dir",
            title: "Upload a folder to a PS4",
            description: "Sends a folder and everything in it from the computer the engine runs \
                          on into a folder on a PS4. Files of the same names there are replaced, \
                          so confirm with the user first. Answers with the transfer's `id`: \
                          transfers_wait follows it.",
            kind: Kind::Destructive { idempotent: false },
            schema: upload_schema(
                "The folder on the engine's computer: its full path.",
                "The folder on the PS4 it goes into, absolute.",
            ),
            run: |ctx, args| Box::pin(upload(ctx, args, true)),
        },
        ToolDef {
            name: "transfers_list",
            title: "List uploads",
            description: "The engine's uploads and how each stands: queued, running, done, failed \
                          or cancelled, with bytes and files done and the speed.",
            kind: Kind::Read,
            schema: object(json!({}), &[]),
            run: route!(path: "/api/transfers", done: "The uploads."),
        },
        ToolDef {
            name: "transfers_wait",
            title: "Wait for an upload",
            description: "Waits until an upload ends, or for `timeout_s`, and answers with its \
                          state. `finished: false` means it still runs: call again. A failed \
                          upload is a finished one: its `error` says why, and transfers_retry \
                          resumes it.",
            kind: Kind::Read,
            schema: object(
                json!({ "id": transfer_id(), "timeout_s": timeout_argument() }),
                &["id"],
            ),
            run: |ctx, args| Box::pin(wait(ctx, args)),
        },
        ToolDef {
            name: "transfers_cancel",
            title: "Cancel an upload",
            description: "Stops an upload. What was sent stays on the PS4, so transfers_retry can \
                          resume it later.",
            kind: Kind::Write { idempotent: true },
            schema: object(json!({ "id": transfer_id() }), &["id"]),
            run: route!(method: "POST", path: "/api/transfers/{id}/cancel", done: "Upload cancelled."),
        },
        ToolDef {
            name: "transfers_retry",
            title: "Retry an upload",
            description: "Starts a failed or cancelled upload again. It resumes from what is \
                          already on the PS4.",
            kind: Kind::Write { idempotent: false },
            schema: object(json!({ "id": transfer_id() }), &["id"]),
            run: route!(method: "POST", path: "/api/transfers/{id}/retry", done: "Upload started again: transfers_wait follows it."),
        },
    ]
}

async fn upload(ctx: ToolCtx, args: Args, folder: bool) -> ToolResult {
    let src = args.required("src")?;
    // The engine runs here: what `src` is can be told before the PS4 is asked anything.
    let local = Path::new(src);
    if local.is_absolute() && local.exists() && local.is_dir() != folder {
        return Err(ToolOutput::error(if folder {
            format!("{src} is a file: upload_file sends a file.")
        } else {
            format!("{src} is a folder: upload_dir sends a folder.")
        }));
    }
    let body = json!({
        "addr": args.required("console")?,
        "src": src,
        "dest": args.required("dest")?,
    });
    let answer = ctx.post("/api/transfers", &body).await?;
    let summary = match answer.get("id").and_then(Value::as_str) {
        Some(id) => format!("Upload queued as transfer {id}: transfers_wait follows it."),
        None => "Upload queued.".to_string(),
    };
    Ok(ToolOutput::ok(summary, answer))
}

/// One transfer from the list, by id.
fn find_transfer<'a>(list: &'a Value, id: &str) -> Option<&'a Value> {
    list.get("transfers")?
        .as_array()?
        .iter()
        .find(|t| t.get("id").and_then(Value::as_str) == Some(id))
}

fn state_of(transfer: &Value) -> &str {
    transfer
        .get("state")
        .and_then(Value::as_str)
        .unwrap_or("unknown")
}

async fn wait(ctx: ToolCtx, args: Args) -> ToolResult {
    let id = args.required("id")?.to_string();
    let limit = Duration::from_secs(
        args.number("timeout_s")
            .unwrap_or(DEFAULT_WAIT_S)
            .min(MAX_WAIT_S),
    );
    let started = Instant::now();
    loop {
        let list = ctx.get("/api/transfers", &[]).await?;
        let Some(transfer) = find_transfer(&list, &id).cloned() else {
            return Err(ToolOutput::error(format!(
                "There is no transfer {}: transfers_list shows them.",
                encode_component(&id)
            )));
        };
        let waited = started.elapsed();
        let finished = ENDED.contains(&state_of(&transfer));
        if finished || waited >= limit {
            let summary = if finished {
                describe(&id, &transfer)
            } else {
                format!(
                    "Transfer {id} is still {} after {} s. Call transfers_wait again to keep \
                     waiting.",
                    state_of(&transfer),
                    waited.as_secs()
                )
            };
            return Ok(ToolOutput::ok(
                summary,
                json!({
                    "id": id,
                    "finished": finished,
                    "waited_s": waited.as_secs(),
                    "transfer": transfer,
                }),
            ));
        }
        tokio::time::sleep(POLL_EVERY.min(limit - waited)).await;
    }
}

/// One line about a transfer.
fn describe(id: &str, transfer: &Value) -> String {
    match state_of(transfer) {
        "failed" => format!(
            "Transfer {id} failed: {}",
            transfer
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("no error given")
        ),
        "done" => format!("Transfer {id} is done."),
        "cancelled" => format!("Transfer {id} was cancelled."),
        other => {
            let number = |name: &str| transfer.get(name).and_then(Value::as_u64).unwrap_or(0);
            let (done, total) = (number("bytes_done"), number("bytes_total"));
            match done.saturating_mul(100).checked_div(total) {
                Some(percent) => format!("Transfer {id} is {other}: {percent} % done."),
                None => format!("Transfer {id} is {other}."),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_transfer_reads_in_one_line() {
        assert_eq!(
            describe("t", &json!({"state": "failed", "error": "disk full"})),
            "Transfer t failed: disk full"
        );
        assert_eq!(
            describe("t", &json!({"state": "done"})),
            "Transfer t is done."
        );
        assert_eq!(
            describe(
                "t",
                &json!({"state": "running", "bytes_done": 25, "bytes_total": 100})
            ),
            "Transfer t is running: 25 % done."
        );
        assert_eq!(
            describe("t", &json!({"state": "queued"})),
            "Transfer t is queued."
        );
    }

    #[test]
    fn a_transfer_is_found_by_its_id() {
        let list = json!({"transfers": [{"id": "a"}, {"id": "b", "state": "done"}]});
        assert_eq!(state_of(find_transfer(&list, "b").unwrap()), "done");
        assert!(find_transfer(&list, "c").is_none());
        assert!(find_transfer(&json!({}), "a").is_none());
    }
}
