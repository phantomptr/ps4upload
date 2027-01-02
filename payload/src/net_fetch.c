/* Downloads made by the helper itself (see net_fetch.h): one connection, one GET, redirects
 * followed. Ported from PS5Upload's helper (dl_net.c: the connection and its TLS check;
 * http_download.c: links, redirects, the answer's limits), without its ranged multi-connection
 * part.
 *
 * Memory: one heap block per download (job_t: the connection with its TLS buffers, the read
 * buffer, the links); every copy is length-checked first; numbers from the answer are checked for
 * overflow; the body never grows past the caller's max.
 *
 * Names: the PS4's own resolver (sceNetResolver*, looked up at run time in libSceNet), as the
 * process has no usable libc DNS. TLS: BearSSL (the copy the tailnet core builds), TLS 1.2 with
 * ECDHE, checked against Mozilla's roots (net_roots.h), the host name and the PS4's clock.
 *
 * NET_FETCH_HOST_TEST (tests/net_fetch_selftest.c): no TLS (an https link fails with "tls" unless
 * the test hook answers it), names through getaddrinfo, the test hooks of net_fetch.h. */
#include "net_fetch.h"

#include <arpa/inet.h>
#include <errno.h>
#include <fcntl.h>
#include <netinet/in.h>
#include <netinet/tcp.h>
#include <poll.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <strings.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/types.h>
#include <time.h>
#include <unistd.h>

#include "minion_server.h"
#include "plog.h"

#ifdef NET_FETCH_HOST_TEST
#include <netdb.h>
#else
#include <sys/sysctl.h>

#include "bearssl.h"
#include "net_roots.h"
#endif

#ifndef PS4UPLOAD_VERSION
#define PS4UPLOAD_VERSION "dev"
#endif
#ifndef MSG_NOSIGNAL
#define MSG_NOSIGNAL 0
#endif

enum {
    LINE_CAP = 8192,              /* one header line or chunk-size line */
    HEAD_CAP = 32768,             /* all header lines of one download (1xx answers and trailers too) */
    URL_CAP = 2048,               /* a link */
    HOST_CAP = 256,               /* a host name */
    EXTRA_CAP = 1024,             /* the caller's request headers */
    REQ_CAP = URL_CAP + HOST_CAP + EXTRA_CAP + 256,
    RBUF_CAP = 16384,             /* the read buffer (holds a whole line and more) */
    REDIRECTS = 5,
    INTERIM = 4,                  /* 1xx answers before the real one */
    MAX_ADDRS = 4,
    SLICE_MS = 250,               /* how often a wait looks at cancel */
    CONNECT_MS = 15000,           /* per address tried */
    IDLE_MS = 30000,              /* a read or write that makes no progress */
    MEM_TIMEOUT_MS = 60000,
    FILE_TIMEOUT_MS = 30 * 60 * 1000,
    PATH_CAP = 1024,
};

/* What went wrong; each is one of the header's tokens. E_CLOSED (the server closed the
 * connection) never leaves this file: it is the end of a body or "failed". */
enum { E_OK, E_BAD_URL, E_UNREACH, E_TLS, E_HTTP, E_TOO_BIG, E_TIMEOUT, E_NOMEM, E_WRITE, E_CANCELLED, E_FAILED, E_CLOSED };

static void set_err(char *err, size_t ecap, int e, int status) {
    static const char *const names[] = { "", "bad_url", "unreachable", "tls", "http", "too_big", "timeout",
                                         "no_memory", "write", "cancelled", "failed", "failed" };
    if (!err || !ecap) return;
    if (e == E_HTTP) snprintf(err, ecap, "http_%d", status);
    else snprintf(err, ecap, "%s", e > 0 && e <= E_CLOSED ? names[e] : "failed");
}

static long long now_ms(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (long long)ts.tv_sec * 1000 + ts.tv_nsec / 1000000;
}

/* ---- links ---- */

static int lower(int c) { return c >= 'A' && c <= 'Z' ? c - 'A' + 'a' : c; }

static int prefix_ci(const char *s, const char *prefix) {
    for (; *prefix; s++, prefix++)
        if (lower((unsigned char)*s) != *prefix) return 0;
    return 1;
}

/* The length of "http(s)://" (with *tls), or 0 for another scheme. */
static size_t scheme_len(const char *url, int *tls) {
    if (prefix_ci(url, "https://")) {
        *tls = 1;
        return 8;
    }
    *tls = 0;
    return prefix_ci(url, "http://") ? 7 : 0;
}

int net_fetch_split(const char *url, int *tls, char *host, size_t hcap, uint16_t *port, char *path, size_t pcap) {
    size_t len, scheme, auth_len, host_len, rest_len, i;
    const char *auth, *colon, *rest;
    if (!url || !tls || !host || !hcap || !port || !path || !pcap) return -1;
    len = strnlen(url, URL_CAP);
    if (len == 0 || len >= URL_CAP) return -1;
    for (i = 0; i < len; i++) {
        unsigned char c = (unsigned char)url[i];
        if (c <= 0x20 || c >= 0x7f || c == '\\') return -1;
    }
    scheme = scheme_len(url, tls);
    if (!scheme) return -1;
    auth = url + scheme;
    auth_len = strcspn(auth, "/?#");
    /* No user name or password, no IPv6 literal. */
    if (auth_len == 0 || memchr(auth, '@', auth_len) || memchr(auth, '[', auth_len)) return -1;
    colon = memchr(auth, ':', auth_len);
    host_len = colon ? (size_t)(colon - auth) : auth_len;
    if (host_len == 0 || host_len >= hcap || host_len >= HOST_CAP) return -1;
    for (i = 0; i < host_len; i++) {
        int c = lower((unsigned char)auth[i]);
        if (!((c >= 'a' && c <= 'z') || (c >= '0' && c <= '9') || c == '.' || c == '-' || c == '_')) return -1;
        host[i] = (char)c;
    }
    host[host_len] = '\0';
    *port = *tls ? 443 : 80;
    if (colon) {
        const char *p = colon + 1, *stop = auth + auth_len;
        unsigned v = 0;
        if (stop - p < 1 || stop - p > 5) return -1;
        for (; p < stop; p++) {
            if (*p < '0' || *p > '9') return -1;
            v = v * 10 + (unsigned)(*p - '0');
        }
        if (v < 1 || v > 65535) return -1;
        *port = (uint16_t)v;
    }
    /* The path and query as sent (never the fragment). */
    rest = auth + auth_len;
    rest_len = strcspn(rest, "#");
    if (rest_len == 0 || rest[0] == '?') {
        if (rest_len + 2 > pcap) return -1;
        path[0] = '/';
        memcpy(path + 1, rest, rest_len);
        path[rest_len + 1] = '\0';
    } else {
        if (rest_len + 1 > pcap) return -1;
        memcpy(path, rest, rest_len);
        path[rest_len] = '\0';
    }
    return 0;
}

