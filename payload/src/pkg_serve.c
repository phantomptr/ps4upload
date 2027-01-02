/* See pkg_serve.h. One thread owns the listener, starts a thread for each connection (at most
 * CONNS), and ends them all before it goes. */
#include "pkg_serve.h"
#include "power_tick.h"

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
#include <sys/time.h>
#include <time.h>
#include <unistd.h>
#ifndef PKG_SERVE_HOST_TEST
#include <sys/param.h>
#include <sys/sysctl.h>
#endif

#include "config.h"

#define LOG(...) (fprintf(stderr, "[parts] " __VA_ARGS__), fputc('\n', stderr))
#define CONNS 4
#define CHUNK (256u * 1024u)
#define REQ_MAX 4096
#define IO_TIMEOUT_S 30
#define TICK_MS 250
#define READ_TRIES 4      /* a drive that fails a read is asked again, a second later each time */
#define RESUMED_MS 30000  /* the clocks this far apart: the PS4 was in rest mode */
#define AFTER_REST_MS 60000 /* the installer is not asked about its tasks right after that */
#define START_WAIT_S 10   /* for a server that is just ending */
#ifdef PKG_SERVE_HOST_TEST
unsigned pkg_serve_test_idle_ms = 5 * 60 * 1000, pkg_serve_test_ask_ms = 10000;
#define IDLE_MS pkg_serve_test_idle_ms
#define ASK_MS pkg_serve_test_ask_ms
#else
#define IDLE_MS (5u * 60u * 1000u)
#define ASK_MS 10000u
#endif

typedef struct {
    uint32_t id; /* 0: free */
    int task;    /* -1: the installer has not taken it yet */
    int broken;  /* a part changed: nothing more is sent */
    pkg_parts_t *set;
    uint64_t last_ms;
    uint64_t moved_ms; /* a piece of it was sent, or asked for */
} session_t;

/* The whole files given to the installer last. */
#define WHOLE_MAX 16
#define WHOLE_UNKNOWN_MS (60u * 60u * 1000u) /* a task the PS4 does not know any more is over by then */
typedef struct {
    char path[PKG_PARTS_PATH_MAX];
    int task; /* -1: free */
    uint64_t at_ms;
} whole_t;

typedef struct {
    int used; /* the server's thread only */
    pthread_t thr;
    int fd;           /* under g_mu; -1 once the connection closed it */
    uint32_t session; /* under g_mu: what it sends, 0 nothing */
    int done;         /* under g_mu */
} conn_t;

static pthread_mutex_t g_mu = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t g_cv = PTHREAD_COND_INITIALIZER; /* the thread went */
static session_t g_s[PKG_SERVE_MAX];
static conn_t g_c[CONNS];
static whole_t *g_w; /* WHOLE_MAX of them, from the first one on */
static int g_up;      /* the thread is there */
static int g_closing; /* it saw no session left and is ending */
static int g_port;
static int (*g_state)(int task);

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

/* A number no page in the PS4's browser can guess. */
static uint32_t random_id(void) {
    uint32_t v = 0;
#ifndef PKG_SERVE_HOST_TEST
    int mib[2] = { CTL_KERN, 37 /* KERN_ARND */ };
    size_t n = sizeof v;
    if (sysctl(mib, 2, &v, &n, NULL, 0) != 0) v = 0;
#else
    int fd = open("/dev/urandom", O_RDONLY);
    if (fd >= 0) {
        if (read(fd, &v, sizeof v) != (ssize_t)sizeof v) v = 0;
        close(fd);
    }
#endif
    return v ? v : (uint32_t)mono_ms() ^ 0x5a5a5a5au;
}

/* ---- sessions (g_mu held) ---- */

static session_t *find_locked(uint32_t id) {
    int i;
    for (i = 0; id && i < PKG_SERVE_MAX; i++)
        if (g_s[i].id == id) return &g_s[i];
    return NULL;
}

static void end_locked(session_t *s, const char *why) {
    int i;
    LOG("%08x: %s", (unsigned)s->id, why);
    /* What is being sent of it stops now, not when the installer has taken it. */
    for (i = 0; i < CONNS; i++)
        if (g_c[i].session == s->id && g_c[i].fd >= 0) shutdown(g_c[i].fd, SHUT_RDWR);
    pkg_parts_free(s->set);
    memset(s, 0, sizeof *s);
}

