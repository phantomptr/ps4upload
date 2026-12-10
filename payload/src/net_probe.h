#ifndef PS4UPLOAD_NET_PROBE_H
#define PS4UPLOAD_NET_PROBE_H

#include <stddef.h>

/* net.reach (method 10): can this PS4 open a TCP connection to {"host":"a.b.c.d","port":"19124",
 * "timeout_ms":"3000"}? The engine asks it before a stream install, so a firewall on the computer
 * is named at once instead of the PS4's installer waiting on it. Answers
 * {"ok":true,"ms":n} or {"ok":false,"timed_out":bool,"errno":n,"err":"...","ms":n}. Returns the
 * answer's length (0 when it did not fit). */
size_t net_probe_reach(const char *body, size_t body_len, char *resp, size_t cap);

#endif
