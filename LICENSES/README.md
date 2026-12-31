# Third-party licenses

PS4Upload itself is GPL-3.0-or-later (`../LICENSE`). Third-party code keeps its own license. This
folder holds the texts that do not live next to the code; the README's
[Credits](../README.md#credits) section lists the projects and how they are used.

| File | Covers |
|---|---|
| `AGPL-3.0.txt` | The Remote Play streaming code ported from chiaki-ng (`engine/crates/ps4upload-rp/src/rp_stream/`), and the engine's Remote Play WebSocket that carries it and its script side (`engine/crates/ps4upload-engine/src/rp_ws.rs`, `rp_auto.rs`) |
| `playactor-ISC.txt` | The Remote Play registration and session code ported from playactor (`engine/crates/ps4upload-rp/src/rp_regist.rs`, `rp_regist_keys.rs`, `rp_session.rs`) |
| `UnRAR-license.txt`, `UnRAR-exception.md` | The UnRAR source compiled into the separate `ps4upload-unrar` program for `.rar` extraction (the engine runs it over pipes, never links it), and the GPLv3 §7 permission to combine it |
| `FidelityFX-FSR-MIT.txt` | The Remote Play upscaling shaders (EASU, RCAS) ported from AMD FidelityFX Super Resolution 1 in `client/src/lib/rpPicture.ts` |
| `ArtCNN-MIT.txt` | The neural network of Remote Play's Smart upscaling (ArtCNN C4F16), its numbers in `client/src/lib/nets/artcnn-c4f16.json` |
| `Anime4K-MIT.txt` | The lighter network for slower devices (Anime4K v3.2 Upscale CNN x2 M), `client/src/lib/shaders/anime4k-m.glsl` |

License texts kept next to the code:

| Location | License |
|---|---|
| `third_party/unrar/LICENSE-MIT`, `LICENSE-APACHE` | MIT or Apache-2.0 (the Rust wrapper) |
| `third_party/sevenz-rust2/LICENSE` | Apache-2.0 |
| `third_party/ava1/LICENSE-MIT`, `LICENSE-APACHE` | MIT or Apache-2.0 |
| `third_party/ava1/c/third_party/monocypher/LICENCE.md` | CC0-1.0 or BSD-2-Clause |
| `third_party/ava1/c/third_party/blake3/LICENSE_*` | CC0-1.0 or Apache-2.0 (with or without LLVM exception) |
| `third_party/bearssl/LICENSE.txt` | MIT (BearSSL, TLS in the PS4Upload Play console app and in `tailnet/`) |
| `third_party/lwip/COPYING` | BSD-3-Clause (lwIP, used by `tailnet/`) |
| `payload/third_party/libsmb2/COPYING`, `LICENCE-LGPL-2.1.txt` | LGPL-2.1-or-later (libsmb2, network shares in the PS4 helper; linked statically into the GPL-3.0 helper, which LGPL-2.1 §3 allows; what we changed is in its `README.md`) |
| `tailnet/NOTICE` | Credits for `tailnet/`: Tailscale (BSD-3-Clause) protocol code it ports, wireguard-go (MIT), Go x/crypto and x/net (BSD-3-Clause) |
| `apps/play/third_party/qrcodegen/` (in each file) | MIT (QR codes in PS4Upload Play) |
| `apps/play/third_party/jetbrains-mono/OFL.txt`, `apps/play/third_party/noto/*-OFL.txt` | SIL Open Font License 1.1 (PS4Upload Play's fonts) |

PS4Upload Play (`apps/play/`) lists everything it is built from, with the licence texts its
packages carry, in `apps/play/NOTICE.md` (libopus, BearSSL, qrcodegen, the fonts, the OpenOrbis
PS4 Toolchain's runtime files in the PS4 package).

Not shipped, fetched at runtime: Go live downloads an FFmpeg GPL build (a pinned version, checked
against its SHA-256) the first time it is used and runs it as its own program
(`engine/crates/ps4upload-engine/src/ffmpeg_tool.rs`); its licence comes with that download. The
Go live and live-feed code itself (`rp_golive.rs`, `rp_live.rs`, `rp_live_ts.rs`, `golive_*.rs`,
`golive_native/`, `ffmpeg_tool.rs`, `frame_decode.rs`) is GPL-3.0-or-later, ported from PS5Upload.

Every release's complete source is this repository at the release's tag; clone it with
`git clone --recursive --branch <tag>` so the `third_party/ava1` submodule comes too (GitHub's
"Source code" downloads leave it out).