static int open_locked(void) {
    int i, n = 0;
    for (i = 0; i < PKG_SERVE_MAX; i++) n += g_s[i].id != 0;
    return n;
}

/* ---- one connection ---- */

static int send_all(int fd, const void *p, size_t n) {
    const char *c = p;
    while (n) {
        ssize_t k = send(fd, c, n, MSG_NOSIGNAL);
        if (k < 0 && errno == EINTR) continue;
        if (k <= 0) return -1;
        c += k;
        n -= (size_t)k;
    }
    return 0;
}

static int send_head(int fd, const char *status, const char *extra, uint64_t len, int keep) {
    char h[512];
    int k = snprintf(h, sizeof h,
                     "HTTP/1.1 %s\r\nContent-Type: application/octet-stream\r\nAccept-Ranges: bytes\r\n"
                     "Last-Modified: Wed, 01 Jan 2025 00:00:00 GMT\r\nContent-Length: %llu\r\n%sConnection: %s\r\n\r\n",
                     status, (unsigned long long)len, extra, keep ? "keep-alive" : "close");
    return k > 0 && (size_t)k < sizeof h ? send_all(fd, h, (size_t)k) : -1;
}

/* A header's value in a request (case-insensitive name): 1, or 0. */
static int header_val(const char *req, const char *name, char *val, size_t cap) {
    size_t nl = strlen(name);
    const char *p = strstr(req, "\r\n");
    while (p && p[2] && p[2] != '\r') {
        const char *line = p + 2, *end = strstr(line, "\r\n");
        if (!end) return 0;
        if ((size_t)(end - line) > nl && strncasecmp(line, name, nl) == 0 && line[nl] == ':') {
            const char *v = line + nl + 1;
            size_t n;
            while (*v == ' ' || *v == '\t') v++;
            n = (size_t)(end - v);
            if (n >= cap) n = cap - 1;
            memcpy(val, v, n);
            val[n] = '\0';
            return 1;
        }
        p = end;
    }
    return 0;
}

/* Digits only, no overflow: 1. */
static int number(const char *s, const char *end, uint64_t *out) {
    uint64_t v = 0;
    if (s == end) return 0;
    for (; s < end; s++) {
        if (*s < '0' || *s > '9' || v > (UINT64_MAX - 9) / 10) return 0;
        v = v * 10 + (uint64_t)(*s - '0');
    }
    *out = v;
    return 1;
}

/* "bytes=a-b", "bytes=a-", "bytes=-n" of `size` (> 0): 1 with *a..*b, 0 (not one range: the whole
 * file is a valid answer), -1 (nothing of the file). */
static int range_of(const char *v, uint64_t size, uint64_t *a, uint64_t *b) {
    const char *dash, *end;
    uint64_t x, y;
    if (strncasecmp(v, "bytes=", 6) != 0) return 0;
    v += 6;
    end = v + strlen(v);
    while (end > v && (end[-1] == ' ' || end[-1] == '\t')) end--;
    dash = memchr(v, '-', (size_t)(end - v));
    if (!dash || memchr(v, ',', (size_t)(end - v))) return 0;
    if (dash == v) {
        if (!number(dash + 1, end, &y)) return 0;
        if (!y) return -1;
        *a = y >= size ? 0 : size - y;
        *b = size - 1;
        return 1;
    }
    if (!number(v, dash, &x)) return 0;
    if (dash + 1 == end) y = size - 1;
    else if (!number(dash + 1, end, &y) || y < x) return 0;
    if (x >= size) return -1;
    *a = x;
    *b = y >= size ? size - 1 : y;
    return 1;
}

/* The session still sends, and was read just now. */
static int goes_on(uint32_t id) {
    session_t *s;
    int ok;
    pthread_mutex_lock(&g_mu);
    s = find_locked(id);
    ok = s && !s->broken;
    if (ok) s->last_ms = s->moved_ms = mono_ms();
    pthread_mutex_unlock(&g_mu);
    return ok;
}

