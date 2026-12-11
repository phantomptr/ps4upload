/* Downloads made by the helper itself, for Minion on the PS4 (cheat repositories, payload sources,
 * a package's head at an http link): HTTP/1.1 GET over plain TCP or TLS (BearSSL, the copy the
 * tailnet core builds; certificates checked against Mozilla's root list, as PS5Upload's helper
 * does), redirects followed (at most 5, never from https to http), bounded in time and size.
 *
 * The answer comes from an untrusted server: every header line, the header block, the body and the
 * numbers are bounded and checked. Errors are short tokens: "bad_url", "unreachable", "tls"
 * (certificate or handshake), "http_<status>", "too_big", "timeout", "no_memory", "write",
 * "cancelled", "failed". */
#ifndef PS4UPLOAD_NET_FETCH_H
#define PS4UPLOAD_NET_FETCH_H

#include <stddef.h>
#include <stdint.h>

typedef struct {
    /* Optional: 1 to stop (polled while reading). */
    int (*cancelled)(void *arg);
    /* Optional: bytes so far and the total (0 unknown). */
    void (*progress)(void *arg, uint64_t done, uint64_t total);
    void *arg;
    /* Optional request headers ("Name: value\r\n" lines), such as a Range. */
    const char *headers;
    unsigned timeout_ms; /* the whole download; 0: 60 s for memory, 30 min for a file */
} net_fetch_opts_t;

/* The body into memory (malloc'd, NUL-ended; the caller frees it), at most max bytes: 0, or -1
 * with err. *status gets the final HTTP status when not NULL. */
int net_fetch_mem(const char *url, size_t max, char **body, size_t *len, const net_fetch_opts_t *o, char *err,
                  size_t ecap);
/* The body into the file at path (written to path.part, renamed when complete), at most max bytes. */
int net_fetch_file(const char *url, const char *path, uint64_t max, const net_fetch_opts_t *o, char *err,
                   size_t ecap);

/* Pure, host-tested: "http(s)://host[:port]/path" split; 0, or -1 (another scheme, userinfo, no
 * host, a port out of range, a control byte). */
int net_fetch_split(const char *url, int *tls, char *host, size_t hcap, uint16_t *port, char *path, size_t pcap);

#endif
