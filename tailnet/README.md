# tailnet

A small, gaming-only Tailscale node in C11, for the engine (through `engine/crates/ps4upload-tailnet`)
and the PS4 helper. Userspace sockets only: no VPN driver, no Tailscale app. The same core as
ps5upload's, kept in step with it by hand.

- Control: keys, `/key` over TLS, the ts2021 Noise channel, HTTP/2, register (pre-auth key or login
  URL), the map long-poll, key-expiry warning.
- Data plane: one poll() thread with the UDP socket (STUN, disco, WireGuard) and non-blocking DERP
  over TLS 1.2; IPv4; answers ICMP echo.
- `tn_config.serve` (src/fwd.c) turns the node into a server of a fixed port list: the list AND the
  tailnet's own access rules decide what gets in; UDP is relayed to 127.0.0.1, TCP ends in lwIP and
  is spliced to 127.0.0.1. `tn_map()` is the reverse: a 127.0.0.1 port that reaches a peer.

```
include/tailnet.h   the public API
src/                crypto, json, keys, net (TCP + BearSSL), noise, hpack, h2, netmap, control,
                    tailnet (control thread), wg, disco, ip, derp, dp (poll loop), fwd, os
lwip-port/          lwIP options and compiler glue
tools/tnctl.c       a command-line node for development
tests/              unit tests (`make test`, ASan + UBSan)
```

Build: `make`, `make test`, `make win` (MinGW compile check), `make ps4` and `make ps4-link` (need
`PS4_PAYLOAD_SDK`). Dependencies: `third_party/ava1` (Monocypher, a submodule), `third_party/bearssl`
and `third_party/lwip` (both vendored).

All memory is allocated in `tn_create()` from the caps in `tn_config` (about 6.4 MiB with the
defaults). Credits and licences: `NOTICE`.
