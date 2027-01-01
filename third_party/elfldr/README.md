# elfldr: PS4Upload's own build

Upstream: <https://github.com/ps4-payload-dev/elfldr> (GPLv3+, John Törnblom), at commit `7c06abb`.
The sources here are upstream's plus `ps4upload.patch`; `elfldr-ps4.elf` is built from them.

The helper is sent to this loader's port, 9021. With GoldHEN, the app starts it through GoldHEN's own
loader on 9090. No release of it starts on firmware 13.52 to 14.04 (v0.7 does not know them), nor on
some firmwares below 6.50. There the app sends this build; everywhere else it still uses the releases
(`client/src/lib/loaderStart.ts`).

## The changes

- **No downloads from web links, and no HTTP requests.** They are the only reason upstream links
  `libSceSsl2` and `libSceHttp2`, which are reported to stop it below 6.50 (upstream issue 19).
  PS4Upload sends the file itself. An HTTP request could also be made by any web page open on the
  same network.
- **A connection that stays silent for 15 seconds is dropped.** The loader serves one connection at a
  time, and upstream waits for ever: a computer that went to sleep while sending kept port 9021 busy
  until the PS4 restarted. The payload that inherits the connection has no such limit.
- **An ELF without section headers, or whose parts lie outside the file, is refused.** Upstream works out
  how much to read from those headers; without them it wrote past its buffer and could stop. The reading
  is in `elfread.c`, tested by `payload/tests/elfldr_read_selftest.c`.
- The start line in its log names this build instead of the time it was compiled.

## As raw code, for GoldHEN's loader

GoldHEN's loader on port 9090 was made for raw code (`.bin` files). Users report that theirs takes
`elfldr.elf` and never starts it, on firmware the loader knows (one on 9.00; issue 227 on 14.02):
most likely a GoldHEN that starts no ELF files. We have none like that to check. Upstream publishes `elfldr.bin`
for loaders of raw code: `bootstrap-bin.c` in front of the ELF, which maps memory, copies the
ELF's parts, fills in its addresses and runs it.

`bootstrap-bin.c` and `bin_x86_64.x` here are upstream's, unchanged. Only the start code is kept,
as `binstart-ps4.bin` (2384 bytes): the engine puts it in front of the ELF loader it sends, this
build or a release, and the ELF's length behind it (`engine/crates/ps4upload-engine/src/own_loader.rs`).
In front of `elfldr-ps4.elf` that is byte for byte what the SDK links as `elfldr-ps4.bin`, which the
Makefile checks. `payload/tests/elfldr_binstart_selftest.c` runs the start code for real on Linux, in front
of a small program. It has not been tried on a PS4 yet.

### What goes out this way is the lean build

`elfldr-ps4-lean.elf` is the same source without `libSceNet`. The SDK links that library into every
program, and the loader never calls it. The kernel log of issue 227 (CUH-12xx, 14.02, GoldHEN 2.4b19)
shows the loader's own process crash each time while the SDK's start code loads it: in
`sceSysmoduleLoadModuleInternal`, on a lock that was never set up. Why it is not set up on that PS4 is not
known. The lean build has no such step. It is sent only when the normal loader did not open port
9021, so nothing changes where that works. It may well be that the helper, which needs such
libraries, then crashes the same way: the kernel log would show it. Not tried on a PS4 yet.

## With the helper in it: ps4upload-helper.bin

One file that starts the loader and PS4Upload's helper, for whoever starts it without the app. It is the
same loader, not a line of it changed, built once more with `carried.c` (ours): a program packed into it is
unpacked, checked and started in a process of its own once port 9021 listens, exactly as if it had been sent
there. `elfldr-carrier.small` is that build without its empty room and is checked in; `carrier.py` and the
engine (`one_file.rs`) put the helper into it and `binstart-ps4.bin` in front. The helper never runs in GoldHEN's own
process, which every payload sent to port 9090 shares. `payload/tests/carried_selftest.c` runs the unpacking
code here. Not tried on a PS4 yet.

## Rebuilding

With the PS4 Payload SDK installed, and `xxd`:

```console
make elfldr        # from the repo root
```

`elfldr-ps4.elf`, `elfldr-ps4-lean.elf`, `binstart-ps4.bin` and `elfldr-carrier.small` are checked in, so building the engine needs no SDK. After
changing a source, build them again and refresh `ps4upload.patch`.

The two `.elf` files were built with LLVM 21 (`LLVM_CONFIG=/usr/lib/llvm-21/bin/llvm-config`): with it they come out
byte for byte the same. Another LLVM gives other code of the same source.
