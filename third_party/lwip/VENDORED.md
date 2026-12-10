# lwIP (vendored)

Upstream: https://github.com/lwip-tcpip/lwip, commit 77dcd25a72509eb83f72b033d219b1d40cd8eb95
(2.2.1), BSD-3-Clause (COPYING).

Only `src/core` and `src/include`, unchanged: what `tailnet/` compiles (IPv4 and TCP, no OS).
Kept in this repository instead of as a git submodule so builds and source downloads never depend
on the upstream server being up.
