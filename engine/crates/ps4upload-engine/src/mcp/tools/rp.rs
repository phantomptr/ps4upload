//! Remote Play: `rp_session`, `rp_start`, `rp_stop`, `rp_settings`, `rp_passcode`, `rp_keyboard`,
//! `rp_frame`, `rp_input`, `rp_input_release`, `rp_controller`, `rp_pair_attempts` (`rp_sequence`
//! and `rp_wait` are in rp_auto.rs). The routes are in API.md, "Remote Play".
//!
//! A session id guards the routes: they refuse a session that is not the one running, so input
//! can never reach a stream it was not meant for. `rp_input` therefore wants its session named, as
//! the route does. A frame or a release cannot do harm, so those find the running session when
//! left to. Not tried on a PS4 yet.

use serde_json::{json, Value};

use super::route::{flag, text};
use super::{object, Args, Kind, ToolCtx, ToolDef, ToolOutput, ToolResult};

/// A picture the size a model reads well and a client carries easily.
const DEFAULT_MAX_WIDTH: u64 = 1280;
/// How long a session started here waits for a call when no app page shows it.
const DEFAULT_KEEP_ALIVE_S: u64 = 300;

const BUTTONS: [&str; 16] = [
    "cross", "circle", "square", "triangle", "up", "down", "left", "right", "l1", "r1", "l3", "r3",
    "options", "share", "touchpad", "ps",
];

/// `value` without its null fields (an object), as a route's body.
pub(super) fn without_nulls(mut value: Value) -> Value {
    if let Some(fields) = value.as_object_mut() {
        fields.retain(|_, v| !v.is_null());
    }
    value
}

fn console_of_session() -> Value {
    json!({
        "type": "string",
        "description": "The PS4's address, as rp_session shows it. Left out, the one streaming.",
    })
}

fn session_of_console() -> Value {
    json!({
        "type": "integer",
        "minimum": 0,
        "description": "The session id from rp_session. Left out, the running one.",
    })
}

pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "rp_session",
            title: "Remote Play session",
            description: "What Remote Play is streaming now: `addr` and `session` (null when \
                          nothing streams), `phase`, `playing`, `attached` (an app page shows \
                          it), `passcode` (the PS4 waits for the user's sign-in passcode), \
                          `keyboard` (the PS4's on-screen keyboard), and `stats`, the last second \
                          of the stream: frames, loss, round trip and sound. rp_start starts a \
                          stream. `last_session` is how the last one ended: frames, sound frames \
                          and why (`code`).",
            kind: Kind::Read,
            schema: object(json!({}), &[]),
            run: |ctx, args| Box::pin(session(ctx, args)),
        },
        ToolDef {
            name: "rp_start",
            title: "Start Remote Play",
            description: "Starts a Remote Play stream from a paired PS4, or joins the one running \
                          there. A PS4 has one Remote Play slot, so only when the user asked for \
                          a stream. With no app page showing it, it ends after `keep_alive_s` \
                          without a call. `not_registered` means the PS4 is not paired yet (the \
                          user pairs it in the app with the number the PS4 shows). If the PS4 \
                          asks for the user's sign-in passcode, rp_session says `passcode: true`: \
                          ask the user for it and send it with rp_passcode.",
            kind: Kind::Write { idempotent: true },
            schema: object(
                json!({
                    "console": super::console(),
                    "height": {
                        "type": "integer",
                        "enum": [720, 1080],
                        "description": "Picture height: 720, or 1080 on a PS4 Pro. Default 720.",
                    },
                    "fps": {
                        "type": "integer",
                        "enum": [30, 60],
                        "description": "Frames a second. Default 30.",
                    },
                    "keep_alive_s": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": 600,
                        "description": "How long it stays with nobody using it, at most 600 s. \
                                        Default 300.",
                    },
                    "keyboard": flag(
                        "Set it up so rp_keyboard can type into the PS4's on-screen keyboard. \
                         Default true.",
                    ),
                    "wait_s": {
                        "type": "integer",
                        "minimum": 0,
                        "maximum": 60,
                        "description": "Wait up to this long for the first picture, a passcode \
                                        request or a failure. Left out, answers at once.",
                    },
                }),
                &["console"],
            ),
            run: |ctx, args| Box::pin(start(ctx, args)),
        },
        ToolDef {
            name: "rp_stop",
            title: "Stop Remote Play",
            description: "Ends a Remote Play stream, for the app showing it too. The PS4 holds \
                          its Remote Play slot for a short while after. Only when the user asked \
                          for it.",
            kind: Kind::Destructive { idempotent: true },
            schema: object(
                json!({
                    "console": console_of_session(),
                    "session": session_of_console(),
                }),
                &[],
            ),
            run: |ctx, args| Box::pin(stop(ctx, args)),
        },
        ToolDef {
            name: "rp_settings",
            title: "Change a running stream",
            description: "What can change while a stream runs: ask for a keyframe (a full \
                          picture). The picture size and frame rate need rp_stop and rp_start.",
            kind: Kind::Write { idempotent: true },
            schema: object(
                json!({
                    "console": console_of_session(),
                    "session": session_of_console(),
                    "keyframe": flag("Ask the PS4 for a full picture now."),
                }),
                &[],
            ),
            run: |ctx, args| Box::pin(settings(ctx, args)),
        },
        ToolDef {
            name: "rp_passcode",
            title: "Answer the PS4's passcode",
            description: "Sends the user's sign-in passcode (four digits) when rp_session says \
                          `passcode: true`, or `cancel` to end the start. Only a passcode the user \
                          gave you for this. It is passed to the PS4 and not kept.",
            kind: Kind::Write { idempotent: false },
            schema: object(
                json!({
                    "console": console_of_session(),
                    "session": session_of_console(),
                    "digits": text("The passcode: four digits."),
                    "cancel": flag("The user would rather not enter it: the start ends."),
                }),
                &[],
            ),
            run: |ctx, args| Box::pin(passcode(ctx, args)),
        },
        ToolDef {
            name: "rp_keyboard",
            title: "Type on the PS4",
            description: "Types into the PS4's on-screen keyboard while it is open (rp_session \
                          says `keyboard.open`), on a stream started with the keyboard set up.",
            // Can do anything a person at the controller can (buy, delete, sign out): a client
            // that follows the annotations asks first.
            kind: Kind::Destructive { idempotent: false },
            schema: object(
                json!({
                    "console": console_of_session(),
                    "session": session_of_console(),
                    "text": text("The whole text the field should hold."),
                    "accept": flag("Confirm the keyboard, as its Done does."),
                }),
                &[],
            ),
            run: |ctx, args| Box::pin(keyboard(ctx, args)),
        },
        ToolDef {
            name: "rp_frame",
            title: "See the game's picture",
            description: "The stream's picture now, as an image, plus its details: size, \
                          `frame_id`, and `frame_age_ms`, which grows when the stream stalls. It \
                          comes from the app's Remote Play screen showing the stream; with no app \
                          page, from the stream itself through Go live's ffmpeg when it is \
                          installed. At most one at a time and five a second.",
            kind: Kind::Read,
            schema: object(
                json!({
                    "console": console_of_session(),
                    "session": session_of_console(),
                    "format": {
                        "type": "string",
                        "enum": ["jpeg", "png"],
                        "description": "The image's format. Default jpeg.",
                    },
                    "max_width": {
                        "type": "integer",
                        "minimum": 0,
                        "maximum": 7680,
                        "description": "Scale down to at most this many pixels wide, 16 or more. \
                                        Default 1280; 0 for the stream's own size.",
                    },
                    "after": {
                        "type": "string",
                        "description": "A `frame_id` from an earlier frame: wait up to 1.5 s for a \
                                        newer picture than that one.",
                    },
                }),
                &[],
            ),
            run: |ctx, args| Box::pin(frame(ctx, args)),
        },
        ToolDef {
            name: "rp_input",
            title: "Press controller buttons",
            description: "Holds a controller state for a short time, then lets go: buttons, \
                          sticks, triggers. It is one more controller, merged with the user's. A \
                          newer input replaces the held one. It answers when the input is sent, \
                          not when the game reacts: take a newer frame to see what happened. After \
                          a failure, look at a frame before sending it again.",
            // Can do anything a person at the controller can (buy, delete, sign out): a client
            // that follows the annotations asks first.
            kind: Kind::Destructive { idempotent: false },
            schema: object(
                json!({
                    "console": {
                        "type": "string",
                        "description": "The PS4's address, as rp_session shows it.",
                    },
                    "session": {
                        "type": "integer",
                        "minimum": 0,
                        "description": "The session id from rp_session. Another session running \
                                        now refuses the input, and nothing is sent.",
                    },
                    "buttons": {
                        "type": "array",
                        "items": { "type": "string", "enum": BUTTONS },
                        "description": "The buttons to hold.",
                    },
                    "left": stick("The left stick"),
                    "right": stick("The right stick"),
                    "l2": trigger("The left trigger"),
                    "r2": trigger("The right trigger"),
                    "duration_ms": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": 5000,
                        "description": "How long to hold it, in ms. Default 100.",
                    },
                }),
                &["console", "session"],
            ),
            run: |ctx, args| Box::pin(input(ctx, args)),
        },
        ToolDef {
            name: "rp_input_release",
            title: "Let go of the controller",
            description: "Lets go of everything this server's controller holds, at once. The \
                          user's own controller is not touched.",
            kind: Kind::Write { idempotent: true },
            schema: object(
                json!({
                    "console": console_of_session(),
                    "session": session_of_console(),
                }),
                &[],
            ),
            run: |ctx, args| Box::pin(release(ctx, args)),
        },
        ToolDef {
            name: "rp_controller",
            title: "What the controller sends",
            description:
                "What Remote Play sends the PS4's controller, for the running session (or \
                          the last one, `running` false): the app's controller (`page`), this \
                          server's (`automation`), and `sent`, both merged as the PS4 gets them, \
                          with buttons by name, `l2`/`r2` 0-255, sticks, and the trigger peaks \
                          since the session started. `triggers_analog` false means only 0 or 255 \
                          ever came: the triggers act as buttons.",
            kind: Kind::Read,
            schema: object(json!({}), &[]),
            run: |ctx, args| Box::pin(controller(ctx, args)),
        },
        ToolDef {
            name: "rp_pair_attempts",
            title: "Recent pairing tries",
            description: "The last few Remote Play pairing tries since the engine started (newest \
                          last): when, the PS4, whether it paired, the PS4's refusal `code` \
                          (80108b09 is a wrong or expired number) and `reason` (not_answering, \
                          wrong_pin, no_account, refused). Never a PIN or a key.",
            kind: Kind::Read,
            schema: object(json!({}), &[]),
            run: |ctx, args| Box::pin(pair_attempts(ctx, args)),
        },
    ]
}

