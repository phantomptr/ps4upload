# PS4Upload

<p align="center">
  <a href="https://ps4upload.phantomptr.com/"><img src="site/assets/og.jpg" alt="PS4Upload: everything for your PS4, in one app." width="100%" /></a>
</p>

<h3 align="center">Send games to your PS4, manage everything on it, and play it from any screen.</h3>

<p align="center">
  Free and open source, for a jailbroken PS4. On Windows, macOS, Linux, Android, iPhone or in any browser. In 21 languages.
</p>

<p align="center">
  <a href="https://github.com/phantomptr/ps4upload/releases/latest"><img alt="Download" height="36" src="https://img.shields.io/badge/⬇_Download-0b72ec?style=for-the-badge&logo=github&logoColor=white" /></a>
  <a href="https://ps4upload.phantomptr.com/"><img alt="Website" height="36" src="https://img.shields.io/badge/Website-ff5c7a?style=for-the-badge&logo=safari&logoColor=white" /></a>
  <a href="https://discord.gg/fzK3xddtrM"><img alt="Discord" height="36" src="https://img.shields.io/badge/Discord-5865F2?style=for-the-badge&logo=discord&logoColor=white" /></a>
  <a href="https://ps4upload.phantomptr.com/faq/"><img alt="Help" height="36" src="https://img.shields.io/badge/Help-8a7dff?style=for-the-badge&logo=readthedocs&logoColor=white" /></a>
  <a href="https://ps4upload.phantomptr.com/rooms/"><img alt="Play Rooms" height="36" src="https://img.shields.io/badge/Play_Rooms-f59e0b?style=for-the-badge&logo=gamejolt&logoColor=white" /></a>
</p>

<p align="center">
  <a href="https://github.com/phantomptr/ps4upload/releases"><img alt="release" src="https://img.shields.io/github/v/release/phantomptr/ps4upload?display_name=tag&sort=semver&color=blue" /></a>
  <a href="https://github.com/phantomptr/ps4upload/releases"><img alt="downloads" src="https://img.shields.io/github/downloads/phantomptr/ps4upload/total?color=blue" /></a>
  <a href="https://github.com/phantomptr/ps4upload/stargazers"><img alt="stars" src="https://img.shields.io/github/stars/phantomptr/ps4upload?color=f5b301" /></a>
  <a href="LICENSE"><img alt="license" src="https://img.shields.io/badge/license-GPL--3-green" /></a>
</p>

## What it does

<table>
  <tr>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: light)" srcset="site/assets/shots/transfers-light.webp" />
        <img src="site/assets/shots/transfers-dark.webp" alt="Uploads: one on its way with its speed and time left, and two waiting." width="100%" />
      </picture>
      <h4>📤 Uploads that don't start over</h4>
      Games, folders and archives. If the connection drops, it goes on where it stopped. If data gets damaged on the way, only that part is sent again.
    </td>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: light)" srcset="site/assets/shots/games-light.webp" />
        <img src="site/assets/shots/games-dark.webp" alt="Games: the covers of the games installed on the PS4." width="100%" />
      </picture>
      <h4>📚 Your games in one place</h4>
      Install packages from this computer, a NAS or a link. See versions and sizes, and which updates and add-ons are missing.
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: light)" srcset="site/assets/shots/room-light.webp" />
        <img src="site/assets/shots/room-dark.webp" alt="Your room: a QR code, a link and a friend asking to play." width="100%" />
      </picture>
      <h4>👥 Friends join from a link</h4>
      Share your screen, or let friends play along on your PS4. They only need a browser.
    </td>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: light)" srcset="site/assets/shots/ask-light.webp" />
        <img src="site/assets/shots/ask-dark.webp" alt="The Ask bar with a sentence typed in, and a card with one button." width="100%" />
      </picture>
      <h4>💬 Say what you want</h4>
      Press Ctrl+K and type "wake the living room". A card says what will happen, with one button to do it. No AI needed, in 21 languages.
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: light)" srcset="site/assets/shots/home-now-light.webp" />
        <img src="site/assets/shots/home-now-dark.webp" alt="Home while a game uploads: its cover, the speed and the time left." width="100%" />
      </picture>
      <h4>🩺 Your PS4 at a glance</h4>
      What is running, temperatures and free space, for every PS4 you have.
    </td>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: light)" srcset="site/assets/shots/setup-light.webp" />
        <img src="site/assets/shots/setup-dark.webp" alt="Play, Set up: a checklist with the done steps ticked." width="100%" />
      </picture>
      <h4>🎮 Play from any screen</h4>
      Remote Play to a computer, phone or browser, with a checklist that takes you there step by step.
    </td>
  </tr>
</table>

