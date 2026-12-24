# ps4upload-rp

Remote Play for a PS4: pairing with the console's PIN, the wake credential, and a stream of H.264
video and Opus sound with DualShock 4 input and rumble.

| System software | `RP-Version` | Paths | Pairs with |
|---|---|---|---|
| 8.00 and later | 10.0 | `/sie/ps4/rp/sess/{rgst,init,ctrl}` | the account ID |
| 7.00 to 7.55 | 9.0 | `/sce/rp/{regist,session,session/ctrl}` | the account ID |
| before 7.00 | 8.0 | the same | the online ID |

Tested on a PS4 Pro on 9.00 (pairing, wake, picture). The two older protocols are not tested on a
PS4 yet: they are checked against both sources and the upstream test vectors only.

## Where it comes from

Ported from PS5Upload's Remote Play code (`ps5upload/engine/crates/ps5upload-core/src/`), which is
itself ported from two projects. The layout is kept close to PS5Upload's so later fixes carry over.

| Here | From PS5Upload | Originally | Licence |
|---|---|---|---|
| `rp_regist.rs`, `rp_regist_keys.rs`, `rp_session.rs` | the same files | [playactor](https://github.com/dhleong/playactor) (Daniel Leong) | ISC, `LICENSES/playactor-ISC.txt` |
| `rp_stream/{mod,takion,crypto,fec,video,audio,mic,feedback,keyboard,proto}.rs` | the same files | [chiaki-ng](https://github.com/streetpea/chiaki-ng) (the Chiaki and chiaki-ng authors) | AGPL-3.0-only, `LICENSES/AGPL-3.0.txt` |
| `rp_stream/guard.rs`, `rp_stream/pad_pace.rs`, `rp_login_pin.rs`, `net.rs`, `wake.rs`, `lib.rs` | PS5Upload's own code | | GPL-3.0-or-later |

Outside this crate, the engine's Remote Play routes and the app's Remote Play screen use it:

| File | From PS5Upload | Licence |
|---|---|---|
| `ps4upload-engine/src/rp_ws.rs` (the WebSocket: framing, the stream sink, pad input, the passcode and keyboard) | a trimmed port of `ps5upload-engine/src/rp_stream_api.rs` and `rp_keyboard.rs` | AGPL-3.0-only, `LICENSES/AGPL-3.0.txt` |
| `ps4upload-engine/src/rp_auto.rs` (the picture and held input for scripts, the controller merge) | a trimmed port of `ps5upload-engine/src/rp_automation.rs`, a part of that streaming API | AGPL-3.0-only, `LICENSES/AGPL-3.0.txt` |
| `ps4upload-engine/src/rp.rs` (pairing, the stored pairing, wake, start/stop/status) | PS5Upload's own code (`rp_control.rs`), rewritten | GPL-3.0-or-later |
| `client/src/lib/rpStream.ts`, `rpFrames.ts`, `rpPad.ts` (WebCodecs decoding, records, controller mapping) | PS5Upload's own code (`client/src/lib/remotePlayStream.ts`, `rpCodec.ts`), H.264 path only | GPL-3.0-or-later |
| `client/src/lib/rpKeyboard.ts`, `rpSnapshot.ts`, `rpButtonMap.ts` (typing, the picture for scripts, the button map) | PS5Upload's own code, the same files | GPL-3.0-or-later |
| `ps4upload-engine/src/mcp/tools/rp.rs`, `rp_auto.rs` (the `rp_*` MCP tools) | PS5Upload's own code (`mcp/tools/rp.rs`, `rp_auto.rs`) | GPL-3.0-or-later |

Each ported file keeps its licence header unchanged. The AGPL-3.0-only parts are linked into
GPL-3.0-or-later PS4Upload as PS5Upload does (GPLv3 section 13); the AGPL's network clause applies
to them.

The PS4 parts were checked against chiaki-ng's `lib/src/{regist,session,ctrl,takion,feedback,rpcrypt,launchspec,streamconnection}.c`
and playactor's `src/remoteplay/` (`crypto/keys.ts`, `crypto/modern.ts`, `crypto/base.ts`,
`registration.ts`):

- `RP-Version: 10.0`; paths `/sie/ps4/rp/sess/{rgst,init,ctrl}`.
- Registration search `SRC2`/`RES2` on UDP 9295, then a 100 ms pause before the request; reply
  headers `PS4-RegistKey`, `PS4-Mac`, `PS4-Nickname`, `RP-Key` (a 16-byte RP-Key is required).
- The PS4 key tables (`rp_regist_keys.rs`): both sources' tables, compared byte for byte (they
  match); SHA-256 digests pinned in a test.
- Registration: seed from the PS4 init table (`(i * 0x20 + off) % 512`, PIN in bytes 12..16);
  aeropause `(nonce[i] ^ aero[i * 0x20 + (pad[0] >> 3)]) + 0x29 + i`; IV HMAC-SHA256 key
  `20d66f5904ea7c14e557ffc52e488ac8`.
