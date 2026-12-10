# What PS4Upload Play needs from the engine, the helper and the hub

PS4Upload Play speaks the same protocol, message for message, as the app it was ported from, with
PS4Upload's names, ports and hub, and PS4Upload's engine serves everything on this page
(`engine/crates/ps4upload-engine/src/`: `join*.rs` and `join_net/` for the rooms and the bridge,
`play_app.rs` for the app's channel, `play_discovery.rs`, `support_api.rs`; the helper's app API
in `payload/src/app_api*.c`). An engine older than that finds nothing here and the app says so.
The app's own tests use the stand-in engine (`tests/fake_engine.py`) and `play-cli`. Not tried
on a PS4 or a PS5 yet.

Detailed message shapes: [ROOMS.md](ROOMS.md) ("Wire" and "What the engine speaks with the app"),
[EASY_JOIN.md](EASY_JOIN.md) ("Interfaces", "Engine"), [ROUTES.md](ROUTES.md) (sections 2, 3, 6)
and [ROOM_CODES.md](ROOM_CODES.md). The code that writes and reads each one is named below.

## Names and numbers that differ from the original

| What | PS4Upload Play | Where in the app |
|---|---|---|
| Engine HTTP and WebSocket port (default) | **19310** | `app.hpp` `port_`, `friends.cpp`, `settings.cpp`, `helper.hpp` |
| Discovery (UDP, the app broadcasts, the engine answers) | **19262** (the original uses 19261; both can run on one network) | `proto.hpp` `kDiscoveryPort` |
| Discovery probe text (first bytes of the 512-byte probe) | `PS4UPLOAD_PLAY_DISCOVER v1` | `proto.hpp` `kProbe` |
| Helper's app API on the console (loopback) | **127.0.0.1:9132** (next to the helper's 9130/9131) | `helper.hpp` `kPort` |
| Hub | `wss://ps4hub.phantomptr.com/ws`, `https://ps4hub.phantomptr.com` | `waiting_room.hpp`, `rooms_net.cpp` |
| Client header to the engine and the hub | `User-Agent: PS4UploadPlay` and `X-PS4Upload-Client: play/<version>` | `ws.cpp`, `ws.hpp`, `hub.cpp` |
| Room code fingerprint `ck` | `sha256("ps4upload-room-code/1:" + CODE)[:16]`, base64url | `invite.cpp` `code_key` (the hub's tests pin the same values) |
| Console code fingerprint `cc` | `sha256("ps4upload-console-code/1:" + CODE)[:16]`, base64url | `invite.cpp` `console_code_key` |
| Bound room id for a secret | `sha256("ps4upload-hub room\0" + secret)`, 21 base64url characters + `h` | `invite.cpp` `room_for_secret` |
| Data folder on the console | `/data/ps4upload-play/` | `src/ps4/platform.cpp`, `src/ps5/main.cpp` |
| Title ids | PS4 build `FAKE99264`, PS5 build `FAKE99265` | `tools/ps4-build.sh`, `sce_sys/param.json` |
| Oldest engine with the internet bridge | 0.1.0 (`route_pick.cpp` `kBridgeVersion`; also in the words "Needs PS4Upload 0.1.0 or newer") | change both when the bridge ships in another version |
| Website for phones (the QR code) and Thanks | `https://ps4upload.phantomptr.com/join/`, `https://ps4upload.phantomptr.com/#thanks` | `waiting_room.hpp`, `rooms_ui.cpp` |

Kept as they are on purpose (key-derivation labels, never shown, shared with the engine's
`room_seal.rs` on `rooms-engine` and with the website): the knock seal's HKDF info
`"ps5upload room knock v1"` and the hand-off's `"ps5upload play handoff v1"` (`src/net/seal.cpp`).

## Routes on the engine (PS4Upload engine, port 19310)

| Route | Kind | Used for | App code |
|---|---|---|---|
| UDP 19262 discovery | datagram | the probe above; the answer is JSON: `name`, `port`, `version`, `id`, `together`, `you: {known, streaming, paired, name}` | `proto.cpp` `probe`, `parse_found`; `net.cpp` |
| `GET /api/join/ws` | WebSocket | the guest socket: hello (`code` / `resume` / nearby / `knock` / `again` / `remember` / `group` / `role: viewer`, `client: {kind: "ps4"\|"ps5", app: "play", v}`, `caps`, `proto: 2`), stages, `joined`, video (Annex-B H.264 from a PS4 host; the PS4 build says `hevc: false`), Opus sound, pad frames up, rumble and light bar down, chat, voice, seats, `seat_ask`, `release`, `keyframe`, `ping`/`pong`, `stats` | `proto.cpp` `hello`, `hello_ex`, `parse_guest`, `pad_frame`; `guest.cpp`, `guest_route.cpp` |
| `GET /api/join/probe` | HTTP | round-trip checks before joining (5 at a time) | `route_probe.cpp` |
| `GET /api/join/preview` | HTTP | a nearby room's Details card | `rooms_net.cpp` |
| `GET /api/join/bridge` | WebSocket | this home's engine joins an internet room for the app: `{"bridge": {"v": 2, "lobby", "knock": {...}}}`, relays `challenge`/`wait`/`no`, takes `{"knock": "sealed"}`, then `{"bridge": "open"}` and the guest hello | `guest_route.cpp`, `route_pick.cpp` |
| `GET /api/play/app` | WebSocket | the companion (host from the couch): `{"hello": {token \| grant + app_id, v}}`, pairing (`pair`, the TV's code), the room doc (`doc`, `rev`), and the host's actions: `room`, `decide` (`allow: group \| me`), `kick` (`block`), `unblock`, `mute`, `chat` (`quick`, `text`), `ready`, `assign`, `users`, `host` (`set`, `user`), `seat`, `take_back_all`, `room_mic`, `voice_link`, `keep_awake`, `settings`, `invite`, `close`, `confirm_friends`, `ping`; answers `done`, `hosting`, `error`, `bye`. A PS4 host's engine answers `assign`, `users`, `take_back_all` and `keep_awake` with `"error": "unsupported"` (one controller, no user picker) and sends `ps5_users: null` | `companion.cpp`, `room_host.cpp`, `seats_app.cpp` |
| `GET /api/support` | HTTP | the supporters list for Thanks & Support (`names`, `anonymous`, `links: {kofi, thanks_page}`); the app ships `supporters.json` (empty today) when the engine has none | `app.cpp`, `rooms_ui.cpp` |

The host-side routes the desktop app uses for the same rooms (`GET /api/join`, `/api/join/friends`,
`/api/join/friends/forget`, `/api/join/friends/send`, `/api/join/assign`, the settings) are the
engine's and the client's; the console app does not call them.

## The helper's app API (console loopback, 127.0.0.1:9132)

Optional: without it the app falls back to discovery and codes. The helper serves it
(`payload/src/app_api.h`, `app_api.c`, `app_api_server.c`): `GET /v1/version` (`api` 2),
`GET /v1/mesh` (the engines with a live AVA1 session, `id`, `port`, `preferred` as `engine`; from
their `mesh.hello`), `GET /v1/play/grants` (one-time pairing grants an engine left with
`play.grant`), `GET /v1/intent` (always `null` on a PS4), `GET /v1/rp` (signed in and PSN account
from the registry; the PS4's Remote Play setting cannot be read, so `service_on` is `true` with
`service_known: false`). What a PS4 helper cannot do answers 409 `{"error":"unsupported"}`:
`POST /v1/rp/enable`, `POST /v1/rp/pin` (a PS4 shows its PIN in Settings › Remote Play Connection
Settings › Add Device) and `POST /v1/tailnet/forward` (no tailnet). `GET /v1/rp/pin` answers
`idle`, `/v1/rp/pin/cancel` `ok`. Code: `helper.cpp`. Not tried on a PS4 yet.

## The hub (ps4hub.phantomptr.com)

`/ws` (protocol v1: `join`, `leave`, `host`, `signal`, `ccode`), `GET /rooms` (`sort`, filters,
`page`, `locked=1&only=locked`), `GET /rooms/status?r=`, `GET /rooms/<id>/preview`,
`GET /rooms/find?k=<ck>`. PS4Upload's hub (#75, at ps4hub.phantomptr.com) speaks all of these
(`engine/crates/ps4upload-hub/PROTOCOL.md`, `COMPAT.md`). Code: `hub.cpp`, `rooms_net.cpp`,
`waiting_room.cpp`, `guest_rtc.cpp`.

## Words that assume a PS5 host

The app's words call the host's console "PS4", and this console "{console}": the PS4 build says
PS4 there, the PS5 build PS5 (`src/ui/strings.cpp`; `tools/i18n.py check` keeps the count the
same in every language). Some still describe PS5
features the engine may not offer for a PS4 host (Quick Play guests, the Create button, giving a
player one of the console's users). They show only when the engine sends those messages, and
PS4Upload's engine never does for a PS4 host: one friend plays on the session's controller and the
rest watch.
