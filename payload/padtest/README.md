# Guests as Players 2–4 on a PS4: spike notes

Status: **a pad was added on the owner's 9.00 PS4 Pro** (2026-12-09, variant C, type 3). Its light
bar turned red (Player 2) and its PS press opened "Who's using this controller?". The PS4 had one
user, already playing with a real pad, so picking it made the console drop the guest pad: a second
user is needed. Not tested yet: a second user on the pad, buttons and sticks in a game, and the
helper's own `vpad.open`.

What held the earlier runs up: `sceUserServiceInitialize`, looked up in a libSceUserService loaded
by hand, crashed. The console stops a crashing process with SIGSTOP before its own handlers run, so
it looked like a call that never came back. Linking the library (as the helper does) fixed it.

## The question

Play Together seats room guests as real co-op players. On the PS5 the helper adds virtual
DualSense pads with `/dev/hid` requests. What is the PS4 way?

## What exists on the PS4

| Route | Evidence | Verdict |
|---|---|---|
| **A. The console's own virtual pads: libScePad `scePadVirtualDevice*`** | The SDK's `libScePad` stub exports `scePadVirtualDeviceAddDevice`, `…InsertData`, `…DeleteDevice`, `…GetRemoteSetting`, `…DisableButtonRemapping` (checked: `orbis-nm -D /opt/ps4-payload-sdk/target/lib/libScePad.so`). At least four public PS4 payloads add working pads with them (sources 1–4). The PS4's AddDevice sends the same request id (`0xC018482A`) as the PS5's `/dev/hid` ADD ioctl (source 4, source 5). | **Chosen.** It works in every game with no game patching. The console treats the pad as real and asks "Who's using this controller?". |
| B. In-game plugin that hooks `scePadOpen`/`scePadReadState` for users 2–4 | Plugins do hook scePad (a public gamepad plugin hooks `scePadRead`, `scePadReadState` and `scePadSetVibration`, source 6). nexHEN loads `.prx` plugins with `plugin_load` (`nexHEN/source/daemon/source/plugin_early_load.cpp`, `enter_plugin`) and `.elf` plugins by injection (`plugins.cpp`, `inject_game_elf`). | Fallback only. It needs per-game hooks, and a second **logged-in user** for each player. A `.prx` needs a fake-signed SELF, and the OpenOrbis `create-fself` tool is not installed here. |
| C. Kernel-level virtual HID or Bluetooth device | No public PS4 work found. `/dev/hid` is not confirmed on the PS4 (`padprobe.elf` checks for it). | Not pursued. |
| D. HEN features | nexHEN offers plugin loading, a kernel log server on 3232, and the BIN/ELF loaders. It has no pad feature. Its source has no handler for GoldHEN's `sys_sdk_*` syscall 500, so plugins that rely on it may not work there. | Used for the kernel log only. |

**Users.** A virtual pad gets a user the same way a real pad does: the console shows its
"Who's using this controller?" picker when PS is pressed on it. The pick (a local user, or a guest
user) signs that user in, and the game sees a normal Player 2 login. No physical controller is
needed for that user. `sceUserServiceLogin`/`Logout` exist in the user service, but no homebrew
caller was found, so they are not used. A pad can be seated straight into a user with
`sceMbusBindDeviceWithUserId(deviceId, userId)`. Public projects disagree on whether that faults
on the PS4 (sources 2, 3, 4), so it runs only when `bind_user` is asked for.

## How the virtual pad is made (route A, from the public payloads)

1. Load `libSceMbus` before touching libScePad. libScePad imports it, and a payload that skips
   this step can die on its first call.
2. Raise the process authid to `0x3800000000010003` and set all 16 Sce capability bytes to 0xFF.
   The virtual-device calls are refused without them.
3. Call `sceUserServiceInitialize(NULL)`, then `scePadInit()`, then `scePadSetProcessPrivilege(1)`.
   The reverse order of the last two answers 0x80920005. On the owner's 9.00 PS4 (first run),
   `scePadInit()` never returned when `sceUserServiceInitialize` had not been called; every public
   caller makes that call first, and they all run inside an existing system process, not one of
   their own from the ELF loader.
4. Call `scePadVirtualDeviceAddDevice(&{size=32, userId=1, 6×0}, type)`. It answers 0x803B0006
   even when the pad was added. The pad's handle is the low 32 bits of the DeviceId the console
   logs: `SCE_MBUS_EVENT_DEVICE_ADDED [DeviceId:0x7030d][type:..][subType:..]`. The log is read
   from the HEN's server on 3232, or from `/dev/klog` when that server is not running.
5. Call `scePadVirtualDeviceInsertData(handle, ScePadData*)`. ScePadData is the usual 120-byte
   struct (layout and static asserts in `src/vpad_ps4.h`). The pad is fed again every 16 ms.