/* Appends src[0..n) to out (at *used, cap bytes), percent-encoding what a link may not hold. 0
 * when it does not fit. */
static int append_encoded(char *out, size_t cap, size_t *used, const char *src, size_t n) {
    static const char hex[] = "0123456789ABCDEF";
    size_t i;
    for (i = 0; i < n; i++) {
        unsigned char c = (unsigned char)src[i];
        if (c <= 0x20 || c >= 0x7f || c == '\\') {
            if (*used + 3 >= cap) return 0;
            out[(*used)++] = '%';
            out[(*used)++] = hex[c >> 4];
            out[(*used)++] = hex[c & 15];
        } else {
            if (*used + 1 >= cap) return 0;
            out[(*used)++] = (char)c;
        }
    }
    out[*used] = '\0';
    return 1;
}

int net_fetch_resolve(const char *base, const char *location, char *out, size_t ocap) {
    char host[HOST_CAP], path[URL_CAP];
    int tls, ok, ctls;
    uint16_t port;
    size_t used = 0, loc_len, s = 0, origin_len, cap;
    if (!base || !location || !out || !ocap) return -1;
    cap = ocap < URL_CAP ? ocap : URL_CAP;
    out[0] = '\0';
    if (net_fetch_split(base, &tls, host, sizeof host, &port, path, sizeof path) != 0) return -1;
    origin_len = scheme_len(base, &tls);
    origin_len += strcspn(base + origin_len, "/?#");
    loc_len = strcspn(location, "#");
    while (loc_len && (location[0] == ' ' || location[0] == '\t')) {
        location++;
        loc_len--;
    }
    while (loc_len && (location[loc_len - 1] == ' ' || location[loc_len - 1] == '\t')) loc_len--;
    if (loc_len == 0) return -1;

    /* A scheme: a letter, then letters, digits, '+', '-', '.', ending in ':' before any '/', '?'. */
    if ((location[0] | 0x20) >= 'a' && (location[0] | 0x20) <= 'z') {
        s = 1;
        while (s < loc_len) {
            int c = lower((unsigned char)location[s]);
            if (!((c >= 'a' && c <= 'z') || (c >= '0' && c <= '9') || c == '+' || c == '-' || c == '.')) break;
            s++;
        }
        if (s >= loc_len || location[s] != ':') s = 0;
    }
    if (s) {
        /* Absolute: only http and https. */
        if (!(s == 4 && prefix_ci(location, "http")) && !(s == 5 && prefix_ci(location, "https"))) return -1;
        ok = append_encoded(out, cap, &used, location, loc_len);
    } else if (loc_len >= 2 && location[0] == '/' && location[1] == '/') {
        ok = append_encoded(out, cap, &used, tls ? "https:" : "http:", tls ? 6 : 5) &&
             append_encoded(out, cap, &used, location, loc_len);
    } else if (location[0] == '/') {
        ok = append_encoded(out, cap, &used, base, origin_len) && append_encoded(out, cap, &used, location, loc_len);
    } else {
        /* Relative to the base's path: a query replaces the query, anything else the last segment. */
        const char *bpath = base + origin_len;
        size_t path_len = strcspn(bpath, "?#"), keep = path_len;
        if (location[0] != '?')
            while (keep && bpath[keep - 1] != '/') keep--;
        ok = append_encoded(out, cap, &used, base, origin_len);
        if (ok && (keep == 0 || bpath[0] != '/')) ok = append_encoded(out, cap, &used, "/", 1);
        if (ok) ok = append_encoded(out, cap, &used, bpath, keep) && append_encoded(out, cap, &used, location, loc_len);
    }
    if (!ok || net_fetch_split(out, &ctls, host, sizeof host, &port, path, sizeof path) != 0) {
        out[0] = '\0';
        return -1;
    }
    return 0;
}

/* ---- the connection ---- */

#ifdef NET_FETCH_HOST_TEST
const net_fetch_test_t *net_fetch_test;
int net_fetch_test_loopback;
#endif

typedef struct {
    int fd;
    int tls;
    int err; /* -E_* of the last low-level failure under TLS */
    int cut; /* https: the connection ended without TLS's own goodbye */
    long long deadline;
    const net_fetch_opts_t *o;
    int redirected; /* this address came from a server's answer, not from the link itself */
    int home;       /* every server so far was at an address of the home network */
#ifdef NET_FETCH_HOST_TEST
    int fake;
    char host[HOST_CAP];
    uint16_t port;
    char req[REQ_CAP];
    const char *resp;
    size_t resp_len, resp_pos;
    int answered;
#else
    br_ssl_client_context sc;
    br_x509_minimal_context xm;
    br_sslio_context ioc;
    unsigned char iobuf[BR_SSL_BUFSIZE_BIDI];
#endif
} conn_t;

static int is_cancelled(const conn_t *c) { return c->o && c->o->cancelled && c->o->cancelled(c->o->arg); }

/* Waits until c->fd is ready for events, at most phase_ms and never past the deadline. 0 or -E. */
static int wait_fd(conn_t *c, short events, int phase_ms) {
    long long until = now_ms() + phase_ms;
    if (until > c->deadline) until = c->deadline;
    for (;;) {
        long long left;
        struct pollfd p;
        int r;
        if (is_cancelled(c)) return -E_CANCELLED;
        left = until - now_ms();
        if (left <= 0) return -E_TIMEOUT;
        p.fd = c->fd;
        p.events = events;
        p.revents = 0;
        r = poll(&p, 1, left < SLICE_MS ? (int)left : SLICE_MS);
        if (r > 0) return 0; /* ready, or an error the next call reports */
        if (r < 0 && errno != EINTR) return -E_FAILED;
    }
}

/* > 0 bytes, 0 when the server closed the connection, or -E. */
static long plain_read(conn_t *c, void *buf, size_t len) {
    for (;;) {
        ssize_t n;
        int w = wait_fd(c, POLLIN, IDLE_MS);
        if (w) return w;
        n = recv(c->fd, buf, len, 0);
        if (n >= 0) return (long)n;
        if (errno != EINTR && errno != EAGAIN && errno != EWOULDBLOCK) return -E_FAILED;
    }
}

static int plain_write(conn_t *c, const void *buf, size_t len) {
    const unsigned char *p = buf;
    while (len) {
        ssize_t n;
        int w = wait_fd(c, POLLOUT, IDLE_MS);
        if (w) return w;
        n = send(c->fd, p, len, MSG_NOSIGNAL);
        if (n > 0) {
            p += n;
            len -= (size_t)n;
        } else if (n < 0 && errno != EINTR && errno != EAGAIN && errno != EWOULDBLOCK) {
            return -E_FAILED;
        }
    }
    return 0;
}

