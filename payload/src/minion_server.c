/* Minion on the PS4: the pages' listener (minion_server.h), after the helper's app API listener
 * (app_api_server.c) and PS5Upload's console page server. */
#include "minion_server.h"
#include "log_files.h"
#include "wake.h"

#include <arpa/inet.h>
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
#include "console_hw.h"
#include "minion_conf.h"
#include "minion_http.h"
#include "minion_page.h"
#include "start_trace.h"

#define CONN_MS 15000u     /* accept to the end of the request */
#define SEND_MS 20000u     /* the answer, from its start (pushed back by minion_extend_deadline) */
#define SLICE_MS 200
#define WATCH_MS 5000u
#define BIND_RETRY_MS 2000
#define BROKEN_MS 5000u
#define PENDING_MAX 48
#define PER_ADDR_MAX 12
#define OWN_MAX 8

typedef struct {
    int fd;
    uint32_t peer;
    uint64_t at;
} conn_t;

typedef struct {
    pthread_t thr;
    int running; /* __atomic: inside its loop */
    int fd;      /* the connection it serves, -1 none */
    uint32_t peer;
    uint64_t deadline;
} worker_t;

static pthread_mutex_t g_mu = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t g_cv = PTHREAD_COND_INITIALIZER;
static pthread_mutex_t g_life = PTHREAD_MUTEX_INITIALIZER; /* start / stop / apply, one at a time */
static conn_t g_pending[PENDING_MAX];
static int g_npending;
static worker_t g_workers[MINION_WORKERS];
static unsigned g_gen; /* under g_mu: which start the workers are of */
static pthread_t g_accept;
static int g_started;
static int g_stop;  /* __atomic */
static int g_bound; /* __atomic */
static int g_accept_done; /* __atomic */
static char g_own[OWN_MAX][16];
static int g_nown;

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

int minion_server_stopping(void) { return __atomic_load_n(&g_stop, __ATOMIC_ACQUIRE); }
int minion_server_running(void) { return __atomic_load_n(&g_bound, __ATOMIC_ACQUIRE); }

/* ---- this PS4's addresses ---- */

static void refresh_own(void) {
    uint8_t *buf = malloc(8192);
    size_t n = 0;
    char found[OWN_MAX][16];
    int nf = 0;
    if (!buf) return;
    if (net_interfaces_rpc(buf, 8191, &n) == 0 && n < 8192) {
        const char *p = (const char *)buf, *e;
        buf[n] = 0;
        while (nf < OWN_MAX && (p = strstr(p, "\"ipv4\":\"")) != NULL) {
            p += 8;
            e = strchr(p, '"');
            if (!e) break;
            if (e > p && (size_t)(e - p) < 16 && strncmp(p, "127.", 4) != 0 && strncmp(p, "0.", 2) != 0) {
                memcpy(found[nf], p, (size_t)(e - p));
                found[nf][e - p] = 0;
                nf++;
            }
            p = e;
        }
    }
    free(buf);
    /* A private address first: the one to show. */
    {
        int i, j;
        for (i = 0; i < nf; i++) {
            int priv = !strncmp(found[i], "192.168.", 8) || !strncmp(found[i], "10.", 3) || !strncmp(found[i], "172.", 4);
            if (priv && i > 0) {
                char t[16];
                memcpy(t, found[i], 16);
                for (j = i; j > 0; j--) memcpy(found[j], found[j - 1], 16);
                memcpy(found[0], t, 16);
            }
        }
    }
    pthread_mutex_lock(&g_mu);
    memcpy(g_own, found, sizeof found);
    g_nown = nf;
    pthread_mutex_unlock(&g_mu);
}

int minion_own_addrs(char out[][16], int max) {
    int i, n;
    pthread_mutex_lock(&g_mu);
    if (!g_nown && !g_started) {
        pthread_mutex_unlock(&g_mu);
        refresh_own();
        pthread_mutex_lock(&g_mu);
    }
    n = g_nown < max ? g_nown : max;
    for (i = 0; i < n; i++) memcpy(out[i], g_own[i], 16);
    pthread_mutex_unlock(&g_mu);
    return n;
}

void minion_log_refused(const char *path, const char *why) {
    static log_gate_t gate;
    int missed;
    if (!log_gate(&gate, 10, &missed)) return;
    if (missed) fprintf(stderr, "[minion] refused %d more request(s) in the minutes before\n", missed);
    fprintf(stderr, "[minion] refused %.120s: %s\n", path, why);
}

