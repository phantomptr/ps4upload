/* The start/stop trace (start_trace.h). */
#include "start_trace.h"

#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <stdarg.h>
#include <stdatomic.h>
#include <stdio.h>
#include <string.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>

#include "config.h"

#define START_TRACE_OLD PS4UPLOAD_STARTUP_LOG ".old"
/* Used while /data/ps4upload cannot be created (the first lines of a broken start). */
#define START_TRACE_FALLBACK "/data/ps4upload_startup.log"

static atomic_int g_stopping;

void start_trace_stopping(void) { atomic_store(&g_stopping, 1); }

static int open_append(const char *path) {
    return open(path, O_WRONLY | O_APPEND | (atomic_load(&g_stopping) ? 0 : O_CREAT), 0644);
}

/* One line at a time: two that rolled the log at once would put a nearly empty file in the place of the
 * history. A writer that hangs on the drive holds the others up for a moment only: they write anyway. */
static pthread_mutex_t g_line_mu = PTHREAD_MUTEX_INITIALIZER;
static int line_lock(void) {
    int i;
    for (i = 0; i < 100; i++) {
        if (pthread_mutex_trylock(&g_line_mu) == 0) return 1;
        usleep(5000);
    }
    return 0;
}

static void put_line(const char *line, size_t len, int may_roll) {
    int fd = open_append(PS4UPLOAD_STARTUP_LOG);
    ssize_t w;
    if (fd < 0) {
        struct stat st;
        fd = open_append(START_TRACE_FALLBACK);
        if (fd < 0) return;
        if (may_roll && fstat(fd, &st) == 0 && st.st_size > (off_t)START_TRACE_MAX) (void)ftruncate(fd, 0);
    } else {
        struct stat st;
        if (may_roll && !atomic_load(&g_stopping) && fstat(fd, &st) == 0 && st.st_size > (off_t)START_TRACE_MAX) {
            close(fd);
            (void)rename(PS4UPLOAD_STARTUP_LOG, START_TRACE_OLD); /* same folder: never across a mount */
            fd = open_append(PS4UPLOAD_STARTUP_LOG);
            if (fd < 0) return;
        }
    }
    do {
        w = write(fd, line, len);
    } while (w < 0 && errno == EINTR);
    (void)fsync(fd);
    close(fd);
}

static int (*g_hold)(const char *line, size_t len); /* __atomic */
void start_trace_hold(int (*hold)(const char *line, size_t len)) { __atomic_store_n(&g_hold, hold, __ATOMIC_RELEASE); }

void start_trace_raw(const char *line, size_t len) {
    int locked = line_lock();
    put_line(line, len, locked);
    if (locked) pthread_mutex_unlock(&g_line_mu);
}

void start_trace(const char *stage) {
    char line[512];
    struct timespec ts;
    int n, i, saved = errno; /* callers log around system calls whose errno they still read */
    if (clock_gettime(CLOCK_REALTIME, &ts) != 0) {
        ts.tv_sec = time(NULL);
        ts.tv_nsec = 0;
    }
    n = snprintf(line, sizeof line, "%lld.%03ld pid=%d v%s %s\n", (long long)ts.tv_sec,
                 (long)(ts.tv_nsec / 1000000), (int)getpid(), PS4UPLOAD_VERSION, stage ? stage : "");
    if (n <= 0) goto out;
    if ((size_t)n >= sizeof line) {
        n = (int)sizeof line - 1;
        line[n - 1] = '\n';
    }
    /* No control character may split one stage into two lines. */
    for (i = 0; i < n - 1; i++) {
        unsigned char c = (unsigned char)line[i];
        if (c < 0x20 || c == 0x7f) line[i] = '?';
    }
    {
        int (*hold)(const char *, size_t) = __atomic_load_n(&g_hold, __ATOMIC_ACQUIRE);
        if (!hold || !hold(line, (size_t)n)) start_trace_raw(line, (size_t)n);
    }
out:
    errno = saved;
}

void start_tracef(const char *fmt, ...) {
    char stage[401];
    va_list ap;
    int saved = errno;
    va_start(ap, fmt);
    (void)vsnprintf(stage, sizeof stage, fmt, ap);
    va_end(ap);
    errno = saved;
    start_trace(stage);
}
