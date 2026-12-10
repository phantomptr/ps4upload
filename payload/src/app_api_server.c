/* The loopback app API's listener and its real operations (see app_api.h).
 *
 * One thread, one connection at a time: the only client is PS4Upload Play on this console, which
 * asks a few small questions now and then.
 *   - the listener is 127.0.0.1 only, never the wildcard address; non-blocking, polled in 200 ms
 *     slices so the stop is noticed. A helper that is still exiting may hold the port: binding is
 *     tried again every 2 s;
 *   - a connection has APP_API_CONN_MS from accept to the end of its request (at most
 *     APP_API_REQ_MAX bytes) and APP_API_SEND_MS to take its answer;
 *   - after rest mode (a clock gap) or when the listener keeps failing, it is closed and bound again;
 *   - every request runs inside the AVA1 local-RPC gate, so the helper's stop waits for a call in
 *     flight and refuses new ones (503 stopping);
 *   - a local process that asks far more often than the app ever does is told 429 slow_down. */
#include "app_api.h"

#include <errno.h>
#include <fcntl.h>
#include <netinet/in.h>
#include <poll.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <time.h>
#include <unistd.h>

#include "ava1_server.h"
#include "config.h"
#include "play_mesh.h"
#include "rp_account.h"
#include "start_trace.h"

#define APP_API_CONN_MS 3000u
#define APP_API_SEND_MS 2000u
#define APP_API_SLICE_MS 200
#define APP_API_WATCH_MS 5000u
#define APP_API_BIND_RETRY_MS 2000
#define APP_API_BROKEN_MS 5000u
/* Requests a second (burst, then rate): far more than the app asks, so only a runaway is slowed. */
#define APP_API_RATE_BURST 120u
#define APP_API_RATE_PER_S 20u

static pthread_t g_thr;
static int g_started;
static int g_stop; /* __atomic */
static int g_done; /* __atomic: the thread has ended */
static char *g_req, *g_resp;

static uint64_t mono_ms(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (uint64_t)ts.tv_sec * 1000u + (uint64_t)ts.tv_nsec / 1000000u;
}

static int64_t real_ms(void) {
    struct timespec ts;
    clock_gettime(CLOCK_REALTIME, &ts);
    return (int64_t)ts.tv_sec * 1000 + (int64_t)ts.tv_nsec / 1000000;
}

static int stopping(void) { return __atomic_load_n(&g_stop, __ATOMIC_ACQUIRE); }

/* ---- the operations ---- */

static int op_rp_readiness(void *ctx, char *out, size_t cap) {
    size_t n = 0;
    (void)ctx;
    if (rp_readiness((uint8_t *)out, cap, &n) != 0 || n >= cap) return -1;
    out[n] = 0;
    return (int)n;
}

static int op_mesh(void *ctx, char *out, size_t cap) {
    (void)ctx;
    return play_mesh_engines_json(mono_ms(), out, cap);
}

static int op_grants_take(void *ctx, char *out, size_t cap) {
    (void)ctx;
    return play_mesh_grants_take_json(mono_ms(), out, cap);
}

/* /v1/play/grants reads: APP_API_GRANT_READS a minute (one thread serves the API: no lock). */
static uint64_t g_grant_window_ms;
static unsigned g_grant_reads;
static int op_grants_allow(void *ctx) {
    uint64_t now = mono_ms();
    (void)ctx;
    if (now - g_grant_window_ms >= 60000u) {
        g_grant_window_ms = now;
        g_grant_reads = 0;
    }
    return ++g_grant_reads <= APP_API_GRANT_READS;
}

static const app_api_ops_t OPS = {
    NULL, PS4UPLOAD_VERSION, op_rp_readiness, op_mesh, op_grants_take, op_grants_allow,
};

/* The rate gate: a token bucket in thousandths of a request. */
static uint64_t g_tokens, g_tokens_at;
static unsigned rate_take(uint64_t now) {
    g_tokens += (now - g_tokens_at) * APP_API_RATE_PER_S;
    g_tokens_at = now;
    if (g_tokens > (uint64_t)APP_API_RATE_BURST * 1000u) g_tokens = (uint64_t)APP_API_RATE_BURST * 1000u;
    if (g_tokens >= 1000u) {
        g_tokens -= 1000u;
        return 0;
    }
    return 1; /* seconds to wait */
}

/* ---- the listener ---- */

static int listen_loopback(unsigned port) {
    struct sockaddr_in a;
    int fd = socket(AF_INET, SOCK_STREAM, 0), one = 1, fl;
    if (fd < 0) return -1;
    (void)fcntl(fd, F_SETFD, FD_CLOEXEC);
    (void)setsockopt(fd, SOL_SOCKET, SO_REUSEADDR, &one, sizeof one);
    memset(&a, 0, sizeof a);
    a.sin_family = AF_INET;
    a.sin_port = htons((uint16_t)port);
    a.sin_addr.s_addr = htonl(INADDR_LOOPBACK); /* never the wildcard address */
    if (bind(fd, (struct sockaddr *)&a, sizeof a) != 0 || listen(fd, 4) != 0) {
        int e = errno;
        close(fd);
        errno = e;
        return -1;
    }
    fl = fcntl(fd, F_GETFL, 0);
    if (fl >= 0) (void)fcntl(fd, F_SETFL, fl | O_NONBLOCK);
    return fd;
}