/* [a, b] of the set: 0 when all of it went. */
static int send_range(int fd, uint32_t id, pkg_parts_t *set, uint64_t a, uint64_t b, uint8_t *buf) {
    int tries = 0;
    while (a <= b) {
        size_t want = b - a + 1 > CHUNK ? CHUNK : (size_t)(b - a + 1);
        long long got;
        if (!goes_on(id)) return -1;
        got = pkg_parts_pread(set, buf, want, a);
        if (got == PKG_PARTS_IO && ++tries < READ_TRIES) {
            sleep((unsigned)tries);
            continue;
        }
        if (got <= 0) {
            session_t *s;
            LOG("%08x: the parts could not be read at %llu (%s)", (unsigned)id, (unsigned long long)a,
                got == PKG_PARTS_CHANGED ? "one changed or is gone" : "read error");
            pthread_mutex_lock(&g_mu);
            if ((s = find_locked(id)) != NULL && got != PKG_PARTS_IO) s->broken = 1;
            pthread_mutex_unlock(&g_mu);
            return -1;
        }
        tries = 0;
        if (send_all(fd, buf, (size_t)got) != 0) return -1;
        a += (uint64_t)got;
    }
    return 0;
}

/* "/<8 hex>/...": the session, or 0. */
static uint32_t target_session(const char *t) {
    uint32_t v = 0;
    int i;
    if (t[0] != '/') return 0;
    for (i = 1; i <= 8; i++) {
        char c = t[i];
        int d = c >= '0' && c <= '9' ? c - '0' : c >= 'a' && c <= 'f' ? c - 'a' + 10 : -1;
        if (d < 0) return 0;
        v = v << 4 | (uint32_t)d;
    }
    return t[9] == '/' ? v : 0;
}

/* One request: 1 when the connection may carry another. */
static int serve_one(conn_t *c, int fd, const char *req, uint8_t *buf) {
    char method[8], target[300], ver[16], v[128], extra[96];
    pkg_parts_t *set = NULL;
    session_t *s;
    uint64_t a = 0, b = 0, size = 0;
    uint32_t id;
    int head, keep, rr = 0, rc;
    if (sscanf(req, "%7s %299s %15s", method, target, ver) != 3) {
        (void)send_head(fd, "400 Bad Request", "", 0, 0);
        return 0;
    }
    keep = strcmp(ver, "HTTP/1.1") == 0;
    if (header_val(req, "Connection", v, sizeof v) && strcasecmp(v, "close") == 0) keep = 0;
    head = strcmp(method, "HEAD") == 0;
    if (!head && strcmp(method, "GET") != 0) {
        (void)send_head(fd, "405 Method Not Allowed", "Allow: GET, HEAD\r\n", 0, 0);
        return 0;
    }
    id = target_session(target);
    pthread_mutex_lock(&g_mu);
    s = find_locked(id);
    if (s && !s->broken && (set = pkg_parts_dup(s->set)) != NULL) {
        s->last_ms = s->moved_ms = mono_ms();
        c->session = id;
    }
    pthread_mutex_unlock(&g_mu);
    if (!set) return send_head(fd, "404 Not Found", "", 0, keep) == 0 && keep;
    size = pkg_parts_total(set);
    if (header_val(req, "Range", v, sizeof v)) rr = range_of(v, size, &a, &b);
    if (rr < 0) {
        snprintf(extra, sizeof extra, "Content-Range: bytes */%llu\r\n", (unsigned long long)size);
        rc = send_head(fd, "416 Range Not Satisfiable", extra, 0, keep);
    } else if (rr == 0) {
        b = size - 1; /* never empty: pkg_serve_start refuses that */
        rc = send_head(fd, "200 OK", "", size, keep);
    } else {
        snprintf(extra, sizeof extra, "Content-Range: bytes %llu-%llu/%llu\r\n", (unsigned long long)a,
                 (unsigned long long)b, (unsigned long long)size);
        rc = send_head(fd, "206 Partial Content", extra, b - a + 1, keep);
    }
    if (rc == 0 && rr >= 0 && !head) rc = send_range(fd, id, set, a, b, buf);
    pkg_parts_free(set);
    pthread_mutex_lock(&g_mu);
    c->session = 0;
    pthread_mutex_unlock(&g_mu);
    return rc == 0 && keep;
}