- Ctrl keys: ambassador `(nonce[i] + 0x36 + i) ^ keys_a[(nonce[0] >> 3) * 0x70 + i]`; bright
  `((keys_b[(nonce[7] >> 3) * 0x70 + i] ^ rp_key[i]) + 0x21 + i) ^ nonce[i]`.
- Ctrl request: `RP-StartBitrate`, no `RP-StreamingType`, no `RP-PadProcNo` (four encrypted
  fields, so our ctrl counter starts at 4). The console's counter starts at 1 when the reply has
  a 16-byte `RP-Server-Type` (decrypted on counter 0; byte 0: 0 PS4, 1 PS4 Pro), else at 0.
- Launch spec without `adaptiveStreamMode`, `videoCodec` and `dynamicRange`; BIG client version 9.
- Takion v9 AV header: 0x17 bytes video, 0x12 audio, no haptics flag byte.
- Pad state v9: 0x19 bytes (`feedback_state_format_v9`), no trailing three bytes of v12.
- H.264 only; microphone packets without the PS5's extra byte; controller type DualShock 4.
- Wake: DDP `WAKEUP` on UDP 987, protocol version `00020020`, credential from the regist key.

Before 8.0 (`rp_version.rs`; `*_ps4_pre10` in rpcrypt.c, the ISC source's `crypto/legacy.ts`): one
fixed registration key with the PIN in bytes 0..4, the aeropause in one piece at 0x11c, its own IV
HMAC key, `Client-Type: Windows`, no `RP-StartBitrate` (three encrypted fields). A session is asked
for as 10.0 first; a PS4 that refuses it names its own version, which is asked next.

Left out (PS5 only, or not needed yet): DualSense haptics, adaptive triggers and its ctrl
messages; HEVC and HDR; motion and orientation (the pad state always says "held still and
level"); the helper-made PIN (`remoteplay.rs`) and Wake & sign in without a stream
(`rp_session::login_session_when_ready`); the Tailscale route. Issue numbers such as `#720` in
comments are PS5Upload's issues, kept with the code they explain.

## Public API

See `src/lib.rs`. In short:

- `register(host, pin, account_id_b64) -> Credentials { regist_key, rp_key, mac, nickname }`
- `Credentials::wake_credential()` and `wake(host, credential)`
- `start_stream(host, &creds, StreamConfig::preset(1080, 60), sink) -> StreamHandle`, with
  `StreamHandle::input(ControllerState)` and `StreamHandle::stop() -> StreamReport`
- `StreamSink`: `video` (Annex-B H.264, `header` for SPS/PPS), `audio` (Opus, or the 14-byte
  header), `rumble`, `light_bar`, `progress`, `passcode_needed` / `passcode`, and more with
  defaults. `run_stream` runs the same on the calling thread.

## Tests

`cargo test -p ps4upload-rp`. Expected values come only from the sources:

- Upstream test vectors: the PS4 seed, the PS4_10 IV, the PS4 ambassador and bright (both
  projects' tests), and chiaki-ng's v9 AV packet parse test.
- No upstream test covers the PS4_10 registration body, the PS4 aeropause, PS4_10 ctrl field
  encryption or the v9 pad state. Those expected bytes were produced by chiaki-ng's `rpcrypt.c`
  compiled unchanged (with OpenSSL) and a verbatim copy of `chiaki_feedback_state_format_v9`,
  driven the way `regist.c` and `ctrl.c` drive them, in a throwaway harness outside the repo.

## UNCONFIRMED

Marked `// UNCONFIRMED:` in the code; none of these could be settled from the sources:

1. `rp_stream/mod.rs` `server_type`: a console whose ctrl reply has no valid `RP-Server-Type`
   starts its counter at 0 (as chiaki-ng does); a PS5 was measured always starting at 1.
2. `rp_stream/guard.rs`: every wait and the one-slot behaviour were measured on a PS5.
3. `rp_stream/audio.rs` `AudioHeader::default_bytes`: the fallback audio header (2 ch, 16 bit,
   48 kHz, 480 samples) is what a PS5 sends.
4. `rp_stream/mod.rs` `pad_info_player`: which of the two pad info forms a PS4 sends.
5. `rp_login_pin.rs` `valid_passcode`: that a PS4 takes its login passcode as four ASCII digits.
6. `rp_regist.rs` `reason_text`: the meaning of refusal 80108b03 on a PS4.

Also untested here: the keyboard and microphone on a PS4 (both follow chiaki-ng, which treats
the PS4 and PS5 the same for them, apart from the microphone packet's extra byte). The app starts
every session with the keyboard set up (as PS5Upload's app does) and answers the passcode request
through the engine (`rp_ws.rs`); neither has been seen on a PS4. The rp_wait/rp_sequence picture
comparison threshold was tuned on a PS5's home screen.
