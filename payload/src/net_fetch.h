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
    /* Optional: 1 to keep only the first max bytes of a longer body (a package's head when the
     * server ignores a Range) instead of failing with "too_big". */
    int first_bytes;
} net_fetch_opts_t;

/* The body into memory (malloc'd, NUL-ended; the caller frees it), at most max bytes: 0, or -1
 * with err. Only a 2xx answer is a body: another final status is the error "http_<status>". */
int net_fetch_mem(const char *url, size_t max, char **body, size_t *len, const net_fetch_opts_t *o, char *err,
                  size_t ecap);
/* The body into the file at path (written to path.part, renamed when complete), at most max bytes. */
int net_fetch_file(const char *url, const char *path, uint64_t max, const net_fetch_opts_t *o, char *err,
                   size_t ecap);

/* Pure, host-tested: "http(s)://host[:port]/path" split; 0, or -1 (another scheme, userinfo, no
 * host, a port out of range, a control byte). */
int net_fetch_split(const char *url, int *tls, char *host, size_t hcap, uint16_t *port, char *path, size_t pcap);

/* Pure, host-tested: where a redirect's Location points from base (absolute, "//host/..",
 * "/path", "name", "?query"), into out: 0, or -1 (not http(s), too long, unusable). */
int net_fetch_resolve(const char *base, const char *location, char *out, size_t ocap);

/* Pure, host-tested: may this address (host order) be connected to? A link itself may name any
 * server. A redirect never leads to the console's own addresses (own), and to an address of the
 * home network only while every server before it was there too (home): a server on the internet
 * must not send the helper to the router or to another device. */
int net_fetch_hop_ok(uint32_t ip, int redirected, int home, const uint32_t *own, int n_own);

#ifdef NET_FETCH_HOST_TEST
/* The tests' hooks: when answer is set, no socket is opened and each request is answered from
 * memory (step bytes per read, 0 = all at once); loopback addresses are allowed when loopback is
 * set; addr_ok is the address rule (an IPv4 address in host order). */
typedef struct {
    int (*answer)(void *arg, const char *host, uint16_t port, int tls, const char *request, const char **resp,
                  size_t *resp_len);
    void *arg;
    size_t step;
    int cut; /* the answer ends as an https connection that broke off does */
} net_fetch_test_t;
extern const net_fetch_test_t *net_fetch_test;
extern int net_fetch_test_loopback;
int net_fetch_test_addr_ok(uint32_t ip);
#endif

#endif
