# PS4Upload's AVA1 application profile

What PS4Upload adds on top of AVA1. The protocol itself is `third_party/ava1/spec/SPEC.md` (the
submodule; the Rust crate `ava1` from crates.io at the same version). This file is the methods and
operations PS4Upload uses, the paths and ports it chooses, and the conventions its engine keeps.

- `app.toml`: the extension schema (method numbers, typed bodies, `JOB_OP_*`, `FSW_*`, error
  codes), copied from PS5Upload's with the same numbers. `make ava1-app-gen` writes
  `payload/gen/ava1_app_gen.h` and `engine/crates/ps4upload-ava1/src/app_gen.rs` from it.
- `MGMT_METHODS.md`: every method the PS4 helper serves, with its body, handler and caller.
- `vectors/`: wire test vectors.

## 1. Roles and ports

| AVA1 term | in PS4Upload |
|---|---|
| node | the helper: `ps4upload.elf` running on the PS4 (GoldHEN or nexHEN), the C library in `third_party/ava1/c/` with PS4Upload's own platform file `payload/src/platform_ps4.c`, and the handlers in `payload/src/` |
| client | the engine: `engine/crates/ps4upload-ava1` on top of the Rust crate `ava1` |
| application | PS4Upload (helper, engine, desktop app and web UI) |

| Port | What |
|---|---|
| **9130** (TCP, on the PS4) | the helper's AVA1 server (`PS4UPLOAD_AVA1_PORT`, `payload/src/config.h`) |
| **9131** (TCP, on the PS4) | the "still running" port (`life_port.c`): open while the helper lives, so a new send knows when the old helper has really gone |
| 9021 (TCP, on the PS4) | the ELF loader the helper is sent to (one process per payload); GoldHEN's own 9090 also works but runs every payload in one shared process |
| 19123 (TCP, this computer) | the engine's HTTP API (`PS4UPLOAD_ENGINE_PORT`), loopback by default |
| 19124 (TCP, this computer) | the engine's package server for Stream & install (`/pkg-host/<token>/<name>.pkg`), on the network |

PS5Upload's helper uses 9120/9121 and its engine 19113: the two apps never answer for each other,
and both can run on one computer.

## 2. Paths on the PS4

Everything the helper keeps is under `/data/ps4upload` (`PS4UPLOAD_ROOT`):

| What | Path |
|---|---|
| identity and trusted devices (the trust store) | `/data/ps4upload/ava/` (never read, listed, written or deleted through any method) |
| job directories (SPEC §14.3): unfinished uploads, kept 7 days | `/data/ps4upload/ava/jobs/` |
| job event log (one line per job open, resume, done, fail) | `/data/ps4upload/ava1_events.log` |
| start-up log (one fsynced line per step) | `/data/ps4upload/startup.log` |
| the helper's stdout and stderr (AVA1's own messages; the engine mirrors new lines into its log) | `/data/ps4upload/stderr.log` |
| takeover flag (a newer helper asks this one to stop) | `/data/ps4upload/takeover` |
| debug switches | `/data/ps4upload/debug/ava1-timing`, `ava1-log-small-off`, `ava1-prealloc-reopen-off` (`payload/Makefile`) |
| sign-in backups, avatar staging | `/data/ps4upload/np-backup/`, `/data/ps4upload/avatar-stage/` |

Paths the methods accept (`payload/src/path_policy.c`): writes inside `/data` (and its real spelling
`/user/data`), `/mnt/usb0..7` and `/mnt/ext0..1`, never those folders themselves; reads anywhere
writable, and any absolute path with the read-only "unsafe read" flag (`FSR_UNSAFE`: app.db, game
icons); never the trust store, and no tree operation (delete, move, upload root) on it or a folder
above it. A write is judged where a link really leads. Save data is refused to the Files operations;
only a restore writes there.

## 3. The data plane

The helper starts AVA1's data plane (`start_data_layer` in `payload/src/ava1_glue.c`) with:

- capabilities `CAP_DATA_PLANE`, `CAP_SHARED_JOBS`, `CAP_READBACK`, `CAP_JOB_RECOVERY`;
- at most 4 workers (the PS4 has few cores to give a payload);
- a credit (bytes in flight over every job) of a quarter of the helper's memory pool, 4 to 32 MiB;
- job directories idle for 7 days removed at start (`ava1_jobs_gc`).

