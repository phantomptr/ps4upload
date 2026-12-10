# Management methods of the PS4 helper (AVA1, port 9130)

Every management method PS4Upload's helper serves over AVA1 on port **9130**: its number and name,
its body, the helper's handler and the engine's caller. The helper dispatches them in
`payload/src/ava1_glue.c` (`rpc()`: the AVA1 data plane first, then a `switch` on the method); the
engine calls them through `engine/crates/ps4upload-ava1/src/client.rs` (`Client::call` and its typed
wrappers), and `POST /api/mgmt/call` calls any of them as it is (API.md).

Method numbers, typed bodies and `JOB_OP_*` numbers are in `app.toml` (this directory), copied from
PS5Upload's schema with the same numbers so the two engines can share code. A number in `app.toml`
that this page does not list is **not served** by the PS4 helper: it answers `ERR_UNKNOWN_METHOD`,
and the engine says 501 `unsupported`. The protocol's own methods (1-3, 16-25) and the rules every
method follows are in `third_party/ava1/spec/SPEC.md` §7; PS4Upload's paths and conventions are in
`PROFILE.md`.

Bodies: a typed body (`FsList`, `NodeStatus`, ...) is the AVA1 wire form from `app.toml`;
`MgmtText` is JSON text in and out (`{ok:true, ...}` or `{ok:false, err, ...}`; the engine turns
`ok:false` into an HTTP error). Unless a row says it was checked on a PS4, a method is not tried on a
PS4 yet.

## Protocol and data plane (AVA1's own)

| Method | Body | Helper | Engine | Notes |
|---|---|---|---|---|
| 1 `node.info` | empty -> `NodeInfo` | `ava1_glue.c` `node_info` | the AVA1 handshake | |
| pairing | the code shown on the TV | `third_party/ava1/c/ava1_server.c`, `ava1_glue.c` | `client.rs` `pair`, `api.rs` `/api/ps4/pair` | |
| 16 `job.copy` | `JobCopy` -> `Status` | `third_party/ava1/c/ava1_copy.c` with the helper's `may_read`/`may_write` | `file_tools.rs` (`/api/ps4/fs/copy`, `/fs/move` across drives) | `JF_MOVE` deletes each source file once its copy is durable |
| 17 `job.status`, 18 `job.cancel`, 21 `job.list` | (AVA1) | the data plane | `api.rs` (`/api/ps4/jobs`), `jobs.rs` (`/api/jobs`) | |
| 20 `job.run` | `JobRun` {op, args} -> `Status` | `ava1_op_register`: op 1 DELETE (`fs_delete.c`), op 12 ARCHIVE_EXTRACT (`zip_extract.c`) | `api.rs` `/api/ps4/fs/delete`, `file_tools.rs` `/fs/extract`, `health.rs` | other ops answer unknown op |
| 24 `job.parked`, 25 `job.discard` | `JobParkedList` -> `JobParkedResult`; `JobRef` -> empty | the data plane (`ava1_parked.c`; the helper advertises `CAP_JOB_RECOVERY`) | `unfinished.rs` (`/api/ps4/unfinished`) | this engine's unfinished uploads, kept 7 days in `/data/ps4upload/ava/jobs` |
| uploads (`JobOpen` and data lanes) | (AVA1 SPEC §11-13) | the data plane | `transfers.rs` | |
| 22 `c2c.allow`, 23 `c2c.send` | (AVA1 SPEC §18) | the data plane | none yet | console to console: not used by this engine |

## Helper methods (typed)