void minion_log_failed(const char *path, const char *text) {
    static log_gate_t gate;
    char line[240];
    size_t i;
    int missed;
    if (!log_gate(&gate, 20, &missed)) return;
    snprintf(line, sizeof line, "%s", text);
    for (i = 0; line[i]; i++)
        if ((unsigned char)line[i] < 0x20) line[i] = ' ';
    if (missed) fprintf(stderr, "[minion] %d more page(s) said that something failed\n", missed);
    fprintf(stderr, "[minion] %.120s: %s\n", path, line);
}

static int peer_is_own(uint32_t peer) {
    int i, ok = 0;
    char a[16];
    struct in_addr in;
    if ((peer >> 24) == 127) return 1;
    in.s_addr = htonl(peer);
    if (!inet_ntop(AF_INET, &in, a, sizeof a)) return 0;
    pthread_mutex_lock(&g_mu);
    for (i = 0; i < g_nown && !ok; i++) ok = !strcmp(g_own[i], a);
    pthread_mutex_unlock(&g_mu);
    return ok;
}

/* ---- sending ---- */

static worker_t *my_worker(void) {
    int i;
    pthread_t me = pthread_self();
    for (i = 0; i < MINION_WORKERS; i++)
        if (pthread_equal(g_workers[i].thr, me)) return &g_workers[i];
    return NULL;
}

void minion_extend_deadline(unsigned ms) {
    worker_t *w = my_worker();
    if (w) w->deadline = mono_ms() + ms;
}

int minion_send_all(int fd, const void *buf, size_t n) {
    const char *p = buf;
    worker_t *w = my_worker();
    uint64_t deadline = w ? w->deadline : mono_ms() + SEND_MS;
    while (n > 0 && !minion_server_stopping()) {
        struct pollfd pf;
        uint64_t now = mono_ms();
        ssize_t k;
        if (now >= deadline) return 0;
        pf.fd = fd;
        pf.events = POLLOUT;
        pf.revents = 0;
        if (poll(&pf, 1, (int)(deadline - now > SLICE_MS ? SLICE_MS : deadline - now)) < 0 && errno != EINTR) return 0;
        if (!(pf.revents & POLLOUT)) {
            if (pf.revents & (POLLERR | POLLHUP | POLLNVAL)) return 0;
            continue;
        }
        k = send(fd, p, n, MSG_NOSIGNAL); /* (another payload may share this process) */
        if (k < 0) {
            if (errno == EINTR || errno == EAGAIN || errno == EWOULDBLOCK) continue;
            return 0;
        }
        p += k;
        n -= (size_t)k;
    }
    return n == 0;
}

static void plain(int fd, int status, const char *text) {
    char head[256];
    int k = snprintf(head, sizeof head,
                     "HTTP/1.1 %d %s\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: %u\r\n"
                     "Connection: close\r\nCache-Control: no-store\r\nX-Frame-Options: DENY\r\n\r\n",
                     status, status == 403 ? "Forbidden" : status == 413 ? "Payload Too Large" : status == 503 ? "Service Unavailable" : "Bad Request",
                     (unsigned)strlen(text));
    if (k > 0 && (size_t)k < sizeof head && minion_send_all(fd, head, (size_t)k)) (void)minion_send_all(fd, text, strlen(text));
}

/* ---- one connection ---- */