/* Loopback, "this network", link-local, multicast and reserved addresses are refused: a server (a
 * redirect) must not point the helper at the console's own services. LAN servers are fine; what a
 * redirect may name besides is net_fetch_hop_ok's. */
static int addr_ok(uint32_t ip) {
#ifdef NET_FETCH_HOST_TEST
    if ((ip >> 24) == 127 && net_fetch_test_loopback) return 1;
#endif
    return (ip >> 24) != 0 && (ip >> 24) != 127 && (ip >> 16) != 0xa9fe && (ip >> 28) < 14;
}

/* An address of a home network (or of a carrier's or a tailnet's: 100.64/10), host order. */
static int is_private(uint32_t ip) {
    return (ip >> 24) == 10 || (ip >> 20) == 0xac1 || (ip >> 16) == 0xc0a8 || (ip >> 22) == (0x64400000u >> 22);
}

int net_fetch_hop_ok(uint32_t ip, int redirected, int home, const uint32_t *own, int n_own) {
    int i;
    if (!redirected) return 1;
    for (i = 0; i < n_own; i++)
        if (own[i] == ip) return 0;
    return home || !is_private(ip);
}

/* The console's own addresses, host order: how many. */
static int own_addrs(uint32_t *out, int cap) {
    char a[MAX_ADDRS * 2][16];
    struct in_addr in;
    int i, n = 0, got = minion_own_addrs(a, MAX_ADDRS * 2);
    for (i = 0; i < got && n < cap; i++)
        if (inet_pton(AF_INET, a[i], &in) == 1) out[n++] = ntohl(in.s_addr);
    return n;
}

#ifdef NET_FETCH_HOST_TEST
int net_fetch_test_addr_ok(uint32_t ip) { return addr_ok(ip); }

/* Addresses (host order) for a name: how many, *seen when any came back at all. */
static int lookup(const char *host, uint32_t *out, int cap, int *seen) {
    struct addrinfo hints, *res = NULL, *a;
    int n = 0;
    memset(&hints, 0, sizeof hints);
    hints.ai_family = AF_INET;
    hints.ai_socktype = SOCK_STREAM;
    if (getaddrinfo(host, NULL, &hints, &res) != 0 || !res) return 0;
    for (a = res; a && n < cap; a = a->ai_next) {
        uint32_t ip;
        if (a->ai_family != AF_INET || !a->ai_addr || a->ai_addrlen < sizeof(struct sockaddr_in)) continue;
        ip = ntohl(((const struct sockaddr_in *)(const void *)a->ai_addr)->sin_addr.s_addr);
        *seen = 1;
        if (addr_ok(ip)) out[n++] = ip;
    }
    freeaddrinfo(res);
    return n;
}
#else
int sceKernelLoadStartModule(const char *path, size_t argc, const void *argv, uint32_t flags, void *opt, int *res);
int sceKernelDlsym(int handle, const char *symbol, void **addr);

/* The PS4's resolver, looked up once (a firmware without it: every name fails, nothing crashes). */
static struct {
    pthread_mutex_t mu;
    int state; /* 0 not looked up, 1 ready, -1 missing */
    int (*pool_create)(const char *, int, int);
    int (*pool_destroy)(int);
    int (*create)(const char *, int, int);
    int (*ntoa)(int, const char *, uint32_t *, int, int, int);
    int (*destroy)(int);
} R = { PTHREAD_MUTEX_INITIALIZER, 0, NULL, NULL, NULL, NULL, NULL };

static void *net_sym(int h, const char *name) {
    void *p = NULL;
    if (sceKernelDlsym(h, name, &p) != 0) return NULL;
    return p;
}

static int resolver_ready(void) {
    int st;
    pthread_mutex_lock(&R.mu);
    if (!R.state) {
        int h = sceKernelLoadStartModule("/system/common/lib/libSceNet.sprx", 0, NULL, 0, NULL, NULL);
        R.state = -1;
        if (h >= 0) {
            R.pool_create = (int (*)(const char *, int, int))net_sym(h, "sceNetPoolCreate");
            R.pool_destroy = (int (*)(int))net_sym(h, "sceNetPoolDestroy");
            R.create = (int (*)(const char *, int, int))net_sym(h, "sceNetResolverCreate");
            R.ntoa = (int (*)(int, const char *, uint32_t *, int, int, int))net_sym(h, "sceNetResolverStartNtoa");
            R.destroy = (int (*)(int))net_sym(h, "sceNetResolverDestroy");
            if (R.pool_create && R.pool_destroy && R.create && R.ntoa && R.destroy) R.state = 1;
        }
        if (R.state != 1)
            PLOG(PLOG_WARN, PLOG_GENERAL, "fetch: the system's name lookup is not available (0x%x)", (unsigned)h);
    }
    st = R.state;
    pthread_mutex_unlock(&R.mu);
    return st == 1;
}

/* Addresses (host order) for a name: how many, *seen when any came back at all. The system call
 * waits on its own (its default timeout); it cannot be cancelled. */
static int lookup(const char *host, uint32_t *out, int cap, int *seen) {
    int memid, rid, n = 0;
    uint32_t a = 0; /* network order */
    if (cap < 1 || !resolver_ready()) return 0;
    memid = R.pool_create("ps4upload_fetch", 4096, 0);
    if (memid < 0) return 0;
    rid = R.create("ps4upload_fetch", memid, 0);
    if (rid >= 0) {
        int rc = R.ntoa(rid, host, &a, 0, 0, 0);
        if (rc == 0 && a) {
            *seen = 1;
            if (addr_ok(ntohl(a))) out[n++] = ntohl(a);
        } else {
            PLOG(PLOG_INFO, PLOG_GENERAL, "fetch: name lookup for %.80s failed (0x%x)", host, (unsigned)rc);
        }
        R.destroy(rid);
    }
    R.pool_destroy(memid);
    return n;
}

#ifndef KERN_ARND
#define KERN_ARND 37
#endif

/* kern.arandom: the kernel's random source (platform_ps4.c reads it the same way). */
static int random_bytes(unsigned char *buf, size_t n) {
    int mib[2] = { CTL_KERN, KERN_ARND };
    while (n > 0) {
        size_t want = n > 256 ? 256 : n, got = want;
        if (sysctl(mib, 2, buf, &got, NULL, 0) != 0 || got == 0) return -1;
        buf += got;
        n -= got;
    }
    return 0;
}

/* BearSSL's low-level callbacks: -1 on any failure, the cause in c->err. */
static int low_read(void *ctx, unsigned char *buf, size_t len) {
    conn_t *c = ctx;
    long n = plain_read(c, buf, len);
    if (n > 0) return n > 0x7fffffff ? 0x7fffffff : (int)n;
    c->err = n == 0 ? -E_CLOSED : (int)n;
    return -1;
}

