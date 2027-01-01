# Releasing PS4Upload

`VERSION` is the one source of the version. `scripts/update-version.js` copies it into every other
file that carries it; the helper reads it at build time. Release notes come from `CHANGELOG.md`.

A release is a tag `vX.Y.Z` on a commit that only the tag reaches (main is never pushed to by a
workflow). There are no pre-releases: the files are collected in a draft, which only we can see,
and it goes out as the latest as soon as every file is there and checked.

## The short way

From a branch with your change committed and its notes under `## Unreleased` in `CHANGELOG.md`:

```bash
scripts/release/fast-release.sh 0.0.1          # or: make fast-release V=0.0.1
```

It runs the quick checks, opens a PR, waits for `PR gate` and merges only when it passed, then
dispatches `release-tag`, waits for `publish`, checks the release with `verify-release.sh` and makes
it the latest. When a check fails or a file stays missing it stops before that, says what is wrong,
and people keep getting the version before.
`--no-gate` merges at once and tags without waiting for CI (emergencies).

## Step by step

1. **Notes.** In the PR, write what changed under `## Unreleased` at the top of `CHANGELOG.md`, in
   plain user words. Say what was not tested ("Not tested on a PS4 yet").
   `node scripts/supporters.mjs` takes the newest list of supporters (the same for every PhantomPtr
   project; `fast-release.sh` stops when ours is older).
2. **Checks.** `make release-check` (`scripts/release/release-check.sh`): version files match
   `VERSION`, the Tauri npm packages match the Rust crates, every locale translates every English
   string, the scripts' tests, shellcheck and the security scan, with one summary at the end.
   Seconds to a minute, no builds; `make release-check FULL=1` adds the engine, client and payload
   host tests (heavy: leave those to CI on a hot machine).
3. **Merge** the PR once `PR gate` passed: `scripts/release/merge-when-green.sh <pr>`. It merges
   only on a passing gate. When the gate failed only because of a runner or an apt mirror
   (`gate-failures.mjs` says `infra`), it re-runs the failed jobs once and waits again.
4. **Tag.** `gh workflow run release-tag.yml --ref main -f version=0.0.1`. It refuses a version
   that is not newer than the last one or already tagged, a CHANGELOG that is not ready, and a
   main commit whose `ci` run did not pass. (The merged
   pull request's pass counts when main holds exactly the same files, so nothing is waited for twice:
   `scripts/release/pr-checks-cover.sh`.) Then it writes the version into every file, renames
   `## Unreleased` to `## 0.0.1`, commits that on top of main, tags the commit, pushes only the
   tag and dispatches `publish.yml`. `-f draft=false` makes it the latest release at once,
   without the check in step 6.
   A `ci` run that failed gets 5 minutes before release-tag gives up, so an automatic re-run of a
   runner failure can start.
5. **Publish** (about 30 minutes) builds the helper ELF, the engine for six systems, the desktop
   apps with the engine and the helper inside, the Android APKs and the iPhone IPA (not gates, see
   "Phone apps" below), and creates the draft with every file plus `SHA256SUMS`. Its last job runs `verify-release.sh --deep`. See "What publish checks" below.
6. **Make it the latest:** `scripts/release/verify-release.sh v0.0.1 --publish`. `fast-release.sh`
   does this itself. Until then `publish` can still add a phone app or package whose build failed;
   that is why it uploads to a draft.

### Docker images

