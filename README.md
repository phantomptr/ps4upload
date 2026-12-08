# PS4Upload

Fast, resumable uploads and package installs for a jailbroken PS4, from a computer or a phone.
The PS4 sibling of [PS5Upload](https://github.com/phantomptr/ps5upload), built the same way:

- **payload/**: the PS4Upload helper, a payload that runs on the PS4 and serves the
  [AVA1](https://github.com/phantomptr/ava1) protocol on port 9120.
- **engine/**: the Rust engine that talks to the helper and serves the app's HTTP API
  (port 19123, so it can run next to PS5Upload's engine on the same computer).
- **client/**: the desktop and phone app (Tauri 2, React, Vite).

> Early development. Nothing here is released yet; see [docs/DESIGN.md](docs/DESIGN.md) for the
> plan and what works on a PS4 versus a PS5.

## What you need on the PS4

- A jailbroken PS4 (tested target: FW 9.00 with GoldHEN; aimed at 9.00–12.02).
- A payload loader that accepts ELF files on port 9021.

## Building

```bash
scripts/install-ps4-sdk.sh        # PS4 Payload SDK (and, on macOS, an LLVM folder with ld.lld)
make help                         # every target
make payload                      # payload/ps4upload.elf
make engine                       # engine/target/debug/ps4upload-engine
make client                       # the app's web UI; make run-client for the desktop dev app
make test                         # engine + client checks
```

## License

GPLv3, see [LICENSE](LICENSE).
