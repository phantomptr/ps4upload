//! Finding PS4s and their helper: `consoles_discover`, `consoles_status`, `consoles_pair`, and the
//! devices that use one: `devices_list`. The saved list's answer for `consoles_list` (care.rs).

use serde_json::{json, Value};

use super::route::{route, text};
use super::{console, object, Args, Kind, ToolCtx, ToolDef, ToolOutput, ToolResult};

pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "consoles_discover",
            title: "Find PS4s on the network",
            description:
                "Asks the local network which PS4s are there (the PS4's own discovery, and \
                          the PS4Upload helper's port), with each one's address, name, firmware, \
                          whether it is on or in rest mode, and whether the helper runs \
                          (helper_running). A PS4 on another network will not answer.",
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
                          version, the PS4's firmware and model. `paired` false: it runs but has \
                          not let this engine in, and `why` says what is needed (code: the code on \
                          the TV; approval: an Allow on another device; closed: the helper sent \
                          again; blocked: an unblock). A failure's `reason` says why not \
                          (helper_not_running, unreachable).",
            kind: Kind::Read,
            schema: object(json!({ "console": console() }), &["console"]),
            run: route!(path: "/api/ps4/status", done: "The helper answers."),
        },
        ToolDef {
            name: "devices_list",
            title: "Devices on a PS4",
            description: "The computers and phones using a PS4 through PS4Upload: which are \
                          connected now, what each is doing, and any that ask to connect. \
                          supported false: the helper there is too old to say.",
            kind: Kind::Read,
            schema: object(json!({ "console": console() }), &["console"]),
            run: route!(path: "/api/mesh/state", done: "The PS4's devices."),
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

/// `consoles_list`: the saved PS4s, and the one a call that names no PS4 goes to (lib.rs
/// `need_addr`): the only saved PS4, when exactly one is saved.
pub(super) async fn saved(ctx: ToolCtx, _args: Args) -> ToolResult {
    let mut answer = ctx.get("/api/consoles/shared", &[]).await?;
    let consoles: Vec<crate::shared_consoles::SavedConsole> = answer
        .get("consoles")
        .cloned()
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default();
    let sole = crate::shared_consoles::sole_addr_of(&consoles);
    let summary = match &sole {
        Some(addr) => format!(
            "{} saved PS4(s). A call that names no PS4 goes to {addr}, the only one saved.",
            consoles.len()
        ),
        None if consoles.is_empty() => "No PS4 is saved: name the PS4 in each call.".to_string(),
        None => format!("{} saved PS4s: name the PS4 in each call.", consoles.len()),
    };
    if let Some(fields) = answer.as_object_mut() {
        fields.insert(
            "default_source".into(),
            json!(if sole.is_some() {
                "only_saved_console"
            } else {
                "none"
            }),
        );
        fields.insert("default_console".into(), json!(sole));
    }
    Ok(ToolOutput::ok(summary, answer))
}