fn stick(which: &'static str) -> Value {
    json!({
        "type": "array",
        "items": { "type": "number", "minimum": -1, "maximum": 1 },
        "minItems": 2,
        "maxItems": 2,
        "description": format!("{which} as [x, y], each -1 to 1 (right and down are positive)."),
    })
}

fn trigger(which: &'static str) -> Value {
    json!({
        "type": "number",
        "minimum": 0,
        "maximum": 1,
        "description": format!("{which}, 0 to 1."),
    })
}

const NOTHING_STREAMS: &str = "Nothing is streaming. rp_start starts a stream if the user asked \
                               for one; in the app it is Remote Play › Start.";

async fn session(ctx: ToolCtx, _args: Args) -> ToolResult {
    let answer = ctx.get("/api/ps4/rp/session", &[]).await?;
    let summary = match answer.get("addr").and_then(Value::as_str) {
        None => NOTHING_STREAMS.to_string(),
        Some(addr) => {
            let session = answer.get("session").cloned().unwrap_or(Value::Null);
            let phase = answer
                .get("phase")
                .and_then(Value::as_str)
                .unwrap_or("starting");
            let attached = answer.get("attached").and_then(Value::as_bool) == Some(true);
            let passcode = if answer.get("passcode").and_then(Value::as_bool) == Some(true) {
                " The PS4 asks for the user's sign-in passcode: ask the user, then rp_passcode."
            } else {
                ""
            };
            format!(
                "{phase} from {addr}, session {session}. {}{passcode}",
                if attached {
                    "An app page shows it."
                } else {
                    "No app page shows it."
                }
            )
        }
    };
    Ok(ToolOutput::ok(summary, answer))
}