6. Call `scePadVirtualDeviceGetRemoteSetting(handle, buf)` for what the game asked of the pad. One
   project reads rumble at bytes 3–4 and the light bar at 5–7; that is not confirmed.
7. Call `scePadVirtualDeviceDeleteDevice(handle)` to remove the pad.

The working device type depends on firmware: 3 on 11.00, 1 on 13.52. **9.00 is not known**, so
`vpad.open` takes `"type"` (default 3).

## What was built

- `payload/src/vpad_ps4.{h,c}`: the helper's AVA1 methods 188–194 (`vpad.open`, `.state`,
  `.states`, `.hb`, `.close`, `.output`, `.status`). Names, numbers and answer shapes are the
  same as PS5Upload's helper, so the engine's Play Together driver can be shared. The watchdog
  rests a pad after 400 ms with no state, removes it after 90 s, and keeps the authid raised only
  while a pad is open. The console calls sit behind `vpad_env_t`.
- `payload/tests/vpad_ps4_selftest.c` is a host test with a fake console, run by `make -C payload host-test`.
- `payload/padtest/padtest.c` builds two ELFs: `make -C payload padprobe padtest`.
- The engine side is not done. `engine/crates/ps4upload-engine` has the method constants but no
  Play Together pad driver yet, so the PS5 engine's `console_pad.rs` is the model.
- Not carried yet: touch, gyro, accel, and reading which user sits on a pad (`has_user` stays
  `null` unless a bind was done).

Licences: the code is written anew from public descriptions. No code was copied.

## Test plan (owner's PS4 Pro, FW 9.00, nexHEN). Ask before each run.

Before you start: read the console's row in `~/cairn/fleet/devices.md`. Send one payload per
session and wait for its notification plus 2 minutes before sending another. Recovery is holding
the power button.

1. **Probe (read only, low risk).** Send `padprobe.elf` to the ELF loader on 9021. You should see
   the notification "PS4Upload pad probe: reading only". Collect the output from the loader
   connection, or from `/data/ps4upload/padtest.log` over FTP 2121, together with
   `/data/ps4upload/debug/pad-calls.bin`.
   - Success: every `scePadVirtualDevice*` call and `sceMbusBindDeviceWithUserId` is found, the
     signed-in users are listed, and the `/dev/klog` and `/dev/hid` results are printed.
   - The `.bin` holds 256 bytes of each call. Disassemble it to confirm the 9.00 arguments before
     step 2.
2. **One pad (medium risk).** Pick a co-op game that shows "Player 2 press X" (any local co-op
   title on the console), or stay on the home screen. Make sure a second local user exists. Send
   `padtest.elf`. Within about 3 s it should add a pad and show the notification "a pad was added
   as Player 2".
   - At t=2 s it presses PS on the pad. The console should show "Who's using this controller?".
   - At t=6 s it presses Cross, which picks the highlighted user. The owner can also pick a user
     with the real pad.
   - From t=10 s, every 2 s the log shows the picked user's `connected 1`, a Cross every second
     and the left stick moving. In a game, Player 2 joins and moves.
   - After about 60 s the pad is removed and the notification "done" appears.
   - The set-up order is chosen by one letter in `/data/ps4upload/debug/padtest-variant` (none: `C`):
     `A` raise the authid, `sceUserServiceInitialize`, `scePadInit`, privilege (its log ends inside
     `sceUserServiceInitialize`, cause unknown: the watchdog wrote nothing, so it may have crashed);
     `B` `scePadInit` with the process's own authid, then raise, privilege;
     `C` `sceUserServiceInitialize` and `scePadInit` with the own authid, then raise, privilege
     (the helper's order);
     `0` the first run's order (raise, `scePadInit`, privilege), which hung.
     Every console call is logged before and after. A call that has not come back after 25 s is
     logged as "stuck in <step>" and the test ends by itself.
   - If AddDevice gives no DeviceId, write `1` into `/data/ps4upload/debug/padtest-type` and run
     again in a later session.
3. **Through the helper.** Send the helper as usual. Call `vpad.open` on slot 2, then `vpad.state`
   and `vpad.status`, from the engine or an AVA1 test client. Same success signs as step 2.

**Risks.** Raising the authid could crash the helper's process. If the helper shares a process
(GoldHEN's 9090 loader), every payload in that process ends with it, so use 9021. A stray pad can
stay on the console until a reboot. A wrong device type might confuse the controller list (a
reboot clears it). None of the projects list 9.00 as tested. AddDevice calls closer together than
2.5 s left a stray pad on one project's console; the helper enforces that gap. If the console
stops answering, hold the power button.

## Sources

Public PS4 homebrew that adds virtual pads, the PS4 SDK stubs and OpenOrbis headers (pad data layout). The list is kept in the private design notes.
