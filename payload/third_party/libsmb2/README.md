# libsmb2 (vendored)

The SMB2/3 client in the PS4 helper (`payload/ps4upload.elf`): Minion on the PS4 uses it to browse
network shares read-only and to hand a package on a share to the PS4's installer
(`payload/src/minion_smb.c`, `minion_smb.h`).

## Source

[sahlberg/libsmb2](https://github.com/sahlberg/libsmb2) at `fc710a3` (2026-10-08, "examples/smb2-share-enum:
build against both the old and new share-enum API"), plus these upstream commits cherry-picked on top
(each fixes how the client handles a server's replies or a dropped connection):

| upstream | |
|---|---|
| `e94eee9` | client: enforce sealed replies, validate transform headers, cap receives (#493) |
| `ee56559` | sync: do not leak state when the connection fails mid-call |
| `b4a409e` | Free everything when a call is cancelled or the context is destroyed |
| `ccc53a1` | libsmb2: fstat: don't use a related compound without a CREATE |
| `8fa34fd` | libsmb2: set an error string when stat/truncate/rename/fstat/echo fail |
| `6cd18a5` | read: refuse a READ reply with more data than was asked for |
| `753e218` | libsmb2: stat/fstat/statvfs: fail a QUERY_INFO reply with no output buffer |
| `5199123` | NTLM: do not memcpy() from a NULL buffer when the encoder first grows |

The same files PS5Upload carries (its `payload/third_party/libsmb2`, last changed there in
`608d81dc`). Only the client library is here: `lib/` (core sources, no Kerberos, no QUIC / SMB
Direct, no platform ports), `include/`, and the licence files. `libdcerpc/`, the examples, tests and
build systems are left out. **The library's sources are unmodified.**

Ours: `config.h`, written by hand for the PS4 Payload SDK's FreeBSD 9 libc (and host builds),
replacing the CMake-generated one. On the PS4 (`__ORBIS__`) it renames the calls the console's libc
lacks, or that the helper must not import (an import the console does not have stops the whole
helper from starting), to the helper's own versions in `payload/src/minion_smb.c`:

| call | on the PS4 |
|---|---|
| `arc4random_buf` | the kernel's `kern.arandom` |
| `getaddrinfo`, `freeaddrinfo` | a numeric IPv4/IPv6 address, else the system's resolver (libSceNet, looked up at run time) |
| `getlogin_r` | none ("Guest" until the share's user is set) |
| `writev`, `readv` | `send` / `recv` (no new import) |
| `gethostname`, `select` | fail (only the library's server half, never used, calls them) |

It also sets `SOL_TCP` to `IPPROTO_TCP` (no `/etc/protocols` for `getprotobyname`) and defines `_U_`,
which `aes128ccm.c` uses and upstream leaves to the build.

`payload/Makefile` compiles every `lib/*.c` with `-DHAVE_CONFIG_H`, as third-party code (not under
`-Werror`), with the helper's memory pool (`HEAP_RENAMES`) so its allocations do not come from the
shared process's small libc heap.

## Licence and what it asks of us

The library (`lib/`, `include/`) is **LGPL-2.1-or-later** (`COPYING`, `LICENCE-LGPL-2.1.txt`; every file
carries the notice). PS4Upload is GPL-3.0-or-later, and the helper links libsmb2 statically into one
ELF. That is allowed: LGPL-2.1 §3 lets the code be used under the GPL (version 2 or any later version,
so GPL-3.0), and the helper is distributed under GPL-3.0 with its complete source.

Obligations we keep:
- ship the licence texts and keep every copyright notice (this folder; nothing removed);
- say what we changed and when (this file: the pin, the cherry-picks, `config.h`);
- make the complete corresponding source of the binary available (this repository: the helper, this
  library and the build files). Anyone can rebuild and relink the helper with a modified libsmb2
  (`make -C payload`).

## Updating

Copy `lib/*.c`, `lib/*.h`, `include/` and the licence files from a newer upstream (or PS5Upload's
copy), rebuild (`make -C payload`), check that the helper's imports did not grow
(`orbis-nm -u payload/ps4upload.elf` against the last release), run `make -C payload host-test`, and
check SMB on a PS4: list a share, install a package from it, and pull the network mid-install.