static void *conn_main(void *arg) {
    conn_t *c = arg;
    int fd = c->fd, one = 1;
    struct timeval tv = { IO_TIMEOUT_S, 0 };
    uint8_t *buf = malloc(CHUNK);
    char *req = malloc(REQ_MAX + 1);
    size_t n = 0;
    (void)setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &tv, sizeof tv);
    (void)setsockopt(fd, SOL_SOCKET, SO_SNDTIMEO, &tv, sizeof tv);
    (void)setsockopt(fd, IPPROTO_TCP, TCP_NODELAY, &one, sizeof one);
    while (buf && req) {
        char *e, saved;
        size_t used;
        int keep;
        req[n] = '\0';
        while ((e = strstr(req, "\r\n\r\n")) == NULL && n < REQ_MAX) {
            ssize_t k = recv(fd, req + n, REQ_MAX - n, 0);
            if (k < 0 && errno == EINTR) continue;
            if (k <= 0) break;
            n += (size_t)k;
            req[n] = '\0';
        }
        if (!e) break;
        used = (size_t)(e + 4 - req);
        saved = req[used];
        req[used] = '\0';
        keep = serve_one(c, fd, req, buf);
        req[used] = saved;
        if (!keep) break;
        memmove(req, req + used, n - used);
        n -= used;
    }
    free(buf);
    free(req);
    pthread_mutex_lock(&g_mu);
    c->fd = -1; /* before it is closed: nobody shuts down a number that is another file by then */
    c->done = 1;
    pthread_mutex_unlock(&g_mu);
    close(fd);
    return NULL;
}

/* ---- the server's thread ---- */

/* The listener on 127.0.0.1, or -1. `port` 0 takes any (the host test). */
static int listen_on(int port) {
    struct sockaddr_in a;
    socklen_t al = sizeof a;
    int one = 1, e, fd = socket(AF_INET, SOCK_STREAM, 0);
    if (fd < 0) return -1;
    (void)setsockopt(fd, SOL_SOCKET, SO_REUSEADDR, &one, sizeof one);
    memset(&a, 0, sizeof a);
    a.sin_family = AF_INET;
    a.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    a.sin_port = htons((uint16_t)port);
    if (bind(fd, (struct sockaddr *)&a, sizeof a) != 0 || listen(fd, 8) != 0 ||
        getsockname(fd, (struct sockaddr *)&a, &al) != 0) {
        e = errno;
        close(fd);
        errno = e;
        return -1;
    }
    /* A connection that is gone again before it is accepted must not hold the thread. */
    (void)fcntl(fd, F_SETFL, fcntl(fd, F_GETFL, 0) | O_NONBLOCK);
    g_port = ntohs(a.sin_port);
    return fd;
}

static void reap(int all) {
    int i;
    for (i = 0; i < CONNS; i++) {
        int done;
        if (!g_c[i].used) continue;
        pthread_mutex_lock(&g_mu);
        done = g_c[i].done;
        if (all && g_c[i].fd >= 0) shutdown(g_c[i].fd, SHUT_RDWR);
        pthread_mutex_unlock(&g_mu);
        if (!done && !all) continue;
        pthread_join(g_c[i].thr, NULL);
        g_c[i].used = 0;
    }
}

static void take(int fd) {
    pthread_attr_t attr;
    int i, rc;
    for (i = 0; i < CONNS && g_c[i].used; i++) {
    }
    if (i == CONNS) { /* the installer asks again */
        close(fd);
        return;
    }
    (void)fcntl(fd, F_SETFL, fcntl(fd, F_GETFL, 0) & ~O_NONBLOCK);
    pthread_mutex_lock(&g_mu);
    g_c[i].fd = fd;
    g_c[i].session = 0;
    g_c[i].done = 0;
    pthread_mutex_unlock(&g_mu);
    pthread_attr_init(&attr);
    (void)pthread_attr_setstacksize(&attr, 128 * 1024);
    rc = pthread_create(&g_c[i].thr, &attr, conn_main, &g_c[i]);
    pthread_attr_destroy(&attr);
    if (rc != 0) {
        pthread_mutex_lock(&g_mu);
        g_c[i].fd = -1;
        pthread_mutex_unlock(&g_mu);
        close(fd);
        return;
    }
    g_c[i].used = 1;
}

