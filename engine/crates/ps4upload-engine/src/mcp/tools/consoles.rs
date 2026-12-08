//! Finding PS4s and their helper: `consoles_discover`, `consoles_status`, `consoles_pair`.

use serde_json::{json, Value};

use super::route::{route, text};
use super::{console, object, Args, Kind, ToolCtx, ToolDef, ToolOutput, ToolResult};

pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "consoles_discover",
            title: "Find PS4s on the network",
            description: "Asks the local network which PS4s are there (the PS4's own discovery, \
                          UDP 987), with each one's address, name, firmware and whether it is on \
                          or in rest mode. A PS4 on another network will not answer.",
            kind: Kind::Read,
            schema: object(
                json!({
                    "timeout_ms": {
                        "type": "integer",
                        "minimum": 100,
                        "maximum": 5000,
                        "description": "How long to listen for answers, in ms. Default 1500.",
                    },
                    "subnets": {
                        "type": "string",
                        "description": "More private /24 networks to ask every address of, \
                                        comma-separated, like 192.168.1.0/24. The engine's own \
                                        networks are always asked; this is for an engine not on \
                                        the PS4's network itself.",
                    },
                }),
                &[],
            ),
            run: |ctx, args| Box::pin(discover(ctx, args)),
        },
        ToolDef {
            name: "consoles_status",
            title: "PS4 helper status",
            description: "Whether the PS4Upload helper runs on a PS4 and answers this engine: its \
                          version, the PS4's firmware and model. A failure's `reason` says why not \
                          (helper_not_running, not_paired, unreachable).",
            kind: Kind::Read,
            schema: object(json!({ "console": console() }), &["console"]),
            run: route!(path: "/api/ps4/status", done: "The helper answers."),
        },
        ToolDef {
            name: "consoles_pair",
            title: "Pair with a PS4's helper",
            description: "Pairs this engine with a helper it did not send itself, with the code \
                          the PS4 shows on the TV. Ask the user for the code.",
            kind: Kind::Write { idempotent: true },
            schema: object(
                json!({
                    "console": console(),
                    "code": text("The code the PS4 shows on the TV."),
                }),
                &["console", "code"],
            ),
            run: route!(method: "POST", path: "/api/ps4/pair", done: "Paired."),
        },
    ]
}

async fn discover(ctx: ToolCtx, args: Args) -> ToolResult {
    let mut query: Vec<(&str, String)> = args
        .number("timeout_ms")
        .map(|ms| vec![("timeout_ms", ms.to_string())])
        .unwrap_or_default();
    if let Some(nets) = args.text("subnets") {
        query.push(("subnets", nets.to_string()));
    }
    let answer = ctx.get("/api/consoles/discover", &query).await?;
    let found = answer
        .get("consoles")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    let summary = if found == 0 {
        "No PS4 answered. It may be off (not in rest mode), on another network, or its network \
         discovery may be blocked: the user can give its address instead."
            .to_string()
    } else {
        format!("{found} PS4(s) answered.")
    };
    Ok(ToolOutput::ok(summary, answer))
}