/* Whether all of it went. */
static int send_all(int fd, const char *p, size_t n, uint64_t deadline) {
    while (n > 0 && !stopping()) {
        struct pollfd pf;
        uint64_t now = mono_ms();
        ssize_t w;
        if (now >= deadline) return 0;
        pf.fd = fd;
        pf.events = POLLOUT;
        pf.revents = 0;
        if (poll(&pf, 1, (int)(deadline - now)) <= 0) return 0;
        w = send(fd, p, n, 0);
        if (w < 0) {
            if (errno == EINTR || errno == EAGAIN || errno == EWOULDBLOCK) continue;
            return 0;
        }
        p += w;
        n -= (size_t)w;
    }
    return n == 0;
}

static void answer_raw(int fd, int status, const char *token, unsigned retry_s) {
    char b[320], extra[48] = "";
    int k;
    if (retry_s) snprintf(extra, sizeof extra, "Retry-After: %u\r\n", retry_s);
    k = snprintf(b, sizeof b,
                 "HTTP/1.1 %d %s\r\nContent-Type: application/json\r\nContent-Length: %u\r\nConnection: close\r\n"
                 "Cache-Control: no-store\r\n%s\r\n{\"error\":\"%s\"}",
                 status,
                 status == 413   ? "Payload Too Large"
                 : status == 503 ? "Service Unavailable"
                 : status == 429 ? "Too Many Requests"
                                 : "Bad Request",
                 (unsigned)(strlen(token) + 12), extra, token);
    if (k > 0 && (size_t)k < sizeof b) (void)send_all(fd, b, (size_t)k, mono_ms() + APP_API_SEND_MS);
}

/* One connection, start to end, within its deadlines. */
static void serve(int fd) {
    uint64_t deadline = mono_ms() + APP_API_CONN_MS;
    size_t got = 0, total = 0, resp;
    int ready = 0, fl;
    fl = fcntl(fd, F_GETFL, 0);
    if (fl >= 0) (void)fcntl(fd, F_SETFL, fl | O_NONBLOCK);
    while (!ready && !stopping()) {
        struct pollfd pf;
        uint64_t now = mono_ms();
        ssize_t r;
        if (now >= deadline) return; /* silent or slow: closed unanswered */
        pf.fd = fd;
        pf.events = POLLIN;
        pf.revents = 0;
        if (poll(&pf, 1, (int)(deadline - now < APP_API_SLICE_MS ? deadline - now : APP_API_SLICE_MS)) <= 0) continue;
        r = recv(fd, g_req + got, APP_API_REQ_MAX - got, 0);
        if (r == 0) return;
        if (r < 0) {
            if (errno == EINTR || errno == EAGAIN || errno == EWOULDBLOCK) continue;
            return;
        }
        got += (size_t)r;
        switch (app_api_request_ready(g_req, got, &total)) {
        case 1: ready = 1; break;
        case 0:
            if (got >= APP_API_REQ_MAX) {
                answer_raw(fd, 413, "too_large", 0);
                return;
            }
            break;
        case -2: answer_raw(fd, 413, "too_large", 0); return;
        default: answer_raw(fd, 400, "bad_request", 0); return;
        }
    }
    if (!ready) return;
    if (rate_take(mono_ms())) {
        answer_raw(fd, 429, "slow_down", 1);
        return;
    }
    /* Counted with the AVA1 workers' RPCs: the stop waits for this call and refuses new ones. */
    if (ava1_server_local_rpc_enter() != 0) {
        answer_raw(fd, 503, "stopping", 0);
        return;
    }
    resp = app_api_handle(g_req, total, PS4UPLOAD_APP_API_PORT, &OPS, g_resp, APP_API_RESP_MAX);
    ava1_server_local_rpc_leave();
    /* A pairing grant the app did not get is offered again (nothing else is ever taken). */
    play_mesh_grants_sent(resp && send_all(fd, g_resp, resp, mono_ms() + APP_API_SEND_MS), mono_ms());
}

static void nap_ms(int ms) {
    while (ms > 0 && !stopping()) {
        (void)poll(NULL, 0, ms < APP_API_SLICE_MS ? ms : APP_API_SLICE_MS);
        ms -= APP_API_SLICE_MS;
    }
}

/* A gap between the two clocks: the console slept (rest mode) since the last look. */
static int resumed(uint64_t mono_prev, uint64_t mono_now, int64_t real_prev, int64_t real_now) {
    int64_t dm = (int64_t)(mono_now - mono_prev), dr = real_now - real_prev;
    return dr - dm > 30000;
}