static void serve(worker_t *w, int fd, uint32_t peer, uint64_t accepted) {
    char *buf = malloc(MH_HEAD_MAX + MH_BODY_MAX + 1);
    size_t got = 0, need = 0;
    mh_req_t *req = malloc(sizeof *req);
    int fl, ready = 0;
    uint64_t deadline = accepted + CONN_MS;
    if (!buf || !req) {
        free(buf);
        free(req);
        return;
    }
    w->deadline = deadline;
    fl = fcntl(fd, F_GETFL, 0);
    if (fl >= 0) (void)fcntl(fd, F_SETFL, fl | O_NONBLOCK);
    while (!ready && !minion_server_stopping()) {
        struct pollfd pf;
        uint64_t now = mono_ms();
        ssize_t r;
        size_t room;
        if (now >= deadline) goto out; /* silent or slow: closed unanswered */
        pf.fd = fd;
        pf.events = POLLIN;
        pf.revents = 0;
        if (poll(&pf, 1, (int)(deadline - now < SLICE_MS ? deadline - now : SLICE_MS)) <= 0) continue;
        room = MH_HEAD_MAX + MH_BODY_MAX - got;
        if (need) room = need - got;
        if (!room) break;
        r = recv(fd, buf + got, room, 0);
        if (r == 0) goto out;
        if (r < 0) {
            if (errno == EINTR || errno == EAGAIN || errno == EWOULDBLOCK) continue;
            goto out;
        }
        got += (size_t)r;
        if (!need) {
            int pr = mh_parse(buf, got, req);
            if (pr == MH_MORE) continue;
            if (pr == MH_TOO_BIG) {
                plain(fd, 413, "Too large");
                goto out;
            }
            if (pr != MH_OK) {
                plain(fd, 400, "Bad request");
                goto out;
            }
            need = req->header_len + (size_t)req->content_length;
        }
        if (got >= need) ready = 1;
    }
    if (!ready) goto out;
    req->peer = peer;
    buf[need] = 0;
    {
        char own[OWN_MAX][16];
        const char *ownp[OWN_MAX];
        int i, n = minion_own_addrs(own, OWN_MAX);
        for (i = 0; i < n; i++) ownp[i] = own[i];
        if (!mh_host_ok(req->host, PS4UPLOAD_MINION_PORT, ownp, (size_t)n)) {
            minion_log_refused(req->path, "the page's name (Host) is not this PS4's");
            plain(fd, 403, "PS4Upload Minion: open this page at this PS4's own address.");
            goto out;
        }
    }
    if (!mh_origin_ok(req->has_origin, req->origin, req->host)) {
        minion_log_refused(req->path, "a page on another site");
        plain(fd, 403, "A page on another site may not use PS4Upload Minion.");
        goto out;
    }
    /* Counted with the AVA1 workers' calls: the helper's stop waits for this page. */
    if (ava1_server_local_rpc_enter() != 0) {
        plain(fd, 503, "The helper is stopping.");
        goto out;
    }
    /* The answer to the press itself is already on its way (this is the next page). */
    if (wake_falling_asleep()) {
        ava1_server_local_rpc_leave();
        plain(fd, 503, "The PS4 is going into rest mode or turning off. This page works again when it is on.");
        goto out;
    }
    w->deadline = mono_ms() + SEND_MS;
    minion_route(req, buf + req->header_len, (size_t)req->content_length, fd);
    ava1_server_local_rpc_leave();
out:
    free(buf);
    free(req);
}

static void *worker_main(void *arg) {
    worker_t *w = arg;
    unsigned gen;
    pthread_mutex_lock(&g_mu);
    gen = g_gen;
    pthread_mutex_unlock(&g_mu);
    for (;;) {
        conn_t c;
        pthread_mutex_lock(&g_mu);
        while (!g_npending && !minion_server_stopping()) pthread_cond_wait(&g_cv, &g_mu);
        if (minion_server_stopping()) {
            pthread_mutex_unlock(&g_mu);
            break;
        }
        c = g_pending[0];
        memmove(g_pending, g_pending + 1, (size_t)(g_npending - 1) * sizeof g_pending[0]);
        g_npending--;
        w->fd = c.fd;
        w->peer = c.peer;
        pthread_mutex_unlock(&g_mu);
        if (mono_ms() < c.at + CONN_MS) serve(w, c.fd, c.peer, c.at);
        /* The answer is all sent: a short linger so the browser reads it before the close. */
        (void)shutdown(c.fd, SHUT_WR);
        close(c.fd);
        pthread_mutex_lock(&g_mu);
        if (gen != g_gen) {
            /* Too busy at a stop to be waited for, and Minion was started again since: its place is
             * another thread's now. */
            pthread_mutex_unlock(&g_mu);
            return NULL;
        }
        w->fd = -1;
        w->peer = 0;
        pthread_mutex_unlock(&g_mu);
    }
    __atomic_store_n(&w->running, 0, __ATOMIC_RELEASE);
    return NULL;
}

/* Connections one address holds now (waiting or served). Under g_mu. */
static int held_by(uint32_t peer) {
    int i, n = 0;
    for (i = 0; i < g_npending; i++) n += g_pending[i].peer == peer;
    for (i = 0; i < MINION_WORKERS; i++) n += g_workers[i].fd >= 0 && g_workers[i].peer == peer;
    return n;
}

static int listen_any(unsigned port) {
    struct sockaddr_in a;
    int fd = socket(AF_INET, SOCK_STREAM, 0), one = 1, fl;
    if (fd < 0) return -1;
    (void)fcntl(fd, F_SETFD, FD_CLOEXEC);
    (void)setsockopt(fd, SOL_SOCKET, SO_REUSEADDR, &one, sizeof one);
    memset(&a, 0, sizeof a);
    a.sin_family = AF_INET;
    a.sin_port = htons((uint16_t)port);
    a.sin_addr.s_addr = htonl(INADDR_ANY);
    if (bind(fd, (struct sockaddr *)&a, sizeof a) != 0 || listen(fd, 16) != 0) {
        int e = errno;
        close(fd);
        errno = e;
        return -1;
    }
    fl = fcntl(fd, F_GETFL, 0);
    if (fl >= 0) (void)fcntl(fd, F_SETFL, fl | O_NONBLOCK);
    return fd;
}

