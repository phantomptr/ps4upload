# Testing PS4Upload

Three layers: the unit tests on a computer, CI on every PR, and a short check on a real PS4
before a release is promoted.

## On a computer

```bash
make test             # engine: fmt, clippy, tests; client: typecheck, lint, tests
make release-check    # the quick checks with one summary (FULL=1 adds make test and host tests)
make test-scripts     # only the scripts' tests (node --test)
make security         # cargo audit, cargo deny, npm audit, pinned actions, gitleaks
make fuzz-smoke        # every fuzz target for 20 s (cargo-fuzz + nightly; engine/fuzz/README.md)
make payload          # the helper builds (needs the PS4 Payload SDK: make install-sdk)
```

- **Engine** (`engine/`): `cargo test --workspace`. Tests that need a helper use a fake one in
  the test itself; none needs a PS4.
- **The helper's C against the engine** (`engine/crates/ps4upload-ctest`):
  `cargo test -p ps4upload-ctest`. Builds the helper's own C (`payload/src`, the AVA1 C library)
  for this computer and starts it inside the test on 127.0.0.1, with a fake PS4 under it
  (`csrc/fake_ps4.c`: notifications, the registry, the launcher, the background installer, the
  user service, the process table, mounts). The tests drive it with the engine's real client
  (`ps4upload-ava1`): pairing by the code on the "TV", the launcher's trust, every `fs.*` method and
  the path rules, uploads with resume, archives, the helper's jobs (delete, extract, copy, move),
  and the console methods (games, power, users, installs, USB, logs). One helper per test file;
  the tests of a file take turns with it. Needs the submodule (`git submodule update --init`).
  `AVA1_CTEST_SANITIZE=1` builds the C with ASan and UBSan.
- **The whole engine on loopback** (`engine/crates/ps4upload-tests`): `cargo test -p ps4upload-tests`.
  The engine as its program builds it (`AppState::from_env` on its own data folder), served on
  127.0.0.1 and called over HTTP as the app calls it, against the stand-in helper
  (`ps4upload_ava1::test_node`). Flows across features (upload, then Files, then a download;
  archives; installs; save backup and restore) and state that must survive a restart (the queue,
  schedules, the speed limit, a resumed upload), with the engine stopped and started again on the
  same folder. The queue test that runs uploads needs 127.0.0.1:9130 free (it skips otherwise).
- **Client** (`client/`): `npm test` (Vitest), `npm run typecheck`, `npm run lint`.
- **Browser smoke test** (`client/e2e/`, Playwright): `npm run build:vite && npm run test:e2e`
  serves the built web UI with a made-up engine (every `/api/` call is answered in the browser;
  no engine, no PS4) and opens every screen. One spec file per screen (home, games, game hub,
  install, files, saves, cheats, payloads, captures, cleanup, users, hardware, settings,
  notifications, activity, logs, processes, transfers, bug report, help, TV mode, first run, ...):
  its heading and controls, the call its main action sends, the empty state, an engine error in
  plain words. `npx playwright test e2e/<screen>.spec.ts` runs one. CI installs the browser;
  locally it needs `npx playwright install chromium` once. Leave it to CI unless you changed it.
- **Strings:** `node scripts/i18n-coverage.mjs`. en.ts is the source; every locale must have every
  key, translated, with the same `{placeholders}`. A string that is right as it is in a language
  (German "Name (optional)") goes in `scripts/i18n-same-as-english.json`. It also runs
  `scripts/i18n-wording.mjs`: no PS5 words where PS4Upload means a PS4, one name per language for
  the helper, Rest Mode and the like, no damaged text.
- **Versions:** `node scripts/update-version.js --check`.

The owner's Mac runs hot: run the part you changed, and let CI run the rest. No stress loops.

## CI

`ci.yml` runs on every PR and every push to main. `PR gate` is the one check to require.

A PR runs only the jobs its change can affect: the `changes` job maps the changed files to lanes
(`.github/scripts/ci-changes.mjs`). A file no rule names, a workflow, a lockfile, `VERSION`, a
script or the submodule runs everything; a push to main always runs everything. `PR gate`
(`.github/scripts/pr-gate.mjs`) passes when every job the change needed succeeded and the others
were skipped on purpose. A new job must be added to the gate's `needs` and to `JOB_LANES` in
`pr-gate.mjs` (a test checks both).

| Job | Runs for | What |
|---|---|---|
| payload | `payload/` | builds the helper with the PS4 Payload SDK; version baked in; preflight; host tests |
| engine | `engine/`, `payload/src/`, `API.md`, and the few files of other parts its tests read | `cargo fmt --check`, clippy with `-D warnings`, `cargo test` |
| hub | `engine/crates/ps4upload-hub/` | the Play Together hub: fmt, clippy, tests, its deploy lockfile matches the engine's, the container builds |
| client | `client/` | typecheck, lint, tests, web build |
| client-e2e | `client/` | the browser smoke test (`client/e2e/`) against the built web UI |
| desktop | `client/`, `engine/` | the Tauri npm/crate versions match; `cargo check`, clippy and the tests of the Tauri app (`client/src-tauri`) on Linux |
| play-app | `apps/play/` | PS4Upload Play: its host tests, then the PS4 and PS5 builds and packages |
| stress-new-tests | every change | each test the change adds or changes, 20 runs (quiet, CPUs busy, slowed down); a test that fails some runs, or a set that never finishes inside its time, fails the job (`scripts/stress-new-tests.mjs`) |
| docs | `CHANGELOG.md` alone | the test that reads it, and the web build that bundles it |
| i18n | every change | `scripts/i18n-coverage.mjs` |
| version-sync | every change | `update-version.js --check`, every script's tests, shellcheck |
| security-scan | every change | `make security`: cargo audit, cargo deny (`deny.toml`), npm audit, every action pinned to a commit, gitleaks over the history (`.gitleaks.toml`) |

