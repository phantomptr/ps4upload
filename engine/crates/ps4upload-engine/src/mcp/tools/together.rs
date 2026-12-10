//! Play Together (`together_*`): the room of the running Remote Play session, its guests and its
//! invites.

use serde_json::{json, Value};

use super::route::{flag, route, text, whole};
use super::{console, object, Args, Kind, ToolCtx, ToolDef, ToolOutput, ToolResult};

pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "together_status",
            title: "Play Together",
            description: "Whether Play Together is open on a PS4, who is in, and who is \
                          waiting to be let in. `guests` are the players; `viewers` are people \
                          who watch and hear with no seat and no controller (`viewers_in` of \
                          `viewers_max`; each has `paused` and `pause`: `players` when the \
                          engine paused their picture to keep the game smooth, `host` when the \
                          user did; `players_trouble`: a player's connection struggles now). \
                          `pending[].role` says whether someone asks to play or to watch \
                          (`viewer`). Internet guests show `via: internet` with their \
                          connection's `path` (direct, or failed with the ICE state) and round \
                          trip; `internet.peers` lists those still connecting too. Each guest's \
                          `link` says how they are connected: `link.path` (`lan`: the home \
                          network, `tailscale`, `internet`: direct through both routers) and \
                          `link.rtt_ms`; for internet guests also (round trip, `sent_kbps`, bytes queued and \
                          buffered on the data channel, the backlog's peaks, `send_waits`; \
                          `video`: `track` when the picture goes as an RTP video track, else \
                          `channel`; `audio`: `track` when the sound goes as an Opus RTP track, else \
                          `channel`; `track`: frames_sent, rtp_packets, nacks, plis, firs, loss, \
                          rtcp_rtt_ms, bwe_kbps against stream_kbps, and `slow` when the \
                          estimate stays under the stream's bitrate: lower the stream's quality; \
                          the connection check: `measuring` for the track's first 2.5 s, \
                          `under_s` seconds under the rate, `fit_kbps` what it carries with 20% \
                          to spare; `behind_jumps` times the link fell behind and the guest was \
                          skipped to the next keyframe, `behind_dropped` the pictures that cost, `wait_max_ms` the longest a \
                          picture waited to go out, `queue_peak_bytes`, `drain_kbps`; \
                          `udp_sent` / `udp_waited` / `udp_lost`: datagrams at the engine's \
                          socket, those it had no room for at once, those that never went), \
                          `skipped` pictures and `key_asks`, and `page`: what the guest's own \
                          page last said about its picture (frames drawn, dropped, late, \
                          decode_ms, stalls, stall_ms) with `quality` in a word (smooth, \
                          stutters, poor) — use it to tell why a friend's picture stutters. The invite's \
                          key, code and links are left out (`invite.hidden`): together_invite \
                          gives the link when the user asks for one.",
            kind: Kind::Read,
            schema: object(json!({ "console": console() }), &["console"]),
            run: |ctx, args| Box::pin(status(ctx, args)),
        },
        ToolDef {
            name: "together_room",
            title: "Play Room",
            description: "The Play Room on a PS4 (read-only): its name, who can see it \
                          (`visibility`: private, friends, public), `size`, whether a password \
                          is set (never the password), approvals, `lock`, the game, whether and \
                          why it is listed in Rooms (`listed.state`, `listed.why`: internet_off, \
                          hub, name, busy, limit, old_hub, locked, host_away, …), how many are \
                          blocked, many wrong passwords lately, the rooms protocol and \
                          capabilities; each player's seat, how they came (`came`: invite, again, \
                          nearby, friends, rooms), device tag, tier and round trip, the host's \
                          mutes; `viewers` (people watching with no seat: name, tag, `state`, \
                          why their picture is paused, whether they may talk) with \
                          `viewers_max`; asks waiting with how they came, the password result \
                          and `role` (player, or viewer: they ask to watch); chat \
                          and voice: modes and counts only (lines in the room's log, voice \
                          kbit/s, who is speaking by seat) — never what anyone said. Use it to \
                          tell why a room isn't in the Rooms list or why someone can't get in.",
            kind: Kind::Read,
            schema: object(json!({ "console": console() }), &["console"]),
            run: |ctx, args| Box::pin(room(ctx, args)),
        },
        ToolDef {
            name: "together_routes",
            title: "Play Together routes",
            description: "How each Play Together guest on a PS4 is connected and how good \
                          that is. `tiers` lists the lines between Excellent, Good and Playable \
                          (round trip ms, jitter ms, loss per thousand, headroom % over the \
                          stream's bitrate; past Playable is Poor). Per guest: `route` (`lan`: \
                          the home network, `tailscale`, `internet`), `tier` and `tier_from` \
                          (`guest`: its app measured it, `engine`: from the round trip and \
                          whether it keeps up), what its app measured on its way \
                          (`route_rtt_ms`, `route_jitter_ms`, `route_loss_permille`), \
                          `route_switches` (times it changed way during play), `backups` (ways \
                          it keeps checking) and `backup_tier` (the best one's). `probe` counts \
                          the checks socket's use (sockets, checks, bursts, refusals). Use it to \
                          tell why a friend's game lags and whether a better way exists.",
            kind: Kind::Read,
            schema: object(json!({ "console": console() }), &["console"]),
            run: route!(path: "/api/join/routes", done: "Play Together routes on that PS4."),
        },
        ToolDef {
            name: "together_open",
            title: "Open Play Together",
            description: "Opens Play Together for the Remote Play session running on a PS4, \
                          so friends can be invited. together_invite then makes the link.",
            kind: Kind::Write { idempotent: true },
            schema: object(json!({ "console": console() }), &["console"]),
            run: route!(method: "POST", path: "/api/join/open", done: "Play Together is open."),
        },
        ToolDef {
            name: "together_invite",
            title: "Invite a friend",
            description: "The invite link and code for friends to join. `share.url` is the one \
                          link to give: as Settings › Play Together › Invites work says, the \
                          internet link (`share.works: anywhere`; it works on the same Wi-Fi \
                          too, and the connection then stays on it), or the home network's link \
                          (`share.works: wifi`, with `share.why`: `setting` when invites work \
                          only on the Wi-Fi, `offline` when the invite service can't be reached). \
                          The same invite comes back until it expires. With `new`, a new one, \
                          and the old link and code stop working. `internet: false` keeps to the \
                          home network's link; `internet: true` insists on the internet one (an \
                          error when invites work only on the Wi-Fi). Whoever has a link can ask \
                          to join: share it only as the user says.",
            kind: Kind::Write { idempotent: false },
            schema: object(
                json!({
                    "console": console(),
                    "new": flag("Make a new invite; the old link and code stop working."),
                    "internet": flag(
                        "Left out: as Invites work says. True: the internet link (friends \
                         anywhere join peer to peer, the hub only introducing them). False: the \
                         home network's link only.",
                    ),
                }),
                &["console"],
            ),
            run: |ctx, args| Box::pin(invite(ctx, args)),
        },
        ToolDef {
            name: "together_decide",
            title: "Answer a guest",
            description: "Lets in or turns away a guest who is asking to join: together_status \
                          lists them with their ids. Letting one in gives them a controller on the \
                          user's console (or, for one who asks to watch, `role: viewer`, the \
                          picture of everything on the PS4's screen), so ask the user. With one \
                          seat, the controller is the stream's own, signed in as the user.",
            kind: Kind::Destructive { idempotent: false },
            schema: object(
                json!({
                    "id": whole("Who is asking: an id from together_status."),
                    "allow": flag("True to let them in, false to turn them away."),
                }),
                &["id", "allow"],
            ),
            run: route!(method: "POST", path: "/api/join/decide", done: "Answered."),
        },
        ToolDef {
            name: "together_kick",
            title: "Let a guest go",
            description: "Takes a guest out of the game. Their way back in stops working.",
            kind: Kind::Destructive { idempotent: true },
            schema: object(
                json!({
                    "console": console(),
                    "player": whole("The guest's player number, from together_status."),
                }),
                &["console", "player"],
            ),
            run: route!(method: "POST", path: "/api/join/kick", done: "They are out."),
        },
        ToolDef {
            name: "together_settings",
            title: "Play Together settings",
            description: "How many guests may join (1 to 3), whether PS and Share are taken \
                          from guests who are playing, where invites work (`invites`: anywhere, \
                          or only on the Wi-Fi), the signalling hub, the STUN servers, and \
                          asking the router for a port (UPnP). One set for every PS4. Whether a \
                          friend may play on the stream's own controller, as the host's PS4 \
                          user, is for the user to set in the app: this tool does not take it.",
            kind: Kind::Write { idempotent: true },
            schema: object(
                json!({
                    "max_players": whole("Guests at most, 1 to 3."),
                    "block_system_buttons": flag(
                        "Take PS and Share from guests who are playing.",
                    ),
                    "invites": {
                        "type": "string",
                        "enum": ["anywhere", "wifi"],
                        "description": "Invites work: `anywhere` (the default: one link that \
                                        works on the Wi-Fi and over the internet) or `wifi` \
                                        (the home network's link only). Kept across restarts.",
                    },
                    "internet_invites": flag(
                        "The older name of `invites`: true is anywhere, false only on the Wi-Fi.",
                    ),
                    "hub_url": text("The signalling hub, a wss:// address (empty: the default)."),
                    "page_base": text(
                        "Where the guest pages are, an https:// address such as \
                         https://play.example.com/ (links open <page_base>join/, pad/ or share/; \
                         empty: the default).",
                    ),
                    "stun": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "STUN servers as host:port (at most 8; empty: none).",
                    },
                    "upnp": flag(
                        "Ask the router for a port (UPnP, NAT-PMP) while an internet invite is \
                         open.",
                    ),
                }),
                &[],
            ),
            run: |ctx, args| Box::pin(settings(ctx, args)),
        },
        ToolDef {
            name: "together_close",
            title: "Close Play Together",
            description: "Sends every guest out and voids the invites. The session itself goes on.",
            kind: Kind::Destructive { idempotent: true },
            schema: object(json!({ "console": console() }), &["console"]),
            run: route!(method: "POST", path: "/api/join/close", done: "Play Together is closed."),
        },
    ]
}

