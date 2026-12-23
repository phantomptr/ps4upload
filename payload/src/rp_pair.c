/* See rp_pair.h. */
#include "rp_pair.h"

#include <arpa/inet.h>
#include <errno.h>
#include <fcntl.h>
#include <netinet/in.h>
#include <poll.h>
#include <pthread.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <time.h>
#include <unistd.h>

#include "apps.h"
#include "rp_pair_wire.h"

#define STEPS 8

typedef struct {
    int fd, pid;
    char buf[256]; /* what was read of the next line */
    size_t have;
    char calls[STEPS][12];
    unsigned rcs[STEPS];
    int done[STEPS], n;
} try_t;

static pthread_mutex_t g_mu = PTHREAD_MUTEX_INITIALIZER;
/* The try whose number waits to be used (fd -1: none). */
static try_t g_live = { .fd = -1 };

static long long now_ms(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (long long)ts.tv_sec * 1000 + ts.tv_nsec / 1000000;
}

static void logf_(const rp_pair_ops_t *ops, const char *fmt, ...) __attribute__((format(printf, 2, 3)));
static void logf_(const rp_pair_ops_t *ops, const char *fmt, ...) {
    char line[160];
    va_list ap;
    va_start(ap, fmt);
    vsnprintf(line, sizeof line, fmt, ap);
    va_end(ap);
    ops->log(line);
}

/* Whether the body says "key":true. */
static int is_true(const char *b, size_t n, const char *key) {
    char pat[40];
    size_t k = (size_t)snprintf(pat, sizeof pat, "\"%s\"", key), i;
    for (i = 0; i + k <= n; i++) {
        if (memcmp(b + i, pat, k) != 0) continue;
        i += k;
        while (i < n && (b[i] == ' ' || b[i] == ':')) i++;
        return i + 4 <= n && memcmp(b + i, "true", 4) == 0;
    }
    return 0;
}

/* The next line from the program, without its newline: 1; 0 none in time; -1 it is gone. */
static int next_line(try_t *t, char *line, size_t cap, int wait_ms) {
    long long until = now_ms() + wait_ms;
    for (;;) {
        char *nl = memchr(t->buf, '\n', t->have);
        struct pollfd p = { t->fd, POLLIN, 0 };
        long long left;
        ssize_t n;
        int r;
        if (nl) {
            size_t len = (size_t)(nl - t->buf);
            if (len >= cap) return -1;
            memcpy(line, t->buf, len);
            line[len] = 0;
            t->have -= len + 1;
            memmove(t->buf, nl + 1, t->have);
            return 1;
        }
        if (t->have >= sizeof t->buf) return -1;
        left = until - now_ms();
        if (left < 0) left = 0;
        r = poll(&p, 1, (int)left);
        if (r < 0 && errno == EINTR) continue;
        if (r <= 0) return 0;
        n = recv(t->fd, t->buf + t->have, sizeof t->buf - t->have, 0);
        if (n <= 0) return -1;
        t->have += (size_t)n;
    }
}

/* A "begin" or "rc" line, kept for the answer. */
static void note_step(try_t *t, const char *line) {
    char call[12];
    unsigned rc;
    if (sscanf(line, "begin %11s", call) == 1) {
        if (t->n >= STEPS) return;
        snprintf(t->calls[t->n], sizeof t->calls[0], "%.11s", call);
        t->done[t->n++] = 0;
    } else if (sscanf(line, "rc %11s %8x", call, &rc) == 2 && t->n > 0 && strcmp(call, t->calls[t->n - 1]) == 0) {
        t->rcs[t->n - 1] = rc;
        t->done[t->n - 1] = 1;
    }
}

static int put(char *out, size_t cap, size_t *at, const char *fmt, ...) __attribute__((format(printf, 4, 5)));
static int put(char *out, size_t cap, size_t *at, const char *fmt, ...) {
    va_list ap;
    int n;
    va_start(ap, fmt);
    n = vsnprintf(out + *at, cap - *at, fmt, ap);
    va_end(ap);
    if (n < 0 || (size_t)n >= cap - *at) return -1;
    *at += (size_t)n;
    return 0;
}