static int low_write(void *ctx, const unsigned char *buf, size_t len) {
    conn_t *c = ctx;
    int w = plain_write(c, buf, len);
    if (w == 0) return len > 0x7fffffff ? 0x7fffffff : (int)len;
    c->err = w;
    return -1;
}

/* TLS 1.2 with ECDHE (what servers offer today), AES-GCM, ChaCha20-Poly1305 and AES-CBC; the
 * chain checked against Mozilla's roots. Smaller than br_ssl_client_init_full. */
static void tls_profile(br_ssl_client_context *cc, br_x509_minimal_context *xc) {
    static const uint16_t suites[] = {
        BR_TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256,       BR_TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256,
        BR_TLS_ECDHE_ECDSA_WITH_AES_256_GCM_SHA384,       BR_TLS_ECDHE_RSA_WITH_AES_256_GCM_SHA384,
        BR_TLS_ECDHE_ECDSA_WITH_CHACHA20_POLY1305_SHA256, BR_TLS_ECDHE_RSA_WITH_CHACHA20_POLY1305_SHA256,
        BR_TLS_ECDHE_ECDSA_WITH_AES_128_CBC_SHA256,       BR_TLS_ECDHE_RSA_WITH_AES_128_CBC_SHA256,
        BR_TLS_ECDHE_ECDSA_WITH_AES_256_CBC_SHA384,       BR_TLS_ECDHE_RSA_WITH_AES_256_CBC_SHA384,
        BR_TLS_ECDHE_ECDSA_WITH_AES_128_CBC_SHA,          BR_TLS_ECDHE_RSA_WITH_AES_128_CBC_SHA,
        BR_TLS_ECDHE_ECDSA_WITH_AES_256_CBC_SHA,          BR_TLS_ECDHE_RSA_WITH_AES_256_CBC_SHA,
    };
    br_ssl_engine_context *e = &cc->eng;
    br_ssl_client_zero(cc);
    br_ssl_engine_set_versions(e, BR_TLS12, BR_TLS12);
    br_ssl_engine_set_suites(e, suites, sizeof suites / sizeof suites[0]);
    br_ssl_engine_set_hash(e, br_sha1_ID, &br_sha1_vtable);
    br_ssl_engine_set_hash(e, br_sha256_ID, &br_sha256_vtable);
    br_ssl_engine_set_hash(e, br_sha384_ID, &br_sha384_vtable);
    br_ssl_engine_set_hash(e, br_sha512_ID, &br_sha512_vtable);
    br_ssl_engine_set_prf_sha256(e, br_tls12_sha256_prf);
    br_ssl_engine_set_prf_sha384(e, br_tls12_sha384_prf);
    br_ssl_engine_set_ec(e, &br_ec_all_m31);
    br_ssl_engine_set_rsavrfy(e, br_rsa_i31_pkcs1_vrfy);
    br_ssl_engine_set_ecdsa(e, br_ecdsa_i31_vrfy_asn1);
    br_ssl_engine_set_gcm(e, &br_sslrec_in_gcm_vtable, &br_sslrec_out_gcm_vtable);
    br_ssl_engine_set_aes_ctr(e, &br_aes_ct64_ctr_vtable);
    br_ssl_engine_set_ghash(e, br_ghash_ctmul64);
    br_ssl_engine_set_chapol(e, &br_sslrec_in_chapol_vtable, &br_sslrec_out_chapol_vtable);
    br_ssl_engine_set_chacha20(e, br_chacha20_ct_run);
    br_ssl_engine_set_poly1305(e, br_poly1305_ctmul_run);
    br_ssl_engine_set_cbc(e, &br_sslrec_in_cbc_vtable, &br_sslrec_out_cbc_vtable);
    br_ssl_engine_set_aes_cbc(e, &br_aes_ct64_cbcenc_vtable, &br_aes_ct64_cbcdec_vtable);
    br_x509_minimal_init(xc, &br_sha256_vtable, NET_ROOTS, NET_ROOTS_NUM);
    br_x509_minimal_set_hash(xc, br_sha256_ID, &br_sha256_vtable);
    br_x509_minimal_set_hash(xc, br_sha384_ID, &br_sha384_vtable);
    br_x509_minimal_set_hash(xc, br_sha512_ID, &br_sha512_vtable);
    br_x509_minimal_set_rsa(xc, br_rsa_i31_pkcs1_vrfy);
    br_x509_minimal_set_ecdsa(xc, &br_ec_all_m31, br_ecdsa_i31_vrfy_asn1);
    br_ssl_engine_set_x509(e, &xc->vtable);
}

/* The handshake on the connected c->fd, the certificate checked for host. 0 or E_*. */
static int tls_start(conn_t *c, const char *host) {
    unsigned char seed[32];
    time_t t = time(NULL);
    tls_profile(&c->sc, &c->xm);
    /* The PS4's clock, as BearSSL counts it: days since 1 January of year 0, seconds in the day. */
    br_x509_minimal_set_time(&c->xm, (uint32_t)(t / 86400) + 719528u, (uint32_t)(t % 86400));
    br_ssl_engine_set_buffer(&c->sc.eng, c->iobuf, sizeof c->iobuf, 1);
    if (random_bytes(seed, sizeof seed) != 0) return E_TLS;
    br_ssl_engine_inject_entropy(&c->sc.eng, seed, sizeof seed);
    memset(seed, 0, sizeof seed);
    if (!br_ssl_client_reset(&c->sc, host, 0)) return E_TLS;
    br_sslio_init(&c->ioc, &c->sc.eng, low_read, c, low_write, c);
    c->err = 0;
    if (br_sslio_flush(&c->ioc) != 0) { /* runs the handshake */
        int e = br_ssl_engine_last_error(&c->sc.eng);
        if (c->err == -E_TIMEOUT || c->err == -E_CANCELLED) return -c->err;
        PLOG(PLOG_WARN, PLOG_GENERAL, "fetch: HTTPS with %.80s failed (BearSSL error %d%s)", host, e,
             e == BR_ERR_X509_EXPIRED ? ": certificate out of date, or the console's clock is wrong" : "");
        return E_TLS;
    }
    return 0;
}
#endif

