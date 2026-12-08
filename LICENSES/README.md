# Third-party licenses

ps4upload itself is GPL-3.0-or-later (`../LICENSE`). Third-party code keeps its own license. This
folder holds the texts that do not live next to the code.

| File | Covers |
|---|---|
| `AGPL-3.0.txt` | The Remote Play streaming code ported from chiaki-ng (`engine/crates/ps4upload-rp/src/rp_stream/`), and the engine's Remote Play WebSocket that carries it (`engine/crates/ps4upload-engine/src/rp_ws.rs`) |
| `playactor-ISC.txt` | The Remote Play registration and session code ported from playactor (`engine/crates/ps4upload-rp/src/rp_regist.rs`, `rp_regist_keys.rs`, `rp_session.rs`) |