static int answer(char *out, size_t cap, size_t *out_len, const try_t *t, const char *err, const char *account,
                  const char *pin) {
    size_t at = 0;
    int i;
    if (err ? put(out, cap, &at, "{\"ok\":false,\"err\":\"%s\"", err)
            : put(out, cap, &at, "{\"ok\":true,\"account_id\":\"%s\"", account))
        return -1;
    if (pin && put(out, cap, &at, ",\"pin\":\"%s\"", pin)) return -1;
    if (put(out, cap, &at, ",\"steps\":[")) return -1;
    for (i = 0; t && i < t->n; i++) {
        if (t->done[i] ? put(out, cap, &at, "%s{\"call\":\"%s\",\"rc\":\"0x%08x\"}", i ? "," : "", t->calls[i], t->rcs[i])
                       : put(out, cap, &at, "%s{\"call\":\"%s\",\"rc\":null}", i ? "," : "", t->calls[i]))
            return -1;
    }
    if (put(out, cap, &at, "]}")) return -1;
    *out_len = at;
    return 0;
}

static void forget(try_t *t) {
    if (t->fd >= 0) close(t->fd);
    memset(t, 0, sizeof *t);
    t->fd = -1;
}

/* Reads the program to its end ("end <word>"). 0 it ended as it should, with the word; -1 it hung
 * or died, and was stopped: the file that says a try is under way stays. */
static int to_end(const rp_pair_ops_t *ops, try_t *t, char *word, size_t cap, const char **why) {
    char line[128];
    for (;;) {
        int r = next_line(t, line, sizeof line, ops->end_ms);
        if (r == 1 && strncmp(line, "end ", 4) == 0) {
            snprintf(word, cap, "%s", line + 4);
            (void)unlink(ops->marker);
            return 0;
        }
        if (r == 1) {
            note_step(t, line);
            continue;
        }
        *why = r == 0 ? "hung" : "stopped";
        logf_(ops, "PAIR the program %s (pid %d)", *why, t->pid);
        if (t->pid > 1) ops->kill(t->pid);
        return -1;
    }
}

/* Gives up (or, `done`, is through with) the number that waits, if there is one. */
static void settle(const rp_pair_ops_t *ops, int done) {
    char word[32];
    const char *why;
    const char *say = done ? "done\n" : "cancel\n";
    if (g_live.fd < 0) return;
    (void)send(g_live.fd, say, strlen(say), 0);
    (void)to_end(ops, &g_live, word, sizeof word, &why);
    forget(&g_live);
}

/* A listener on 127.0.0.1, a port of the system's choosing. */
static int listen_here(uint16_t *port) {
    struct sockaddr_in a;
    socklen_t len = sizeof a;
    int fd = socket(AF_INET, SOCK_STREAM, 0);
    if (fd < 0) return -1;
    memset(&a, 0, sizeof a);
#ifndef RP_PAIR_NO_SIN_LEN /* the host test on Linux */
    a.sin_len = sizeof a;
#endif
    a.sin_family = AF_INET;
    a.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    if (bind(fd, (struct sockaddr *)&a, sizeof a) != 0 || listen(fd, 2) != 0 ||
        getsockname(fd, (struct sockaddr *)&a, &len) != 0) {
        close(fd);
        return -1;
    }
    *port = ntohs(a.sin_port);
    return fd;
}

static int make_token(char out[RPP_TOKEN + 1]) {
    uint8_t raw[RPP_TOKEN / 2];
    size_t i;
    int fd = open("/dev/urandom", O_RDONLY);
    ssize_t n = fd < 0 ? -1 : read(fd, raw, sizeof raw);
    if (fd >= 0) close(fd);
    if (n != (ssize_t)sizeof raw) return -1;
    for (i = 0; i < sizeof raw; i++) snprintf(out + 2 * i, 3, "%02x", raw[i]);
    return 0;
}

/* Waits for the program to come back with the token. 0, or -1. */
static int accept_it(const rp_pair_ops_t *ops, int lfd, const char *token, try_t *t) {
    long long until = now_ms() + ops->start_ms;
    while (now_ms() < until) {
        struct pollfd p = { lfd, POLLIN, 0 };
        char line[128], want[RPP_TOKEN + 8];
        int pid = 0;
        if (poll(&p, 1, (int)(until - now_ms())) <= 0) continue;
        t->fd = accept(lfd, NULL, NULL);
        if (t->fd < 0) continue;
#ifdef SO_NOSIGPIPE
        {
            int one = 1;
            (void)setsockopt(t->fd, SOL_SOCKET, SO_NOSIGPIPE, &one, sizeof one);
        }
#endif
        snprintf(want, sizeof want, "hello %s ", token);
        if (next_line(t, line, sizeof line, 2000) == 1 && strncmp(line, want, strlen(want)) == 0) {
            pid = atoi(line + strlen(want));
            t->pid = pid > 1 && pid != (int)getpid() ? pid : 0;
            return 0;
        }
        forget(t); /* some other program looked at the port */
    }
    return -1;
}