/* Connects c->fd to ip:port. 0 or -E. */
static int connect_one(conn_t *c, uint32_t ip, uint16_t port) {
    struct sockaddr_in sa;
    int one = 1, fl, w, soerr = 0;
    socklen_t sl = sizeof soerr;
    memset(&sa, 0, sizeof sa);
    sa.sin_family = AF_INET;
    sa.sin_port = htons(port);
    sa.sin_addr.s_addr = htonl(ip);
    c->fd = socket(AF_INET, SOCK_STREAM, 0);
    if (c->fd < 0) return -E_UNREACH;
    (void)setsockopt(c->fd, IPPROTO_TCP, TCP_NODELAY, &one, sizeof one);
#ifdef SO_NOSIGPIPE
    (void)setsockopt(c->fd, SOL_SOCKET, SO_NOSIGPIPE, &one, sizeof one);
#endif
    fl = fcntl(c->fd, F_GETFL, 0);
    if (fl < 0 || fcntl(c->fd, F_SETFL, fl | O_NONBLOCK) != 0) return -E_UNREACH;
    if (connect(c->fd, (struct sockaddr *)&sa, sizeof sa) == 0) return 0;
    if (errno != EINPROGRESS) return -E_UNREACH;
    w = wait_fd(c, POLLOUT, CONNECT_MS);
    if (w) return w;
    if (getsockopt(c->fd, SOL_SOCKET, SO_ERROR, &soerr, &sl) != 0) return -E_UNREACH;
    if (soerr == 0) return 0;
    return soerr == ETIMEDOUT ? -E_TIMEOUT : -E_UNREACH;
}

static void conn_close(conn_t *c) {
    if (c->fd >= 0) close(c->fd);
    c->fd = -1;
}

/* Opens the connection to host:port (TLS when tls). 0 or E_*. */
static int conn_open(conn_t *c, const char *host, uint16_t port, int tls) {
    uint32_t addrs[MAX_ADDRS], own[MAX_ADDRS * 2];
    struct in_addr literal;
    int n = 0, seen = 0, is_literal = 0, rc = -E_UNREACH, i, k, n_own;
    c->fd = -1;
    c->tls = tls;
    c->err = 0;
#ifdef NET_FETCH_HOST_TEST
    c->fake = net_fetch_test != NULL;
#endif
    if (inet_pton(AF_INET, host, &literal) == 1) {
        seen = is_literal = 1;
        if (addr_ok(ntohl(literal.s_addr))) addrs[n++] = ntohl(literal.s_addr);
#ifdef NET_FETCH_HOST_TEST
    } else if (c->fake) {
        addrs[n++] = 0x08080808; /* a name stands for a server on the internet */
#endif
    } else {
        n = lookup(host, addrs, MAX_ADDRS, &seen);
    }
    n_own = c->redirected ? own_addrs(own, MAX_ADDRS * 2) : 0;
    for (i = k = 0; i < n; i++)
        if (net_fetch_hop_ok(addrs[i], c->redirected, c->home, own, n_own)) addrs[k++] = addrs[i];
    n = k;
#ifdef NET_FETCH_HOST_TEST
    if (c->fake && n) {
        c->home = c->home && is_private(addrs[0]);
        snprintf(c->host, sizeof c->host, "%s", host);
        c->port = port;
        c->req[0] = '\0';
        c->resp = NULL;
        c->resp_len = c->resp_pos = 0;
        c->answered = 0;
        return 0;
    }
#endif
    if (is_cancelled(c)) return E_CANCELLED;
    /* A checked certificate is matched to a name: a link with an address cannot be checked. */
    if (tls && is_literal) return E_TLS;
    if (!n) {
        PLOG(PLOG_INFO, PLOG_GENERAL, "fetch: %.80s: %s", host, seen ? "an address downloads may not use" : "no address");
        return E_UNREACH;
    }
    for (i = 0; i < n; i++) {
        rc = connect_one(c, addrs[i], port);
        if (rc == 0 || rc == -E_CANCELLED || rc == -E_TIMEOUT) break;
        conn_close(c);
    }
    if (rc != 0) {
        conn_close(c);
        return -rc;
    }
    c->home = c->home && is_private(addrs[i]);
#ifdef NET_FETCH_HOST_TEST
    if (tls) {
        conn_close(c);
        return E_TLS;
    }
#else
    if (tls) {
        rc = tls_start(c, host);
        if (rc) {
            conn_close(c);
            return rc;
        }
    }
#endif
    return 0;
}

/* The whole request. 0 or E_*. */
static int conn_write(conn_t *c, const char *buf, size_t len) {
#ifdef NET_FETCH_HOST_TEST
    if (c->fake) {
        size_t have = strlen(c->req);
        if (have + len >= sizeof c->req) return E_FAILED;
        memcpy(c->req + have, buf, len);
        c->req[have + len] = '\0';
        return 0;
    }
    return -plain_write(c, buf, len);
#else
    if (!c->tls) return -plain_write(c, buf, len);
    c->err = 0;
    if (br_sslio_write_all(&c->ioc, buf, len) != 0 || br_sslio_flush(&c->ioc) != 0)
        return c->err && c->err != -E_CLOSED ? -c->err : E_FAILED;
    return 0;
#endif
}

/* > 0 bytes, 0 at the end of the stream, or -E. */
static long conn_read(conn_t *c, void *buf, size_t len) {
    if (len > 0x7fffffff) len = 0x7fffffff;
#ifdef NET_FETCH_HOST_TEST
    if (c->fake) {
        size_t n;
        if (is_cancelled(c)) return -E_CANCELLED;
        if (!c->answered) {
            c->answered = 1;
            if (net_fetch_test->answer(net_fetch_test->arg, c->host, c->port, c->tls, c->req, &c->resp, &c->resp_len))
                return -E_FAILED;
        }
        n = c->resp_len - c->resp_pos;
        if (n > len) n = len;
        if (net_fetch_test->step && n > net_fetch_test->step) n = net_fetch_test->step;
        memcpy(buf, c->resp + c->resp_pos, n);
        c->resp_pos += n;
        c->cut = !n && net_fetch_test->cut;
        return (long)n;
    }
    return plain_read(c, buf, len);
#else
    int n;
    if (!c->tls) return plain_read(c, buf, len);
    c->err = 0;
    n = br_sslio_read(&c->ioc, buf, len);
    if (n > 0) return n;
    /* The end of the stream: a close_notify, or (as browsers allow) a plain close. */
    if (c->err == -E_CLOSED) {
        c->cut = 1;
        return 0;
    }
    if (c->err) return c->err;
    return br_ssl_engine_last_error(&c->sc.eng) == BR_ERR_OK ? 0 : -E_TLS;
#endif
}

/* ---- reading the answer ---- */

typedef struct {
    conn_t *c;
    size_t pos, end;
    size_t head_used; /* header bytes read so far (HEAD_CAP) */
    unsigned char buf[RBUF_CAP];
} rd_t;

/* More bytes into the buffer: > 0, 0 at the end of the stream, or -E. */
static long rd_fill(rd_t *r) {
    long n;
    if (r->pos) {
        memmove(r->buf, r->buf + r->pos, r->end - r->pos);
        r->end -= r->pos;
        r->pos = 0;
    }
    if (r->end == sizeof r->buf) return -E_FAILED;
    n = conn_read(r->c, r->buf + r->end, sizeof r->buf - r->end);
    if (n > 0) r->end += (size_t)n;
    return n;
}