| Method | Body | Helper | Engine | Notes |
|---|---|---|---|---|
| 4 `node.status` | empty -> `NodeStatus` (`ps5_kernel` carries the PS4's firmware, `caps` is JSON `{platform, fw, data, model}`) | `ava1_glue.c` `node_status` | `lib.rs` `/api/ps4/status` | checked on a PS4 Pro (9.00) |
| 5 `node.shutdown` | empty -> empty (the reply first, then the exit) | `ava1_glue.c` `node_shutdown` | `lib.rs` `/api/ps4/shutdown`, the helper send (`ps4upload-core` payload.rs) | |
| 33 `fs.list` | `FsList` -> `FsListResult` (pages, `more`) | `payload/src/mgmt_fs.c` `mgmt_fs_list` | `lib.rs` `/api/ps4/fs/list`, `walk.rs` | |
| 34 `fs.stat` | `FsPath` -> `FsStat` | `mgmt_fs.c` `mgmt_fs_stat` | `api.rs`, `install_runs.rs` (verify) | |
| 35 `fs.mkdir` | `FsMkdir` -> empty (parents made) | `mgmt_fs.c` `mgmt_fs_mkdir` | `api.rs` | writable roots only |
| 36 `fs.rename` | `FsRename` -> empty; `ERR_CROSS_DEVICE` across drives | `mgmt_fs.c` `mgmt_fs_rename` | `api.rs`, `file_tools.rs` | |
| 38 `fs.read` | `FsRead` -> `FsReadResult` (`FS_READ_MAX` a call; `FSR_UNSAFE` for read-only system files) | `mgmt_fs.c` `mgmt_fs_read` | `api.rs` downloads, `games.rs` (app.db), `helper_send.rs` (the log mirror) | never the trust store `/data/ps4upload/ava` |
| 44 `fs.freespace` | `FsPath` -> free and total bytes | `mgmt_fs.c` `mgmt_fs_freespace` | `api.rs`, `preflight.rs` | |

## Helper methods (`MgmtText`)

| Method | Body | Helper | Engine | Notes |
|---|---|---|---|---|
| 10 `net.reach` | {host, port, timeout_ms?} -> {ok:true, ms} or {ok:false, timed_out, errno, err, ms} | `payload/src/net_probe.c` | `install_runs.rs` (the reach check of a stream install; `/api/ps4/install/reach`) | one non-blocking TCP connect from the PS4, 100..15000 ms, nothing sent; the same answer as PS5Upload's helper. An older helper answers unknown method and the check is skipped |
| 32 `fs.volumes` | {} -> {ok, volumes:[{path, fs, total, free, writable, device, drive, drive_id, drive_id_why}]} | `payload/src/apps.c` `apps_volumes` (`drive_ids.c`) | `api.rs` `/api/ps4/volumes`, `saves_usb.rs` | |
| 50 `app.launch` | {title_id} -> {ok, app_id} or {ok:false, err, code} | `apps.c` `apps_launch` | `api.rs` `/api/ps4/apps/launch` (experimental) | |
| 53 `app.lifecycle` | {op: running \| stop} -> {ok, running, app_id} or {ok, stopped} | `apps.c` `apps_lifecycle` | `api.rs`, `saves.rs`, `saves_auto.rs` | |
| 73 `hw.temps` | {} -> {ok, cpu, soc, cpu_usage_pct} (Celsius; the CPU's usage since the call before; null when unknown: `cpu_usage.c`) | `apps.c` `apps_temps` | `api.rs` `/api/ps4/temps` | |
| 80 `power.control` | {op: reboot \| rest \| off \| tick} -> {ok} or {ok:false, err, code}; tick (keep the PS4 from resting by itself): {ok, ticked} or err not_available | `apps.c` `apps_power`, `power_tick.c` | `api.rs` `/api/ps4/power`, `/api/ps4/power/tick` | the PS4 often closes the connection before it answers: the engine counts that as done |
| 139 `rp.readiness` | {} -> Remote Play's registry state | `payload/src/rp_account.c` `rp_readiness` | `api.rs`, `rp.rs`, `registry.rs` | read only |
| 197 `log.level` | {level?: 1-5, cats?: {name: 1-5}, until_s?} (empty: read) -> {ok, level, cats, until_s} | `ava1_glue.c` `log_level` (`plog.c`) | `api.rs` `/api/ps4/log-level` | a level above info ends after `until_s`; `payload/tests/plog_selftest.c` |
| 58 `proc.list` | {} -> {ok, procs:[{pid, ppid, name, title_id, app_id, memory_mib, threads, kind: app\|payload\|system, is_self, protected: null\|helper\|kernel\|system}], self, truncated} | `payload/src/proc_list.c` | `ps4upload-engine/src/console_tools.rs` | sysctl(KERN_PROC_PROC) and sceKernelGetAppInfo, as the PS4 Payload SDK's `ps` sample; read-only; `payload/tests/proc_rules_selftest.c` |
| 60 `proc.kill` | {pid, name?} -> {ok, pid, name} or {ok:false, err: protected (why) \| not_found \| changed \| refused \| bad_request} | `payload/src/proc_list.c` | `console_tools.rs` | SIGKILL after reading the process and its app info again, only for a game or app (a non-NPXS title id) or a homebrew payload (no app id, a `.elf` name that is not Sony's); never pid 0/1, the helper's own process, a P_SYSTEM/P_KTHREAD process or any other process (`proc_rules.c`); `name` given and different now: `changed` |
| 147 `net.ports` | {} -> {ok, ports:[{port, proto}], checked:[ports], next: -1, elapsed_ms} | `payload/src/proc_list.c` | `console_tools.rs` | a fixed list of 18 ports (homebrew and this app's: see `PORTS`), TCP and UDP: a bind on INADDR_ANY each, closed at once |
| 122 `notif.list` | {since_seq?} -> {ok, notifications:[{seq, time, text}], next_seq} | `payload/src/notify_rpc.c` (`notify_ring.c`) | `ps4upload-engine/src/messages.rs` | the helper's own notifications only (the last 32, in memory); `payload/tests/notify_ring_selftest.c` |
| 124 `notif.clear` | {} -> {ok, removed} | `notify_rpc.c` | `messages.rs` | the list only; the screen is not touched |
| 125 `toast.send` | {text} -> {ok} or {ok:false, err: bad_request \| refused, code} | `notify_rpc.c` -> `notify.c` | `messages.rs` (also once per install that ends) | sceKernelSendNotificationRequest, as the pairing code; text 1..240 bytes, control characters as spaces |
| 16 `job.copy` (core) | `JobCopy` -> `Status` | the AVA1 data plane (`third_party/ava1/c/ava1_copy.c`) with the helper's `may_read`/`may_write` | `ps4upload-engine/src/file_tools.rs` (`/api/ps4/fs/copy`, `/fs/move` across drives) | `JF_MOVE` deletes each source file once its copy is durable; the engine also keeps save data out |
| 37 `fs.chmod` | `FsChmod` -> empty | `payload/src/mgmt_fs.c` `mgmt_fs_chmod` | `file_tools.rs` | one path, bits & 07777; writable roots only, never the trust store, a folder above it or save data |
| 39 `fs.write` | `FsWrite` -> empty (`FSW_*` flags) | `mgmt_fs.c` `mgmt_fs_write` | `file_tools.rs` (whole file in 48 KiB `FSW_AT_OFFSET` chunks, the last with `FSW_COMMIT` and `FSW_CREATE` or `FSW_OVERWRITE`) | written to `<path>.ps4upload.tmp` (O_NOFOLLOW, fresh with O_EXCL on the first chunk), fsync, renamed over `<path>`; a folder there is never replaced; same path rules as `fs.chmod` |
| 213 `install.cancel` | {task} -> {ok, task, unregistered} or {ok:false, err: bad_request \| no_task \| unavailable \| refused, code} | `payload/src/install.c` `install_cancel_rpc` | `ps4upload-engine/src/console_tools.rs` | sceBgftServiceDownloadStopTask then sceBgftServiceIntDownloadUnregisterTask, looked up in libSceBgft at run time with the other installer calls (missing: `unavailable`, nothing called), unregister only after a stop that answered 0; signatures as OpenOrbis `include/orbis/Bgft.h` declares them (`int32_t f(OrbisBgftTaskId)`); only after the helper started an install (`no_task` before); by task number, not content id as on the PS5 |
| 144 `usb.eject` | {mount_point} -> {ok} or {ok:false, err: bad_request \| not_mounted \| busy \| refused, code} | `payload/src/usb_eject.c` | `console_tools.rs` | /mnt/usb0../mnt/usb7 only, mounted (getmntinfo), sync() then unmount(2) without MNT_FORCE; a toast says it can be removed; `payload/tests/usb_eject_selftest.c` |
| 208 `reg.read` | {q, skip?, budget_ms?, misses?} -> {ok, probed, found, next, elapsed_ms, entries:[...], miss?} (PS5Upload's grammar and answer) | `payload/src/reg_scan.c` (carried over from PS5Upload's helper) | `ps4upload-engine/src/registry.rs` (follows `next`, snapshots and diffs in the engine) | sceRegMgrGetInt/Str/Bin only (linked, as `rp_account.c`), one lock taken 64 probes at a time; secrets answered as a hash (the PS4's account id is at 0x0500 in a user's block, as on the PS5; 0x0400 is hidden too); `payload/tests/reg_scan_selftest.c` |
| 8 `log.syslog` | {max_bytes?} -> plain text (not JSON): the newest max_bytes (default 64 KiB, at most 192 KiB) from a whole line | `payload/src/sys_log.c` | `ps4upload-engine/src/console_logs.rs`, the bug report | sysctlbyname("kern.msgbuf"), two passes (size, then read; at most 1 MiB); read-only, takes nothing away; control bytes as `?`; `payload/tests/sys_log_selftest.c` |
| 7 `log.klog` | {max_bytes?} -> plain text; ERR_BUSY "klog_busy" when another reader holds /dev/klog and no log server answers on 3232 (`klog_relay.c`) | `sys_log.c` | `console_logs.rs` | open("/dev/klog", O_RDONLY\|O_NONBLOCK), one read, close: what is queued now, taken from it |
| 82 `time.get` | {} -> {ok, unix, usec, uptime_s} | `sys_log.c` | `console_logs.rs` (offset against the computer) | gettimeofday and CLOCK_MONOTONIC only; `time.set` (83) is not served: the PS4 Payload SDK has no Sony call to set the date, and setting the kernel clock directly is untested |
| 76 `hw.fan_threshold` | {op: get} -> {ok, celsius}; {op: set, celsius} -> {ok, celsius, before, read_back} or {ok:false, err: bad_request \| out_of_range (min, max) \| unavailable \| refused, errno} | `payload/src/fan.c` | `ps4upload-engine/src/fan.rs` (saved per PS4, set again for a newly started helper) | open("/dev/icc_fan", O_RDONLY); a 28-byte profile (the size the ioctl numbers encode) read with 0xC01C8F08, byte 5 (°C) changed, written with 0xC01C8F07, read again; a refused read writes a zeroed profile with byte 5 set; 60..79 only (79 is the PS4's own); one lock; `payload/tests/fan_selftest.c` |
| 20 `job.run (op ARCHIVE_EXTRACT)` (12) | `JobRun` {path, dest, overwrite?: "1"} -> `Status` (files and bytes, `current` the cause) | `payload/src/zip_extract.c` (`zip_index.c`, `inflate.c`) | `ps4upload-engine/src/file_tools.rs` | a .zip only (stored, deflate, zip64 sizes); the whole archive is checked first (names: no absolute, `..`, `.`, `\`, `:`; methods; encryption; existing files; free space plus the drive's margin); folders made below dest never through a link; each file written to `.zip-<16 hex>.ava-part` beside it (the name checked to fit before anything is written), CRC-32 checked, renamed; dest under the delete/rename rules; `payload/tests/inflate_selftest.c` (against zlib), `zip_index_selftest.c` |
| 94 `user.list` | {} -> {ok, users:[{slot, user_id, name, state:{account_id, np_env, login_flag}, activated}]} | `payload/src/accounts.c` | `ps4upload-engine/src/accounts.rs` | reads per slot (base + (slot-1)*0x10000): 0x07800100 user_id int, 0x07800200 user_name str 17, 0x07800500 account_id bin 8, 0x07800800 login_flag int, 0x0780B007 NP/env str; `payload/tests/accounts_selftest.c` |
| 90 `profile.activate` | {op: activate, slot, account_id} or {op: restore, slot, account_id?, np_env?, login_flag?} -> {ok, slot, user_id, before, after} or {ok:false, err: bad_request \| no_user \| refused \| readback_mismatch, key, code} | `accounts.c` | `accounts.rs` (a backup in the data folder before; `/restore` from it) | sceRegMgrSetBin account_id (8), SetStr NP/env "np" (3), SetInt login_flag 6, the writes and keys of charlyzard/PS4OfflineAccountActivator (9.00), bucanero/apollo-ps4 `source/offline_act.c`, sleirsgoevy/ps4-web-activator, quatrixone/p5-manager `offact-ps4`; signatures as OpenOrbis `include/orbis/RegMgr.h`; each write read back, a failure puts back what was read before; refused for a slot with no user |
| 182 `profile.np_state` | {slot} -> {ok, slot, user_id, activated, signed_in, online_id, dob, sub_account, offline_adult, age, login_flag, files:{auth_dat, config_dat, account_dat, token_dat}, backup, backup_slot} or {ok:false, err: bad_request \| no_user} | `payload/src/np_signin.c` | `ps4upload-engine/src/np_signin.rs` | read only; `payload/tests/np_signin_selftest.c` |
| 183 `profile.np_backup` | {slot} -> {ok, slot, user_id, created, text} or {ok:false, err: bad_request \| no_user \| not_foreground \| not_activated \| io} | `np_signin.c` | `np_signin.rs` (`/signin`: a copy of `text` kept by the engine, then the send) | keeps in /data/ps4upload/np-backup/0x<uid>.txt what np-fake-signin's PS4 build (np-fake-signin.c, `write_registry_state` and `write_np_files`) overwrites: 9 string and 13 int keys at slot 1's offset and the user's slot's, auth.dat, config.dat, account.dat, token.dat; the first backup is never replaced, another slot's rows are added once; only for the foreground user with an account id (as the payload itself requires) |
| 184 `profile.np_restore` | {slot} -> {ok, slot, user_id, written, failed, skipped} or {ok:false, err: bad_request \| no_user \| no_backup \| io} | `np_signin.c` | `np_signin.rs` | writes only listed keys, only values readable before, each read back; removes files that were absent; renames the backup to .restored when all went back |
| 93 `profile.set_local_username` | {slot, user_id, name} -> {ok, slot, user_id, before, after} or {ok:false, err: bad_request \| no_user \| changed \| not_available \| refused \| readback_mismatch, code} | `payload/src/users_manage.c` | `ps4upload-engine/src/users_manage.rs` | sceUserServiceSetUserName, looked up at run time (sceKernelLoadStartModule + sceKernelDlsym on libSceUserService.sprx; the PS4 Payload SDK's libSceUserService stub exports it); read back with sceUserServiceGetUserName (else the registry's user_name); a mismatch puts the old name back; `payload/tests/users_manage_selftest.c` |
| 96 `user.delete` | {slot, user_id} -> {ok, slot, user_id, slot_now_empty} or {ok:false, err: bad_request \| no_user \| changed \| not_available \| user_signed_in \| user_state_unknown \| refused, code} | `users_manage.c` | `users_manage.rs` (Settings › Experimental) | sceUserServiceDestroyUser (looked up at run time; in the SDK stub); refused for the foreground user (sceUserServiceGetForegroundUser) and any in sceUserServiceGetLoginUserIdList; an unreadable list refuses |
| 91 `profile.apply_avatar` | {op: list \| read \| apply, user_id, name?, offset?, remove?} -> list {files:[{name,size}]}, read {size, offset, hex (64 KiB at most)}, apply {copied, removed} | `users_manage.c` | `users_manage.rs` (makes the files, keeps the old ones on the computer, stages them in /data/ps4upload/avatar-stage/0x<UID>/ with fs.write) | /system_data/priv/cache/profile/0x<UID>/ (capitals, else small letters when only that exists); only avatar*/picture* .png/.dds, online.json, version.json are listed, read, written or removed; each written to a temporary name and renamed |
| 95 `user.create` | not served: the PS4 has no call to add a user | | `users_manage.rs` answers 501 `create_on_ps4` | |

## PS4Upload-only methods (400+)

| Method | Body | Helper | Engine | Notes |
|---|---|---|---|---|
| 400 `pkg.install` | `MgmtText` {op: probe} -> {ok, available, why}; {op: start, path} -> {ok, task, content_id, title_id, type, size, patch} or {ok:false, err: refused, code, already_installed}; {op: status, task} -> {ok, transferred, length, error, rest_sec, preparing, local_copy}; {op: start_url, url, content_id, type, size, patch} -> the same as start (Stream & install: the PS4 downloads the link); {op: uninstall, title_id, what: game \| patch} -> {ok, title_id} or {ok:false, err} | `payload/src/install.c` (BGFT loaded at run time) | `ps4upload-engine/src/api.rs`, `pkg_host.rs` (stream installs: `start_url`), `install_runs.rs` (follows `status`), `queue.rs` | the PS4's background installer copies and installs on its own |