`release-tag` also dispatches `docker-engine.yml` at the tag. It checks the tag against
`VERSION`, builds the helper, builds `ghcr.io/phantomptr/ps4upload-engine` and
`ghcr.io/phantomptr/ps4upload-engine-webui` on amd64 and arm64 (one job per architecture: the
engine is the same program in both), runs each one
(`scripts/docker-smoke.sh`) and pushes `:0.0.1`. When the release goes out, `:latest` and `:0.0` move
to it (the workflow's `promote` job, on the `released` event); a release published as the latest
at once moves them in the same run. A failed run re-runs its failed jobs by itself, up to twice
(`rerun-failed.yml`, as publish does). It refuses to rebuild the images of a release that is
already out. Again by hand:
`gh workflow run docker-engine.yml --ref v0.0.1 -f tag=v0.0.1`.

The first push creates both packages as **private**. Once, in the owner's GitHub account:
Packages, each package, Package settings, Change visibility to Public (and check that the
package is linked to this repository), or `docker pull` asks everyone to log in.

### What a release carries

The list is `scripts/release/expected-assets.sh`; `publish.yml` and `verify-release.sh` both read it.

| File | What |
|---|---|
| `PS4Upload-X.Y.Z-mac-arm64.dmg`, `-mac-x64.dmg` | Mac app (Apple silicon, Intel): signed with the project's own certificate, or ad-hoc ("Code signing" below) |
| `PS4Upload-X.Y.Z-win-{x64,arm64}-setup.exe` | Windows installer (installs WebView2 when missing); signed only when Azure signing is set up |
| `PS4Upload-X.Y.Z-win-{x64,arm64}.zip` | Windows, no install: the app, its engine, the RAR helper and the PS4 helper side by side |
| `PS4Upload-X.Y.Z-linux-{x64,arm64}.AppImage`, `.deb`, `.rpm` | Linux |
| `PS4Upload-X.Y.Z-linux-{x64,arm64}.zip` | Linux, no install: the AppImage, `PS4Upload.sh` (starts it without FUSE and with the white-screen fixes, `scripts/release/linux-launcher.sh`) and `LICENSE` |
| `ps4upload-engine-X.Y.Z-<system>` | the engine on its own (macos-arm64/x64, linux-x64/arm64, windows-x64/arm64) |
| `ps4upload-unrar-X.Y.Z-<system>` | the engine's RAR helper, for the same systems: kept next to the engine as `ps4upload-unrar[.exe]` |
| `ps4upload-X.Y.Z.elf` | the PS4 helper on its own |
| `PS4Upload-X.Y.Z-mac-{arm64,x64}.app.tar.gz` | the Mac app as copies up to 0.0.8 install their update |
| `latest.json` | the in-app updater's manifest: each download, its SHA-256 and its signature ("The in-app updater" below) |
| `LICENSE`, `SHA256SUMS` | |

Optional (`expected-assets.sh --optional`): a release may lack these, because the phone builds
and the signature of `latest.json` are not gates.

| File | What |
|---|---|
| `PS4Upload-X.Y.Z-android.apk`, `-android-armv7.apk` | Android (arm64; older 32-bit phones), signed with the project's key |
| `PS4Upload-X.Y.Z-ios-unsigned.ipa` | iPhone, unsigned: the sideloading app signs it with the user's Apple ID |
| `latest.json.sig` | the signature of `latest.json`, for copies of it that are not on GitHub ("Other places to update from" below) |
| `altstore.json` | the iOS source (AltStore, SideStore), made from the IPA by `gen-altstore-source.py` |

Inside the desktop app, the engine and its RAR helper `ps4upload-unrar` are Tauri sidecars
(`externalBin`, next to the app's own program, where the engine looks for the RAR helper) and the
PS4 helper is a resource (`ps4upload.elf`). All are added by
`client/src-tauri/tauri.release.conf.json`, which only release builds pass (`tauri build --config
...`), so `tauri dev` and CI's `cargo check` do not need them. The sidecar files must be named
`client/src-tauri/binaries/ps4upload-{engine,unrar}-<target triple>[.exe]`; `publish.yml` and
`make dist` put them there.

### What publish checks

- **Before building:** the tag matches `VERSION`, and the release is not already out.
- **Faster start:** the desktop builds do their setup while the helper builds, and wait for the
  helper ELF only when they need it (`wait-for-artifact.mjs`; if the helper build failed, they
  stop at once).
- **Virus scan:** the `virus-scan` job scans each build's files with ClamAV, with that day's
  signatures, as they are uploaded (`scan-artifacts.mjs`, `clamscan-parallel.sh`).
  `create-release` scans anything it did not cover before publishing. A hit stops the release.
- **Every file:** the release folder must have every file in `expected-assets.sh`, none empty,
  and nothing that list and its `--optional` list do not name. A missing phone file is a warning.
- **Provenance:** each file gets a signed record that this workflow built it from this tag.
  Anyone can check a download: `gh attestation verify <file> -R phantomptr/ps4upload`.
- **Latest:** a release published as full (`draft=false`) never moves "latest" back to an
  older version.
- **After publishing:** `verify-release.sh --deep` checks every file is on the release,
  `SHA256SUMS` names them all, and the helper ELF matches its checksum and its provenance.
- **Retries:** apt goes through main's `scripts/ci-apt.sh` (a fix on main reaches an existing
  tag), and Tauri bundling is tried three times. A failed run asks `rerun-failed.yml` to re-run
  its failed jobs once it has finished, up to twice; a real error fails three times and stays
  failed for a person to read. A dry run is never re-run.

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

`gh workflow run publish.yml --ref main -f dry_run=true` builds the helper, every desktop app and
the phone apps from main and publishes nothing (about 25 minutes). Run it when the build itself changed (Tauri,
plugins, bundling): a tag cannot be moved, so a failed publish costs a version number (v0.0.1's
publish failed on a Tauri package mismatch; `scripts/check-tauri-versions.mjs` now guards that).

The Windows setup needs a look of its own: nothing else here starts it on a freshly installed Windows
(up to 14.0.21 the engine did not start there, for want of a Microsoft file). With the dry run's
Windows x64 setup and its `.sig`, in the Emutron repository (6 minutes, needs 12 GB of free memory;
take its `emutron-windows` lock first):

```bash
make test-windows APPS=ps4upload SETUP=/path/to/PS4Upload-setup.exe
```

## When something fails

- **release-tag says ci did not pass:** fix it or re-run a flake (`gh run rerun <id> --failed`),
  then dispatch again. Nothing was tagged. `-f force=true` skips the wait (emergencies only).
- **publish failed after the tag:** it re-runs its failed jobs by itself, up to twice
  (`rerun-failed.yml`). If it is still red, read why: `node scripts/release/gate-failures.mjs
  <run id>` sorts each failure into runner trouble or a real error. Then re-run its failed jobs
  (`gh run rerun <id> --failed`), or dispatch it again for the same tag:
  `gh workflow run publish.yml --ref v0.0.1 -f tag=v0.0.1`. It refuses to rebuild a release that
  is already out.
- **virus-scan or the release scan found something:** do not publish. Download the build
  artifact from the run, scan it yourself, and find out which file and why before anything else.
- **Wrong notes or a broken build shipped:** a tag cannot be moved or deleted (the tag ruleset).
  Fix it on main and cut the next version.

## Phone apps (Android, iPhone)

A phone app cannot start the engine as a second program, so the Android and iPhone apps link
`ps4upload-engine` in as a library and serve it on 127.0.0.1:19310 from inside the app
(`client/src-tauri/src/engine_mobile.rs`), with the helper ELF built in. The phone projects
(`client/src-tauri/gen/`) are not committed: `tauri android init` / `tauri ios init` make them
and `android-postinit-patch.sh` / `ios-postinit-patch.sh` patch them, in CI and in
`make android-init` / `make ios-init`.

`build-android` and `build-ios` in `publish.yml` are **not release gates**: they are
continue-on-error, so a failed phone build ends with a warning and the release ships without that
file. The run stays green, so its summary names what is missing, and a run that fills a draft tries the
failed build again (up to twice, through `rerun-failed.yml`) and adds the file to the release; a
release published as the full one is not tried again. `build-play` is the same. Read the warning
before publishing. A dry run builds them too. `ios.yml` builds the IPA by
hand between releases (Actions > ios > Run workflow).

**The Android signing key (the owner, once).** An APK must be signed, and an update installs over
the app only when it carries the same signature, so every release uses one key kept as repository
secrets. Without them `android-sign.sh` refuses to sign (a throwaway key would make an APK that
cannot update the installed app), the job warns, and the release has no APK. To set it up:

1. Make the key on your own computer and set it as a secret (keep the file and passwords out of
   the repository, and back them up: a lost key means everyone must uninstall to get the next
   version):
   ```bash
   keytool -genkeypair -v -keystore ~/ps4upload-android.jks -alias ps4upload \
     -keyalg RSA -keysize 4096 -validity 10000
   # macOS's own base64, line breaks removed: a Homebrew base64 writes CRLF (plain base64 broke the secret once).
   /usr/bin/base64 -i ~/ps4upload-android.jks | tr -d '\r\n' | gh secret set ANDROID_KEYSTORE_BASE64 -R phantomptr/ps4upload
   ```
2. Add the other three repository secrets (`gh secret set NAME -R phantomptr/ps4upload`, or
   Settings > Secrets and variables > Actions):
   - `ANDROID_KEYSTORE_PASSWORD`: the keystore password from step 1
   - `ANDROID_KEY_ALIAS`: `ps4upload` (the `-alias` from step 1)
   - `ANDROID_KEY_PASSWORD`: the key's password (the keystore password if you gave none)

**iPhone:** nothing to add. The IPA is unsigned; people sideload it with their own Apple ID.
`altstore.json` on each release is the iOS source: it describes the release's IPA, and carries the
previous release's file over when a build has no IPA. Do not publish a release whose
create-release warned "no altstore.json".

The iPhone build (build-ios, ios.yml) runs on `macos-26`, GitHub's standard macOS runner. A
larger runner with a newer Xcode needs a runner group this repository is allowed to use; then
change `runs-on` in both files.

## Code signing

What is signed, and with what:

| What | Signed with | Without the secrets |
|---|---|---|
| Mac app, its engine and RAR helper (in the app and on their own) | the project's own self-made certificate (`MACOS_SIGNING_P12_BASE64`, `MACOS_SIGNING_P12_PASSWORD`) | ad-hoc, as before |
| Windows app exe, installer, engine and RAR helper (x64 and ARM64) | Azure Artifact Signing, optional (`AZURE_*`) | not signed, as before |
| Updates (all desktop installers) | the updater key ("The in-app updater" below) | no `latest.json`; create-release refuses |
| Android APKs | the project's Android key ("Phone apps" above) | the build refuses to sign |

A build without the macOS or Windows secrets still works and says so in a notice on the run;
nothing fails because of them. The owner declined paid signing: nothing is notarized by Apple,
so Gatekeeper still warns on first open whichever way the Mac app is signed, and Windows shows
SmartScreen unless Azure signing is set up. FAQ.md tells people how to open the app anyway.

### macOS signing

An ad-hoc signature is tied to one build's exact contents, so after every update macOS treats
PS4Upload as a new app and asks again for the folders people allowed (Documents, Downloads,
Desktop, network volumes). Signed with the same certificate every release, an update is the same
app to macOS and the access stays. The certificate is self-made: no Apple account, nothing to
pay, and the Mac never has to trust it (only its private key is used to sign).

`build-desktop` (`scripts/release/macos-sign.sh`) imports the `.p12` into a keychain of its own,
signs the engine and the RAR helper (`com.phantomptr.ps4upload.engine`, `.unrar`), builds the app
with that identity (`com.phantomptr.ps4upload`; `signingIdentity` in `tauri.conf.json` stays `-`
for local builds), checks that the app in the `.dmg` and the updater's app both carry the
certificate, and removes the keychain.

**The owner, once, on their Mac** (needs `openssl` and `gh` logged in):

```bash
scripts/release/make-macos-cert.sh
```

It makes the certificate (CN "PS4Upload", code signing, 20 years), checks macOS can sign with it,
saves `~/ps4upload-macos-signing.p12`, sets both repository secrets, and puts the `.p12`'s
password on the clipboard (it is never printed). **Save the `.p12` and its password in a password
manager.** The first release signed this way asks people for folder access one last time; after
that it stays. A new certificate later resets it again for everyone, so the script refuses to run
while the `.p12` or the secret exists.

To set the secrets again from the saved `.p12` (macOS's own `base64`: a Homebrew one writes CRLF):

```bash
gh secret set MACOS_SIGNING_P12_BASE64 -R phantomptr/ps4upload \
  --body "$(/usr/bin/base64 -i ~/ps4upload-macos-signing.p12 | tr -d '\r\n')"
gh secret set MACOS_SIGNING_P12_PASSWORD -R phantomptr/ps4upload   # paste the saved password
```

### Windows signing (optional)

With an Azure Artifact Signing account (paid by the month), set these repository secrets:
`AZURE_TENANT_ID`, `AZURE_CLIENT_ID`, `AZURE_CLIENT_SECRET` (an app registration with the
"Artifact Signing Certificate Profile Signer" role), `AZURE_SIGNING_ENDPOINT` (e.g.
`https://eus.codesigning.azure.net/`), `AZURE_SIGNING_ACCOUNT` and `AZURE_SIGNING_PROFILE`.
`build-desktop` then signs the engine and RAR helper exes after building them, and Tauri signs the
app exe and the installer (`bundle.windows.signCommand`), all through
`scripts/release/azure-sign.ps1`, on x64 and ARM64. `AZURE_SIGNING_ACCOUNT` is the switch: without
it the steps are skipped. Not tried with a real account yet.

## The in-app updater

The app reads `latest.json` from the newest release
(`https://github.com/phantomptr/ps4upload/releases/latest/download/latest.json`), or with
pre-releases turned on from the newest release of any kind. On a computer it downloads the file
for its own kind of copy, checks it against the SHA-256 and the signature in `latest.json`, and
installs it itself where it can (`client/src-tauri/src/updates.rs`, `update_signature.rs`,
`self_install.rs`):

| Copy | File | How |
|---|---|---|
| Mac app | `.dmg` | the app in it takes this one's place once it has quit |
| Windows, installed | `-setup.exe` | the setup, in its update mode |
| Windows, no install | `.zip` | `PS4Upload.exe` and every `ps4upload*` file beside it are swapped |
| Linux AppImage | `.zip` | the `PS4Upload.AppImage` and `PS4Upload.sh` in it |
| Linux `.deb`, `.rpm` | the same | the package manager, after a password prompt |

A file with no signature, or with one that is not ours or is for another version, is never
installed. On Android, the app checks the APK against the SHA-256 and hands it to Android's
installer, which checks who signed it. iPhones get a link to the unsigned IPA; the iOS source
follows the latest release.

**The key is set up.** The public key is `plugins.updater.pubkey` in
`client/src-tauri/tauri.conf.json` (public, committed): the app reads it from there, and so does
Tauri's bundler when it signs. The private key and its password are the
`TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` repository secrets. The owner
keeps the private key and its password; losing it means existing installs can't verify updates
(people would have to download the next version by hand).

How publish uses it:

- `build-desktop` passes the secrets to `tauri build` and turns on `createUpdaterArtifacts` (only
  then: Tauri fails a build asked for updater files without the key). Tauri writes a `.sig` next to
  each installer: the Mac `.app.tar.gz` (the bundles are `app,dmg` for it), the Windows
  `-setup.exe`, and the Linux `.AppImage`, `.deb` and `.rpm`. A step of its own then signs what
  Tauri does not: the `.dmg` and the Windows and Linux `.zip`. Every signature names the version.
- `create-release` keeps the signatures out of the release and writes `latest.json` from them
  (`scripts/release/gen-updater-manifest.py`): `assets`, `sha256` and `signatures` are what the
  app reads. `platforms` is for copies up to 0.0.8, which updated with Tauri's own updater, and has
  to stay for them: it maps each system and install type
  (`darwin-aarch64-app`, `windows-x86_64-nsis`, `linux-x86_64-appimage`, `linux-x86_64-deb`,
  `linux-x86_64-rpm`, ...) to its file and signature.
- `latest.json` and `PS4Upload-X.Y.Z-mac-{arm64,x64}.app.tar.gz` are required files. Without the
  secret the builds warn and make no signatures (a dry run still builds everything), and
  create-release refuses to publish.

### Other places to update from

`client/src-tauri/src/update_sources.rs`. The app asks github.com, as ever. When that gives no answer
for 8 seconds, or the connection fails, it asks api.github.com for the same release, and when that
doesn't answer either, the mirror: SourceForge, project `phantomptr`, folder `PS4Upload/`, with
`latest.json` and `latest.json.sig` at the top and each release's files in `PS4Upload/X.Y.Z/`. An
error from github.com (404, rate limit, 5xx) is an answer: nobody else is asked. Pre-releases come
from GitHub alone. **Settings › Updates › Update from** can put the mirror first.

- The app believes a mirror's `latest.json` only with `latest.json.sig`: made with the updater key
  above, over the file's exact bytes, for the version it names. So copy both files byte for byte.
  `create-release` makes it with `tauri signer sign --app-version X.Y.Z`, like the signatures of the
  `.dmg` and the zips: base64 of a minisign signature file (the format is written down in
  `scripts/release/check-manifest-signature.mjs`, which checks one with the public key in
  `tauri.conf.json`).
- If it could not be signed, the release still comes out without it, with a warning:
  `verify-release.sh` warns too, and fails on one that is there and wrong.
- Copying a release to the mirror is not done here: one job does it for all projects. It must put a
  release's files in place first and `latest.json` with its signature last, and only for a release that
  is out.

To try an update against a stand-in server, build with the feature `update-test`. Only such a build
reads `PS4UPLOAD_TEST_MIRROR` (a base address, `http://` too) and `PS4UPLOAD_TEST_UPDATE_KEY` (the
content of a `.pub` file) when it starts; `scripts/release/update-test.test.mjs` keeps the feature out
of the workflows. `--config` gives the build an older version without touching `VERSION`:

```bash
cd client && npx tauri signer generate --ci -p "" -w /somewhere/test.key
npx tauri build --features update-test --config '{"version":"14.0.1"}' --config src-tauri/tauri.release.conf.json
PS4UPLOAD_TEST_MIRROR=http://127.0.0.1:8000/PS4Upload \
  PS4UPLOAD_TEST_UPDATE_KEY="$(cat /somewhere/test.key.pub)" <the built app>
```

The server's `latest.json.sig` and the file signatures in its `latest.json` have to be made with the
test key, and for the version `latest.json` names. The new version it installs should be a test build
too if the next step is another update from there. Do not install or give away such a build.

To replace the key (only if it leaked or was lost: every installed copy keeps trusting the old
public key until people install a version with the new one by hand):

```bash
cd client && npx tauri signer generate -w ~/.tauri/ps4upload-updater.key
gh secret set TAURI_SIGNING_PRIVATE_KEY < ~/.tauri/ps4upload-updater.key
gh secret set TAURI_SIGNING_PRIVATE_KEY_PASSWORD      # type the password from the line above
```

then paste the content of `~/.tauri/ps4upload-updater.key.pub` into `plugins.updater.pubkey` in
`client/src-tauri/tauri.conf.json`.

## Rust toolchain

`rust-toolchain.toml` pins Rust. Moving it means changing every `toolchain:` line in
`.github/workflows/*.yml` to the same version (`grep -rn "toolchain: 1\." .github/workflows`) and
running `make test`.
