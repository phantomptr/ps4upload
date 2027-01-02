/* net_fetch.c on this computer (NET_FETCH_HOST_TEST): links, redirects, the answer's parsing and
 * limits from memory, then a plain-HTTP download from a server thread on 127.0.0.1 (loopback only;
 * no internet). */
#include "net_fetch.h"

#include <arpa/inet.h>
#include <netinet/in.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <unistd.h>

static int fails;

#define CHECK(cond)                                                    \
    do {                                                               \
        if (!(cond)) {                                                 \
            fprintf(stderr, "FAIL %s:%d: %s\n", __FILE__, __LINE__, #cond); \
            fails++;                                                   \
        }                                                              \
    } while (0)

/* The console's own address, for the redirect rule (minion_server.c's, on the PS4). */
int minion_own_addrs(char out[][16], int max) {
    if (max < 1) return 0;
    snprintf(out[0], 16, "192.168.1.50");
    return 1;
}

/* ---- links ---- */

static void test_split(void) {
    char host[64], path[64];
    uint16_t port = 0;
    int tls = -1;
    CHECK(net_fetch_split("http://Example.COM/a/b?c=d#frag", &tls, host, sizeof host, &port, path, sizeof path) == 0);
    CHECK(tls == 0 && port == 80 && strcmp(host, "example.com") == 0 && strcmp(path, "/a/b?c=d") == 0);
    CHECK(net_fetch_split("HTTPS://h.io", &tls, host, sizeof host, &port, path, sizeof path) == 0);
    CHECK(tls == 1 && port == 443 && strcmp(host, "h.io") == 0 && strcmp(path, "/") == 0);
    CHECK(net_fetch_split("https://h.io:8443?x=1", &tls, host, sizeof host, &port, path, sizeof path) == 0);
    CHECK(tls == 1 && port == 8443 && strcmp(path, "/?x=1") == 0);
    CHECK(net_fetch_split("http://10.0.0.2:65535/p", &tls, host, sizeof host, &port, path, sizeof path) == 0);
    CHECK(port == 65535 && strcmp(host, "10.0.0.2") == 0);
    CHECK(net_fetch_split("http://h#only", &tls, host, sizeof host, &port, path, sizeof path) == 0);
    CHECK(strcmp(path, "/") == 0);

    static const char *const bad[] = {
        "ftp://h/x", "h/x", "http://", "http:///x", "http://u:p@h/x", "http://u@h/", "http://h:0/",
        "http://h:65536/", "http://h:/", "http://h:8x/", "http://h:123456/", "http://h/a b", "http://h/a\x01",
        "http://h/\x7f", "http://h/\xc3\xa9", "http://[::1]/", "http://h\\x/", "http://h!/", "", "javascript:x",
    };
    for (size_t i = 0; i < sizeof bad / sizeof bad[0]; i++) {
        int r = net_fetch_split(bad[i], &tls, host, sizeof host, &port, path, sizeof path);
        if (r != -1) fprintf(stderr, "accepted: %s\n", bad[i]);
        CHECK(r == -1);
    }
    /* What does not fit is refused, never cut. */
    CHECK(net_fetch_split("http://abcdefgh/x", &tls, host, 8, &port, path, sizeof path) == -1);
    CHECK(net_fetch_split("http://h/abcdefgh", &tls, host, sizeof host, &port, path, 8) == -1);
    CHECK(net_fetch_split("http://h/abcdefg", &tls, host, sizeof host, &port, path, 8) == -1);
    CHECK(net_fetch_split("http://h/abcdef", &tls, host, sizeof host, &port, path, 8) == 0);
    char longurl[3000];
    memset(longurl, 'a', sizeof longurl);
    memcpy(longurl, "http://h/", 9);
    longurl[sizeof longurl - 1] = '\0';
    CHECK(net_fetch_split(longurl, &tls, host, sizeof host, &port, path, sizeof path) == -1);
}

static void resolves(const char *base, const char *loc, const char *want) {
    char out[256];
    int r = net_fetch_resolve(base, loc, out, sizeof out);
    if (want) {
        if (r != 0 || strcmp(out, want) != 0) fprintf(stderr, "resolve %s + %s = %s (want %s)\n", base, loc, r ? "-1" : out, want);
        CHECK(r == 0 && strcmp(out, want) == 0);
    } else {
        if (r != -1) fprintf(stderr, "resolve %s + %s accepted: %s\n", base, loc, out);
        CHECK(r == -1);
    }
}

static void test_resolve(void) {
    resolves("http://a.com/d/x?q", "https://b.org/f", "https://b.org/f");
    resolves("https://a.com/d/x", "//c.net/g", "https://c.net/g");
    resolves("http://a.com/d/x", "//c.net/g", "http://c.net/g");
    resolves("http://a.com:81/d/x?q", "/root?z", "http://a.com:81/root?z");
    resolves("http://a.com/d/x?q", "y", "http://a.com/d/y");
    resolves("http://a.com/d/x?q", "sub/y", "http://a.com/d/sub/y");
    resolves("http://a.com/d/x?q", "?r=1", "http://a.com/d/x?r=1");
    resolves("http://a.com", "y", "http://a.com/y");
    resolves("http://a.com?q", "y", "http://a.com/y");
    resolves("http://a.com/d/x", "../y", "http://a.com/d/../y");
    resolves("http://a.com/d/x", "  /sp ace#frag  ", "http://a.com/sp%20ace");
    resolves("http://a.com/d/x", "/caf\xc3\xa9", "http://a.com/caf%C3%A9");
    resolves("http://a.com/d/x", "HTTP://B.com/x", "HTTP://B.com/x");
    resolves("http://a.com/d/x", "ftp://b.com/x", NULL);
    resolves("http://a.com/d/x", "javascript:alert(1)", NULL);
    resolves("http://a.com/d/x", "", NULL);
    resolves("http://a.com/d/x", "   ", NULL);
    resolves("http://a.com/d/x", "http://u@b.com/", NULL);
    resolves("http://a.com/d/x", "//", NULL);
    resolves("ftp://a.com/", "/x", NULL);
    /* A result too long for out is refused. */
    char out[16];
    CHECK(net_fetch_resolve("http://a.com/", "/0123456789", out, sizeof out) == -1);
    CHECK(net_fetch_resolve("http://a.com/", "/01", out, sizeof out) == 0 && strcmp(out, "http://a.com/01") == 0);
}

static void test_addr(void) {
    net_fetch_test_loopback = 0;
    CHECK(!net_fetch_test_addr_ok(0x7f000001));  /* 127.0.0.1 */
    CHECK(!net_fetch_test_addr_ok(0x00000000));  /* 0.0.0.0 */
    CHECK(!net_fetch_test_addr_ok(0xa9fe0101));  /* 169.254.1.1 */
    CHECK(!net_fetch_test_addr_ok(0xe0000001));  /* 224.0.0.1 */
    CHECK(!net_fetch_test_addr_ok(0xffffffff));
    CHECK(net_fetch_test_addr_ok(0x0a000001));   /* 10.0.0.1 */
    CHECK(net_fetch_test_addr_ok(0xc0a80102));   /* 192.168.1.2 */
    CHECK(net_fetch_test_addr_ok(0x08080808));
}

/* ---- answers from memory ---- */

typedef struct {
    const char *host;   /* NULL: any */
    const char *target; /* the request line's target */
    int tls;            /* -1: any */
    const char *resp;
    size_t resp_len;    /* 0: strlen */
} route_t;

static const route_t *routes;
static size_t n_routes;
static char last_req[4096];
static char last_host[256];
static int requests;
static int cancel_after; /* the cancel hook says yes from this many calls (0: never) */
static int cancel_calls;

static int answer(void *arg, const char *host, uint16_t port, int tls, const char *request, const char **resp,
                  size_t *resp_len) {
    char target[2048];
    (void)arg;
    (void)port;
    requests++;
    snprintf(last_req, sizeof last_req, "%s", request);
    snprintf(last_host, sizeof last_host, "%s", host);
    if (sscanf(request, "GET %2047s HTTP/1.1", target) != 1) return -1;
    for (size_t i = 0; i < n_routes; i++) {
        const route_t *r = &routes[i];
        if (r->host && strcmp(r->host, host) != 0) continue;
        if (strcmp(r->target, target) != 0) continue;
        if (r->tls >= 0 && r->tls != tls) continue;
        *resp = r->resp;
        *resp_len = r->resp_len ? r->resp_len : strlen(r->resp);
        return 0;
    }
    static const char nf[] = "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n";
    *resp = nf;
    *resp_len = sizeof nf - 1;
    return 0;
}

static net_fetch_test_t hook = { answer, NULL, 0, 0 };

static int cancel_cb(void *arg) {
    (void)arg;
    return cancel_after && ++cancel_calls >= cancel_after;
}

static uint64_t prog_done, prog_total;
static int prog_calls;
static void prog_cb(void *arg, uint64_t done, uint64_t total) {
    (void)arg;
    prog_done = done;
    prog_total = total;
    prog_calls++;
}

/* One download from the routes, byte by byte and all at once: both must agree. Returns the
 * result of the byte-by-byte run; body/err hold its answer. */
static int fetch2(const char *url, size_t max, const net_fetch_opts_t *o, char *body_out, size_t bcap, char *err,
                  size_t ecap) {
    int res[2];
    char errs[2][64], bodies[2][1024];
    for (int k = 0; k < 2; k++) {
        char *body = NULL;
        size_t len = 0;
        hook.step = k == 0 ? 1 : 0;
        cancel_calls = 0;
        res[k] = net_fetch_mem(url, max, &body, &len, o, errs[k], sizeof errs[k]);
        bodies[k][0] = '\0';
        if (res[k] == 0) {
            CHECK(body != NULL && strlen(body) == len);
            snprintf(bodies[k], sizeof bodies[k], "%s", body);
        } else {
            CHECK(body == NULL && len == 0);
        }
        free(body);
    }
    CHECK(res[0] == res[1]);
    CHECK(strcmp(errs[0], errs[1]) == 0);
    CHECK(strcmp(bodies[0], bodies[1]) == 0);
    hook.step = 0;
    snprintf(err, ecap, "%s", errs[0]);
    snprintf(body_out, bcap, "%s", bodies[0]);
    return res[0];
}

#define ROUTES(arr)                              \
    do {                                         \
        routes = arr;                            \
        n_routes = sizeof arr / sizeof arr[0];   \
    } while (0)

static void expect(const char *url, size_t max, const net_fetch_opts_t *o, int want_rc, const char *want) {
    char body[1024], err[64];
    int rc = fetch2(url, max, o, body, sizeof body, err, sizeof err);
    const char *got = rc == 0 ? body : err;
    if (rc != want_rc || strcmp(got, want) != 0)
        fprintf(stderr, "%s: got %d \"%s\", want %d \"%s\"\n", url, rc, got, want_rc, want);
    CHECK(rc == want_rc && strcmp(got, want) == 0);
}

static void test_bodies(void) {
    static char long_line[10000], big_head[40000];
    static const route_t r[] = {
        { "ex.com", "/len?b", 0, "HTTP/1.1 200 OK\r\nContent-Length: 5\r\nContent-Type: text/plain\r\n\r\nhello", 0 },
        { "ex.com", "/chunked", 0,
          "HTTP/1.1 200 OK\r\nTransfer-Encoding: Chunked\r\n\r\n5\r\nhello\r\n6;ext=1\r\n world\r\n0\r\nX-T: 1\r\n\r\n", 0 },
        { "ex.com", "/chunkhex", 0, "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nA \r\n0123456789\r\n0\r\n\r\n", 0 },
        { "ex.com", "/close", 0, "HTTP/1.0 200 OK\r\n\r\nuntil the end", 0 },
        { "ex.com", "/close", 1, "HTTP/1.0 200 OK\r\n\r\nuntil the end", 0 },
        { "ex.com", "/lf", 0, "HTTP/1.1 200 OK\nContent-Length: 2\n\nok", 0 },
        { "ex.com", "/continue", 0, "HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\nyes", 0 },
        { "ex.com", "/nocontent", 0, "HTTP/1.1 204 No Content\r\n\r\n", 0 },
        { "ex.com", "/empty", 0, "HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n", 0 },
        { "ex.com", "/gone", 0, "HTTP/1.1 410 Gone\r\nContent-Length: 4\r\n\r\ngone", 0 },
        { "ex.com", "/500", 0, "HTTP/1.1 500 Oops\r\n\r\n", 0 },
        { "ex.com", "/302-no-location", 0, "HTTP/1.1 302 Found\r\nContent-Length: 0\r\n\r\n", 0 },
        { "ex.com", "/big", 0, "HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\n0123456789", 0 },
        { "ex.com", "/bigchunked", 0, "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4\r\n0123\r\n6\r\n456789\r\n0\r\n\r\n", 0 },
        { "ex.com", "/bigclose", 0, "HTTP/1.1 200 OK\r\n\r\n0123456789", 0 },
        { "ex.com", "/both", 0, "HTTP/1.1 200 OK\r\nContent-Length: 5\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n", 0 },
        { "ex.com", "/gzip-te", 0, "HTTP/1.1 200 OK\r\nTransfer-Encoding: gzip, chunked\r\n\r\n0\r\n\r\n", 0 },
        { "ex.com", "/gzip-ce", 0, "HTTP/1.1 200 OK\r\nContent-Encoding: gzip\r\nContent-Length: 1\r\n\r\nx", 0 },
        { "ex.com", "/identity-ce", 0, "HTTP/1.1 200 OK\r\nContent-Encoding: identity\r\nContent-Length: 1\r\n\r\nx", 0 },
        { "ex.com", "/badlen", 0, "HTTP/1.1 200 OK\r\nContent-Length: 12a\r\n\r\nx", 0 },
        { "ex.com", "/neglen", 0, "HTTP/1.1 200 OK\r\nContent-Length: -1\r\n\r\nx", 0 },
        { "ex.com", "/hugelen", 0, "HTTP/1.1 200 OK\r\nContent-Length: 99999999999999999999\r\n\r\nx", 0 },
        { "ex.com", "/twolen", 0, "HTTP/1.1 200 OK\r\nContent-Length: 1\r\nContent-Length: 2\r\n\r\nxx", 0 },
        { "ex.com", "/samelen", 0, "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nContent-Length: 2\r\n\r\nxx", 0 },
        { "ex.com", "/short", 0, "HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\nabc", 0 },
        { "ex.com", "/shortchunk", 0, "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nab", 0 },
        { "ex.com", "/noend", 0, "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\nab\r\n", 0 },
        { "ex.com", "/badchunk", 0, "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nzz\r\nab\r\n0\r\n\r\n", 0 },
        { "ex.com", "/hugechunk", 0, "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n10000000000000000\r\nab\r\n0\r\n\r\n", 0 },
        { "ex.com", "/nocrlf", 0, "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\nabX\r\n0\r\n\r\n", 0 },
        { "ex.com", "/http2", 0, "HTTP/2 200 OK\r\n\r\n", 0 },
        { "ex.com", "/garbage", 0, "hello there\r\n\r\n", 0 },
        { "ex.com", "/nothing", 0, "", 0 },
        { "ex.com", "/nohead-end", 0, "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n", 0 },
        { "ex.com", "/fold", 0, "HTTP/1.1 200 OK\r\nX-A: 1\r\n  folded\r\nContent-Length: 1\r\n\r\nx", 0 },
        { "ex.com", "/space-name", 0, "HTTP/1.1 200 OK\r\nContent-Length : 1\r\n\r\nx", 0 },
        { "ex.com", "/bare-cr", 0, "HTTP/1.1 200 OK\r\nX-A: a\rb\r\nContent-Length: 1\r\n\r\nx", 0 },
        { "ex.com", "/switch", 0, "HTTP/1.1 101 Switching\r\n\r\n", 0 },
        { "ex.com", "/many1xx", 0,
          "HTTP/1.1 100 A\r\n\r\nHTTP/1.1 100 B\r\n\r\nHTTP/1.1 100 C\r\n\r\nHTTP/1.1 100 D\r\n\r\nHTTP/1.1 100 E\r\n\r\n"
          "HTTP/1.1 200 OK\r\nContent-Length: 1\r\n\r\nx", 0 },
        { "ex.com", "/longline", 0, long_line, 0 },
        { "ex.com", "/bighead", 0, big_head, 0 },
        { "ex.com", "/nul", 0, "HTTP/1.1 200 OK\r\nX-A: a\0b\r\nContent-Length: 1\r\n\r\nx", 49 },
    };
    /* A 9000-byte header line; a block of 600 lines of 60 bytes (36 KB). */
    {
        size_t n = (size_t)snprintf(long_line, sizeof long_line, "HTTP/1.1 200 OK\r\nX-Long: ");
        memset(long_line + n, 'a', 9000);
        snprintf(long_line + n + 9000, sizeof long_line - n - 9000, "\r\nContent-Length: 1\r\n\r\nx");
        n = (size_t)snprintf(big_head, sizeof big_head, "HTTP/1.1 200 OK\r\n");
        for (int i = 0; i < 600; i++)
            n += (size_t)snprintf(big_head + n, sizeof big_head - n, "X-H%03d: %050d\r\n", i, i);
        snprintf(big_head + n, sizeof big_head - n, "Content-Length: 1\r\n\r\nx");
    }
    net_fetch_opts_t o;
    memset(&o, 0, sizeof o);
    net_fetch_test = &hook;
    ROUTES(r);

    o.headers = "Range: bytes=0-4\r\nX-Two: b\r\n";
    expect("http://ex.com/len?b#frag", 100, &o, 0, "hello");
    CHECK(strncmp(last_req, "GET /len?b HTTP/1.1\r\nHost: ex.com\r\n", 35) == 0);
    CHECK(strstr(last_req, "\r\nRange: bytes=0-4\r\nX-Two: b\r\n\r\n") != NULL);
    CHECK(strstr(last_req, "Connection: close\r\n") && strstr(last_req, "Accept-Encoding: identity\r\n"));
    o.headers = NULL;
    expect("http://ex.com:8080/len?b", 100, NULL, 0, "hello");
    CHECK(strstr(last_req, "Host: ex.com:8080\r\n") != NULL);

    expect("http://ex.com/chunked", 100, NULL, 0, "hello world");
    expect("http://ex.com/chunkhex", 100, NULL, 0, "0123456789");
    expect("http://ex.com/close", 100, NULL, 0, "until the end");
    /* without a length, and the https connection broke off: a part is not the file */
    expect("https://ex.com/close", 100, NULL, 0, "until the end");
    hook.cut = 1;
    expect("https://ex.com/close", 100, NULL, -1, "failed");
    hook.cut = 0;
    expect("http://ex.com/lf", 100, NULL, 0, "ok");
    expect("http://ex.com/continue", 100, NULL, 0, "yes");
    expect("http://ex.com/nocontent", 100, NULL, 0, "");
    expect("http://ex.com/empty", 100, NULL, 0, "");
    expect("http://ex.com/gone", 100, NULL, -1, "http_410");
    expect("http://ex.com/500", 100, NULL, -1, "http_500");
    expect("http://ex.com/missing", 100, NULL, -1, "http_404");
    expect("http://ex.com/302-no-location", 100, NULL, -1, "http_302");

    /* Size limits. */
    expect("http://ex.com/big", 10, NULL, 0, "0123456789");
    expect("http://ex.com/big", 9, NULL, -1, "too_big");
    expect("http://ex.com/bigchunked", 9, NULL, -1, "too_big");
    expect("http://ex.com/bigchunked", 10, NULL, 0, "0123456789");
    expect("http://ex.com/bigclose", 9, NULL, -1, "too_big");
    expect("http://ex.com/bigclose", 10, NULL, 0, "0123456789");
    o.first_bytes = 1;
    expect("http://ex.com/big", 4, &o, 0, "0123");
    expect("http://ex.com/bigchunked", 5, &o, 0, "01234");
    expect("http://ex.com/bigclose", 0, &o, 0, "");
    expect("http://ex.com/big", 50, &o, 0, "0123456789");
    o.first_bytes = 0;

    /* What this client does not take. */
    static const char *const broken[] = {
        "/both", "/gzip-te", "/gzip-ce", "/badlen", "/neglen", "/hugelen", "/twolen", "/short", "/shortchunk",
        "/noend", "/badchunk", "/hugechunk", "/nocrlf", "/http2", "/garbage", "/nothing", "/nohead-end", "/fold",
        "/space-name", "/bare-cr", "/switch", "/many1xx", "/longline", "/bighead", "/nul",
    };
    for (size_t i = 0; i < sizeof broken / sizeof broken[0]; i++) {
        char url[128];
        snprintf(url, sizeof url, "http://ex.com%s", broken[i]);
        expect(url, 100, NULL, -1, "failed");
    }
    expect("http://ex.com/identity-ce", 100, NULL, 0, "x");
    expect("http://ex.com/samelen", 100, NULL, 0, "xx");

    /* Bad links and headers. */
    expect("ftp://ex.com/x", 100, NULL, -1, "bad_url");
    expect("http://u@ex.com/x", 100, NULL, -1, "bad_url");
    o.headers = "X-No-End: 1";
    expect("http://ex.com/len?b", 100, &o, -1, "failed");
    o.headers = "X-Inject: 1\r\n\r\nGET / HTTP/1.1\r\n";
    expect("http://ex.com/len?b", 100, &o, -1, "failed");
    o.headers = "Bad Name: 1\r\n";
    expect("http://ex.com/len?b", 100, &o, -1, "failed");
    o.headers = NULL;

    /* Progress and cancel. */
    o.progress = prog_cb;
    prog_calls = 0;
    expect("http://ex.com/big", 100, &o, 0, "0123456789");
    CHECK(prog_calls >= 2 && prog_done == 10 && prog_total == 10);
    expect("http://ex.com/chunked", 100, &o, 0, "hello world");
    CHECK(prog_done == 11 && prog_total == 0);
    o.progress = NULL;
    o.cancelled = cancel_cb;
    cancel_after = 1;
    expect("http://ex.com/big", 100, &o, -1, "cancelled");
    cancel_after = 3; /* during the body */
    {
        char *body = NULL;
        size_t len = 0;
        char err[32];
        hook.step = 1;
        cancel_calls = 0;
        CHECK(net_fetch_mem("http://ex.com/big", 100, &body, &len, &o, err, sizeof err) == -1);
        CHECK(strcmp(err, "cancelled") == 0 && body == NULL);
        hook.step = 0;
    }
    cancel_after = 0;
    o.cancelled = NULL;

    /* No output pointers: refused, not a crash. */
    {
        char err[32];
        size_t len;
        CHECK(net_fetch_mem("http://ex.com/big", 100, NULL, &len, NULL, err, sizeof err) == -1);
        CHECK(net_fetch_mem("http://ex.com/big", 100, NULL, &len, NULL, NULL, 0) == -1);
    }
}

static void test_redirects(void) {
    static const route_t r[] = {
        { "a.com", "/d/start", 0, "HTTP/1.1 302 Found\r\nLocation: next?x=1\r\nContent-Length: 0\r\n\r\n", 0 },
        { "a.com", "/d/next?x=1", 0, "HTTP/1.1 301 Moved\r\nLocation: //b.org:8080/abs\r\n\r\n", 0 },
        { "b.org", "/abs", 0, "HTTP/1.1 307 Temp\r\nLocation: https://s.net/file\r\nContent-Length: 3\r\n\r\nabc", 0 },
        { "s.net", "/file", 1, "HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\ndone", 0 },
        { "s.net", "/down", 1, "HTTP/1.1 302 Found\r\nLocation: http://a.com/d/start\r\n\r\n", 0 },
        { "s.net", "/rel", 1, "HTTP/1.1 308 Perm\r\nLocation: /file\r\n\r\n", 0 },
        { "a.com", "/r1", 0, "HTTP/1.1 302 F\r\nLocation: /r2\r\n\r\n", 0 },
        { "a.com", "/r2", 0, "HTTP/1.1 302 F\r\nLocation: /r3\r\n\r\n", 0 },
        { "a.com", "/r3", 0, "HTTP/1.1 302 F\r\nLocation: /r4\r\n\r\n", 0 },
        { "a.com", "/r4", 0, "HTTP/1.1 302 F\r\nLocation: /r5\r\n\r\n", 0 },
        { "a.com", "/r5", 0, "HTTP/1.1 302 F\r\nLocation: /r6\r\n\r\n", 0 },
        { "a.com", "/r6", 0, "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nr6", 0 },
        { "a.com", "/r0", 0, "HTTP/1.1 302 F\r\nLocation: /r1\r\n\r\n", 0 },
        { "a.com", "/loop", 0, "HTTP/1.1 302 F\r\nLocation: /loop\r\n\r\n", 0 },
        { "a.com", "/ftp", 0, "HTTP/1.1 302 F\r\nLocation: ftp://a.com/x\r\n\r\n", 0 },
        { "a.com", "/twoloc", 0, "HTTP/1.1 302 F\r\nLocation: /r6\r\nLocation: /r5\r\n\r\n", 0 },
        { "a.com", "/up", 0, "HTTP/1.1 302 F\r\nLocation: https://s.net/file\r\n\r\n", 0 },
    };
    net_fetch_test = &hook;
    ROUTES(r);
    requests = 0;
    expect("http://a.com/d/start", 100, NULL, 0, "done");
    CHECK(requests == 8); /* 4 each way */
    CHECK(strcmp(last_host, "s.net") == 0);
    expect("https://s.net/rel", 100, NULL, 0, "done");
    expect("http://a.com/up", 100, NULL, 0, "done");
    /* Never from https to http. */
    expect("https://s.net/down", 100, NULL, -1, "failed");
    /* Five redirects are followed, a sixth is not. */
    expect("http://a.com/r1", 100, NULL, 0, "r6");
    expect("http://a.com/r0", 100, NULL, -1, "failed");
    expect("http://a.com/loop", 100, NULL, -1, "failed");
    expect("http://a.com/ftp", 100, NULL, -1, "failed");
    expect("http://a.com/twoloc", 100, NULL, -1, "failed");
}

/* Where a redirect may lead: never to the console itself, and from the internet never into the
 * home network. */
static void test_redirect_hops(void) {
    static const uint32_t own[] = { 0xc0a80132 }; /* 192.168.1.50 */
    static const route_t r[] = {
        { "pub.com", "/self", 0, "HTTP/1.1 302 F\r\nLocation: http://192.168.1.50:9133/x\r\n\r\n", 0 },
        { "pub.com", "/router", 0, "HTTP/1.1 302 F\r\nLocation: http://192.168.1.1/x\r\n\r\n", 0 },
        { "pub.com", "/pub", 0, "HTTP/1.1 302 F\r\nLocation: http://8.8.4.4/x\r\n\r\n", 0 },
        { "192.168.1.9", "/nas", 0, "HTTP/1.1 302 F\r\nLocation: http://192.168.1.1/x\r\n\r\n", 0 },
        { "192.168.1.9", "/self", 0, "HTTP/1.1 302 F\r\nLocation: http://192.168.1.50:9133/x\r\n\r\n", 0 },
        { "192.168.1.9", "/out", 0, "HTTP/1.1 302 F\r\nLocation: http://pub.com/router\r\n\r\n", 0 },
        { NULL, "/x", 0, "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok", 0 },
    };
    CHECK(net_fetch_hop_ok(0xc0a80101, 0, 1, own, 1) && net_fetch_hop_ok(0xc0a80132, 0, 1, own, 1)); /* typed */
    CHECK(!net_fetch_hop_ok(0xc0a80132, 1, 1, own, 1) && !net_fetch_hop_ok(0xc0a80132, 1, 0, own, 1));
    CHECK(net_fetch_hop_ok(0xc0a80101, 1, 1, own, 1) && !net_fetch_hop_ok(0xc0a80101, 1, 0, own, 1));
    CHECK(!net_fetch_hop_ok(0x0a000001, 1, 0, own, 1));                                               /* 10.0.0.1 */
    CHECK(!net_fetch_hop_ok(0xac100001, 1, 0, own, 1) && !net_fetch_hop_ok(0xac1fffff, 1, 0, own, 1)); /* 172.16/12 */
    CHECK(net_fetch_hop_ok(0xac200001, 1, 0, own, 1) && net_fetch_hop_ok(0xac0f0001, 1, 0, own, 1));
    CHECK(!net_fetch_hop_ok(0x64400001, 1, 0, own, 1) && !net_fetch_hop_ok(0x647fffff, 1, 0, own, 1)); /* 100.64/10 */
    CHECK(net_fetch_hop_ok(0x64800001, 1, 0, own, 1) && net_fetch_hop_ok(0x643f0001, 1, 0, own, 1));
    CHECK(net_fetch_hop_ok(0x08080808, 1, 0, own, 1) && net_fetch_hop_ok(0x08080808, 1, 0, NULL, 0));

    net_fetch_test = &hook;
    ROUTES(r);
    expect("http://192.168.1.1/x", 100, NULL, 0, "ok");
    expect("http://pub.com/self", 100, NULL, -1, "unreachable");
    expect("http://pub.com/router", 100, NULL, -1, "unreachable");
    expect("http://pub.com/pub", 100, NULL, 0, "ok");
    expect("http://192.168.1.9/nas", 100, NULL, 0, "ok");
    expect("http://192.168.1.9/self", 100, NULL, -1, "unreachable");
    expect("http://192.168.1.9/out", 100, NULL, -1, "unreachable");
}

static void test_file(void) {
    static const route_t r[] = {
        { "f.com", "/ok", 0, "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n2\r\nde\r\n0\r\n\r\n", 0 },
        { "f.com", "/short", 0, "HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\nabc", 0 },
        { "f.com", "/empty", 0, "HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n", 0 },
    };
    char tdir[256], path[300], part[320], err[32], buf[16];
    const char *tmp = getenv("TMPDIR");
    struct stat st;
    net_fetch_test = &hook;
    ROUTES(r);
    if (!tmp || !tmp[0] || strlen(tmp) > 200) tmp = "/tmp";
    snprintf(tdir, sizeof tdir, "%s/net_fetch_selftest.XXXXXX", tmp);
    if (!mkdtemp(tdir)) {
        fprintf(stderr, "FAIL: mkdtemp\n");
        fails++;
        return;
    }
    snprintf(path, sizeof path, "%s/out.bin", tdir);
    snprintf(part, sizeof part, "%s.part", path);

    CHECK(net_fetch_file("http://f.com/ok", path, 100, NULL, err, sizeof err) == 0);
    {
        FILE *f = fopen(path, "rb");
        size_t n = f ? fread(buf, 1, sizeof buf, f) : 0;
        if (f) fclose(f);
        CHECK(n == 5 && memcmp(buf, "abcde", 5) == 0);
    }
    CHECK(stat(part, &st) != 0);
    unlink(path);

    CHECK(net_fetch_file("http://f.com/ok", path, 4, NULL, err, sizeof err) == -1 && strcmp(err, "too_big") == 0);
    CHECK(stat(path, &st) != 0 && stat(part, &st) != 0);
    CHECK(net_fetch_file("http://f.com/short", path, 100, NULL, err, sizeof err) == -1 && strcmp(err, "failed") == 0);
    CHECK(stat(path, &st) != 0 && stat(part, &st) != 0);
    CHECK(net_fetch_file("http://f.com/missing", path, 100, NULL, err, sizeof err) == -1 && strcmp(err, "http_404") == 0);
    CHECK(stat(path, &st) != 0 && stat(part, &st) != 0);
    CHECK(net_fetch_file("http://f.com/empty", path, 100, NULL, err, sizeof err) == 0);
    CHECK(stat(path, &st) == 0 && st.st_size == 0);
    unlink(path);
    {
        char nodir[300];
        snprintf(nodir, sizeof nodir, "%s/no/such/dir/x", tdir);
        CHECK(net_fetch_file("http://f.com/ok", nodir, 100, NULL, err, sizeof err) == -1 && strcmp(err, "write") == 0);
    }
    rmdir(tdir);
}

/* ---- a real socket on 127.0.0.1 ---- */

typedef struct {
    int lfd;
    int mode; /* 0: answer, 1: say nothing until the client goes */
} srv_t;

static void *server(void *arg) {
    srv_t *s = arg;
    int fd = accept(s->lfd, NULL, NULL);
    char req[2048];
    size_t used = 0;
    if (fd < 0) return NULL;
    while (used < sizeof req - 1) {
        ssize_t n = recv(fd, req + used, sizeof req - 1 - used, 0);
        if (n <= 0) break;
        used += (size_t)n;
        req[used] = '\0';
        if (strstr(req, "\r\n\r\n")) break;
    }
    if (s->mode == 0) {
        static const char resp[] = "HTTP/1.1 200 OK\r\nContent-Length: 12\r\nConnection: close\r\n\r\nhello socket";
        (void)!send(fd, resp, sizeof resp - 1, 0);
    } else {
        char c;
        (void)!recv(fd, &c, 1, 0); /* until the client closes */
    }
    close(fd);
    return NULL;
}

static void test_socket(void) {
    struct sockaddr_in sa;
    socklen_t sl = sizeof sa;
    srv_t s;
    pthread_t th;
    char url[64], err[32], *body = NULL;
    size_t len = 0;
    net_fetch_opts_t o;
    net_fetch_test = NULL;
    memset(&sa, 0, sizeof sa);
    sa.sin_family = AF_INET;
    sa.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    s.lfd = socket(AF_INET, SOCK_STREAM, 0);
    if (s.lfd < 0 || bind(s.lfd, (struct sockaddr *)&sa, sizeof sa) != 0 || listen(s.lfd, 4) != 0 ||
        getsockname(s.lfd, (struct sockaddr *)&sa, &sl) != 0) {
        fprintf(stderr, "FAIL: no loopback listener\n");
        fails++;
        return;
    }
    snprintf(url, sizeof url, "http://127.0.0.1:%u/x", (unsigned)ntohs(sa.sin_port));

    /* Loopback is refused outside the tests. */
    net_fetch_test_loopback = 0;
    CHECK(net_fetch_mem(url, 100, &body, &len, NULL, err, sizeof err) == -1 && strcmp(err, "unreachable") == 0);
    net_fetch_test_loopback = 1;

    s.mode = 0;
    CHECK(pthread_create(&th, NULL, server, &s) == 0);
    CHECK(net_fetch_mem(url, 100, &body, &len, NULL, err, sizeof err) == 0);
    CHECK(body && len == 12 && strcmp(body, "hello socket") == 0);
    free(body);
    body = NULL;
    pthread_join(th, NULL);

    s.mode = 1;
    memset(&o, 0, sizeof o);
    o.timeout_ms = 400;
    CHECK(pthread_create(&th, NULL, server, &s) == 0);
    CHECK(net_fetch_mem(url, 100, &body, &len, &o, err, sizeof err) == -1 && strcmp(err, "timeout") == 0);
    pthread_join(th, NULL);

    /* https cannot be checked against an address. */
    snprintf(url, sizeof url, "https://127.0.0.1:%u/x", (unsigned)ntohs(sa.sin_port));
    CHECK(net_fetch_mem(url, 100, &body, &len, NULL, err, sizeof err) == -1 && strcmp(err, "tls") == 0);
    close(s.lfd);
    net_fetch_test_loopback = 0;
}

int main(void) {
    test_split();
    test_resolve();
    test_addr();
    test_bodies();
    test_redirects();
    test_redirect_hops();
    test_file();
    test_socket();
    if (fails) {
        fprintf(stderr, "net_fetch_selftest: %d failed\n", fails);
        return 1;
    }
    printf("net_fetch_selftest: ok\n");
    return 0;
}