apt installs go through `scripts/ci-apt.sh`: each download try is on a clock and the next try
reads another Ubuntu mirror, so a slow mirror costs a retry rather than the job.

**Automatic re-runs.** When a `ci` run fails only because of GitHub's runners (a job that never
got a runner, a runner that went away) or an apt mirror, `ci-runner-retry.yml` re-runs its failed
jobs, at most twice. `scripts/release/gate-failures.mjs <run id>` prints that verdict for any run.
A real failure (a test, a compile error, a timeout) is never re-run. `merge-when-green.sh` re-runs
such a failure once itself while it waits to merge.

**Other workflows:**

| Workflow | When | What |
|---|---|---|
| `codeql.yml` | PRs, main, weekly | code scanning for the C, Rust, TypeScript and the workflows; a new alert (high or higher, or an error) blocks the merge (`CodeQL` check, main ruleset) |
| `scorecard.yml` | main, weekly | OpenSSF Scorecard (supply-chain checks), results in code scanning |
| `coverage.yml` | weekly, by hand | the engine's test coverage as a downloadable report; not a gate |
| `fuzz.yml` | nightly, by hand | every fuzz target in `engine/fuzz` for 2 minutes (`make fuzz-smoke`); a crash's input is kept as an artifact; not a gate |
| `ava1-soak.yml` | weekly, by hand | an hour of whole jobs against the helper's real C under ASan + UBSan + LSan (`ps4upload-ctest`'s `tests/soak.rs`); after every round no job runs, no descriptor is left open, memory stays bounded; not a gate |
| `flake-hunter.yml` | nightly, by hand | the timing-sensitive tests over and over; keeps one open issue, "Nightly flake report"; not a gate |
| `docker-engine.yml` | PRs that touch the engine, the client or the Dockerfiles; main; releases | builds and smoke-tests the two Docker images (`scripts/docker-smoke.sh`); a release publishes them (RELEASING.md) |
| `ios.yml` | by hand | the unsigned iPhone build alone, without a release (RELEASING.md) |
| `pages.yml` | a change to `site/` or `FAQ.md` on main, after a release, daily | deploys the website |
| `uptime.yml` | every 30 minutes | the hub, the website and the update file answer; two failed checks in a row open a "Down:" issue |
| `stats-snapshot.yml` | daily | public numbers (downloads, stars, CI activity) for the website's stats page |
| `issue-triage.yml` | new bug reports | closes a report with no description, version or evidence, saying what to add; reopens it when the author adds it (`scripts/issue-evidence.mjs`) |

The release workflows (`release-tag.yml`, `publish.yml`, `rerun-failed.yml`) are described in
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
2. On the PS4, start the jailbreak and the ELF loader (elfldr, port 9021; the owner's Pro has
   GoldHEN load it automatically). Each payload it starts runs in its own process. GoldHEN's own
   loader (9090) also starts the helper, but inside one process shared with every other payload
   (FTP, DNS): test there too before a release. Never check a loader port with a bare connect:
   the loader counts that as a send.
   - Before sending: `make preflight` (libraries and imports match the SDK).
   - First time on a console or loader: `make send-hello PS4_HOST=<ip>`. A "PS4Upload hello"
     notification and `/data/ps4upload/hello.txt` mean the loader runs our payloads. Then wait
     2 minutes before sending the helper.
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

## Logs and debugging on a PS4

The helper writes its logs in `/data/ps4upload` on the PS4:

| File | What is in it |
|---|---|
| `startup.log` (`.old`) | one line per start-up and stop step, written to disk at once: shows how far a start got |
| `stderr.log` (`.old`) | the helper's and AVA1's messages, `2026-12-08T07:50:18.360Z [info:transfer] ...` (UTC) |
| `ava1_events.log` | one line per transfer job: opened, done or failed, with the reason |
| `hello.txt` | one line per `make send-hello` run: process id, parent, user |

Ways to read them:

- **Helper running:** the app's Logs screen, the bug report, or
  `GET /api/ps4/fs/download?addr=<ip>&path=/data/ps4upload/stderr.log`.
- **Helper not running (or stuck):** `make ps4-log PS4_HOST=<ip>` reads them over the PS4's FTP
  server (port 2121).

Log levels: `info` by default. The engine can raise the helper's level for a while with the
`log.level` method (`{"level":4,"cats":{"transfer":5},"until_s":600}`; categories: general, api,
connection, helper, pairing, transfer, install, cleanup, files, games, ui). Every management call
is logged at `trace` in `api`.

Day-to-day commands:

```bash
make preflight                                   # the ELF's imports vs the SDK (also run by send-payload)
make ps4-restore PS4_HOST=<ip> PS4_BOOT_PAYLOADS="ftpsrv-ps4.elf nanodns-ps4.elf"   # after a boot
make smoke-ps4 PS4_HOST=<ip> [SMOKE_ARGS="--stop --big-mb=500"]                     # the check list
make ps4-log PS4_HOST=<ip>                       # read the logs over FTP
make send-hello PS4_HOST=<ip>                    # a new loader or console: does it run our payloads?
```

What the first PS4 runs taught (each is now handled in the helper):

- GoldHEN's own loader (9090) runs every payload inside one shared process. A payload there must
  never call `exit()`, and that process had only about 2 MiB of heap: the helper brings its own
  128 MiB pool. The ELF loader on 9021 gives each payload its own process.
- Connecting to a loader port counts as sending a payload: never check one with a bare connect.
