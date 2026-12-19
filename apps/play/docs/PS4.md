# The PS4 build

PS4Upload Play's main build: the guest app for the PS4 (title `FAKE99264`, content id
`UP9000-FAKE99264_00-PS4UPLOADPLAY000`, name "PS4Upload Play", category `gd`), built with the
OpenOrbis PS4 Toolchain and packed by PS4Upload's own PS4 package writer.

**On a PS4 Pro (9.00) 0.0.13 installs, opens, lists the rooms and closes; the rest is not tested yet.** It compiles with no errors, links, passes the import check and the
package reads back file for file. It has not been installed or run on any console.

**Never install or launch it on a PS5.** On the owner's PS5s (FW 13.60) launching any PS4 fake
package, even an untouched OpenOrbis sample, powers the console off while the package's file
system is mounted, before the app starts. Test on a real PS4 only.

## How to build

```
make -C apps/play ps4        # dist/PS4Upload-Play-<VERSION>-ps4.pkg
make -C apps/play ps4-pkg    # only the package, from an already compiled build/ps4/play.elf
make -C apps/play unit       # host tests; test_ps4 checks the picture conversion and the pad mapping
```

1. `tools/fetch-openorbis.sh`: the OpenOrbis PS4 Toolchain release v0.5.4,
   `toolchain-llvm-18.tar.gz`, checked against its published SHA-256
   (`3c7cd5bb593ca74fa1c13fd59f3938dc0fc07985167f7275063019e63abe4526`) and unpacked into
   `.deps/openorbis-0.5.4/`. Set `OO_PS4_TOOLCHAIN` to use another unpacked copy.
2. In the play build image (Docker, `docker/Dockerfile`): `tools/build-in-container.sh assets`
   (art, music, font, translations into `build/assets`), then `tools/ps4-build.sh compile`:
   target `x86_64-pc-freebsd12-elf -march=btver2` (Jaguar has AVX and F16C, no AVX2 or FMA),
   OpenOrbis's musl headers, libc++ and import stubs and its `link.x`; libopus 1.5.2 (pinned
   SHA-256), BearSSL, qrcodegen, the WebRTC library (`rtc/`, Rust, the pinned nightly), the app
   (everything but `src/ps5/`) and `src/ps4/`. Then `tools/ps4-preflight.py` checks every import
   of `play.elf` against the system modules it links, and fails on an undefined weak symbol.
3. On this computer (macOS, or x86_64 Linux; cargo): `tools/ps4-build.sh pkg` runs the
   toolchain's `create-fself` (`bin/macos/create-fself-macos` is an x86_64 program: Rosetta on
   Apple Silicon) on the relative path `play.elf` (it writes the input path into its output), for
   `eboot.bin` (paid 0x3800000000000011); lays out the folder (`eboot.bin`, `sce_sys/icon0.png`,
   the samples' `sce_sys/about/right.sprx` and `sce_module/` (libc.prx, libSceFios2.prx),
   `assets/`, `LICENSE`, `NOTICE.md`); writes `sce_sys/param.sfo` (`ps4-app-pkg sfo`: APP_TYPE 1,
   APP_VER/VERSION from VERSION, ATTRIBUTE 0, CATEGORY `gd`, CONTENT_ID, DOWNLOAD_DATA_SIZE 0,
   SYSTEM_VER 0, TITLE, TITLE_ID); and packs it (`ps4-app-pkg build`, `ps4upload_fpkg::ps4_app_pkg`):
   it refuses an `eboot.bin` that is not a PS4 SELF, writes `<content id>.pkg.partial`, reads it
   back with the PS4 package reader comparing every file's SHA-256, then renames it and checks
   content id, title id and CATEGORY. `make ps4-pkg` copies it to
   `dist/PS4Upload-Play-<VERSION>-ps4.pkg` and runs `ps4-app-pkg check` on the copy.
4. APP_VER/VERSION has two parts (`NN.NN`): major x 10 + minor, then the patch, so 0.0.3 is
   `00.03`, 0.0.30 is `00.30` and 0.1.2 is `01.02` (the build stops if a version does not fit:
   major or minor over 9, patch over 99).