static void nap_ms(int ms) {
    while (ms > 0 && !minion_server_stopping()) {
        (void)poll(NULL, 0, ms < SLICE_MS ? ms : SLICE_MS);
        ms -= SLICE_MS;
    }
}

static int resumed(uint64_t mono_prev, uint64_t mono_now, int64_t real_prev, int64_t real_now) {
    int64_t dm = (int64_t)(mono_now - mono_prev), dr = real_now - real_prev;
    return dr - dm > 30000;
}

static void *accept_main(void *arg) {
    int lfd = -1, logged_fail = 0;
    uint64_t err_since = 0, watch_at = mono_ms(), mono_prev = mono_ms();
    int64_t real_prev = real_ms();
    (void)arg;
    refresh_own();
    while (!minion_server_stopping()) {
        struct pollfd pf;
        struct sockaddr_in sa;
        socklen_t sl = sizeof sa;
        uint32_t peer;
        minion_conf_t conf;
        int r;
        if (mono_ms() - watch_at >= WATCH_MS) {
            uint64_t m = mono_ms();
            int64_t t = real_ms();
            watch_at = m;
            refresh_own();
            if (resumed(mono_prev, m, real_prev, t) && lfd >= 0) {
                fprintf(stderr, "[minion] resumed (clock gap); binding port %d again\n", PS4UPLOAD_MINION_PORT);
                close(lfd);
                lfd = -1;
                __atomic_store_n(&g_bound, 0, __ATOMIC_RELEASE);
            }
            mono_prev = m;
            real_prev = t;
        }
        if (lfd < 0) {
            lfd = listen_any(PS4UPLOAD_MINION_PORT);
            if (lfd < 0) {
                if (!logged_fail++) start_tracef("MINION bind :%d failed errno=%d; retrying", PS4UPLOAD_MINION_PORT, errno);
                nap_ms(BIND_RETRY_MS);
                continue;
            }
            start_tracef("MINION_OPEN :%d", PS4UPLOAD_MINION_PORT);
            __atomic_store_n(&g_bound, 1, __ATOMIC_RELEASE);
            logged_fail = 0;
            err_since = 0;
        }
        pf.fd = lfd;
        pf.events = POLLIN;
        pf.revents = 0;
        r = poll(&pf, 1, SLICE_MS);
        if (r == 0) {
            err_since = 0;
            continue;
        }
        if (r < 0 || (pf.revents & (POLLERR | POLLHUP | POLLNVAL))) {
            if (r < 0 && errno == EINTR) continue;
            if (!err_since) err_since = mono_ms();
            else if (mono_ms() - err_since >= BROKEN_MS) {
                fprintf(stderr, "[minion] listener failing; binding again\n");
                close(lfd);
                lfd = -1;
                __atomic_store_n(&g_bound, 0, __ATOMIC_RELEASE);
                err_since = 0;
                continue;
            }
            nap_ms(50);
            continue;
        }
        r = accept(lfd, (struct sockaddr *)&sa, &sl);
        if (r < 0) {
            int e = errno;
            if (e != EAGAIN && e != EWOULDBLOCK && e != EINTR && e != ECONNABORTED && e != EMFILE && e != ENFILE &&
                e != ENOBUFS && e != ENOMEM) {
                if (!err_since) err_since = mono_ms();
                else if (mono_ms() - err_since >= BROKEN_MS) {
                    close(lfd);
                    lfd = -1;
                    __atomic_store_n(&g_bound, 0, __ATOMIC_RELEASE);
                    err_since = 0;
                    continue;
                }
            }
            nap_ms(50);
            continue;
        }
        err_since = 0;
        (void)fcntl(r, F_SETFD, FD_CLOEXEC);
        peer = sa.sin_family == AF_INET ? ntohl(sa.sin_addr.s_addr) : 0;
        /* Only this PS4, unless the owner let the network in. */
        minion_conf_get(&conf);
        if (!conf.enabled || (!conf.lan && !peer_is_own(peer))) {
            close(r);
            continue;
        }
        pthread_mutex_lock(&g_mu);
        if (g_npending >= PENDING_MAX || held_by(peer) >= PER_ADDR_MAX) {
            pthread_mutex_unlock(&g_mu);
            close(r);
            continue;
        }
        g_pending[g_npending].fd = r;
        g_pending[g_npending].peer = peer;
        g_pending[g_npending].at = mono_ms();
        g_npending++;
        pthread_cond_signal(&g_cv);
        pthread_mutex_unlock(&g_mu);
    }
    if (lfd >= 0) close(lfd);
    __atomic_store_n(&g_bound, 0, __ATOMIC_RELEASE);
    start_tracef("MINION_CLOSED :%d", PS4UPLOAD_MINION_PORT);
    __atomic_store_n(&g_accept_done, 1, __ATOMIC_RELEASE);
    return NULL;
}

