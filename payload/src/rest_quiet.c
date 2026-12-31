/* See rest_quiet.h. No Sony call: host-tested. */
#include "rest_quiet.h"

#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>

#include "start_trace.h"

static pthread_mutex_t g_mu = PTHREAD_MUTEX_INITIALIZER;
static int g_watched, g_on;
static int64_t g_until; /* monotonic seconds, 0 = until the rest is over or did not come */
static char g_lines[REST_QUIET_HOLD_BYTES];
static size_t g_len;
static unsigned g_lost;
/* stdout and stderr go into a pipe meanwhile: it never waits, and what does not fit is dropped. */
static int g_pipe_r = -1, g_out = -1, g_err = -1;

static void (*g_tell)(int on);

static int hold(const char *line, size_t len) {
    int held = 0;
    pthread_mutex_lock(&g_mu);
    if (g_on) {
        held = 1;
        if (len <= sizeof g_lines - g_len) {
            memcpy(g_lines + g_len, line, len);
            g_len += len;
        } else {
            g_lost++;
        }
    }
    pthread_mutex_unlock(&g_mu);
    return held;
}

static void close_fd(int *fd) {
    if (*fd >= 0) close(*fd);
    *fd = -1;
}

static void pipe_begin(void) {
    int p[2];
    if (pipe(p) != 0) return;
    g_out = dup(STDOUT_FILENO);
    g_err = dup(STDERR_FILENO);
    if (g_out < 0 || g_err < 0 || fcntl(p[0], F_SETFL, O_NONBLOCK) != 0 || fcntl(p[1], F_SETFL, O_NONBLOCK) != 0) {
        close_fd(&g_out);
        close_fd(&g_err);
        close(p[0]);
        close(p[1]);
        return;
    }
    g_pipe_r = p[0];
    (void)dup2(p[1], STDOUT_FILENO);
    (void)dup2(p[1], STDERR_FILENO);
    close(p[1]);
}

static void pipe_end(void) {
    char buf[1024];
    ssize_t n;
    if (g_pipe_r < 0) return;
    (void)dup2(g_out, STDOUT_FILENO);
    (void)dup2(g_err, STDERR_FILENO);
    close_fd(&g_out);
    close_fd(&g_err);
    while ((n = read(g_pipe_r, buf, sizeof buf)) > 0 || (n < 0 && errno == EINTR))
        if (n > 0 && write(STDERR_FILENO, buf, (size_t)n) < 0) break;
    close_fd(&g_pipe_r);
}

static void begin_locked(void) {
    if (g_on || !g_watched) return;
    g_on = 1;
    g_len = 0;
    g_lost = 0;
    pipe_begin();
    start_trace_hold(hold);
    if (g_tell) g_tell(1);
}

static void end(void) {
    static char out[REST_QUIET_HOLD_BYTES]; /* only one caller gets past g_on */
    size_t len;
    unsigned lost;
    pthread_mutex_lock(&g_mu);
    if (!g_on) {
        pthread_mutex_unlock(&g_mu);
        return;
    }
    start_trace_hold(NULL);
    len = g_len;
    lost = g_lost;
    memcpy(out, g_lines, len);
    if (len) start_trace_raw(out, len);
    pipe_end();
    if (g_tell) g_tell(0);
    g_on = 0;
    g_until = 0;
    pthread_mutex_unlock(&g_mu);
    if (lost) start_tracef("REST_QUIET %u line(s) did not fit and were left out", lost);
}

void rest_quiet_watched(int on) {
    pthread_mutex_lock(&g_mu);
    g_watched = on;
    pthread_mutex_unlock(&g_mu);
}

void rest_quiet_tell(void (*fn)(int on)) { g_tell = fn; }

void rest_quiet_begin(void) {
    pthread_mutex_lock(&g_mu);
    begin_locked();
    g_until = 0;
    pthread_mutex_unlock(&g_mu);
}

void rest_quiet_woke(int64_t mono_s) {
    pthread_mutex_lock(&g_mu);
    begin_locked();
    g_until = mono_s + REST_QUIET_AFTER_S;
    pthread_mutex_unlock(&g_mu);
}

void rest_quiet_tick(int64_t mono_s, int falling) {
    int over;
    pthread_mutex_lock(&g_mu);
    over = g_on && !falling && mono_s >= g_until;
    pthread_mutex_unlock(&g_mu);
    if (over) end();
}

void rest_quiet_end(void) { end(); }

int rest_quiet(void) {
    int on;
    pthread_mutex_lock(&g_mu);
    on = g_on;
    pthread_mutex_unlock(&g_mu);
    return on;
}
