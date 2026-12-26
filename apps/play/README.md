# PS4Upload Play

A console app for playing a friend's PS4 game, streamed by PS4Upload on their computer, on your
own console with your own controller. Two builds of the same code:

- **PS4** (title `FAKE99264`, the main build, `src/ps4/`): the guest. Join a Play Room (a room on
  the network, Play again, a friend's room, the public Rooms list, an invite pushed to this
  console, the phone's QR code, or its 6-character code) and play it full screen: picture
  (hardware H.264 decode), sound (Opus), rumble and light bar, room chat and voice with the
  controller's mic, and several controllers as several players.
- **PS5** (title `FAKE99265`, `src/ps5/`): the same guest, plus the companion role (see the room,
  let friends in, share the invite code and QR code, change the room's settings).

Every shortcut is TOUCHPAD + one button: + △ chat, + L1 mic on/off, + □ the Room menu; hold
OPTIONS + TOUCHPAD for the host's PS button; hold L1 + R1 + OPTIONS + TOUCHPAD to leave.

**On a PS4 Pro (9.00) it installs, opens, lists the rooms and closes; joining a room is not tested yet.** The PS4 build compiles, links, passes its import check and packs;
it has not been run on any console. See [docs/PS4.md](docs/PS4.md) for what is assumed.

The app needs a PS4Upload engine with Play Together and the app's channel (the release after
0.0.3): the routes and messages it uses are listed in [docs/ENGINE.md](docs/ENGINE.md). It only ever dials out: to the engine's
`/api/join/ws` and `/api/play/app` (port 19310), a UDP probe to port 19262 to find it, the hub
at `wss://ps4hub.phantomptr.com/ws` (or the one picked in Settings › Rooms hub, kept in `hubs.json`), and the console's own helper on `127.0.0.1:9132` when it
runs. Settings and the log are in `/data/ps4upload-play/`.

The app speaks PS4Upload's 21 languages: the console's system language when it is one of them
(else English), or the one picked in Settings. English is `src/ui/strings.hpp`; the others are
`i18n/<code>.json` (`python3 tools/i18n.py export` refreshes `i18n/en.json`, `check` runs in
`make test`). Chinese, Japanese, Korean, Arabic, Persian, Hindi, Bengali and Thai words are
shaped at build time with the pinned Noto fonts and shipped as small pictures
(`assets/i18n/<code>.bin`).

How rooms, routes and easy join work: [docs/ROOMS.md](docs/ROOMS.md),
[docs/ROUTES.md](docs/ROUTES.md), [docs/EASY_JOIN.md](docs/EASY_JOIN.md),
[docs/ROOM_CODES.md](docs/ROOM_CODES.md).

## Build

```sh
make -C apps/play ps4        # dist/PS4Upload-Play-<VERSION>-ps4.pkg (the PS4 app)
make -C apps/play            # the PS5 build: dist/FAKE99265/
make -C apps/play release    # also dist/PS4Upload-Play-<VERSION>-ps5.zip (+ .sha256)
make -C apps/play pkg        # dist/Play-for-PS5-FAKE99265-<VERSION>.pkg from dist/FAKE99265/
make -C apps/play test       # host unit tests and the network code against a stand-in engine
make -C apps/play shots      # every screen as a .bmp in build/host-tests/shots (after a build)
```

Or from the repository root: `make play-ps4` (the PS4 package), `make play` (that and the PS5
folder and zip), `make play-pkg` (both packages) and `make test-play`.

The compile steps run in Docker (`docker/Dockerfile`: Ubuntu 24.04, clang-18, lld-18, a pinned
Rust nightly); `PLAY_NO_DOCKER=1 ./build.sh` runs the PS5 steps on a Linux host that has the same
tools. The build fetches what it needs into `.deps/`, each checked by hash or commit: the PS5
payload SDK, libopus, the Noto fonts, the ATRAC9 converter and, for the PS4 build, the OpenOrbis
PS4 Toolchain v0.5.4 (`tools/fetch-openorbis.sh`; or set `OO_PS4_TOOLCHAIN` to an unpacked one).

- **PS4 package**: `tools/ps4-build.sh` compiles for the PS4's CPU, links with the OpenOrbis
  toolchain, checks every import (`tools/ps4-preflight.py`), then on this computer makes
  `eboot.bin` with the toolchain's `create-fself` (on an Apple Silicon Mac it runs under Rosetta)
  and packs the folder with PS4Upload's own PS4 package writer
  (`cargo run -p ps4upload-fpkg --bin ps4-app-pkg`), which reads the package back file for file.
  `ps4-app-pkg check <file.pkg> --content-id UP9000-FAKE99264_00-PS4UPLOADPLAY000` checks any copy.
- **PS5 package**: `tools/ps5-pkg.sh` packs `dist/FAKE99265/` with a PS5 package writer built
  from source at a pinned tag (it needs git and cargo; see the script), blocks stored, and reads
  it back. The folder install stays the main way on a PS5.

The version is VERSION (`0.0.3`); the PS5 build carries it as `contentVersion` `00.000.003`
(`node scripts/update-version.js` keeps it in step) and the PS4 build as APP_VER `00.03` (major x 10 +
minor, then the patch).

**Never launch the PS4 package on a PS5.** On the owner's PS5s (FW 13.60) launching any PS4 fake
package powers the console off.

## Install by hand (development)

- PS4: install `PS4Upload-Play-<VERSION>-ps4.pkg` with your package installer, then open
  PS4Upload Play from the home screen.
- PS5: copy `dist/FAKE99265/` to `/data/homebrew/FAKE99265` and register it, or install
  `Play-for-PS5-FAKE99265-<VERSION>.pkg`.

With a file `/data/ps4upload-play/dev` present, the app also reads one command at a time from
`/data/ps4upload-play/cmd`: `join ADDR PORT CODE`, `nearby ADDR PORT`, `host ADDR PORT`, `pick`,
`pickhost`, `pair`, `drop`, `leave`, `home`, `rooms`, `card N` (`card N watch`), `seat`, `thanks`,
`notice`, `exit`.

`tests/play_cli.cpp` is the app's network side on a computer (`build/host-tests/play-cli join
ADDR PORT CODE`, `companion ADDR PORT --pair`, `discover`), handy against a real engine.

Where the code comes from: [NOTICE.md](NOTICE.md). PS4Upload Play is free, comes with no
warranty and is not affiliated with or endorsed by Sony Interactive Entertainment; its Terms &
privacy screen and [DISCLAIMER.md](../../DISCLAIMER.md) have the terms.