/* Asks how each install stands, without g_mu: one that is over is served no longer. */
static void ask_tasks(void) {
    int tasks[PKG_SERVE_MAX], n = 0, i;
    uint32_t ids[PKG_SERVE_MAX];
    int (*state)(int);
    pthread_mutex_lock(&g_mu);
    state = g_state;
    for (i = 0; i < PKG_SERVE_MAX; i++) {
        if (!g_s[i].id || g_s[i].task < 0) continue;
        ids[n] = g_s[i].id;
        tasks[n++] = g_s[i].task;
    }
    pthread_mutex_unlock(&g_mu);
    for (i = 0; state && i < n; i++) {
        int st = state(tasks[i]);
        session_t *s;
        pthread_mutex_lock(&g_mu);
        s = find_locked(ids[i]);
        if (s && s->task == tasks[i]) {
            if (st == 0) end_locked(s, "the install is over");
            else if (st > 0) s->last_ms = mono_ms(); /* also while the PS4 has it paused or waiting */
        }
        pthread_mutex_unlock(&g_mu);
    }
}

static void *serve_main(void *arg) {
    int lfd = (int)(intptr_t)arg, i, over = 0, deaf = 0;
    uint64_t asked = mono_ms(), m0 = asked, quiet_until = 0;
    int64_t r0 = real_ms();
    while (!over) {
        struct pollfd pf = { lfd, POLLIN, 0 };
        uint64_t m;
        int64_t r;
        int k = lfd >= 0 ? poll(&pf, 1, TICK_MS) : (usleep(TICK_MS * 1000), 0);
        if (k > 0) {
            int c = accept(lfd, NULL, NULL);
            if (c >= 0) take(c);
            else if ((pf.revents & (POLLERR | POLLHUP | POLLNVAL)) ||
                     (errno != EAGAIN && errno != EWOULDBLOCK && errno != EINTR && errno != ECONNABORTED)) {
                /* No memory or descriptor passes; a listener that broke is bound again. */
                if (errno != EMFILE && errno != ENFILE && errno != ENOBUFS && errno != ENOMEM) {
                    close(lfd);
                    lfd = -1;
                }
                usleep(TICK_MS * 1000);
            }
        }
        reap(0);
        m = mono_ms();
        r = real_ms();
        if ((r - r0) - (int64_t)(m - m0) > RESUMED_MS && lfd >= 0) {
            LOG("back from rest mode: binding port %d again", g_port);
            close(lfd);
            lfd = -1;
            quiet_until = m + AFTER_REST_MS;
        }
        m0 = m;
        r0 = r;
        if (lfd < 0) {
            lfd = listen_on(g_port);
            if (lfd < 0 && !deaf) LOG("port %d could not be bound (errno %d): trying on", g_port, errno);
            if (lfd >= 0 && deaf) LOG("port %d is bound", g_port);
            deaf = lfd < 0;
        }
        if (m - asked >= ASK_MS && m >= quiet_until) {
            asked = m;
            ask_tasks();
        }
        pthread_mutex_lock(&g_mu);
        for (i = 0; i < PKG_SERVE_MAX; i++)
            if (g_s[i].id && m >= quiet_until && m > g_s[i].last_ms && m - g_s[i].last_ms >= IDLE_MS)
                end_locked(&g_s[i], "nobody asked for it any more");
        if (!open_locked()) over = g_closing = 1;
        pthread_mutex_unlock(&g_mu);
    }
    if (lfd >= 0) close(lfd);
    reap(1);
    LOG("server ended");
    pthread_mutex_lock(&g_mu);
    g_up = g_closing = 0;
    pthread_cond_broadcast(&g_cv);
    pthread_mutex_unlock(&g_mu);
    return NULL;
}

/* g_mu held. Until the thread has gone (`closing`: the one that is ending; another may start), at
 * most `ms`: 1 when it has. */
static int gone_locked(int ms, int closing) {
    struct timespec until;
    clock_gettime(CLOCK_REALTIME, &until);
    until.tv_sec += ms / 1000;
    until.tv_nsec += (long)(ms % 1000) * 1000000L;
    if (until.tv_nsec >= 1000000000L) {
        until.tv_sec++;
        until.tv_nsec -= 1000000000L;
    }
    while (closing ? g_closing : g_up)
        if (pthread_cond_timedwait(&g_cv, &g_mu, &until) != 0) break;
    return closing ? !g_closing : !g_up;
}

