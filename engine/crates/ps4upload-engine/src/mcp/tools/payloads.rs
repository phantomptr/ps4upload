//! Payloads, sent to the PS4's ELF loader (GoldHEN's, port 9021 by default):
//! `payloads_send`, `payloads_send_helper`, `payloads_stop_helper`.

use serde_json::{json, Value};

use super::route::{route, text};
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
            name: "payloads_send",
            title: "Send a payload to a PS4",
            description: "Sends a payload (.elf or .bin, at most 64 MiB) from the engine's \
                          computer to the PS4's loader, which runs it at once. A payload can do \
                          anything on the PS4: only send what the user asked for, and confirm \
                          first.",
            kind: Kind::Destructive { idempotent: false },
            schema: object(
                json!({
                    "console": console(),
                    "path": text("The .elf or .bin on the engine's computer: its full path."),
                    "port": port_argument(),
                }),
                &["console", "path"],
            ),
            run: route!(method: "POST", path: "/api/ps4/payloads/send", done: "Payload sent."),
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