int rp_pair_request(const rp_pair_ops_t *ops, const char *body, size_t len, char *out, size_t cap, size_t *out_len) {
    char stop_after[8] = "pin", account[32] = "", token[RPP_TOKEN + 1], line[128], word[32], pin[12] = "";
    const char *err = NULL, *why = NULL;
    uint16_t port = 0;
    try_t t;
    int lfd = -1, fd, rc;
    if (!is_true(body, len, "experimental")) return answer(out, cap, out_len, NULL, "experimental_off", NULL, NULL);
    if (apps_json_str(body, len, "stop_after", stop_after, sizeof stop_after) == 0 && strcmp(stop_after, "load") != 0 &&
        strcmp(stop_after, "init") != 0 && strcmp(stop_after, "clear") != 0 && strcmp(stop_after, "pin") != 0)
        return answer(out, cap, out_len, NULL, "bad_request", NULL, NULL);

    memset(&t, 0, sizeof t);
    t.fd = -1;
    pthread_mutex_lock(&g_mu);
    settle(ops, 0);
    if (access(ops->marker, F_OK) == 0 && !is_true(body, len, "again")) {
        err = "last_try_failed";
        goto out;
    }
    if (ops->account(account, sizeof account) != 0 || !account[0]) {
        err = "no_account";
        goto out;
    }
    if (make_token(token) != 0 || (lfd = listen_here(&port)) < 0) {
        err = "did_not_start";
        goto out;
    }
    /* On the disk before anything is sent: what is left behind by a try that took the PS4 down.
     * Without it no try is made. */
    fd = open(ops->marker, O_WRONLY | O_CREAT | O_TRUNC, 0644);
    if (fd < 0 || fsync(fd) != 0) {
        if (fd >= 0) close(fd);
        err = "did_not_start";
        goto out;
    }
    close(fd);
    logf_(ops, "PAIR sending the program to the loader (to %s)", stop_after);
    if (ops->launch(port, token, stop_after) != 0) {
        (void)unlink(ops->marker); /* nothing ran */
        err = "no_loader";
        goto out;
    }
    if (accept_it(ops, lfd, token, &t) != 0) {
        err = "did_not_start";
        goto out;
    }
    logf_(ops, "PAIR the program runs as pid %d", t.pid);
    for (;;) {
        rc = next_line(&t, line, sizeof line, ops->call_ms);
        if (rc != 1) {
            err = rc == 0 ? "hung" : "stopped";
            logf_(ops, "PAIR the program %s in %s", err, t.n ? t.calls[t.n - 1] : "its start");
            if (t.pid > 1) ops->kill(t.pid);
            break;
        }
        if (strcmp(line, "shared") == 0) {
            (void)unlink(ops->marker);
            err = "shared_process";
            break;
        }
        if (strncmp(line, "end ", 4) == 0) {
            (void)unlink(ops->marker);
            snprintf(word, sizeof word, "%.31s", line + 4);
            if (strcmp(word, "ok") != 0) err = word;
            break;
        }
        if (strncmp(line, "pin ", 4) == 0) {
            if (strlen(line + 4) == 8 && strspn(line + 4, "0123456789") == 8) {
                snprintf(pin, sizeof pin, "%.8s", line + 4);
                break;
            }
            (void)send(t.fd, "cancel\n", 7, 0);
            if (to_end(ops, &t, word, sizeof word, &why) != 0) err = why;
            else err = "bad_pin";
            break;
        }
        note_step(&t, line);
    }
out:
    if (lfd >= 0) close(lfd);
    /* Only a word this knows goes into the answer. */
    if (err == word && strcmp(word, "load_failed") != 0 && strcmp(word, "not_there") != 0 &&
        strcmp(word, "init_failed") != 0 && strcmp(word, "pin_failed") != 0 && strcmp(word, "bad_pin") != 0)
        err = "stopped";
    rc = answer(out, cap, out_len, &t, err, account, pin[0] ? pin : NULL);
    if (pin[0] && !err && rc == 0) g_live = t; /* it waits for "done" or "cancel" */
    else forget(&t);
    pthread_mutex_unlock(&g_mu);
    return rc;
}

int rp_pair_cancel(const rp_pair_ops_t *ops, const char *body, size_t len, char *out, size_t cap, size_t *out_len) {
    int n;
    pthread_mutex_lock(&g_mu);
    settle(ops, is_true(body, len, "done"));
    pthread_mutex_unlock(&g_mu);
    n = snprintf(out, cap, "{\"ok\":true}");
    if (n < 0 || (size_t)n >= cap) return -1;
    *out_len = (size_t)n;
    return 0;
}

