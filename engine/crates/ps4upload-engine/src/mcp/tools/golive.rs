//! Go live: `golive_status`, `golive_start`, `golive_stop`, `golive_destination_remove`. Stream
//! keys stay in the engine: `golive_status` shows only each one's last four characters.

use serde_json::{json, Value};

use super::route::{route, text, whole};
use super::{object, Args, Kind, ToolCtx, ToolDef, ToolOutput, ToolResult};

pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "golive_status",
            title: "Go live",
            description: "Whether the Remote Play session is streaming to other sites, the saved \
                          destinations (each key shown only by its last four characters), what \
                          each site allows, and whether ffmpeg is there.",
            kind: Kind::Read,
            schema: object(json!({}), &[]),
            run: route!(path: "/api/stream/status", done: "Go live."),
        },
        ToolDef {
            name: "golive_start",
            title: "Start going live",
            description: "Streams the running Remote Play session to saved destinations, in \
                          public: confirm with the user first, and name the sites. Needs ffmpeg \
                          (golive_status says; POST /api/stream/tools/ffmpeg/install fetches it) \
                          and a running session. Destinations are added in the app or by POST \
                          /api/stream/destinations.",
            kind: Kind::Destructive { idempotent: false },
            schema: object(
                json!({
                    "destinations": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "The destinations' ids, from golive_status.",
                    },
                    "audio_kbps": whole("Audio bitrate in kilobits per second. Left out, the default."),
                }),
                &["destinations"],
            ),
            run: |ctx, args| Box::pin(golive_start(ctx, args)),
        },
        ToolDef {
            name: "golive_stop",
            title: "Stop going live",
            description: "Stops streaming to other sites. The Remote Play session goes on.",
            kind: Kind::Write { idempotent: true },
            schema: object(json!({}), &[]),
            run: route!(method: "POST", path: "/api/stream/stop", done: "No longer live."),
        },
        ToolDef {
            name: "golive_destination_remove",
            title: "Remove a Go live destination",
            description: "Forgets a saved destination and its stream key.",
            kind: Kind::Destructive { idempotent: true },
            schema: object(
                json!({ "id": text("The destination's id, from golive_status.") }),
                &["id"],
            ),
            run: route!(
                method: "DELETE",
                path: "/api/stream/destinations/{id}",
                done: "Removed it.",
            ),
        },
    ]
}

async fn golive_start(ctx: ToolCtx, args: Args) -> ToolResult {
    let ids: Vec<Value> = args
        .value("destinations")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if ids.is_empty() {
        return Err(ToolOutput::error(
            "Name at least one destination: golive_status lists them.",
        ));
    }
    let destinations: Vec<Value> = ids.iter().map(|id| json!({ "key_id": id })).collect();
    let mut body = json!({ "destinations": destinations });
    if let Some(audio) = args.number("audio_kbps") {
        body["audio_kbps"] = json!(audio);
    }
    let answer = ctx.post("/api/stream/start", &body).await?;
    Ok(ToolOutput::ok("Live.", answer))
}