async fn start(ctx: ToolCtx, args: Args) -> ToolResult {
    let body = without_nulls(json!({
        "addr": args.required("console")?,
        "height": args.number("height"),
        "fps": args.number("fps"),
        "keep_alive_s": args.number("keep_alive_s").unwrap_or(DEFAULT_KEEP_ALIVE_S),
        "keyboard": args.value("keyboard").and_then(Value::as_bool).unwrap_or(true),
        "wait_s": args.number("wait_s"),
        "join": true,
    }));
    let answer = ctx.post("/api/ps4/rp/start", &body).await?;
    let summary = if answer.get("passcode").and_then(Value::as_bool) == Some(true) {
        "The PS4 asks for the user's sign-in passcode: ask the user, then send it with \
         rp_passcode."
    } else if answer.get("started").and_then(Value::as_bool) == Some(false) {
        "A stream was already running with this PS4: joined it. rp_session says how it stands."
    } else if answer.get("playing").and_then(Value::as_bool) == Some(true) {
        "Streaming. rp_frame shows the picture."
    } else {
        "Asked for the stream. rp_session says how it stands."
    };
    Ok(ToolOutput::ok(summary, answer))
}

/// The PS4 and session a frame or release is for: as given, or the running one.
async fn target(ctx: &ToolCtx, args: &Args) -> Result<(String, Option<u64>), ToolOutput> {
    let console = args.text("console").map(str::to_string);
    let session = args.number("session");
    if let (Some(console), Some(session)) = (&console, session) {
        return Ok((console.clone(), Some(session)));
    }
    let running = ctx.get("/api/ps4/rp/session", &[]).await?;
    let running_addr = running.get("addr").and_then(Value::as_str);
    let Some(console) = console.or_else(|| running_addr.map(str::to_string)) else {
        return Err(ToolOutput::error(
            "Nothing is streaming, so there is no picture or controller to use. rp_start starts a \
             stream if the user asked for one; in the app it is Remote Play › Start.",
        ));
    };
    // The running session's id says nothing about another PS4: the route answers for that.
    let same = running_addr.is_some_and(|a| a.trim().eq_ignore_ascii_case(console.trim()));
    let running_session = running
        .get("session")
        .and_then(Value::as_u64)
        .filter(|_| same);
    Ok((console, session.or(running_session)))
}

/// Calls a route that names the PS4 and session, found as [`target`] finds them, with the tool's
/// other arguments as its fields.
async fn session_call(
    ctx: &ToolCtx,
    args: &Args,
    path: &str,
    fields: &[&str],
) -> Result<Value, ToolOutput> {
    let (console, session) = target(ctx, args).await?;
    let mut body = without_nulls(json!({ "addr": console, "session": session }));
    for field in fields {
        if let Some(value) = args.value(field) {
            body[*field] = value.clone();
        }
    }
    ctx.post(path, &body).await
}

async fn stop(ctx: ToolCtx, args: Args) -> ToolResult {
    let answer = session_call(&ctx, &args, "/api/ps4/rp/stop", &[]).await?;
    Ok(ToolOutput::ok(
        "Stopped the stream. The PS4 holds its Remote Play slot for a short while.",
        answer,
    ))
}

async fn settings(ctx: ToolCtx, args: Args) -> ToolResult {
    let answer = session_call(&ctx, &args, "/api/ps4/rp/settings", &["keyframe"]).await?;
    Ok(ToolOutput::ok("Changed the stream.", answer))
}

async fn passcode(ctx: ToolCtx, args: Args) -> ToolResult {
    let answer = session_call(&ctx, &args, "/api/ps4/rp/passcode", &["digits", "cancel"]).await?;
    Ok(ToolOutput::ok(
        "Passed that on. rp_session says how the start stands.",
        answer,
    ))
}

async fn keyboard(ctx: ToolCtx, args: Args) -> ToolResult {
    let answer = session_call(&ctx, &args, "/api/ps4/rp/keyboard", &["text", "accept"]).await?;
    Ok(ToolOutput::ok("Sent to the keyboard.", answer))
}

