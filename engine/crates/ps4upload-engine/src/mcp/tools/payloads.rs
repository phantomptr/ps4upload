//! Payloads, sent to the PS4's ELF loader (GoldHEN's, port 9021 by default):
//! `payloads_send`, `payloads_send_helper`, `payloads_stop_helper`.

use serde_json::{json, Value};

use super::route::{flag, route, text, Route};
use super::{console, object, Args, Kind, ToolCtx, ToolDef, ToolOutput, ToolResult};

fn port_argument() -> Value {
    json!({
        "type": "integer",
        "minimum": 1,
        "maximum": 65535,
        "description": "The loader's port. Default 9021 (the ELF loader); GoldHEN's own loader is \
                        9090.",
    })
}

pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "payloads_catalog",
            title: "Known PS4 payloads",
            description: "A short list of known PS4 payloads, each with its project and release \
                          pages. A list of links: nothing in it is downloaded by itself. One \
                          with an `asset_hint` can be downloaded with \
                          payloads_source_download (its `id`).",
            kind: Kind::Read,
            schema: object(json!({}), &[]),
            run: route!(path: "/api/payloads/catalog", done: "The known PS4 payloads."),
        },
        ToolDef {
            name: "payloads_sources",
            title: "Payload sources",
            description: "The payload sources the user added (GitHub or Gitea repositories), \
                          each with its downloaded versions on the engine's computer and the one \
                          in use (`current`, whose `path` payloads_send takes).",
            kind: Kind::Read,
            schema: object(json!({}), &[]),
            run: route!(path: "/api/payloads/sources", done: "The payload sources."),
        },
        ToolDef {
            name: "payloads_source_download",
            title: "Download a payload source's release",
            description:
                "Downloads the newest release's .elf or .bin of a payload source the user \
                          added, or of a payload in payloads_catalog (or the release `tag`), to the engine's computer; it becomes the \
                          current version and the copy before it is kept for a rollback. Sends \
                          nothing to a PS4.",
            kind: Kind::Destructive { idempotent: true },
            schema: object(
                json!({
                    "id": text("The id, from payloads_sources or payloads_catalog."),
                    "tag": text("A release's tag; left out, the newest."),
                    "file": text("One of that release's files; left out, the usual one."),
                }),
                &["id"],
            ),
            run: route!(method: "POST", path: "/api/payloads/sources/{id}/download", done: "Downloaded."),
        },
        ToolDef {
            name: "payloads_updates",
            title: "Payload updates",
            description: "The last update check: for each payload source with a download, the \
                          version here, the newest release and whether it is newer.",
            kind: Kind::Read,
            schema: object(json!({}), &[]),
            run: route!(path: "/api/payloads/updates", done: "The last update check."),
        },
        ToolDef {
            name: "payloads_updates_check",
            title: "Check payload updates",
            description: "Reads each downloaded payload source's newest release now and says \
                          which are newer than the copy here. Downloads nothing.",
            kind: Kind::Write { idempotent: true },
            schema: object(json!({}), &[]),
            run: route!(method: "POST", path: "/api/payloads/updates/check", done: "Checked."),
        },
        ToolDef {
            name: "payloads_rollback",
            title: "Roll a payload back",
            description: "Makes the kept copy before the current one (or the version `tag`) of a \
                          payload source current again. Sends nothing to a PS4.",
            kind: Kind::Write { idempotent: false },
            schema: object(
                json!({
                    "id": text("The source's id, from payloads_sources."),
                    "tag": text("A kept version's tag; left out, the one before the current."),
                }),
                &["id"],
            ),
            run: route!(method: "POST", path: "/api/payloads/sources/{id}/rollback", done: "Rolled back."),
        },
        ToolDef {
            name: "payloads_send",
            title: "Send a payload to a PS4",
            description: "Sends a payload (.elf or .bin, at most 64 MiB) from the engine's \
                          computer to the PS4's loader, which runs it at once. A payload can do \
                          anything on the PS4: only send what the user asked for, and confirm \
                          first. With `wait_for_install` nothing is sent yet: it answers with a \
                          `job_id`, and the payload goes once when no install runs or waits its \
                          turn on that PS4, whether those worked or not. payloads_waiting follows \
                          it, payloads_waiting_cancel stops it until the send begins. Only the \
                          state `sent` means sent; `unknown` means the send broke midway: look at \
                          the PS4 before sending it again. Waiting payloads are gone when the \
                          engine restarts. The PS4Upload helper can't wait.",
            kind: Kind::Destructive { idempotent: false },
            schema: object(
                json!({
                    "console": console(),
                    "path": text("The .elf or .bin on the engine's computer: its full path."),
                    "port": port_argument(),
                    "raw": flag(
                        "Send the ELF loader as raw code, for GoldHEN's port 9090 where an ELF \
                         sent there never opens port 9021 (older GoldHEN versions start raw code \
                         only). Only for the ELF loader's file: the engine's own, or one \
                         downloaded in Payloads. Not for port 9021.",
                    ),
                    "wait_for_install": flag(
                        "Wait until no install runs or waits its turn on that PS4, then send once.",
                    ),
                    "wait_s": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": crate::payload_wait::MAX_WAIT_S,
                        "description": "With `wait_for_install`: give up after this many seconds. \
                                        Default 3600.",
                    },
                    "only_if_running": text(
                        "With `wait_for_install`: a title ID, like CUSA00001. When the time to \
                         send comes and that is not the running game, the job ends as cancelled.",
                    ),
                }),
                &["console", "path"],
            ),
            run: |ctx, args| {
                const NOW: Route = Route {
                    method: "POST",
                    path: "/api/ps4/payloads/send",
                    done: "Payload sent.",
                    ..Route::DEFAULT
                };
                const LATER: Route = Route {
                    done: "Nothing is sent yet: it goes when that PS4 has no install any more.",
                    ..NOW
                };
                let waits = args.flag("wait_for_install") == Some(true);
                Box::pin(super::route::run(ctx, args, if waits { &LATER } else { &NOW }))
            },
        },
        ToolDef {
            name: "payloads_waiting",
            title: "Payloads that wait for an install",
            description: "The payloads sent with `wait_for_install`: the ones that wait, and the \
                          ones that ended lately, each with its state, what it waits for and why \
                          it ended. Asks no PS4.",
            kind: Kind::Read,
            schema: object(json!({}), &[]),
            run: route!(path: "/api/ps4/payloads/waiting", done: "The waiting payloads."),
        },
        ToolDef {
            name: "payloads_waiting_cancel",
            title: "Cancel a waiting payload",
            description: "Ends a payload that still waits for an install; nothing is sent then. \
                          `cancelled: false` means it is being sent or is over.",
            kind: Kind::Write { idempotent: true },
            schema: object(
                json!({ "id": text("The `job_id` payloads_send answered with.") }),
                &["id"],
            ),
            run: route!(
                method: "POST",
                path: "/api/ps4/payloads/waiting/{id}/cancel",
                in_query: true,
                done: "Asked it to stop."
            ),
        },
        ToolDef {
            name: "payloads_send_helper",
            title: "Send the PS4Upload helper",
            description: "Sends the PS4Upload helper built into this engine to a PS4's loader. A \
                          helper already running there is stopped first, which ends what it is \
                          doing (uploads, installs): confirm with the user first.",
            kind: Kind::Destructive { idempotent: false },
            schema: object(
                json!({ "console": console(), "port": port_argument() }),
                &["console"],
            ),
            run: |ctx, args| Box::pin(send_helper(ctx, args)),
        },
        ToolDef {
            name: "payloads_stop_helper",
            title: "Stop the PS4Upload helper",
            description: "Asks the PS4Upload helper on a PS4 to exit (the PS4 stays on). What it \
                          is doing stops, and nothing reaches that PS4 until the helper is sent \
                          again: confirm with the user first.",
            kind: Kind::Destructive { idempotent: true },
            schema: object(json!({ "console": console() }), &["console"]),
            run: route!(method: "POST", path: "/api/ps4/shutdown", in_query: true, done: "The helper was asked to exit."),
        },
    ]
}

async fn send_helper(ctx: ToolCtx, args: Args) -> ToolResult {
    let mut query = vec![("host", args.required("console")?.to_string())];
    if let Some(port) = args.number("port") {
        query.push(("port", port.to_string()));
    }
    let answer = ctx.post_query("/api/payload/send", &query).await?;
    let summary = match answer.get("status").and_then(Value::as_str) {
        Some(status) if !status.is_empty() => format!("Helper sent: {status}"),
        _ => "Helper sent.".to_string(),
    };
    Ok(ToolOutput::ok(summary, answer))
}

#[cfg(test)]
mod tests {
    use super::super::find;

    #[test]
    fn the_library_tools_say_what_they_can_do() {
        for (name, read_only, destructive) in [
            ("payloads_catalog", true, false),
            ("payloads_sources", true, false),
            ("payloads_updates", true, false),
            ("payloads_updates_check", false, false),
            ("payloads_rollback", false, false),
            ("payloads_source_download", false, true),
        ] {
            let v = find(name).unwrap().kind.annotations();
            assert_eq!(v["readOnlyHint"].as_bool(), Some(read_only), "{name}");
            assert_eq!(v["destructiveHint"].as_bool(), Some(destructive), "{name}");
        }
    }
}