**New in 14:** one design shared with [PS5Upload](https://github.com/phantomptr/ps5upload), the bar that does what
you write, sharing your screen with a friend, automations, alerts on your phone, save backups that show
their moment, Home Assistant, and Remote Play below firmware 8.00. Every version is in the
[changelog](CHANGELOG.md).

> **What is tested:** a PS4 Pro with firmware 9.00, and a user plays on 5.05. Many newer parts have been
> tried only on a pretend PS4 so far. The changelog says so for each of them.

## What you need on the PS4

- A jailbroken PS4 with GoldHEN or nexHEN (tested on FW 9.00). The helper starts on the firmwares
  its toolkit knows, up to 14.04, and users report that it works on 5.05, 12.50, 13.52
  and 14.02.
- The ELF loader (`elfldr`) running on **port 9021**. nexHEN starts it by itself; with GoldHEN the
  app can start it for you. [The FAQ](FAQ.md#how-do-i-get-it-working-with-goldhen-or-nexhen) has every
  step, and says which version your firmware needs.

## On a computer (Mac, Windows, Linux)

**Can't reach GitHub well?** The newest version is also on **[SourceForge](https://sourceforge.net/projects/phantomptr/files/PS4Upload/)**: open the folder with
the highest version number. The files are the same.<br>
**GitHub 下载慢或打不开？** 最新版本也可以在 **[SourceForge](https://sourceforge.net/projects/phantomptr/files/PS4Upload/)** 下载：打开版本号最大的文件夹即可，文件完全相同。

From the [Releases](https://github.com/phantomptr/ps4upload/releases) page:

| Computer | File |
|---|---|
| Windows | `PS4Upload-<ver>-win-x64-setup.exe` (ARM PCs: `-win-arm64-setup.exe`; to run without installing: `-win-x64.zip` or `-win-arm64.zip`) |
| Mac | `PS4Upload-<ver>-mac-arm64.dmg` (Apple silicon) or `-mac-x64.dmg` (Intel) |
| Linux | `PS4Upload-<ver>-linux-x64.AppImage`, `.deb` (Debian, Ubuntu) or `.rpm` (Fedora, Bazzite); to run without installing: `-linux-x64.zip` (start `PS4Upload.sh` in it). ARM: the `linux-arm64` files |

The Mac app is signed with PS4Upload's own certificate (not a paid Apple one, and not notarized);
the Windows files are signed only when a release's notes say so. macOS and Windows may still warn
the first time: the [FAQ](FAQ.md) says how to open them. Once
installed, What's new › **Install the update** updates the app in place (it installs only updates
signed by PS4Upload). `SHA256SUMS` on each release lists every file's checksum.

## On a phone (Android, iPhone)

The phone app is the same app as on a computer, laid out for a small screen, and it does its work
on the phone itself: no computer needed. Your phone and your PS4 must be on the same network.

> Not tested on a phone with a PS4 yet. The phone apps are built with every release, but nobody
> has tried them against a real PS4.

| Phone | File | How to install |
|---|---|---|
| Android | `PS4Upload-<ver>-android.apk` (older 32-bit phones: `-android-armv7.apk`) | Allow "install unknown apps" for your browser or file manager, then open the `.apk`. On Android 17, allow local network access when asked, or the app can't reach the PS4. |
| iPhone | `PS4Upload-<ver>-ios-unsigned.ipa` | iOS 15 or later. Sideload it with AltStore or SideStore and your Apple ID (a free one works; the app must be refreshed every 7 days). Turn on Developer Mode and allow **Local Network** when the app asks. |

Both are on the [Releases](https://github.com/phantomptr/ps4upload/releases) page. A release may
come without a phone file when that build failed; take the one from the release before it.

On iPhone, AltStore and SideStore can also keep the app up to date: in **Sources**, press **+** and
add `https://ps4upload.phantomptr.com/altstore.json` (the same file as
`https://github.com/phantomptr/ps4upload/releases/latest/download/altstore.json`, from the newest
full release).

If the app doesn't find your PS4 by itself, type the PS4's address on the Connection screen.

**On a TV.** The Android file also installs on Android TV and Google TV, where the app opens in
TV mode and the remote moves between its controls. Not tested on a TV yet.

**Files from the phone.** Files › Upload, Install (a .pkg), Cheats › Add and Payloads › Send payload take
files from the phone's own file picker. On a phone the app first copies each picked file into
itself (a bar shows how far it got, with a Cancel button), so the phone needs as much free space
as the file takes; a big game package takes a while. The copy is removed once the upload,
install, cheat or payload is done or removed from its list (a failed upload keeps its copy so it
can be tried again), and anything left over is removed the next time the app starts, except the
packages still waiting on the Install list. Folders can't be picked on a phone: pick the files.
Not tested on a phone with a PS4 yet.

**Keep the app open while it works.** A phone stops an app it no longer shows: an upload or an
install started on the phone can pause or stop when you switch to another app or the screen
stays locked. Open PS4Upload again and resume it from Activity & Logs or Upload & Install. On Android
the microphone (Remote Play's Mic, voice in a Play room) asks for permission the first time you
turn it on.

## Play on your other device

**Play › Another device** gives you a code for your car, laptop, TV or phone. Open
[ps4upload.phantomptr.com/play](https://ps4upload.phantomptr.com/play/) there (no app needed): it
wakes your PS4 at home, starts Play and ends it when you leave. Not tested on a PS4 or in a car yet.

## Building

PS4Upload has three parts:

- **payload/**: the PS4Upload helper, a payload that runs on the PS4 and serves the
  [AVA1](https://github.com/phantomptr/ava1) protocol on port 9130.
- **engine/**: the Rust engine that talks to the helper and serves the app's HTTP API
  (port 19310, so it can run next to PS5Upload's engine on the same computer), described in [API.md](API.md).
- **client/**: the desktop and phone app (Tauri 2, React, Vite).

```bash
scripts/install-ps4-sdk.sh        # PS4 Payload SDK (and, on macOS, an LLVM folder with ld.lld)
make help                         # every target
make payload                      # payload/ps4upload.elf
make engine                       # engine/target/debug/ps4upload-engine (and ps4upload-unrar)
make client                       # the app's web UI; make run-client for the desktop dev app
make test                         # engine + client checks
make android-init                 # the Android project (needs the Android SDK, an NDK, JDK 25)
make ios-init                     # the Xcode project (needs Xcode)
```

The APK and the IPA themselves are built by GitHub Actions (`publish.yml`, and `ios.yml` by hand);
RELEASING.md has the details, including the signing key the Android build needs.

### Build it yourself

You don't have to use our downloads: the app can be built on your own computer, from this source, on
Windows, macOS and Linux. The FAQ has [help for when it stops](FAQ.md#can-i-build-ps4upload-myself).

**1. Get the tools**, once.

| System | What to install |
|---|---|
| **Ubuntu, Debian, WSL2** | `sudo apt-get update && sudo apt-get install -y git make curl unzip file build-essential clang lld llvm patchelf xdg-utils libgtk-3-dev libwebkit2gtk-4.1-dev libappindicator3-dev librsvg2-dev libsoup-3.0-dev libjavascriptcoregtk-4.1-dev`, then [Node.js 26](https://nodejs.org) and [Rust](https://rustup.rs) |
| **macOS** | `xcode-select --install`, then [Homebrew](https://brew.sh), [Node.js 26](https://nodejs.org) and [Rust](https://rustup.rs) |
| **Windows** | [Git](https://git-scm.com), [Node.js 26](https://nodejs.org), [Rust](https://rustup.rs) with the Visual Studio C++ Build Tools it asks for, GNU Make (`winget install ezwinports.make`), and WSL2 with Ubuntu for the PS4 helper. Work in a **Git Bash** window |

Open a new terminal window afterwards, so that they are found. The right version of Rust downloads by
itself on the first build (`rust-toolchain.toml`).

**2. Get the source.** Take a released version, not the newest work in progress:

```bash
git clone --recurse-submodules https://github.com/phantomptr/ps4upload.git
cd ps4upload
git checkout v<version>      # for example the number on the Releases page
make install-sdk             # the PS4 Payload SDK, checked against its SHA-256 (not on Windows)
make setup                   # the submodules and the libraries
```

**3. Build.** On a Mac or Linux:

```bash
make dist
```

It builds the PS4 helper, the engine and the app for the computer you build on. The app is then in
`client/src-tauri/target/release/bundle/`. If the AppImage step fails on Linux, run
`APPIMAGE_EXTRACT_AND_RUN=1 NO_STRIP=true make dist`, as our releases do.

On Windows, build the helper in WSL2 first (the Linux tools above, then `make install-sdk` and
`make payload` in the same folder; the app cannot send a helper it was built without). Then, in Git
Bash, `make dist -o payload` builds the rest and leaves the helper as it is. The installer is in
`bundle/nsis/`.

**What was tried:** `make payload` on Ubuntu. `make dist` does what our releases do on GitHub's
computers, but nobody has tried these steps on a clean computer yet, and least of all on Windows.

**What to expect.** Your files won't be byte for byte the same as ours: ours are packed on GitHub's
computers, and the Mac app is signed with our certificate. PS4Upload Play's PS4 package is built on
its own, in Docker: `make play-ps4`.

**Or check ours.** `gh attestation verify <file> -R phantomptr/ps4upload` (with the
[GitHub CLI](https://cli.github.com)) shows that a download was built from this source by this
repository's [release workflow](.github/workflows/publish.yml) and not changed since.

## Minion: PS4Upload in the PS4's browser

Minion is a set of pages made for the controller that you open in the PS4's own **Internet
Browser**, so you can install and look after things with no computer in your hands. The PS4Upload
helper serves it on the PS4 itself: no computer needs to be on.

- **Home:** the PS4, free space on each drive, temperatures, what is running and what just
  finished.
- **Install:** packages on the PS4 or a USB drive, on your network shares, or at a link, with the
  same checks as the app before installing (space, firmware, already installed, its game).
  Installs go into the PS4's queue and run one after another, page closed or not; pause, start
  again, move and remove them in **Queue**.
- **Collection:** your game folders on the PS4, USB drives and network shares, what the PS4 has of
  each game, and **Install next** to queue what it is missing (the game first, then its update and
  add-ons).
- **Games** (with uninstall), **Cheats** (the PS4 downloads them from your cheat repositories),
  **Payloads** (the PS4 downloads them and sends them to its payload loader, with the app's
  warnings), **Saves** (back up now and put a backup back, kept on the PS4), **Power** (rest mode,
  restart, turn off, the fan threshold with the app's warning, eject a USB drive, Cleanup), and
  the pages' **Language**.

**Open it.** Minion is on while the helper runs. On the PS4, open **Library › Internet Browser**,
move the pointer onto the address bar at the top with the left stick and press **✕**, type
`http://127.0.0.1:9133/` and press **R2** (the keyboard's Go key), then add a bookmark
(**OPTIONS › Add Bookmark**) so next time it is one press. Or install the small **PS4Upload
Minion** app from **Settings › This PS4 › Minion** (`Minion-FAKE99266-<version>.pkg` on each
release): it opens Minion from the PS4's home screen, and says so when the helper isn't running.
Never install it on a PS5.

**Settings › This PS4 › Minion** in the app turns it off for that PS4. Only the PS4's own browser
may open it, unless you turn on **Open Minion from other devices on your network**: a phone or
computer at home then opens `http://<PS4 address>:9133/`, and so can anyone else on that network,
so leave it off on a network you share. Anything that removes or replaces something asks first.

What only the computer has (packages made in the Workshop, the computer's own folders) is in
**Minion from this computer** on the same Settings page (off by default). The PS4's pages link to
it while it is on, at an address such as `http://192.168.1.10:19310/minion`; the computer must
stay on with PS4Upload running. Only that PS4 may open it, and only the Minion pages. If the PS4
can't open it, let PS4Upload through the computer's firewall.

Move with the left stick (the pointer) or the arrow buttons, and press ✕. Not tried on a PS4 yet.

## Docker / web UI

PS4Upload can also run on a Linux server (a home server, a NAS, a mini PC) and be used from a
browser on your network, with no app installed. Each release has two images for amd64 and arm64:

- `ghcr.io/phantomptr/ps4upload-engine-webui`: the app in your browser at
  `http://<server address>:19310`.
- `ghcr.io/phantomptr/ps4upload-engine`: the engine alone, without the web UI.

```bash
docker compose -f engine/compose.yaml up -d     # edit the two values marked EDIT first
```

or by hand:

```bash
docker run -d --name ps4upload --network host --restart unless-stopped \
  -v ps4upload-data:/data -v /srv/ps4/pkgs:/pkgs:ro \
  -e PS4UPLOAD_ALLOW_IP=192.168.1.0/24 \
  ghcr.io/phantomptr/ps4upload-engine-webui:latest
```

- **The engine has no password.** `PS4UPLOAD_ALLOW_IP` lists the computers that may use it
  (addresses or ranges, comma-separated); every other one is turned away with a message naming
  its address. Anyone you let in can install, delete and read files on your PS4: keep it to your
  home network and never open it to the internet.
- **Host networking** (`--network host`, Linux only): finding PS4s is a network broadcast, and
  installs have the PS4 download the package from the server (port 19311). Neither works through
  Docker's default network, and Docker Desktop on macOS and Windows cannot do host networking.
- **Files on the server.** A browser has no file picker for the server's files: type the path as
  the container sees it, such as `/pkgs/game.pkg` for the folder mounted above (Upload &
  Install, Games, Files, Cheats). Downloads from the PS4 go to your browser's downloads.
- `/data` keeps the engine's own files (its key for the helper, its log, bug reports): keep it on
  a volume. Behind a reverse proxy at a path, set `PS4UPLOAD_BASE_URL=/ps4`; the proxy must pass
  the original `Host` (or `X-Forwarded-Host`). `PS4UPLOAD_ENGINE_PORT` moves the port.
- **The names it answers to.** The engine answers to its address, `localhost`, one-word names and
  names such as `nas.local`, `nas.lan` or a Tailscale name. Behind a reverse proxy on your own
  domain, add it with `PS4UPLOAD_ALLOW_HOST=ps4.example.com` (comma-separated; `*.example.com`
  for everything below it); any other name gets a 403, so a web page cannot reach the engine by
  pointing its own name at it. `X-Forwarded-Host` counts only from a proxy whose address is in
  `PS4UPLOAD_ALLOW_IP` (`127.0.0.1` for a proxy on the same computer).

- **Minion with the NAS image:** Minion itself runs on the PS4 (see above). For the server's own
  folders, open the web UI, select your PS4 on Connection, and turn on **Minion from this
  computer** in Settings › This PS4 › Minion. The PS4's pages then link to
  `http://<server address>:19310/minion` (with `PS4UPLOAD_BASE_URL`, below that path). A PS4
  already inside `PS4UPLOAD_ALLOW_IP` can open it too.

More in [SELF_HOSTING.md](SELF_HOSTING.md) (settings, updating, building the image) and
[REVERSE_PROXY.md](REVERSE_PROXY.md) (a name of your own, HTTPS, a path). Not tested with a PS4 yet.

## Use with an AI assistant (MCP)

The engine has an MCP server built in, so Claude, Cursor, Codex, Gemini CLI and other MCP clients
can use your PS4 for you: list and move files, upload, install packages, back up saves, check
temperatures. It runs whenever the app is open, at:

```
http://127.0.0.1:19310/mcp
```

**MCP & API** in the app's sidebar has the commands below ready to copy, a list of every tool,
and a switch to let assistants only look.

- **Claude Code:** `claude mcp add --scope user --transport http ps4upload http://127.0.0.1:19310/mcp`,
  then `claude mcp list` should say Connected.
- **Codex:** `codex mcp add ps4upload --url http://127.0.0.1:19310/mcp`
- **OpenCode:** `opencode mcp add ps4upload --url http://127.0.0.1:19310/mcp`
- **Gemini CLI:** `gemini mcp add --scope user --transport http ps4upload http://127.0.0.1:19310/mcp`
- **Cursor:** in `~/.cursor/mcp.json`: `{ "mcpServers": { "ps4upload": { "url": "http://127.0.0.1:19310/mcp" } } }`
- **Claude Desktop** starts a program instead: in its config (Settings → Developer → Edit Config),
  `{ "mcpServers": { "ps4upload": { "command": "<engine path>", "args": ["mcp"] } } }`, where
  `<engine path>` is `ps4upload-engine` next to the PS4Upload program (on a Mac,
  `/Applications/PS4Upload.app/Contents/MacOS/ps4upload-engine`). Its custom connectors run from
  the cloud and can't reach your computer, so use this.

If the engine isn't on port 19310, use its port instead. Keep these in mind:

- **It answers only this computer** (and the computers in `PS4UPLOAD_ALLOW_IP` on a Docker
  engine), and **has no password**: an assistant connected to it can do whatever you can,
  including deleting files on your PS4.
- **Tools that can lose something** (deleting, uploading over files, uninstalling, restoring saves,
  power, sending a payload, and the general `api_request`) are marked so your assistant asks you
  first. Keep them on "ask".
- Pass your PS4's address when you ask for something, or let the assistant find it on the network.
- Paths for files to send are on the computer the engine runs on; every other path is on the PS4.

Setup for each client, the stdio bridge and read-only mode are in [MCP.md](MCP.md); the full list
of tools and routes is in [API.md](API.md#ai-assistants-mcp). Tested with a stand-in
engine only: not tested with an assistant on a PS4 yet.

## Help and news

PS4Upload has its own channels on the [UndefinedLab Discord](https://discord.gg/fzK3xddtrM):

- [#ps4upload-chat](https://discord.com/channels/1464735724434624524/1579734397119238214): questions, help and news.
- [#ps4upload-bugs](https://discord.com/channels/1464735724434624524/1579734427922075748): bug reports (a screenshot or log lines, and your PS4Upload version).

**A security problem?** Please don't post details in public:
[report it privately](https://github.com/phantomptr/ps4upload/security/advisories/new).

Join the server first with [this invite](https://discord.gg/fzK3xddtrM); the channel links open once you're in.

## Disclaimer

> **PS4Upload is provided for research, educational, interoperability and homebrew development
> purposes only.** It is not affiliated with, endorsed by, or connected to Sony Interactive
> Entertainment Inc. "PlayStation" and "PS4" are trademarks of Sony Interactive Entertainment
> Inc., used here for identification only.
>
> **Use this software entirely at your own risk.** It is provided "as is", without warranty of
> any kind, express or implied, including but not limited to warranties of merchantability,
> fitness for a particular purpose, and non-infringement.

**Full terms: [DISCLAIMER.md](DISCLAIMER.md).** By downloading, building, installing or using
this software you accept them. If you do not agree, do not use it.

In plain words:

- **It works with a modified PS4.** It only works on a PS4 you jailbroke yourself (for example
  with GoldHEN). Doing that may void your warranty and break the platform's terms of service.
  PS4Upload does not put your PS4 in that state and cannot undo it.
- **It writes to your PS4.** It uploads files, installs packages, restores saves and adds cheat
  files. A mistake can corrupt data or need a restart or, at worst, a reinstall. Back up
  anything you cannot afford to lose before you begin.
- **No piracy.** Use it only with a PS4 and games you own or have the right to use. It does not
  provide games or help anyone get games they don't own, and requests for that are refused.
- **You accept the real risks.** A modified console can be damaged, lose saves and licences, or
  be banned from online services. The authors, contributors and distributors are not liable for
  any of that, and you agree to hold them harmless from any claim arising from your use of it.
- **No support is guaranteed.** PS4Upload is a free, volunteer-built tool. Questions are welcome
  on the UndefinedLab Discord, but fixes and updates are not promised.
- **Privacy.** No accounts and no usage data (no telemetry, analytics or tracking). Your files,
  saves, settings and logs stay on your own computer, phone and PS4; the app talks to your PS4
  directly on your network. A bug report goes only where you post it.
- **Other people's tools.** GoldHEN, payloads, cheat files and other tools the app works with
  belong to their authors, under their own licences and terms.
- **Donations are voluntary.** A donation is a gift: it buys nothing, unlocks nothing, creates
  no obligation and isn't refundable.
- **Contact.** Legal questions and copyright or takedown requests:
  phantomptr@gmail.com or a [GitHub issue](https://github.com/phantomptr/ps4upload/issues).
  Security problems: [SECURITY.md](SECURITY.md).

This section and [DISCLAIMER.md](DISCLAIMER.md) are a plain-language summary, not legal advice.

## Credits

PS4Upload builds on these open-source projects (their licence texts are in [LICENSES](LICENSES)):

* [playactor](https://github.com/dhleong/playactor) (Daniel Leong, ISC) — Remote Play registration
  (with its key tables) and the control session, ported to Rust in `engine/crates/ps4upload-rp`
* [chiaki-ng](https://github.com/streetpea/chiaki-ng) (Streetpea and the Chiaki authors,
  AGPL-3.0-only) — Remote Play streaming: session, control, Takion, crypto, FEC, video and audio,
  ported to Rust in `engine/crates/ps4upload-rp`
* [AMD FidelityFX Super Resolution 1](https://github.com/GPUOpen-Effects/FidelityFX-FSR) (MIT) —
  Remote Play upscaling and sharpening, ported to WebGL 2 in `client/src/lib/rpPicture.ts`
* [ArtCNN](https://github.com/Artoriuz/ArtCNN) (Joao Chrisostomo, Kacper Michajłow, MIT) and, for
  slower devices, [Anime4K](https://github.com/bloc97/Anime4K) (bloc97, MIT) — the small networks of
  Remote Play's Smart upscaling, in `client/src/lib/nets` and `client/src/lib/shaders`
* [FFmpeg](https://ffmpeg.org) (GPL builds: [BtbN's FFmpeg-Builds](https://github.com/BtbN/FFmpeg-Builds)
  for Windows and Linux, [Martin Riedl's](https://ffmpeg.martin-riedl.de) for macOS) — Go live's
  sound conversion and the picture of a stream with no app page showing it; **fetched at runtime**:
  downloaded from its own home the first time you use Go live, checked against a pinned SHA-256,
  and run as its own program. It is not shipped with PS4Upload
* [AVA1](https://github.com/phantomptr/ava1) — the transfer protocol between the app and the PS4
* [libsmb2](https://github.com/sahlberg/libsmb2) (Ronnie Sahlberg and contributors,
  LGPL-2.1-or-later) — network shares (SMB) for Minion on the PS4, built into the PS4 helper from
  `payload/third_party/libsmb2`
* [Tailscale](https://github.com/tailscale/tailscale) and [WireGuard](https://www.wireguard.com) —
  the protocols PS4Upload's own Tailscale node speaks ([`tailnet/NOTICE`](tailnet/NOTICE) lists
  what it ports); [BearSSL](https://www.bearssl.org) and [lwIP](https://savannah.nongnu.org/projects/lwip/)
  are built into it
* [UnRAR](https://www.rarlab.com/) (Alexander Roshal) — `.rar` extraction on **desktop and
  Docker**, compiled from the source the `unrar_sys` crate bundles into its own program,
  `ps4upload-unrar`, which holds only PS4Upload's own code and UnRAR and which the engine runs over
  pipes (UnRAR is never linked into the engine); used to *extract only*, never to compress
* [sevenz-rust2](https://github.com/hasenbanck/sevenz-rust2) — `.7z` reading, in
  [`third_party/sevenz-rust2`](third_party/sevenz-rust2) with a fix for archives over 4 GB on
  32-bit phones; [zip](https://crates.io/crates/zip) — `.zip` reading
* [tar](https://crates.io/crates/tar), [zstd](https://crates.io/crates/zstd) (Zstandard),
  [flate2](https://crates.io/crates/flate2), [lzma-rust2](https://crates.io/crates/lzma-rust2) and
  [bzip2](https://crates.io/crates/bzip2) (libbz2-rs-sys) — reading tar archives and zstd-packed
  `.zip` entries
* [zbus](https://github.com/z-galaxy/zbus) — the Linux app's link to the desktop
* [unrar](https://crates.io/crates/unrar) — the Rust wrapper for `.rar` extraction, in
  [`third_party/unrar`](third_party/unrar) with a fix for an out-of-bounds read on multi-volume
  archives
* The [PS4 Payload SDK](https://github.com/ps4-payload-dev/sdk) — the toolchain the PS4 helper is
  built with
* Offline account activation: [PS4OfflineAccountActivator](https://github.com/charlyzard/PS4OfflineAccountActivator)
  (charlyzard), [apollo-ps4](https://github.com/bucanero/apollo-ps4) (bucanero, GPL-3.0),
  [ps4-web-activator](https://github.com/sleirsgoevy/ps4-web-activator) (sleirsgoevy),
  [p5-manager](https://github.com/quatrixone/p5-manager) (quatrixone) and
  [offact](https://github.com/ps5-payload-dev/offact) (ps5-payload-dev, GPL-3.0; the same keys
  and slot layout on the PS5) — which registry keys a PS4
  user's offline activation writes (account id, NP/env, login flag), which
  `payload/src/accounts.c` writes itself; no code is taken from them
* Offline PlayStation Network sign-in: [np-fake-signin](https://github.com/earthonion/np-fake-signin)
  (earthonion) — the payload Accounts › Sign in offline sends. It is not bundled: the app downloads
  its PS4 build from the project's releases when you ask. Its repository publishes no licence, so
  all rights stay with its author. `payload/src/np_signin.c` backs up and puts back what it
  writes, from reading its source; no code is taken from it
* User pictures: PS5Upload's profile picture code (the same author's) — the DXT5 encoder and the
  file set, which `engine/crates/ps4upload-engine/src/users_manage.rs` follows
* PS4 fan control: [ps4fancontrol](https://github.com/Ps3itaTeam/ps4fancontrol) (Ps3itaTeam,
  GPL-3.0) and its fork by [JKeyRandom](https://github.com/JKeyRandom/ps4fancontrol) (GPL-3.0),
  [payload-fan-control-ps4](https://github.com/grimstatic/payload-fan-control-ps4) (grimstatic) and
  [PS4-fan-control](https://github.com/ethylamine/PS4-fan-control) (ethylamine), with Zer0xFF's
  notes on the fan controller — how the fan threshold is set (`/dev/icc_fan`, the ioctl numbers,
  byte 5 of the profile, 79 °C as the PS4's own), which `payload/src/fan.c` implements itself; no
  code is taken from them
* [elfldr](https://github.com/ps4-payload-dev/elfldr) (John Törnblom, GPL-3.0-or-later) — the PS4's
  ELF loader; PS4Upload carries [its own build](third_party/elfldr) for the firmwares its releases
  don't start on
* [Alembic](https://github.com/fthdgn-gh/Alembic) (fthdgn-gh, GPL-3.0-or-later) and
  [LibOrbisPkg](https://github.com/maxton/LibOrbisPkg) (maxton, LGPL-3.0) — how a PS4 fake package
  is read and written, which `engine/crates/ps4upload-fpkg` follows (by way of PS5Upload's package
  code, the same author's)
* [LibProsperoPKG](https://github.com/SvenGDK/LibProsperoPKG) (SvenGDK, GPL-3.0) — the public
  debug packaging key values built into `engine/crates/ps4upload-fpkg/src/keys.rs` (values only,
  no code), and the reference packages its license entries were checked against

## Thanks

* [GoldHEN](https://github.com/GoldHEN/GoldHEN) (SiSTRo and the GoldHEN team): the homebrew
  enabler most PS4Upload users run. Its loader starts the PS4Upload helper, and its menu turns on
  the cheats PS4Upload adds.
* Everyone who tests PS4Upload and reports bugs on the UndefinedLab Discord.

PS4Upload is one tool among many. The PS4 homebrew scene is full of great work, most of it made
by people in their spare time. If something here saves you time, the people behind the tools it
lives alongside deserve the same thanks. **Please support them too.**

## License

GPLv3 (GPL-3.0-or-later), see [LICENSE](LICENSE). The Remote Play streaming code in
`engine/crates/ps4upload-rp` and the engine's Remote Play WebSocket (`rp_ws.rs`, `rp_auto.rs`) are AGPL-3.0-only (their files say so): see
[LICENSES/AGPL-3.0.txt](LICENSES/AGPL-3.0.txt).

**`.rar` support / UnRAR:** the desktop and Docker builds ship the UnRAR source compiled into a
separate program, `ps4upload-unrar`, that contains only PS4Upload's own code and UnRAR (used only
to *extract* RAR, never to compress or build a RAR-compatible archiver). The engine starts it and
talks to it over pipes; it does not link UnRAR. A GPLv3 §7 exception covers combining PS4Upload's
code with UnRAR in that program, and UnRAR's own license is reproduced as required. See
[`LICENSES/UnRAR-exception.md`](LICENSES/UnRAR-exception.md) and
[`LICENSES/UnRAR-license.txt`](LICENSES/UnRAR-license.txt).

## Support

If you find PS4Upload useful, consider buying me a coffee!

* Join UndefinedLab on Discord: [https://discord.gg/fzK3xddtrM](https://discord.gg/fzK3xddtrM)
  (`#ps4upload-chat` for help, `#ps4upload-bugs` for bug reports)
* Support me on Ko-fi: [https://ko-fi.com/B0B81S0WUA](https://ko-fi.com/B0B81S0WUA)
* Follow me on X: [@phantomptr](https://x.com/phantomptr)

[![Support me on Ko-fi](https://storage.ko-fi.com/cdn/kofi3.png?v=3)](https://ko-fi.com/B0B81S0WUA)

**Crypto**, straight to my hardware wallet. Send each coin only on its own network; anything
else can't be recovered.

| Coin | Network | Address |
| --- | --- | --- |
| BTC | Bitcoin | `bc1q36gxkvd3wfxy9azm8hft3rru9m6m9hjvn7u20n` |
| ETH | Ethereum | `0x2e787654db543B69FB011E16995C274dFAfc2286` |
| SOL | Solana | `G1q5XCCn3mePYpcx7uY17CwDsUaAZTcty56huUDvVqjG` |
| XRP | XRP Ledger | `rEVq3si3sm9NuWNuZiUZFKsUtwC3w9SrjR` (no destination tag needed) |

The same addresses, with a Copy button, are in the app under **Thanks & Support**. Support is
voluntary: a donation is a gift that buys nothing and isn't refundable (see
[Disclaimer](#disclaimer)).

<!-- supporters:start (scripts/supporters.mjs) -->
aazzawe · AciDFliX · ALi · Andre · Angry Cj · Ayan Bhattacharya · b1ackcoffee · B3aver08 · Bakasur · Beetle · BigPapii420 · broski · Bud · Christian · clincher · cybercho · Dan · David Rabilero · Dennis · DM · Doobey · drsam · f0d · Ferko · Florian · gabuscus · GerardoPTC · giorgen71 · GorFMan · Gr33k420 · Griffdaddy · Heng · here · hernanr1993 · Ice · J. R. Acosta · Jakob Trammell · Jasx316 · JB · Joe Szymkowicz · Joey Lam · John Malpas · Jojo007 · K3n1ch1V · Khairul Hazziq Zufar Che Zulkifly · kheops · Kojo220 · Kornakkel · KreeD · kuttenkop de kutjelikker · LEO · LSSwart · Luc56 · Lucky · maephisto · MagneTo · mais · Man Nguyen · Marc · Marv530e · Matt · Mayankk! · Mehmet · Meylan · mikekay1 · Milan Jana · Moes · Mohd Rahimi Samsuddin · Moleculdoooo · Muucuusss · nebula · Niftyas · Niko · OLEKSII MARTYNOV · Pablo · Pedro Madureira · Peejay571 · peter · PS5FOREVA · Reinyaa · reo · Ronnie K. · Rubén · RunWhiteboyRun · Ry · SailorJill · Saketh · San · Slappula · Snowcone Wizard · Sponge Bob · StrijderNL · thanks · Thanks man · thdork · The One Piece Is Real · TheOnlyDRAGooN (z3rounit) · TheSpielor · Tom · TOPMUSICMAN8 · Turcan Vadim · USER · Waleed · washbear · WordsWorthLess · YouTube: Clawh · Zeiko

…and 13 anonymous supporters. Thank you all! 💛

<!-- supporters:end -->