/* g_mu held: the server is there. */
static int up_locked(void) {
    pthread_attr_t attr;
    pthread_t t;
    int fd, rc;
    if (g_closing && !gone_locked(START_WAIT_S * 1000, 1)) return 0;
    if (g_up) return 1;
    fd = listen_on(PS4UPLOAD_PARTS_SERVE_PORT);
    if (fd < 0) {
        LOG("127.0.0.1:%d not bound (errno %d)", (int)PS4UPLOAD_PARTS_SERVE_PORT, errno);
        return 0;
    }
    pthread_attr_init(&attr);
    (void)pthread_attr_setstacksize(&attr, 128 * 1024);
    (void)pthread_attr_setdetachstate(&attr, PTHREAD_CREATE_DETACHED);
    rc = pthread_create(&t, &attr, serve_main, (void *)(intptr_t)fd);
    pthread_attr_destroy(&attr);
    if (rc != 0) {
        close(fd);
        return 0;
    }
    g_up = 1;
    return 1;
}

uint32_t pkg_serve_start(pkg_parts_t *set, const char *name, char *url, size_t ucap, const char **err) {
    session_t *s = NULL;
    uint32_t id = 0;
    int i, k;
    *err = "failed";
    if (!set || !pkg_parts_total(set) || strspn(name, "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-_") != strlen(name)) {
        pkg_parts_free(set);
        return 0;
    }
    pthread_mutex_lock(&g_mu);
    for (i = 0; i < PKG_SERVE_MAX && !s; i++)
        if (!g_s[i].id) s = &g_s[i];
    if (!s) *err = "busy";
    /* (A wait in up_locked lets go of the lock: the free place is looked for again after it.) */
    if (s && up_locked()) {
        for (s = NULL, i = 0; i < PKG_SERVE_MAX && !s; i++)
            if (!g_s[i].id) s = &g_s[i];
        do id = random_id();
        while (find_locked(id));
        k = snprintf(url, ucap, "http://127.0.0.1:%d/%08x/%s.pkg", g_port, (unsigned)id, name);
        if (s && k > 0 && (size_t)k < ucap) {
            s->id = id;
            s->task = -1;
            s->broken = 0;
            s->set = set;
            s->last_ms = s->moved_ms = mono_ms();
            LOG("%08x: %u parts, %llu bytes", (unsigned)id, pkg_parts_count(set), (unsigned long long)pkg_parts_total(set));
            set = NULL;
        }
    }
    pthread_mutex_unlock(&g_mu);
    if (!set) return id;
    pkg_parts_free(set);
    return 0;
}

void pkg_serve_task(uint32_t session, int task) {
    session_t *s;
    int i;
    pthread_mutex_lock(&g_mu);
    /* The PS4 hands numbers out again: an older session with this one is over. */
    for (i = 0; i < PKG_SERVE_MAX; i++)
        if (g_s[i].id && g_s[i].id != session && g_s[i].task == task) end_locked(&g_s[i], "its task ended");
    if ((s = find_locked(session)) != NULL) s->task = task;
    pthread_mutex_unlock(&g_mu);
}

void pkg_serve_whole(const char *path, int task) {
    whole_t *w = NULL;
    int i;
    if (task < 0 || strlen(path) >= sizeof w->path) return;
    pthread_mutex_lock(&g_mu);
    if (!g_w && (g_w = malloc(WHOLE_MAX * sizeof *g_w)) != NULL)
        for (i = 0; i < WHOLE_MAX; i++) g_w[i].task = -1;
    /* its number's older place (the PS4 hands them out again), a free one, or the oldest */
    for (i = 0; g_w && i < WHOLE_MAX; i++)
        if (g_w[i].task == task) g_w[i].task = -1;
    for (i = 0; g_w && i < WHOLE_MAX; i++)
        if (!w || (w->task >= 0 && (g_w[i].task < 0 || g_w[i].at_ms < w->at_ms))) w = &g_w[i];
    if (w) {
        snprintf(w->path, sizeof w->path, "%s", path);
        w->task = task;
        w->at_ms = mono_ms();
    }
    pthread_mutex_unlock(&g_mu);
}

/* "/user/data/x" and "/data/x" are the same file. */
static const char *plain(const char *p) { return strncmp(p, "/user/data/", 11) == 0 ? p + 5 : p; }