static void *app_api_main(void *arg) {
    int lfd = -1, logged_fail = 0;
    uint64_t err_since = 0, watch_at = mono_ms(), mono_prev = mono_ms();
    int64_t real_prev = real_ms();
    (void)arg;
    g_tokens = (uint64_t)APP_API_RATE_BURST * 1000u;
    g_tokens_at = mono_ms();
    while (!stopping()) {
        struct pollfd pf;
        int r;
        if (mono_ms() - watch_at >= APP_API_WATCH_MS) {
            uint64_t m = mono_ms();
            int64_t t = real_ms();
            watch_at = m;
            if (resumed(mono_prev, m, real_prev, t) && lfd >= 0) {
                fprintf(stderr, "[appapi] resumed (clock gap); binding 127.0.0.1:%u again\n", (unsigned)PS4UPLOAD_APP_API_PORT);
                close(lfd);
                lfd = -1;
            }
            mono_prev = m;
            real_prev = t;
        }
        if (lfd < 0) {
            lfd = listen_loopback(PS4UPLOAD_APP_API_PORT);
            if (lfd < 0) {
                if (!logged_fail++) start_tracef("APP_API bind 127.0.0.1:%d failed errno=%d; retrying", PS4UPLOAD_APP_API_PORT, errno);
                nap_ms(APP_API_BIND_RETRY_MS);
                continue;
            }
            start_tracef("APP_API_OPEN 127.0.0.1:%d", PS4UPLOAD_APP_API_PORT);
            logged_fail = 0;
            err_since = 0;
        }
        pf.fd = lfd;
        pf.events = POLLIN;
        pf.revents = 0;
        r = poll(&pf, 1, APP_API_SLICE_MS);
        if (r == 0) {
            err_since = 0;
            continue;
        }
        if (r < 0 || (pf.revents & (POLLERR | POLLHUP | POLLNVAL))) {
            if (r < 0 && errno == EINTR) continue;
            if (!err_since) err_since = mono_ms();
            else if (mono_ms() - err_since >= APP_API_BROKEN_MS) {
                fprintf(stderr, "[appapi] listener failing; binding again\n");
                close(lfd);
                lfd = -1;
                err_since = 0;
                continue;
            }
            nap_ms(50);
            continue;
        }
        r = accept(lfd, NULL, NULL);
        if (r < 0) {
            /* Never leave the loop on an accept error: rest mode can return odd ones. */
            int e = errno;
            if (e != EAGAIN && e != EWOULDBLOCK && e != EINTR && e != ECONNABORTED && e != EMFILE && e != ENFILE &&
                e != ENOBUFS && e != ENOMEM) {
                if (!err_since) err_since = mono_ms();
                else if (mono_ms() - err_since >= APP_API_BROKEN_MS) {
                    fprintf(stderr, "[appapi] accept failing (errno %d); binding again\n", e);
                    close(lfd);
                    lfd = -1;
                    err_since = 0;
                    continue;
                }
            }
            nap_ms(50);
            continue;
        }
        err_since = 0;
        serve(r);
        close(r);
    }
    if (lfd >= 0) close(lfd);
    start_tracef("APP_API_CLOSED 127.0.0.1:%d", PS4UPLOAD_APP_API_PORT);
    __atomic_store_n(&g_done, 1, __ATOMIC_RELEASE);
    return NULL;
}

int app_api_start(void) {
    pthread_attr_t attr;
    int rc;
    if (g_started) return 0;
    if (!g_req) g_req = malloc(APP_API_REQ_MAX + 1);
    if (!g_resp) g_resp = malloc(APP_API_RESP_MAX);
    if (!g_req || !g_resp) {
        start_trace("APP_API out of memory");
        return -1;
    }
    __atomic_store_n(&g_stop, 0, __ATOMIC_RELEASE);
    __atomic_store_n(&g_done, 0, __ATOMIC_RELEASE);
    if (pthread_attr_init(&attr) != 0) return -1;
    (void)pthread_attr_setstacksize(&attr, 256 * 1024);
    rc = pthread_create(&g_thr, &attr, app_api_main, NULL);
    pthread_attr_destroy(&attr);
    if (rc != 0) {
        start_trace("APP_API_NO_THREAD");
        return -1;
    }
    g_started = 1;
    return 0;
}

void app_api_stop(void) {
    int i;
    if (!g_started) return;
    /* The thread sees it within a slice and closes its listener. Waited for (a call in flight is
     * bounded by its deadlines) but not forever: a Sony call that hangs must not hold the stop. */
    __atomic_store_n(&g_stop, 1, __ATOMIC_RELEASE);
    for (i = 0; i < 30 && !__atomic_load_n(&g_done, __ATOMIC_ACQUIRE); i++) usleep(100 * 1000);
    if (__atomic_load_n(&g_done, __ATOMIC_ACQUIRE)) pthread_join(g_thr, NULL);
    else {
        start_trace("APP_API still busy at the stop; left to finish");
        pthread_detach(g_thr);
    }
    g_started = 0;
}
