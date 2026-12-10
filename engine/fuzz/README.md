# Fuzzing the parsers

[cargo-fuzz](https://github.com/rust-fuzz/cargo-fuzz) targets for every parser in PS4Upload that
reads something it did not write: files a person hands the app, what a PS4 (or anything posing as
one) sends, what strangers send the Play Together hub, and the engine's own files after a crash.
A crash here is a real bug: these parsers run on input from anywhere.

This folder is its own cargo workspace. The engine's workspace, its tests and the PR checks never
build it; it needs a nightly toolchain and `cargo install cargo-fuzz`, which nothing else here
does. The nightly `fuzz` workflow runs every target.

## Targets

| Target | What it reads |
|---|---|
| `pkg_header` | A PS4 package's container: header, entry table, `peek`, `Ps4Package::open`, Stream & install's header reader |
| `sfo` | `param.sfo`, through the package reader's and the Library's parsers |
| `ava1_frames` | An AVA1 frame header, the core AVA1 messages and PS4Upload's own (`ps4upload_ava1::gen`); what decodes must encode and decode to the same value |
| `archive_index` | The listing of a `.zip`, `.7z` or tar (plain or compressed) an upload makes before sending |
| `rp_packets` | Remote Play: protobuf messages, Takion A/V packets into the video and audio assemblers, audio header, keyboard events, the registration answer, a typed PIN, the app's WebSocket text and pad frames |
| `settings_files` | The engine's own files: queue, schedules, automatic save backups, speed limit, experimental switches, Minion, the Collection, saved sources, Remote Play pairings |
| `engine_text` | Text from outside: an FTP listing, a source path, cheat names and a cheat index, a payload repository link, allow lists, a schedule time, a job id, a file mode |
| `hub_messages` | The hub: a room card, a list query, STUN packets, the client header, a room name, the control file, the geo table |
| `helper_c` | The PS4 helper's own C (`payload/src`): package header, `.zip` central directory, raw DEFLATE, method bodies, log levels, toasts, the kernel log's limits, account ids, activation, paths, process names, a registry query |

Most targets read their input from memory. `archive_index` and `settings_files` write it to one
scratch file first (their readers take a path), reused for every run. `.rar` is not here: it is
read by the separate UnRAR helper program.

## Running

From the repository root:

```sh
make fuzz-smoke                              # every target, 20 s each
make fuzz-smoke FUZZ_SECONDS=120 FUZZ_TARGETS="sfo helper_c"
```

Or from this folder, one target as long as you like:

```sh
cargo +nightly fuzz run sfo corpus/sfo -- -max_total_time=600
```

What a run finds stays in `corpus/<target>/` (not committed). A crash's input goes to
`artifacts/<target>/`; replay it with `cargo +nightly fuzz run <target> artifacts/<target>/<file>`,
then make it a plain unit test next to the parser before fixing it.

The owner's computer runs hot: keep local runs short and let the nightly workflow do the long
ones.