`job.run` operations the helper registers (`JOB_OP_*` in `app.toml`):

| op | name | what |
|----|------|------|
| 1 | `JOB_OP_DELETE` | delete a tree (`payload/src/fs_delete.c`); refuses a path outside the writable roots and a mount point |
| 12 | `JOB_OP_ARCHIVE_EXTRACT` | a `.zip` on the PS4 extracted into a folder there (`payload/src/zip_extract.c`) |

Every other `JOB_OP_*` number in `app.toml` is PS5Upload's and answers unknown op here.

Unfinished uploads (`job.parked`, `job.discard`) are this engine's own uploads only (the job
directory remembers who opened it); the engine lists and discards them at `/api/ps4/unfinished`.

## 4. Errors

A refused call answers an AVA1 error status (`ERR_PATH`, `ERR_EXISTS`, `ERR_CROSS_DEVICE`,
`ERR_BUSY`, `ERR_UNKNOWN_JOB`, `ERR_IO`, `ERR_PROTOCOL`, `ERR_INTERNAL`, `ERR_UNKNOWN_METHOD`) with a
short cause (`fs_list_dir_path_denied`; a system error ends in `_errno_<n>`, so `_errno_2` is a
missing file). `MgmtText` methods answer `{ok:false, err, ...}` instead for what they refuse
themselves. The engine maps both to HTTP (`ava1_err` and `text_call_value` in
`engine/crates/ps4upload-engine/src/`): 404 `not_found` for a missing file, 403 `not_allowed` for
`ERR_PATH`, 409 for `exists`, `cross_device`, `busy`, 501 `unsupported` for an unknown method, 502
for a helper that does not answer (`helper_not_running`, `unreachable`).

## 5. Filesystem calls

- `fs.list` answers in pages (`more`); the engine's `walk.rs` reads every page.
- `fs.read` answers at most `FS_READ_MAX` bytes a call; downloads read in that size.
- `fs.write` writes in chunks (`FSW_AT_OFFSET`), the last with `FSW_COMMIT` and `FSW_CREATE` or
  `FSW_OVERWRITE`: the data goes to `<path>.ps4upload.tmp` beside the target and is renamed over it
  at the commit, so a cut write never leaves half a file. A leftover `.ps4upload.tmp` is one of the
  health scan's leftovers.
- `fs.rename` across drives answers `ERR_CROSS_DEVICE`; the engine then copies (`job.copy` with
  `JF_MOVE`).

## 6. The helper's life

1. Folders and the start-up log; privileges; the firmware.
2. Single instance (`takeover.c`): a helper already on 9130 is asked to stop, or this one exits.
3. The "still running" port 9131, then the AVA1 server on 9130, then a notification on the TV.
4. It runs until `node.shutdown` or a newer helper takes over, then stops cleanly. It never ends
   the process: GoldHEN's loader on 9090 runs every payload in one shared process.

A send of the helper (`ps4upload-core` `payload.rs`) first connects to the loader, then asks the
running helper to stop (`node.shutdown`) and waits until 9130 and 9131 have closed, and only then
sends the new one. The engine's gate (`helper_send.rs`) allows one send per PS4 at a time, two
minutes between two helpers to the same PS4, and no new helper while an upload, queue item, install
or scan runs there (unless forced). The engine stamps each helper image with its own key, so the
new helper trusts it without pairing; another device pairs with the code shown on the TV.

## 7. The engine's side

- `ps4upload-ava1` (`client.rs`): one `Client` per engine, with typed wrappers for the methods the
  engine uses, and `call` for any other (`POST /api/mgmt/call`).
- Uploads (`transfers.rs`), the queue (`queue.rs`) and installs (`install_runs.rs`) send their state
  changes to the event feed (`GET /api/events`) and the event journal (`<data>/events/`).
- Stream & install: the engine serves the package on 19124 and gives the PS4's installer the link
  (`pkg.install` `start_url`); before that, the helper's `net.reach` checks the PS4 can connect to it.