/* One header (or chunk-size) line without its line end, NUL-ended in line (LINE_CAP + 1 bytes),
 * counted against HEAD_CAP when head. 0 or -E (E_CLOSED: the stream ended first). */
static int rd_line(rd_t *r, char *line, size_t *len, int head) {
    for (;;) {
        unsigned char *start = r->buf + r->pos, *nl = memchr(start, '\n', r->end - r->pos);
        if (nl) {
            size_t n = (size_t)(nl - start), used = n + 1;
            if (n && start[n - 1] == '\r') n--;
            if (n > LINE_CAP || memchr(start, '\r', n) || memchr(start, '\0', n)) return -E_FAILED;
            if (head) {
                r->head_used += used;
                if (r->head_used > HEAD_CAP) return -E_FAILED;
            }
            memcpy(line, start, n);
            line[n] = '\0';
            r->pos += used;
            *len = n;
            return 0;
        }
        if (r->end - r->pos > LINE_CAP + 1) return -E_FAILED;
        {
            long f = rd_fill(r);
            if (f == 0) return -E_CLOSED;
            if (f < 0) return (int)f;
        }
    }
}

typedef struct {
    int status;
    int has_len;
    uint64_t len;
    int chunked;
    int has_location;
    char location[URL_CAP];
} head_t;