No nptitle.dat, npbind.dat or trophies: the app uses no PSN services. The writer makes the
licence (license.dat/info), keystone and PlayGo files itself.

## What compiled

Everything the PS5 build compiles except `src/ps5/` (`src/pad/` is shared) compiles for the PS4 with **0 errors and 0
warnings** (with `-Wall -Wextra`), and links into one ELF:

| part | files | result |
| --- | --- | --- |
| core | 15 | ok |
| net | 7 (+ tls_roots.c) | ok |
| ui | 3 | ok |
| app | 17 | ok |
| libopus 1.5.2 (fixed point) | 129 | ok |
| BearSSL | 293 | ok |
| qrcodegen | 1 | ok |
| src/pad (shared with the PS5) | 1 | ok |
| src/ps4 (new) | 8 .cpp + emutls.c | ok |
| src/voice (shared with the PS5) | 2 | ok |
| the WebRTC library (`rtc/`, Rust) | 1 staticlib | ok |

Every import of the linked ELF is checked on every build (`tools/ps4-preflight.py`, below).

## WebRTC on the PS4 (built, not run)

The PS4 app joins rooms over the internet by itself, as the PS5 app does (docs/ROUTES.md): the
same WebRTC library (`rtc/`, str0m 0.26), the same `src/net/rtc.cpp` and `app/guest_rtc.cpp`;
`route_pick.cpp` offers the WebRTC way on every build (the PS4-only "only reachable over the
internet" message and its fallbacks are gone; a WebRTC failure says what failed, as on the PS5).

- Built in `tools/ps4-build.sh compile`, in the play build image, with the PS5 build's command
  (`tools/build-in-container.sh`): `cargo build --release --target x86_64-unknown-freebsd
  -Z build-std=std,panic_abort -Z panic-immediate-abort`, RUSTFLAGS `-Z tls-model=emulated
  -C panic=immediate-abort --cfg getrandom_backend="custom"`, plus `-C target-cpu=btver2` (Jaguar).
  Into `$PS4_OUT/rtc`; `CARGO_HOME` is `$PS4_OUT/cargo` (seeded from the PS5 build's downloads).
- Why the FreeBSD target fits: OpenOrbis's `libc.a` is musl, but its threads, clocks, errno
  (`__errno_location` calls libkernel's `__error`) and sockets are libkernel's, i.e. FreeBSD's ABI,
  which is what Rust's std for FreeBSD expects. The library's imports after linking, all
  libkernel's: `__error`, `_umtx_op`, `clock_gettime` (Rust passes FreeBSD's CLOCK_MONOTONIC = 4,
  the right id for libkernel), `pthread_getthreadid_np`, `pthread_key_create`,
  `pthread_key_delete`, `pthread_setspecific`. Its libc calls (malloc, posix_memalign, memcpy,
  strerror_r, log, pow, ...) come from musl's `libc.a`, linked in.
- Two things OpenOrbis does not have, now the app's own:
  - `__emutls_get_address` (`src/ps4/emutls.c`): emulated TLS, compiler-rt's scheme (an index per
    variable, a per-thread array in a libkernel pthread key, freed at thread end). It uses no
    `pthread_once` or mutex: musl's headers size those types differently from libkernel's. Tried
    off the console with 16 threads x 100,000 updates of four thread-local variables (initial
    value, zeroed, 100 bytes, 64-byte aligned): no mix-ups (x86 Linux, clang `-femulated-tls`).
  - `arc4random_buf` (`src/ps4/rtc_glue.cpp`): std's hash-map keys only; from `kern.arandom` (the
    app's `secure_random`), else the app's own mixer. The library's keys and certificates come
    from `prtc_platform_random`, as on the PS5.
- The import check, `tools/ps4-preflight.py` (run by `ps4-build.sh` after linking): each import of
  `play.elf` must be exported by one of the modules it links (OpenOrbis's stubs: libkernel,
  libSceNet, libSceSysmodule, libSceUserService, libSceSystemService, libSceVideoOut, libScePad,
  libSceVideodec2, libSceAudioOut, libSceAudioIn), and an undefined weak symbol fails it (it
  would be called at address 0). Last build (0.0.3): 119 imports, 7 of them the WebRTC library's,
  0 missing.
- Size (0.0.3): `play.elf` 4,746,104 bytes (the WebRTC library is about 3 MB of it); the package 36,962,304 bytes.

Untested (needs a PS4): that the app starts with the library in; emulated TLS over libkernel's
pthread keys; `_umtx_op`; UDP to the internet from a PS4 app (STUN, ICE, DTLS through a home
router); the AES-GCM and SCTP rate on a 1.6 GHz Jaguar next to the picture decode.

## Room voice on the PS4 (built, not run)

`src/ps5/voice.cpp` and `mic.cpp` moved to `src/voice/` (`voice_io.cpp`, `mic.cpp`) and are
built for both consoles unchanged: the microphone on a thread of its own through libSceAudioIn
(the voice-chat port, 16 kHz mono, 256-sample grains, opened only while the mic is switched on
in a room and the app is in front), Opus at 24 kb/s in 20 ms frames (12 kb/s in 40 ms when the
engine says so), the voice-activity gate for open mic, the host's mute, the others' voices
decoded and mixed into `src/ps4/sound.cpp`'s output with the game's sound dipped under them,
volume and mute per person, and the speaking indicator. `sound.cpp` also checks for a headset
every 2 s (`sceAudioOutGetPortState`, bit 0x40), as on the PS5: open mic needs one.

The one difference: **no push-to-talk button.** The DualShock 4's SHARE is the PS4's and never
reaches an app, so `platform::kTalkButton` is false on the PS4 and the Room menu's mic switch is
the talk switch ("While my mic is on"), as on a PS5 where the host lets the game have Create.

Untested (needs a PS4): `sceAudioInOpen(user, 0, 0, 256, 16000, 0)` on a PS4 (the PS5's
parameters; public PS4 sources give the same for the voice port), with the DualShock 4's own mic
and a headset on its jack; `sceAudioInGetSilentState`; the headset bit; the Opus encoder's CPU
time on a Jaguar beside the decode.

## The PS5 check (built, not run)

A PS5 installs PS4 packages and opens them in its PS4 mode. At start the PS4 app reads the CPU
with CPUID (`src/ps4/console.cpp`, an instruction, no system call, logged as `cpu: ...`): every
PS4 and PS4 Pro has AMD Jaguar cores, family 16h; a PS5 has Zen 2, family 17h. Anything but an
AMD family 16h gets a screen in the console's language, "This is PS4Upload Play for PS4, and this
console is a PS5 ...", and the app closes on ✕ or ○; nothing else starts (no network, rooms or
sound). The family arithmetic is tested on the host (`test_ps4`).

