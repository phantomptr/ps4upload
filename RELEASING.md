# Releasing PS4Upload

`VERSION` is the one source of the version. `scripts/update-version.js` copies it into every other
file that carries it; the helper reads it at build time. Release notes come from `CHANGELOG.md`.

A release is a tag `vX.Y.Z` on a commit that only the tag reaches (main is never pushed to by a
workflow). Releases start as **pre-releases**; promote one after trying it on a PS4.

## The short way

From a branch with your change committed and its notes under `## Unreleased` in `CHANGELOG.md`:

```bash
scripts/release/fast-release.sh 0.0.1          # or: make fast-release V=0.0.1
```

It runs the quick checks, opens a PR, waits for `PR gate` and merges only when it passed, then
dispatches `release-tag`, waits for `publish`, and checks the release with `verify-release.sh`.
`--no-gate` merges at once and tags without waiting for CI (emergencies).

Then try it on the PS4 ([TESTING.md](TESTING.md), "On a PS4") and promote it:

```bash
scripts/release/verify-release.sh v0.0.1 --promote
```

## Step by step

1. **Notes.** In the PR, write what changed under `## Unreleased` at the top of `CHANGELOG.md`, in
   plain user words. Say what was not tested ("Not tested on a PS4 yet").
2. **Checks.** `make release-check`: version files match `VERSION`, every locale translates every
   English string, the release scripts' tests pass.
3. **Merge** the PR once `PR gate` passed: `scripts/release/merge-when-green.sh <pr>`.
4. **Tag.** `gh workflow run release-tag.yml --ref main -f version=0.0.1`. It refuses a version
   that is not newer than the last one or already tagged, a CHANGELOG that is not ready, and a
   main commit whose `ci` run did not pass. Then it writes the version into every file, renames
   `## Unreleased` to `## 0.0.1`, commits that on top of main, tags the commit, pushes only the
   tag and dispatches `publish.yml`. `-f prerelease=false` makes it the latest release at once.
5. **Publish** (about 30 minutes) builds the helper ELF, the engine for five systems, the desktop
   apps with the engine and the helper inside, and creates the release with every file plus
   `SHA256SUMS`. Its last job runs `verify-release.sh`.
6. **Promote** after a PS4 test: `scripts/release/verify-release.sh v0.0.1 --promote`.

### What a release carries

The list is `scripts/release/expected-assets.sh`; `publish.yml` and `verify-release.sh` both read it.

| File | What |
|---|---|
| `PS4Upload-X.Y.Z-mac-arm64.dmg`, `-mac-x64.dmg` | Mac app (Apple silicon, Intel), ad-hoc signed |
| `PS4Upload-X.Y.Z-win-x64-setup.exe` | Windows installer (installs WebView2 when missing) |
| `PS4Upload-X.Y.Z-win-x64.zip` | Windows, no install: the app, its engine and the helper side by side |
| `PS4Upload-X.Y.Z-linux-{x64,arm64}.AppImage`, `.deb` | Linux |
| `ps4upload-engine-X.Y.Z-<system>` | the engine on its own (macos-arm64/x64, linux-x64/arm64, windows-x64) |
| `ps4upload-X.Y.Z.elf` | the PS4 helper on its own |
| `LICENSE`, `SHA256SUMS` | |

Inside the desktop app, the engine is a Tauri sidecar (`externalBin`, next to the app's own
program) and the helper is a resource (`ps4upload.elf`). Both are added by
`client/src-tauri/tauri.release.conf.json`, which only release builds pass (`tauri build --config
...`), so `tauri dev` and CI's `cargo check` do not need them. The sidecar file must be named
`client/src-tauri/binaries/ps4upload-engine-<target triple>[.exe]`; `publish.yml` and `make dist`
put it there.

## After a release

The release commit lives on the tag only, so main still has the old version files and calls the
release's notes `## Unreleased`. The next PR catches up (fast-release does this by itself):

```bash
node scripts/update-version.js 0.0.1                 # main's version files to the release
git show v0.0.1:CHANGELOG.md > CHANGELOG.md          # the release's notes under ## 0.0.1
# then add a new "## Unreleased" section above it with the new notes
```

`release-tag` refuses the next version until main's CHANGELOG has the last release's section, so
the old notes never ship twice.

## Before tagging: a dry run

`gh workflow run publish.yml --ref main -f dry_run=true` builds the helper and every desktop app
from main and publishes nothing (about 25 minutes). Run it when the build itself changed (Tauri,
plugins, bundling): a tag cannot be moved, so a failed publish costs a version number (v0.0.1's
publish failed on a Tauri package mismatch; `scripts/check-tauri-versions.mjs` now guards that).

## When something fails

- **release-tag says ci did not pass:** fix it or re-run a flake (`gh run rerun <id> --failed`),
  then dispatch again. Nothing was tagged. `-f force=true` skips the wait (emergencies only).
- **publish failed after the tag:** re-run its failed jobs (`gh run rerun <id> --failed`), or
  dispatch it again for the same tag: `gh workflow run publish.yml --ref v0.0.1 -f tag=v0.0.1`.
  It refuses to rebuild a release that was already promoted.
- **Wrong notes or a broken build shipped:** a tag cannot be moved or deleted (the tag ruleset).
  Fix it on main and cut the next version.

## No code signing

The owner declined paid signing. The Mac app is ad-hoc signed (`signingIdentity: "-"`), so
macOS shows the Gatekeeper warning on first open; Windows shows SmartScreen. FAQ.md tells people
how to open the app anyway.

## The in-app updater (off, needs the owner)

The Tauri updater only accepts signed update files, and making them needs a private key at build
time, so it is **off** (`bundle.createUpdaterArtifacts: false`, no updater plugin). To turn it on,
the owner:

1. Makes the key pair once, on their own computer (keep the private key out of the repository):
   ```bash
   cd client && npx tauri signer generate -w ~/.tauri/ps4upload-updater.key
   ```
2. Adds two repository secrets (Settings > Secrets and variables > Actions):
   - `TAURI_SIGNING_PRIVATE_KEY`: the content of `~/.tauri/ps4upload-updater.key`
   - `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`: the password typed in step 1 (blank if none)
3. Tells the next change to wire it (code, not secrets): the `tauri-plugin-updater` crate and
   `@tauri-apps/plugin-updater`, the plugin in `client/src-tauri/src/lib.rs` and its permission in
   `capabilities/`, `plugins.updater.pubkey` (the `.pub` file's content; public, it goes in
   `tauri.conf.json`) and `plugins.updater.endpoints:
   ["https://github.com/phantomptr/ps4upload/releases/latest/download/latest.json"]`,
   `bundle.createUpdaterArtifacts: true`, the two secrets as env on publish's "Build the desktop
   app" step, and a `latest.json` built from the `.sig` files in create-release (added to
   `expected-assets.sh`). `releases/latest` only follows promoted releases, so pre-releases never
   reach people through the updater.

A lost private key means people must download the next version by hand: back it up.

## Rust toolchain

`rust-toolchain.toml` pins Rust. Moving it means changing every `toolchain:` line in
`.github/workflows/*.yml` to the same version (`grep -rn "toolchain: 1\." .github/workflows`) and
running `make test`.