async fn frame(ctx: ToolCtx, args: Args) -> ToolResult {
    let (console, session) = target(&ctx, &args).await?;
    let mut query = vec![
        ("addr", console),
        ("json", "1".to_string()),
        ("format", args.text("format").unwrap_or("jpeg").to_string()),
        (
            "max_width",
            args.number("max_width")
                .unwrap_or(DEFAULT_MAX_WIDTH)
                .to_string(),
        ),
    ];
    if let Some(session) = session {
        query.push(("session", session.to_string()));
    }
    if let Some(after) = args.text("after") {
        query.push(("after", after.to_string()));
    }
    let mut answer = ctx.get("/api/ps4/rp/frame", &query).await?;
    let image = answer
        .as_object_mut()
        .and_then(|fields| fields.remove("image_base64"));
    let Some(Value::String(image)) = image else {
        return Err(ToolOutput::error_with(
            "The engine's answer holds no picture.",
            answer,
        ));
    };
    let mime_type = if answer.get("format").and_then(Value::as_str) == Some("png") {
        "image/png"
    } else {
        "image/jpeg"
    };
    // Kept small, so rp_wait can compare with this picture by its id.
    let kept = super::rp_auto::Frame {
        meta: answer,
        image_base64: image,
        mime_type,
    };
    super::rp_auto::remember(session, &kept);
    let (answer, image) = (kept.meta, kept.image_base64);
    let number = |name: &str| answer.get(name).and_then(Value::as_u64).unwrap_or(0);
    let summary = format!(
        "Frame {} from {}, {}x{}, {} ms old.",
        answer
            .get("frame_id")
            .and_then(Value::as_str)
            .unwrap_or("(no id)"),
        answer
            .get("addr")
            .and_then(Value::as_str)
            .unwrap_or("the PS4"),
        number("width"),
        number("height"),
        number("frame_age_ms"),
    );
    Ok(ToolOutput::ok(summary, answer).with_image(image, mime_type))
}

async fn input(ctx: ToolCtx, args: Args) -> ToolResult {
    let body = without_nulls(json!({
        "addr": args.required("console")?,
        "session": args.number("session"),
        "buttons": args.value("buttons"),
        "left": args.value("left"),
        "right": args.value("right"),
        "l2": args.value("l2"),
        "r2": args.value("r2"),
        "duration_ms": args.number("duration_ms"),
    }));
    let answer = ctx.post("/api/ps4/rp/input", &body).await?;
    let held_for = args.number("duration_ms").unwrap_or(100);
    Ok(ToolOutput::ok(
        format!(
            "Sent, holding for {held_for} ms. That says it was sent, not that the game reacted: \
             take a newer frame to see."
        ),
        answer,
    ))
}

async fn release(ctx: ToolCtx, args: Args) -> ToolResult {
    let (console, session) = target(&ctx, &args).await?;
    let body = without_nulls(json!({ "addr": console, "session": session }));
    let answer = ctx.post("/api/ps4/rp/input/release", &body).await?;
    Ok(ToolOutput::ok("Let go of everything.", answer))
}

async fn controller(ctx: ToolCtx, _args: Args) -> ToolResult {
    let answer = ctx.get("/api/ps4/rp/controller", &[]).await?;
    let summary = if answer.get("session").is_none_or(Value::is_null) {
        "No Remote Play session has sent controller input since the engine started.".to_string()
    } else {
        let sent = &answer["sent"];
        format!(
            "{} session {}: the PS4 was last sent L2 {} R2 {}; peaks L2 {} R2 {}.",
            if answer["running"] == true {
                "Running"
            } else {
                "Last"
            },
            answer["session"],
            sent["state"]["l2"],
            sent["state"]["r2"],
            sent["peak_l2"],
            sent["peak_r2"],
        )
    };
    Ok(ToolOutput::ok(summary, answer))
}

async fn pair_attempts(ctx: ToolCtx, _args: Args) -> ToolResult {
    let answer = ctx.get("/api/ps4/rp/pair/attempts", &[]).await?;
    let tries = answer["attempts"].as_array().map_or(0, Vec::len);
    let summary = match answer["attempts"].as_array().and_then(|a| a.last()) {
        None => "No pairing tried since the engine started.".to_string(),
        Some(last) if last["ok"] == true => format!("{tries} kept; the last one paired."),
        Some(last) => format!(
            "{tries} kept; the last one did not pair{}.",
            last["reason"]
                .as_str()
                .map(|c| format!(" ({c})"))
                .unwrap_or_default()
        ),
    };
    Ok(ToolOutput::ok(summary, answer))
}
