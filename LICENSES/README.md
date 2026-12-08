# Third-party licenses

ps4upload itself is GPL-3.0-or-later (`../LICENSE`). Third-party code keeps its own license. This
folder holds the texts that do not live next to the code.

| File | Covers |
|---|---|
| `AGPL-3.0.txt` | The Remote Play streaming code ported from chiaki-ng (`engine/crates/ps4upload-rp/src/rp_stream/`), and the engine's Remote Play WebSocket that carries it (`engine/crates/ps4upload-engine/src/rp_ws.rs`) |
| `playactor-ISC.txt` | The Remote Play registration and session code ported from playactor (`engine/crates/ps4upload-rp/src/rp_regist.rs`, `rp_regist_keys.rs`, `rp_session.rs`) |
PS4Upload itself is GPL-3.0-or-later (`../LICENSE`). Third-party code keeps its own license. This
folder holds the texts that do not live next to the code; the README's
[Credits](../README.md#credits) section lists the projects and how they are used.

| File | Covers |
|---|---|
| `UnRAR-license.txt`, `UnRAR-exception.md` | The UnRAR source compiled into the separate `ps4upload-unrar` program for `.rar` extraction (the engine runs it over pipes, never links it), and the GPLv3 §7 permission to combine it |

License texts kept next to the code:

| Location | License |
|---|---|
| `third_party/unrar/LICENSE-MIT`, `LICENSE-APACHE` | MIT or Apache-2.0 (the Rust wrapper) |
| `third_party/sevenz-rust2/LICENSE` | Apache-2.0 |
| `third_party/ava1/LICENSE-MIT`, `LICENSE-APACHE` | MIT or Apache-2.0 |
| `third_party/ava1/c/third_party/monocypher/LICENCE.md` | CC0-1.0 or BSD-2-Clause |
| `third_party/ava1/c/third_party/blake3/LICENSE_*` | CC0-1.0 or Apache-2.0 (with or without LLVM exception) |

Every release's complete source is this repository at the release's tag; clone it with
`git clone --recursive --branch <tag>` so the `third_party/ava1` submodule comes too (GitHub's
"Source code" downloads leave it out).
