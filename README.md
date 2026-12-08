<p align="center"><img src="logo.png" width="160" alt="PS4Upload"></p>

# PS4Upload

Fast, resumable uploads and package installs for a jailbroken PS4, from a computer or a phone.
[![UndefinedLab on Discord](https://img.shields.io/badge/discord-UndefinedLab-5865F2?logo=discord&logoColor=white)](https://discord.gg/fzK3xddtrM)

The PS4 sibling of [PS5Upload](https://github.com/phantomptr/ps5upload), built the same way:

- **payload/**: the PS4Upload helper, a payload that runs on the PS4 and serves the
  [AVA1](https://github.com/phantomptr/ava1) protocol on port 9130.
- **engine/**: the Rust engine that talks to the helper and serves the app's HTTP API
  (port 19123, so it can run next to PS5Upload's engine on the same computer).
- **client/**: the desktop and phone app (Tauri 2, React, Vite).

> Early development. Nothing here is released yet. The engine's API is described in [API.md](API.md).

## What you need on the PS4

- A jailbroken PS4 (tested target: FW 9.00 with GoldHEN; aimed at 9.00–12.02).
- The PS4 ELF loader (elfldr) on port 9021, for example started by GoldHEN after the jailbreak.
  GoldHEN's own loader on port 9090 also works.

## Building

```bash
scripts/install-ps4-sdk.sh        # PS4 Payload SDK (and, on macOS, an LLVM folder with ld.lld)
make help                         # every target
make payload                      # payload/ps4upload.elf
make engine                       # engine/target/debug/ps4upload-engine
make client                       # the app's web UI; make run-client for the desktop dev app
make test                         # engine + client checks
```

## Help and news

PS4Upload has its own channels on the [UndefinedLab Discord](https://discord.gg/fzK3xddtrM):

- [#ps4upload-chat](https://discord.com/channels/1464735724434624524/1579734397119238214): questions, help and news.
- [#ps4upload-bugs](https://discord.com/channels/1464735724434624524/1579734427922075748): bug reports (a screenshot or log lines, and your PS4Upload version).

Join the server first with [this invite](https://discord.gg/fzK3xddtrM); the channel links open once you're in.

## Credits

PS4Upload builds on these open-source projects (their licence texts are in [LICENSES](LICENSES)):

* [playactor](https://github.com/dhleong/playactor) (Daniel Leong, ISC) — Remote Play registration
  (with its key tables) and the control session, ported to Rust in `engine/crates/ps4upload-rp`
* [chiaki-ng](https://github.com/streetpea/chiaki-ng) (Streetpea and the Chiaki authors,
  AGPL-3.0-only) — Remote Play streaming: session, control, Takion, crypto, FEC, video and audio,
  ported to Rust in `engine/crates/ps4upload-rp`
* [AVA1](https://github.com/phantomptr/ava1) — the transfer protocol between the app and the PS4
* The [PS4 Payload SDK](https://github.com/ps4-payload-dev/sdk) — the toolchain the PS4 helper is
  built with

## License

GPLv3 (GPL-3.0-or-later), see [LICENSE](LICENSE). The Remote Play streaming code in
`engine/crates/ps4upload-rp` is AGPL-3.0-only (its files say so): see
[LICENSES/AGPL-3.0.txt](LICENSES/AGPL-3.0.txt).