static int tchar(int c) {
    return (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9') ||
           (c && strchr("!#$%&'*+-.^_`|~", c) != NULL);
}

/* A decimal number of 1-19 digits. 0, or -1. */
static int number(const char *s, size_t n, uint64_t *out) {
    uint64_t v = 0;
    size_t i;
    if (n == 0 || n > 19) return -1;
    for (i = 0; i < n; i++) {
        if (s[i] < '0' || s[i] > '9') return -1;
        v = v * 10 + (uint64_t)(s[i] - '0');
    }
    *out = v;
    return 0;
}

/* "HTTP/1.x NNN[ reason]". The status, or -1. */
static int status_line(const char *l, size_t n) {
    int st;
    if (n < 12 || memcmp(l, "HTTP/1.", 7) != 0 || (l[7] != '0' && l[7] != '1') || l[8] != ' ') return -1;
    if (l[9] < '1' || l[9] > '5' || l[10] < '0' || l[10] > '9' || l[11] < '0' || l[11] > '9') return -1;
    if (n > 12 && l[12] != ' ') return -1;
    st = (l[9] - '0') * 100 + (l[10] - '0') * 10 + (l[11] - '0');
    return st;
}

static int name_is(const char *name, size_t n, const char *want) {
    return strlen(want) == n && strncasecmp(name, want, n) == 0;
}

/* One "Name: value" line into h. 0, or -1 for a line this client does not take. */
static int header(head_t *h, char *line, size_t n) {
    char *colon = memchr(line, ':', n), *v, *end = line + n;
    size_t name_len, vlen, i;
    if (!colon || colon == line) return -1; /* also a folded line (starts with a space) */
    name_len = (size_t)(colon - line);
    for (i = 0; i < name_len; i++)
        if (!tchar((unsigned char)line[i])) return -1;
    v = colon + 1;
    while (v < end && (*v == ' ' || *v == '\t')) v++;
    while (end > v && (end[-1] == ' ' || end[-1] == '\t')) end--;
    vlen = (size_t)(end - v);
    for (i = 0; i < vlen; i++) {
        unsigned char c = (unsigned char)v[i];
        if ((c < 0x20 && c != '\t') || c == 0x7f) return -1;
    }
    v[vlen] = '\0';
    if (name_is(line, name_len, "Content-Length")) {
        uint64_t len;
        if (number(v, vlen, &len) != 0) return -1;
        if (h->has_len && len != h->len) return -1;
        h->has_len = 1;
        h->len = len;
    } else if (name_is(line, name_len, "Transfer-Encoding")) {
        /* Only "chunked" (identity was asked for; anything else is not readable here). */
        if (h->chunked || vlen != 7 || strncasecmp(v, "chunked", 7) != 0) return -1;
        h->chunked = 1;
    } else if (name_is(line, name_len, "Content-Encoding")) {
        if (vlen && !(vlen == 8 && strncasecmp(v, "identity", 8) == 0)) return -1;
    } else if (name_is(line, name_len, "Location")) {
        if (h->has_location || vlen >= sizeof h->location) return -1;
        memcpy(h->location, v, vlen + 1);
        h->has_location = 1;
    }
    return 0;
}

/* The answer's head (after any 1xx answers). 0 or -E. */
static int read_head(rd_t *r, head_t *h, char *line) {
    int interim;
    for (interim = 0;; interim++) {
        size_t n;
        int rc = rd_line(r, line, &n, 1);
        if (rc) return rc == -E_CLOSED ? -E_FAILED : rc;
        memset(h, 0, sizeof *h);
        h->status = status_line(line, n);
        if (h->status < 0) return -E_FAILED;
        for (;;) {
            rc = rd_line(r, line, &n, 1);
            if (rc) return rc == -E_CLOSED ? -E_FAILED : rc;
            if (n == 0) break;
            if (header(h, line, n) != 0) return -E_FAILED;
        }
        /* Both: a sign of a broken or hostile server. */
        if (h->has_len && h->chunked) return -E_FAILED;
        if (h->status >= 200) return 0;
        if (h->status == 101 || interim >= INTERIM) return -E_FAILED;
    }
}

enum { B_NONE, B_LENGTH, B_CHUNKED, B_CLOSE };

typedef struct {
    int mode;
    uint64_t left;  /* B_LENGTH: of the body; B_CHUNKED: of this chunk */
    int in_chunk;   /* B_CHUNKED: a chunk's data is being read */
    int after_data; /* B_CHUNKED: a chunk's line end comes next */
    int done;
} body_t;

/* A chunk-size line: hex digits, then nothing, white space or ";extensions". 0, or -1. */
static int chunk_size(const char *l, size_t n, uint64_t *out) {
    uint64_t v = 0;
    size_t i = 0;
    for (; i < n; i++) {
        int c = lower((unsigned char)l[i]), d;
        if (c >= '0' && c <= '9') d = c - '0';
        else if (c >= 'a' && c <= 'f') d = c - 'a' + 10;
        else break;
        if (i >= 16) return -1;
        v = v * 16 + (uint64_t)d;
    }
    if (i == 0) return -1;
    while (i < n && (l[i] == ' ' || l[i] == '\t')) i++;
    if (i < n && l[i] != ';') return -1;
    *out = v;
    return 0;
}

/* The next piece of the body (*p, *n; already taken from the buffer, valid until the next call).
 * 0 with a piece, 1 at the end, or -E. */
static int body_next(rd_t *r, body_t *b, char *line, const unsigned char **p, size_t *n) {
    size_t avail;
    if (b->done) return 1;
    if (b->mode == B_NONE || (b->mode == B_LENGTH && b->left == 0)) {
        b->done = 1;
        return 1;
    }
    if (b->mode == B_CHUNKED && !b->in_chunk) {
        size_t len;
        uint64_t size;
        int rc;
        if (b->after_data) {
            rc = rd_line(r, line, &len, 0);
            if (rc) return rc == -E_CLOSED ? -E_FAILED : rc;
            if (len) return -E_FAILED;
            b->after_data = 0;
        }
        rc = rd_line(r, line, &len, 0);
        if (rc) return rc == -E_CLOSED ? -E_FAILED : rc;
        if (chunk_size(line, len, &size) != 0) return -E_FAILED;
        if (size == 0) {
            /* Trailers (ignored) up to the blank line, within the header limit. */
            for (;;) {
                rc = rd_line(r, line, &len, 1);
                if (rc) return rc == -E_CLOSED ? -E_FAILED : rc;
                if (!len) break;
            }
            b->done = 1;
            return 1;
        }
        b->left = size;
        b->in_chunk = 1;
    }
    if (r->pos == r->end) {
        long f = rd_fill(r);
        if (f < 0) return (int)f;
        if (f == 0) {
            /* Cut short; also a body without a length, which ends with the connection, when that broke
             * off: what came cannot be told from a part of it. */
            if (b->mode != B_CLOSE || r->c->cut) return -E_FAILED;
            b->done = 1;
            return 1;
        }
    }
    avail = r->end - r->pos;
    if (b->mode != B_CLOSE && avail > b->left) avail = (size_t)b->left;
    *p = r->buf + r->pos;
    *n = avail;
    r->pos += avail;
    if (b->mode != B_CLOSE) {
        b->left -= avail;
        if (b->mode == B_CHUNKED && b->left == 0) {
            b->in_chunk = 0;
            b->after_data = 1;
        }
    }
    return 0;
}

/* ---- where the body goes ---- */

typedef struct sink sink_t;
struct sink {
    int (*start)(sink_t *s, uint64_t total);
    int (*put)(sink_t *s, const unsigned char *p, size_t n);
};

typedef struct {
    sink_t s;
    unsigned char *buf;
    size_t len, cap, max;
} mem_sink_t;

static int mem_grow(mem_sink_t *m, size_t want) {
    unsigned char *nb;
    if (want <= m->cap) return 0;
    nb = realloc(m->buf, want);
    if (!nb) return E_NOMEM;
    m->buf = nb;
    m->cap = want;
    return 0;
}

static int mem_start(sink_t *s, uint64_t total) {
    mem_sink_t *m = (mem_sink_t *)s;
    m->len = 0;
    /* A known size (never above max): one allocation. */
    return mem_grow(m, (total && total <= m->max ? (size_t)total : 0) + 1);
}

static int mem_put(sink_t *s, const unsigned char *p, size_t n) {
    mem_sink_t *m = (mem_sink_t *)s;
    /* run() never passes more than max - len, so need <= max + 1. */
    if (n > m->max - m->len) return E_TOO_BIG;
    if (m->len + n + 1 > m->cap) {
        size_t need = m->len + n + 1, want = m->cap < 16384 ? 16384 : m->cap;
        while (want < need) want = want > SIZE_MAX / 2 ? need : want * 2;
        if (want > m->max + 1) want = m->max + 1;
        if (mem_grow(m, want)) return E_NOMEM;
    }
    memcpy(m->buf + m->len, p, n);
    m->len += n;
    return 0;
}

typedef struct {
    sink_t s;
    int fd;
    char part[PATH_CAP];
} file_sink_t;

static int file_start(sink_t *s, uint64_t total) {
    file_sink_t *f = (file_sink_t *)s;
    (void)total;
    if (f->fd >= 0) return 0;
    f->fd = open(f->part, O_WRONLY | O_CREAT | O_TRUNC, 0644);
    return f->fd < 0 ? E_WRITE : 0;
}

static int file_put(sink_t *s, const unsigned char *p, size_t n) {
    file_sink_t *f = (file_sink_t *)s;
    while (n) {
        ssize_t w = write(f->fd, p, n);
        if (w < 0 && errno == EINTR) continue;
        if (w <= 0) return E_WRITE;
        p += w;
        n -= (size_t)w;
    }
    return 0;
}

/* ---- the download ---- */

typedef struct {
    conn_t c;
    rd_t r;
    head_t h;
    char url[2][URL_CAP];
    char host[HOST_CAP];
    char path[URL_CAP];
    char line[LINE_CAP + 1];
    char req[REQ_CAP];
    const char *step; /* what it was doing: 30 places end in "failed" */
} job_t;

/* The caller's request headers: "Name: value\r\n" lines of printable bytes. */
static int extra_ok(const char *h) {
    if (strnlen(h, EXTRA_CAP) >= EXTRA_CAP) return 0;
    while (*h) {
        const char *e = strstr(h, "\r\n"), *colon, *q;
        if (!e) return 0;
        colon = memchr(h, ':', (size_t)(e - h));
        if (!colon || colon == h) return 0;
        for (q = h; q < colon; q++)
            if (!tchar((unsigned char)*q)) return 0;
        for (q = colon + 1; q < e; q++)
            if (*q != '\t' && ((unsigned char)*q < 0x20 || (unsigned char)*q > 0x7e)) return 0;
        h = e + 2;
    }
    return 1;
}

static int is_redirect(int st) { return st == 301 || st == 302 || st == 303 || st == 307 || st == 308; }

static void progress(const net_fetch_opts_t *o, uint64_t done, uint64_t total) {
    if (o && o->progress) o->progress(o->arg, done, total);
}

/* The download into s. E_* (*status: the last answer's status). */
static int run(job_t *j, const char *url, const net_fetch_opts_t *o, unsigned def_ms, uint64_t max, sink_t *s,
               int *status) {
    const char *extra = o && o->headers ? o->headers : "";
    unsigned ms = o && o->timeout_ms ? o->timeout_ms : def_ms;
    int first_bytes = o && o->first_bytes, i;
    j->c.o = o;
    j->c.fd = -1;
    j->c.redirected = 0;
    j->c.home = 1;
    j->c.deadline = now_ms() + ms;
    j->r.c = &j->c;
    *status = 0;
    if (!extra_ok(extra)) return E_FAILED;
    if (strnlen(url, URL_CAP) >= URL_CAP) return E_BAD_URL;
    snprintf(j->url[0], URL_CAP, "%s", url);
    for (i = 0;; i++) {
        char *cur = j->url[i % 2], *next = j->url[(i + 1) % 2], port_s[8] = "";
        int tls, rc, n;
        uint16_t port;
        uint64_t done = 0, shown;
        body_t b;
        if (is_cancelled(&j->c)) return E_CANCELLED;
        if (now_ms() >= j->c.deadline) return E_TIMEOUT;
        if (net_fetch_split(cur, &tls, j->host, sizeof j->host, &port, j->path, sizeof j->path) != 0)
            return i ? E_FAILED : E_BAD_URL;
        if (port != (tls ? 443 : 80)) snprintf(port_s, sizeof port_s, ":%u", (unsigned)port);
        n = snprintf(j->req, sizeof j->req,
                     "GET %s HTTP/1.1\r\nHost: %s%s\r\nUser-Agent: PS4Upload/%s\r\nAccept: */*\r\n"
                     "Accept-Encoding: identity\r\nConnection: close\r\n%s\r\n",
                     j->path, j->host, port_s, PS4UPLOAD_VERSION, extra);
        if (n < 0 || (size_t)n >= sizeof j->req) return E_BAD_URL;
        j->step = "connecting";
        j->c.cut = 0;
        rc = conn_open(&j->c, j->host, port, tls);
        if (rc) return rc;
        j->step = "asking";
        rc = conn_write(&j->c, j->req, (size_t)n);
        j->r.pos = j->r.end = j->r.head_used = 0;
        if (!rc) j->step = "reading the answer's head";
        if (!rc) rc = -read_head(&j->r, &j->h, j->line);
        if (rc) {
            conn_close(&j->c);
            return rc == E_CLOSED ? E_FAILED : rc;
        }
        *status = j->h.status;
        if (is_redirect(j->h.status) && j->h.has_location) {
            conn_close(&j->c);
            j->step = "following a redirect";
            if (i >= REDIRECTS) return E_FAILED;
            if (net_fetch_resolve(cur, j->h.location, next, URL_CAP) != 0) return E_FAILED;
            /* Never from https to plain http. */
            if (tls && !prefix_ci(next, "https://")) return E_FAILED;
            j->c.redirected = 1;
            continue;
        }
        if (j->h.status < 200 || j->h.status > 299) {
            conn_close(&j->c);
            return E_HTTP;
        }

        /* The body. */
        j->step = "reading the file";
        if (j->h.has_len && j->h.len > max && !first_bytes) {
            conn_close(&j->c);
            return E_TOO_BIG;
        }
        shown = j->h.has_len ? (j->h.len > max ? max : j->h.len) : 0;
        memset(&b, 0, sizeof b);
        b.mode = j->h.status == 204 || j->h.status == 205 ? B_NONE
                 : j->h.chunked                            ? B_CHUNKED
                 : j->h.has_len                            ? B_LENGTH
                                                           : B_CLOSE;
        b.left = j->h.len;
        rc = s->start(s, shown);
        if (!rc) progress(o, 0, shown);
        while (!rc) {
            const unsigned char *p = NULL;
            size_t got = 0;
            int more;
            if (is_cancelled(&j->c)) {
                rc = E_CANCELLED;
                break;
            }
            more = body_next(&j->r, &b, j->line, &p, &got);
            if (more == 1) break;
            if (more < 0) {
                rc = more == -E_CLOSED ? E_FAILED : -more;
                break;
            }
            if (got > max - done) {
                if (!first_bytes) {
                    rc = E_TOO_BIG;
                    break;
                }
                got = (size_t)(max - done);
            }
            if (got) rc = s->put(s, p, got);
            if (rc) break;
            done += got;
            progress(o, done, shown);
            if (first_bytes && done == max) break;
        }
        conn_close(&j->c);
        return rc;
    }
}

static void log_fail(const char *what, job_t *j, int e, int status) {
    char tok[24];
    set_err(tok, sizeof tok, e, status);
    PLOG(PLOG_INFO, PLOG_GENERAL, "fetch: %s from %.80s: %s (%s)", what, j->host[0] ? j->host : "(no host)", tok,
         j->step ? j->step : "before it began");
}

int net_fetch_mem(const char *url, size_t max, char **body, size_t *len, const net_fetch_opts_t *o, char *err,
                  size_t ecap) {
    mem_sink_t m;
    job_t *j;
    int e, status = 0;
    if (body) *body = NULL;
    if (len) *len = 0;
    if (!url || !body || !len) {
        set_err(err, ecap, E_BAD_URL, 0);
        return -1;
    }
    j = calloc(1, sizeof *j);
    if (!j) {
        set_err(err, ecap, E_NOMEM, 0);
        return -1;
    }
    memset(&m, 0, sizeof m);
    m.s.start = mem_start;
    m.s.put = mem_put;
    m.max = max < SIZE_MAX ? max : SIZE_MAX - 1;
    e = run(j, url, o, MEM_TIMEOUT_MS, m.max, &m.s, &status);
    if (!e && !m.buf) e = mem_grow(&m, 1);
    if (e) {
        log_fail("download", j, e, status);
        free(m.buf);
        free(j);
        set_err(err, ecap, e, status);
        return -1;
    }
    free(j);
    m.buf[m.len] = '\0';
    *body = (char *)m.buf;
    *len = m.len;
    if (err && ecap) err[0] = '\0';
    return 0;
}

int net_fetch_file(const char *url, const char *path, uint64_t max, const net_fetch_opts_t *o, char *err,
                   size_t ecap) {
    file_sink_t f;
    job_t *j;
    int e, status = 0, n;
    if (!url || !path || !path[0]) {
        set_err(err, ecap, !url ? E_BAD_URL : E_WRITE, 0);
        return -1;
    }
    memset(&f, 0, sizeof f);
    f.fd = -1;
    f.s.start = file_start;
    f.s.put = file_put;
    n = snprintf(f.part, sizeof f.part, "%s.part", path);
    if (n < 0 || (size_t)n >= sizeof f.part) {
        set_err(err, ecap, E_WRITE, 0);
        return -1;
    }
    j = calloc(1, sizeof *j);
    if (!j) {
        set_err(err, ecap, E_NOMEM, 0);
        return -1;
    }
    e = run(j, url, o, FILE_TIMEOUT_MS, max, &f.s, &status);
    /* An empty body still makes its (empty) file. */
    if (!e && f.fd < 0) e = file_start(&f.s, 0);
    if (f.fd >= 0) {
        if (!e && fsync(f.fd) != 0) e = E_WRITE;
        if (close(f.fd) != 0 && !e) e = E_WRITE;
        f.fd = -1;
        if (!e && rename(f.part, path) != 0) e = E_WRITE;
        if (e) unlink(f.part);
    }
    if (e) {
        log_fail("download to a file", j, e, status);
        free(j);
        set_err(err, ecap, e, status);
        return -1;
    }
    free(j);
    if (err && ecap) err[0] = '\0';
    return 0;
}