Not known: whether a PS5's PS4 mode reports its own CPU to a PS4 app or a Jaguar. If it reports
a Jaguar, the check lets the app run there, as before. No other signal was found to be reliable
without a PS5 to look at: OpenOrbis's libkernel has no `sceKernelIsProspero`-style call, and
`sceKernelGetCompiledSdkVersion` is the app's own SDK, not the console's. And it cannot help
where the console powers off at launch (above): that happens before the app starts.

## What needed `#ifdef`s

Only small ones, all `PLAY_PS4` next to the existing `PLAY_PS5`:

- `net/net.cpp`, `net/hub.cpp`: non-blocking sockets through `SO_NBIO`, `sceNetInit`,
  `sceKernelUsleep`, no `getaddrinfo` (same as the PS5).
- `net/net.cpp` `now_us`: OpenOrbis's headers are musl's (CLOCK_MONOTONIC = 1) while
  `clock_gettime` is libkernel's (FreeBSD ids: 1 is CLOCK_VIRTUAL, 4 is CLOCK_MONOTONIC), so the
  PS4 build passes 4.
- `net/tls.cpp`: random numbers from `kern.arandom`, names through `sceNetResolver*` (same as the
  PS5).
- `app/platform.hpp`: `kTalkButton` (false: the DualShock 4 has no talk button for an app).
- Compiler flags: `-D_DEFAULT_SOURCE` (musl hides `usleep`/`nanosleep`/clock ids under
  `-std=c++20` otherwise); no `-mavx2 -mfma`.