#ifndef RP_PAIR_HOST_TEST
/* ── The console ─────────────────────────────────────────────────────────────────────────────── */
#include <signal.h>
#include <sys/time.h>

#include "config.h"
#include "rp_account.h"
#include "start_trace.h"

#define LOADER_PORT 9021

/* The program (rp_pair_elf.S). */
extern const uint8_t rp_pair_elf[], rp_pair_elf_end[];

static int c_account(char *out, size_t cap) {
    uint8_t buf[2048];
    size_t n = 0;
    if (rp_readiness(buf, sizeof buf, &n) != 0) return -1;
    return apps_json_str((const char *)buf, n, "account_id", out, cap);
}

static void c_log(const char *line) { start_trace(line); }

static void c_kill(int pid) {
    start_tracef("PAIR ending pid %d", pid);
    (void)kill((pid_t)pid, SIGKILL);
}

/* All of it to the loader on this PS4, as any sender does; the loader runs it at the end. */
static int send_to_loader(const uint8_t *b, size_t n) {
    struct sockaddr_in a;
    struct timeval to = { 5, 0 };
    char sink[64];
    int fd = socket(AF_INET, SOCK_STREAM, 0);
    if (fd < 0) return -1;
    memset(&a, 0, sizeof a);
    a.sin_len = sizeof a;
    a.sin_family = AF_INET;
    a.sin_port = htons(LOADER_PORT);
    a.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    (void)setsockopt(fd, SOL_SOCKET, SO_SNDTIMEO, &to, sizeof to);
    to.tv_sec = 1;
    (void)setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &to, sizeof to);
    if (connect(fd, (struct sockaddr *)&a, sizeof a) != 0) {
        close(fd);
        return -1;
    }
    while (n) {
        ssize_t w = send(fd, b, n, 0);
        if (w < 0 && errno == EINTR) continue;
        if (w <= 0) {
            /* A reset and not a close: the end of the stream is the loader's word to run it, and
             * half a program must never run. */
            struct linger lg = { 1, 0 };
            (void)setsockopt(fd, SOL_SOCKET, SO_LINGER, &lg, sizeof lg);
            close(fd);
            return -1;
        }
        b += w;
        n -= (size_t)w;
    }
    (void)shutdown(fd, SHUT_WR);
    (void)recv(fd, sink, sizeof sink, 0); /* at most a second, for the loader's side */
    close(fd);
    return 0;
}

static int c_launch(uint16_t port, const char *token, const char *stop_after) {
    size_t n = (size_t)(rp_pair_elf_end - rp_pair_elf), i;
    uint8_t *img = malloc(n);
    rpp_slot_t slot;
    int rc = -1, found = 0;
    if (!img) return -1;
    memcpy(img, rp_pair_elf, n);
    for (i = 0; i + sizeof slot <= n; i++) {
        if (memcmp(img + i, RPP_MAGIC, sizeof RPP_MAGIC) != 0) continue;
        found++;
        memset(&slot, 0, sizeof slot);
        memcpy(slot.magic, RPP_MAGIC, sizeof RPP_MAGIC);
        slot.port = port;
        slot.helper_pid = (uint32_t)getpid();
        memcpy(slot.token, token, RPP_TOKEN);
        snprintf(slot.stop_after, sizeof slot.stop_after, "%s", stop_after);
        memcpy(img + i, &slot, sizeof slot);
        i += sizeof slot;
    }
    if (found == 1) rc = send_to_loader(img, n);
    else start_tracef("PAIR the program's slot was found %d times: not sent", found);
    free(img);
    return rc;
}

/* Named for this program: the one before it hung on every PS4, which says nothing of this one. */
#define TRY_FILE PS4UPLOAD_ROOT "/rp-pair-try-2"

int rp_pair_offered(void) {
    /* While one runs its file is there too: not a failed one. */
    int busy = pthread_mutex_trylock(&g_mu) != 0, ok;
    ok = busy || g_live.fd >= 0 || access(TRY_FILE, F_OK) != 0;
    if (!busy) pthread_mutex_unlock(&g_mu);
    return ok;
}

static const rp_pair_ops_t OPS = { c_account, c_launch, c_kill, c_log, TRY_FILE,
                                   8000, (RPP_CALL_S + 3) * 1000, (RPP_CALL_S + 3) * 1000 };

int rp_request_rpc(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len) {
    return rp_pair_request(&OPS, body, len, (char *)out, cap, out_len);
}

int rp_cancel_rpc(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len) {
    return rp_pair_cancel(&OPS, body, len, (char *)out, cap, out_len);
}
#endif