int pkg_serve_reads(const char *path) {
    char part[PKG_PARTS_PATH_MAX];
    int (*state)(int);
    int i, st, task = -1, hit = 0;
    unsigned k;
    uint64_t at = 0;
    path = plain(path);
    pthread_mutex_lock(&g_mu);
    for (i = 0; i < PKG_SERVE_MAX && !hit; i++)
        for (k = 0; g_s[i].id && k < pkg_parts_count(g_s[i].set) && !hit; k++)
            hit = pkg_parts_path(g_s[i].set, k, part, sizeof part) == 0 && !strcmp(plain(part), path);
    for (i = 0; g_w && i < WHOLE_MAX && !hit; i++)
        if (g_w[i].task >= 0 && !strcmp(plain(g_w[i].path), path) && g_w[i].at_ms >= at) {
            task = g_w[i].task;
            at = g_w[i].at_ms;
        }
    state = g_state;
    pthread_mutex_unlock(&g_mu);
    if (hit || task < 0) return hit;
    st = state ? state(task) : -1;
    if (st == 0) pkg_serve_task_over(task);
    return st > 0 || (st < 0 && mono_ms() - at < WHOLE_UNKNOWN_MS);
}

void pkg_serve_each(path_hold_use_fn use, void *ctx) {
    char part[PKG_PARTS_PATH_MAX];
    unsigned k;
    int i, n, st, task, got;
    int (*state)(int);
    for (i = 0; i < PKG_SERVE_MAX; i++) {
        for (k = 0, got = 1; got; k++) {
            pthread_mutex_lock(&g_mu);
            got = g_s[i].id && k < pkg_parts_count(g_s[i].set) && pkg_parts_path(g_s[i].set, k, part, sizeof part) == 0;
            pthread_mutex_unlock(&g_mu);
            if (got) use(ctx, part, HOLD_USE);
        }
    }
    for (n = 0; n < WHOLE_MAX; n++) {
        pthread_mutex_lock(&g_mu);
        task = g_w ? g_w[n].task : -1;
        if (task >= 0) snprintf(part, sizeof part, "%s", g_w[n].path);
        state = g_state;
        pthread_mutex_unlock(&g_mu);
        /* (one the PS4 does not know any more is not taken for a running one here) */
        st = task >= 0 && state ? state(task) : -1;
        if (st > 0) use(ctx, part, HOLD_USE);
        else if (st == 0) pkg_serve_task_over(task); /* not asked about again */
    }
}

void pkg_serve_task_over(int task) {
    int i;
    pthread_mutex_lock(&g_mu);
    for (i = 0; g_w && task >= 0 && i < WHOLE_MAX; i++)
        if (g_w[i].task == task) g_w[i].task = -1;
    for (i = 0; task >= 0 && i < PKG_SERVE_MAX; i++)
        if (g_s[i].id && g_s[i].task == task) end_locked(&g_s[i], "the install is over");
    pthread_mutex_unlock(&g_mu);
}

void pkg_serve_stop(uint32_t session) {
    session_t *s;
    pthread_mutex_lock(&g_mu);
    if ((s = find_locked(session)) != NULL) end_locked(s, "stopped");
    pthread_mutex_unlock(&g_mu);
}

int pkg_serve_open(void) {
    int n;
    pthread_mutex_lock(&g_mu);
    n = open_locked();
    pthread_mutex_unlock(&g_mu);
    return n;
}

int pkg_serve_moving(void) {
    int i, yes = 0;
    pthread_mutex_lock(&g_mu);
    for (i = 0; i < PKG_SERVE_MAX; i++) yes |= g_s[i].id && mono_ms() - g_s[i].moved_ms < TICK_STUCK_S * 1000u;
    pthread_mutex_unlock(&g_mu);
    return yes;
}

int pkg_serve_shutdown(int wait_ms) {
    int i, ok;
    pthread_mutex_lock(&g_mu);
    for (i = 0; i < PKG_SERVE_MAX; i++)
        if (g_s[i].id) end_locked(&g_s[i], "the helper stops");
    ok = gone_locked(wait_ms, 0);
    pthread_mutex_unlock(&g_mu);
    return ok;
}

void pkg_serve_set_state(int (*state)(int task)) {
    pthread_mutex_lock(&g_mu);
    g_state = state;
    pthread_mutex_unlock(&g_mu);
}

#ifdef PKG_SERVE_HOST_TEST
int pkg_serve_test_running(void) {
    int up;
    pthread_mutex_lock(&g_mu);
    up = g_up;
    pthread_mutex_unlock(&g_mu);
    return up;
}
#endif