static int start_locked(void) {
    pthread_attr_t attr;
    int i;
    if (g_started) return 0;
    __atomic_store_n(&g_stop, 0, __ATOMIC_RELEASE);
    __atomic_store_n(&g_accept_done, 0, __ATOMIC_RELEASE);
    pthread_mutex_lock(&g_mu);
    g_gen++;
    g_npending = 0;
    pthread_mutex_unlock(&g_mu);
    if (pthread_attr_init(&attr) != 0) return -1;
    (void)pthread_attr_setstacksize(&attr, 512 * 1024);
    for (i = 0; i < MINION_WORKERS; i++) {
        g_workers[i].fd = -1;
        g_workers[i].peer = 0;
        __atomic_store_n(&g_workers[i].running, 1, __ATOMIC_RELEASE);
        if (pthread_create(&g_workers[i].thr, &attr, worker_main, &g_workers[i]) != 0) {
            __atomic_store_n(&g_workers[i].running, 0, __ATOMIC_RELEASE);
            memset(&g_workers[i].thr, 0, sizeof g_workers[i].thr);
        }
    }
    if (pthread_create(&g_accept, &attr, accept_main, NULL) != 0) {
        pthread_attr_destroy(&attr);
        start_trace("MINION_NO_THREAD");
        __atomic_store_n(&g_stop, 1, __ATOMIC_RELEASE);
        pthread_cond_broadcast(&g_cv);
        for (i = 0; i < MINION_WORKERS; i++)
            if (__atomic_load_n(&g_workers[i].running, __ATOMIC_ACQUIRE) || g_workers[i].thr) pthread_detach(g_workers[i].thr);
        return -1;
    }
    pthread_attr_destroy(&attr);
    g_started = 1;
    return 0;
}

static void stop_locked(void) {
    int i, k;
    if (!g_started) return;
    __atomic_store_n(&g_stop, 1, __ATOMIC_RELEASE);
    pthread_mutex_lock(&g_mu);
    pthread_cond_broadcast(&g_cv);
    pthread_mutex_unlock(&g_mu);
    for (k = 0; k < 30 && !__atomic_load_n(&g_accept_done, __ATOMIC_ACQUIRE); k++) usleep(100 * 1000);
    if (__atomic_load_n(&g_accept_done, __ATOMIC_ACQUIRE)) pthread_join(g_accept, NULL);
    else pthread_detach(g_accept);
    for (i = 0; i < MINION_WORKERS; i++) {
        for (k = 0; k < 30 && __atomic_load_n(&g_workers[i].running, __ATOMIC_ACQUIRE); k++) usleep(100 * 1000);
        if (!__atomic_load_n(&g_workers[i].running, __ATOMIC_ACQUIRE)) pthread_join(g_workers[i].thr, NULL);
        else {
            start_tracef("MINION worker %d still busy at the stop; left to finish", i);
            pthread_detach(g_workers[i].thr);
        }
    }
    pthread_mutex_lock(&g_mu);
    for (i = 0; i < g_npending; i++) close(g_pending[i].fd);
    g_npending = 0;
    pthread_mutex_unlock(&g_mu);
    g_started = 0;
}

int minion_server_start(void) {
    minion_conf_t c;
    int rc = 0;
    minion_conf_get(&c);
    pthread_mutex_lock(&g_life);
    if (c.enabled) rc = start_locked();
    else start_trace("MINION off (the owner turned it off)");
    pthread_mutex_unlock(&g_life);
    return rc;
}

void minion_server_stop(void) {
    pthread_mutex_lock(&g_life);
    stop_locked();
    pthread_mutex_unlock(&g_life);
}

void minion_server_apply(void) {
    minion_conf_t c;
    minion_conf_get(&c);
    pthread_mutex_lock(&g_life);
    if (c.enabled && !g_started) (void)start_locked();
    else if (!c.enabled && g_started) stop_locked();
    pthread_mutex_unlock(&g_life);
}
