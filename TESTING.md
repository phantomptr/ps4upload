# Testing PS4Upload

Three layers: the unit tests on a computer, CI on every PR, and a short check on a real PS4
before a release is promoted.

## On a computer

```bash
make test             # engine: fmt, clippy, tests; client: typecheck, lint, tests
make release-check    # version files match VERSION, i18n coverage, release scripts' tests
make test-scripts     # only the release scripts' tests (node --test)
make payload          # the helper builds (needs the PS4 Payload SDK: make install-sdk)
```

- **Engine** (`engine/`): `cargo test --workspace`. Tests that need a helper use a fake one in
  the test itself; none needs a PS4.
- **Client** (`client/`): `npm test` (Vitest), `npm run typecheck`, `npm run lint`.
- **Strings:** `node scripts/i18n-coverage.mjs`. en.ts is the source; every locale must have every
  key, translated, with the same `{placeholders}`. A string that is right as it is in a language
  (German "Name (optional)") goes in `scripts/i18n-same-as-english.json`.
- **Versions:** `node scripts/update-version.js --check`.

The owner's Mac runs hot: run the part you changed, and let CI run the rest. No stress loops.

## CI

`ci.yml` runs on every PR and every push to main. `PR gate` is the one check to require; it
passes only when every job did:

| Job | What |
|---|---|
| payload | builds the helper with the PS4 Payload SDK; the version is baked in |
| engine | `cargo fmt --check`, clippy with `-D warnings`, `cargo test` |
| client | typecheck, lint, tests, web build |
| desktop | `cargo check` of the Tauri app on Linux |
| i18n | `scripts/i18n-coverage.mjs` |
| version-sync | `update-version.js --check`, the release scripts' tests, shellcheck |

The release workflows (`release-tag.yml`, `publish.yml`) are described in
[RELEASING.md](RELEASING.md).

## On a PS4

Do this with the release's own files (the pre-release), before promoting it.

**Before you start**

- Read the PS4's row in `~/cairn/fleet/devices.md` (IP, firmware, what runs on it).
- Ask the owner first unless they asked for the test. Recovery is the power button, by hand.
- **One helper send per session.** After a send, wait until the app shows the helper's status,
  then 2 more minutes, before any other send. Never send over a helper that is running unless
  the step below says so.
- Never launch a PS4 package on a PS5.

**Steps**

1. Install the release on a computer on the same network (dmg, setup.exe or AppImage) and open
   it. The Connection screen shows the app engine as running, with the release's version.
2. On the PS4, start the jailbreak and an ELF loader. The helper is linked against the PS4's
   system libraries, so it needs a loader that links them when it starts a payload (the SDK's
   ELF loader, port 9021). GoldHEN's own loader on 9090 is not proven to start it (2026-12-07:
   a send to 9090 did not start the helper and left the FTP server stuck). Never check a loader
   port with a bare connect: the loader counts that as a send.
   - Before sending: `make preflight` (libraries and imports match the SDK).
   - First time on a console or loader: `make send-hello PS4_HOST=<ip> PS4_PORT=<port>`. A
     "PS4Upload hello" notification and `/data/ps4upload/hello.txt` mean the loader runs our
     payloads. Then wait 2 minutes before sending the helper.
   - If something does not start: `make ps4-log PS4_HOST=<ip>` reads the startup log over FTP.
3. **Add the PS4:** Find PS4s, or type its IP address. It shows as "Helper not running".
4. **Send the helper** once. Within a few seconds the PS4 shows a notification and the app shows
   "Helper running (version X.Y.Z)" with the release's version. Wait 2 minutes.
5. **Pairing:** on a second computer (or after clearing the app's data folder), add the same PS4.
   The app asks for the code shown on the TV; type it. It pairs; a wrong code is refused.
6. **Upload** a small folder and one large file (a few GB). Progress moves; the files are on the
   PS4 with the right sizes (Files screen).
7. **Resume:** start a large upload, quit the app mid-way, open it again and upload the same file.
   It continues from where it stopped instead of starting over.
8. **Files:** make a folder, rename it, delete it.
9. **Bug report:** create one from the Bug Report screen. The zip has the app's and the PS4's
   logs, with IP addresses and user names hidden.
10. **Stop the helper** from the app. The PS4 stays on and responsive.

Write down what was tested and on which firmware in the PR or the release notes. Anything not
tested gets "Not tested on a PS4 yet" in the notes.

**If the PS4 stops answering:** do not send again. Wait 2 minutes; if it still does not answer,
the owner restarts it with the power button. Note what happened in `~/cairn/fleet/lessons.md`.
