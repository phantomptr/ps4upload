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

## Rebuilding

With the PS4 Payload SDK installed, and `xxd`:

```console
make elfldr        # from the repo root
```

`elfldr-ps4.elf` is checked in, so building the engine needs no SDK. After changing a source, build it
again and refresh `ps4upload.patch`.