## The PS4 platform layer (`src/ps4`)

- `display.cpp`: `sceVideoOutOpen`, three linear 1920x1080 A8R8G8B8 sRGB framebuffers in
  write-combined direct memory, flip with vsync; before drawing, it waits (on the flip event) until
  at most one flip is pending. The app's canvas is R,G,B,A in memory, so red and blue are swapped
  while copying. The copy, and the game picture's conversion, are split over the caller and three
  worker threads, as on the PS5. The overlay bands (chat, toasts) are blended over game pictures.
- `nv12.cpp`: decoded NV12 to A8R8G8B8, BT.709 limited range with the PS5's integer formula,
  respecting the decoder's pitch. Pictures smaller than the screen are scaled to fill it by nearest
  sample, as on the PS5; each source row is converted once even when the scale repeats it (a 720p
  picture costs 0.9 M conversions, not 2 M). Built with `-march=btver2` (Jaguar: SSE4.1 and AVX,
  no AVX2 or FMA) the rows go 8 pixels a step with SSE4.1 (`pmaddwd`, saturating packs), the
  scalar integer formula exactly; the scalar path stays for other builds. Tested on the host:
  `tests/test_ps4.cpp` checks every Y with every U,V pair, and rows of widths 1-70 at odd
  offsets, SSE4.1 against scalar, bit for bit (in `test_ps4_btver2`). Not timed on a PS4.
- `video.cpp`: the game picture, modelled on `src/ps5/video.cpp`: a queue of access units from
  the network thread, one libSceVideodec2 decoder (module 0xCF, as the PS5's 207), depth 1, the
  parameter sets in front of each keyframe, keyframe waits, skip to the newest when behind, a
  rebuild after five errors in a row, the same stats. **H.264 only**: the hello tells the engine
  `hevc:false, main10:false` (`app/guest.cpp`, `PLAY_PS4`), so an HEVC session gets the engine's
  codec warning and shows no picture. The libSceVideodec2 structures are shared with the PS5 build
  (`src/ps5/vdec2.hpp`, moved out of `src/ps5/sys.hpp` unchanged).
- `sound.cpp`: `src/ps5/sound.cpp` without the room's voices and the headset check:
  `sceAudioOutOpen` (256 frames, 48 kHz, S16 stereo), the game's Opus through the jitter buffer,
  menu music (`music.pcm`, now in the package) and button sounds.
- `mem.cpp`: direct memory, as `src/ps5/mem.cpp`.
- The controller is the PS5's own thread, now shared: `src/pad/padio.cpp` (moved from
  `src/ps5/`), with the mapping in `src/core/padmap.cpp` (tested on the host). One thread reads
  `scePadRead` every 4 ms for the menus (held and pressed bits, the left stick as the d-pad, "the
  system has the pad" from the intercepted bit); while joined it sends the pad to the host as the
  PS5 does (buttons through the held chords, sticks, triggers, up to two touches scaled to
  1920x1080, gyro and acceleration; on a change, motion alone every 8 ms, a heartbeat every
  100 ms; "nothing pressed" once while the system or the Room menu has the pad), applies the
  host's rumble (`scePadSetVibration`) and light bar (`scePadSetLightBar`, reset when leaving),
  and seats the other signed-in users' controllers on connections of their own, as the PS5 build
  does (integration design (d); not local multi-player in one window, #1075). The only
  difference: `scePadSetVibrationMode` is the PS5's only, so the PS5 passes it in
  `padio::Options` and the PS4 passes nothing. `tests/test_ps4.cpp` takes a DualShock 4 sample
  laid out byte by byte as the PS4's ScePadData through to the engine's pad frame.
- `platform.cpp`: `sceUserServiceInitialize` / `GetInitialUser` / `GetUserName`, the system
  language, files under `/data/ps4upload-play`, assets from `/app0/assets`, and `main`.
- Room voice: `src/voice/` (shared with the PS5), below. No-op: the power tick.

### Video and sound: written, built, not run

**Not run on a PS4 yet** (nor on a PS5: launching any PS4 fPKG powers our PS5 off, see below).
Everything here compiles with 0 errors and 0 warnings and links; the package builds. What is only
assumed, to check first on a real PS4 (each is logged):

- The libSceVideodec2 structures: the same as the PS5's (the sizes the shadPS4 emulator uses for
  PS4 games agree). If the output structure is the older, shorter one, `frame_pitch_in_bytes` is 0
  and the pixel pitch is used.
- The memory types: Onion (cached, type 0) for the decoder's CPU memory, CPU+GPU memory, its
  pictures (the CPU reads them for the conversion) and the access units; Garlic (write-combined,
  type 3) for its GPU memory. The PS5 uses type 12 for all of them, which the PS4 does not have.
- The H.264 level: it asks for 5.2 (as the PS5), then 5.1, then 4.2 if creating fails.
- That the pictures are linear NV12 with the chroma plane right after the reported height (as
  measured on the PS5). The first picture's size, format and pitch are logged.
- That `libSceVideodec2` resolves after `sceSysmoduleLoadModule(0xCF)` (the ELF imports it).
- Speed: the conversion is 4 threads of SSE4.1 rows on a 1.6 GHz Jaguar, plus the hardware
  decode. The log's `stats:` line every 10 s gives decode and convert times; 1080p60 may not
  keep up, 720p (the likely PS4 stream) has the better chance.

### The controller: written, built, not run

**Not run on a PS4 yet.** The PS4 build streams the pad, takes the host's rumble and light bar,
and seats other controllers, all with the PS5's code; it compiles with 0 warnings, links (the
ELF imports `scePadSetVibration`, `scePadSetLightBar`, `scePadResetLightBar`,
`scePadSetMotionSensorState`, `scePadGetControllerInformation`, `scePadClose`,
`sceUserServiceGetLoginUserIdList`, all in OpenOrbis's stubs) and the package builds. Assumed, to
check first on a real PS4:

- ScePadData is the PS5's 120-byte layout, with acceleration (g) at 0x1c and angular velocity
  (rad/s) at 0x28. OpenOrbis's `OrbisPadData` names these two the other way round (`vel`, then
  `acell`); if the console agrees with OpenOrbis, the host gets gyro and acceleration swapped (a
  game's motion aiming would move with tilt, not turn). Check: hold the pad still; acceleration
  reads about 1 g on one axis and the gyro about 0.
- `scePadGetControllerInformation` puts the touchpad's resolution at bytes 4-7 (the DualShock 4
  is expected to say about 1920x943). The log line `pad: touchpad WxH (info rc)` shows it; if it
  stays 1920x1080, touches near the bottom edge never reach the host's bottom rows.