/// The room part of `GET /api/join`, with chat and voice as counts only (never a line).
pub(super) fn room_summary(state: &Value) -> Value {
    let mut room = state.get("room").cloned().unwrap_or(Value::Null);
    if let Some(r) = room.as_object_mut() {
        let lines = r
            .remove("chat_log")
            .and_then(|l| l.as_array().map(Vec::len))
            .unwrap_or(0);
        r.insert("chat_lines".into(), json!(lines));
        let blocked = r
            .remove("blocked")
            .and_then(|b| b.as_array().map(Vec::len))
            .unwrap_or(0);
        r.insert("blocked".into(), json!(blocked));
    }
    let guests: Vec<Value> = state["guests"]
        .as_array()
        .map(|g| {
            g.iter()
                .map(|g| {
                    json!({
                        "player": g["player"], "name": g["name"], "state": g["state"],
                        "came": g["came"], "tag": g["tag"], "from_rooms": g["from_rooms"],
                        "tier": g["tier"], "rtt_ms": g["rtt_ms"], "route": g["route"],
                        "muted": g["muted"], "proto": g["proto"],
                        "voice": g.get("voice").map(|v| json!({
                            "mic": v["mic"], "speaking": v["speaking"], "paused": v["paused"],
                            "in_kbps": v["in_kbps"], "out_kbps": v["out_kbps"],
                        })),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let asks: Vec<Value> = state["pending"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|a| {
                    json!({"id": a["id"], "name": a["name"], "came": a["came"], "tag": a["tag"],
                           "role": a["role"],
                           "password_ok": a["password_ok"], "from_rooms": a["from_rooms"]})
                })
                .collect()
        })
        .unwrap_or_default();
    // Who watches (no seat, no controller): by id, as they have no player number.
    let viewers: Vec<Value> = state["viewers"]
        .as_array()
        .map(|v| {
            v.iter()
                .map(|v| {
                    json!({
                        "id": v["id"], "name": v["name"], "state": v["state"],
                        "came": v["came"], "tag": v["tag"], "pause": v["pause"],
                        "talk": v["talk"], "muted": v["muted"],
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    json!({"open": state["open"], "room": room, "players": guests, "viewers": viewers,
           "viewers_max": state["viewers_max"], "asks": asks})
}

/// `GET /api/join` without the room's chat lines (an agent gets counts, never what people said).
async fn status(ctx: ToolCtx, args: Args) -> ToolResult {
    let console = args
        .text("console")
        .ok_or_else(|| ToolOutput::error("Name the PS4."))?
        .to_string();
    let mut state = ctx.get("/api/join", &[("addr", console)]).await?;
    if let Some(r) = state.get_mut("room").and_then(Value::as_object_mut) {
        let lines = r
            .remove("chat_log")
            .and_then(|l| l.as_array().map(Vec::len))
            .unwrap_or(0);
        r.insert("chat_lines".into(), json!(lines));
    }
    Ok(ToolOutput::ok("Play Together on that PS4.", state))
}

async fn room(ctx: ToolCtx, args: Args) -> ToolResult {
    let console = args
        .text("console")
        .ok_or_else(|| ToolOutput::error("Name the PS4."))?
        .to_string();
    let state = ctx.get("/api/join", &[("addr", console)]).await?;
    Ok(ToolOutput::ok(
        "The Play Room on that PS4.",
        room_summary(&state),
    ))
}

async fn settings(ctx: ToolCtx, args: Args) -> ToolResult {
    let mut body = serde_json::Map::new();
    for (name, value) in args.entries() {
        if !value.is_null() {
            body.insert(name.clone(), value.clone());
        }
    }
    let answer = ctx.post("/api/join/settings", &Value::Object(body)).await?;
    Ok(ToolOutput::ok("Changed.", answer))
}

/// The invite as the host's app asks for it: `internet` left out is `share` (the one link, as
/// Invites work says); given, it is passed on as it is.
fn invite_body(args: &Args) -> Value {
    let mut body = serde_json::Map::new();
    for (name, value) in args.entries() {
        if !value.is_null() {
            body.insert(name.clone(), value.clone());
        }
    }
    if !body.contains_key("internet") {
        body.insert("share".into(), Value::Bool(true));
    }
    Value::Object(body)
}

async fn invite(ctx: ToolCtx, args: Args) -> ToolResult {
    let answer = ctx.post("/api/join/invite", &invite_body(&args)).await?;
    Ok(ToolOutput::ok("The invite.", answer))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(v: Value) -> Args {
        match v {
            Value::Object(m) => Args(m),
            _ => Args::default(),
        }
    }

    /// together_invite without `internet` asks for the one link (as Invites work says); with it,
    /// the agent's choice goes as it is.
    #[test]
    fn the_room_tool_never_carries_chat_lines() {
        let state = json!({"open": true,
            "room": {"name": "Couch", "chat_log": [{"text": "secret"}], "blocked": [{"name": "Lee"}]},
            "guests": [{"player": 2, "name": "Mia", "came": "rooms", "voice": {"mic": "on"}}],
            "viewers": [{"id": 7, "name": "Vic", "state": "paused", "pause": "players", "rtt_ms": 20}],
            "viewers_max": 2,
            "pending": [{"id": 3, "name": "Jo", "came": "invite", "password_ok": null, "role": "viewer"}]});
        let v = room_summary(&state);
        assert!(!v.to_string().contains("secret"), "{v}");
        assert_eq!(v["room"]["chat_lines"], 1);
        assert_eq!(v["room"]["blocked"], 1);
        assert_eq!(v["players"][0]["came"], "rooms");
        assert_eq!(v["asks"][0]["came"], "invite");
        assert_eq!(v["asks"][0]["role"], "viewer");
        assert_eq!(
            (
                &v["viewers"][0]["name"],
                &v["viewers"][0]["pause"],
                &v["viewers_max"]
            ),
            (&json!("Vic"), &json!("players"), &json!(2))
        );
    }

    #[test]
    fn an_invite_follows_invites_work_unless_told() {
        let b = invite_body(&args(json!({"console": "1.2.3.4"})));
        assert_eq!(b, json!({"console": "1.2.3.4", "share": true}));
        let b = invite_body(&args(
            json!({"console": "1.2.3.4", "internet": false, "new": true}),
        ));
        assert_eq!(
            b,
            json!({"console": "1.2.3.4", "internet": false, "new": true})
        );
        let tools = tools();
        let s = &tools
            .iter()
            .find(|t| t.name == "together_settings")
            .unwrap()
            .schema;
        assert_eq!(
            s["properties"]["invites"]["enum"],
            json!(["anywhere", "wifi"])
        );
    }

    /// A friend let in plays with the host's own PS4 user: clients ask before that, and no tool
    /// takes the setting that allows it.
    #[test]
    fn playing_as_the_host_is_the_users_to_allow() {
        let tools = tools();
        let tool = |name: &str| tools.iter().find(|t| t.name == name).unwrap();
        let decide = tool("together_decide").kind.annotations();
        assert_eq!(decide["destructiveHint"], true);
        let settings = &tool("together_settings").schema["properties"];
        assert!(settings.get("max_players").is_some());
        assert!(settings.get("stream_seat").is_none());
        assert!(settings.get("guest_profiles").is_none());
    }
}