- The DualShock 4's SHARE button is the system's and never reaches an app, so a PS4 guest has
  no Create bit (the host never sees Create; push-to-talk on Create has nothing to hold). The PS
  button goes through the held chord, as on the PS5.
- `scePadSetVibration`'s two bytes are {large (left), small (right)} motor, 0-255, as the host
  sends them. The log shows the first five calls and the `stats:` line counts them.
- An app may set the light bar (`scePadSetLightBar`), and `scePadResetLightBar` gives it back to
  the user's colour.
- Other signed-in users: `sceUserServiceGetLoginUserIdList` lists up to 4 ids on the PS4 (the
  buffer has room for 64), and `scePadOpen(user, 0, 0, NULL)` opens each one's pad from this
  app. The log says `pad: another user ... open`.
- The intercepted bit (0x80000000) marks the system's samples, as on the PS5.
- `scePadSetMotionSensorState(handle, true)` turns the motion sensors on (logged).

## First run on a PS4: what to check

Everything below is written and built, and assumed from public sources and the PS5's behaviour;
the log (`/data/ps4upload-play/`) prints each one. In order: the home screen on screen and the
pad working; the decoder's structures, memory types and the H.264 level (the first picture's
size, format and pitch are logged); the `stats:` line's decode and convert times at 720p and
1080p; sound; the pad's motion axes and touchpad size; the mic and a headset; WebRTC to a room
on the internet. A real PS4 (1.6 GHz Jaguar) is slower than a PS5 in its PS4 mode, so a decode
time measured on a PS5 says little here.
