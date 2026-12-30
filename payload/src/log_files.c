/* See log_files.h. */
#include "log_files.h"

#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>

int log_stderr_guard(const char *path, long long max) {
    struct stat st, cur;
    char old[256];
    int fd;
    if (fstat(STDERR_FILENO, &st) != 0 || !S_ISREG(st.st_mode) || (long long)st.st_size < max) return 0;
    /* Only the file itself: one the app took away, or another payload's, is left alone. */
    if (stat(path, &cur) != 0 || cur.st_ino != st.st_ino || cur.st_dev != st.st_dev) return 0;
    if ((size_t)snprintf(old, sizeof old, "%s.old", path) >= sizeof old || rename(path, old) != 0) return 0;
    fd = open(path, O_WRONLY | O_CREAT | O_APPEND, 0644);
    if (fd < 0) return 0; /* what follows still goes into the old one */
    (void)dup2(fd, STDOUT_FILENO);
    (void)dup2(fd, STDERR_FILENO);
    if (fd != STDOUT_FILENO && fd != STDERR_FILENO) close(fd);
    return 1;
}

int log_gate_at(log_gate_t *g, int per_minute, long long now_ms, int *missed) {
    long long since = __atomic_load_n(&g->since_ms, __ATOMIC_ACQUIRE);
    if ((since == 0 || now_ms - since >= 60000) &&
        __atomic_compare_exchange_n(&g->since_ms, &since, now_ms, 0, __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE))
        __atomic_store_n(&g->n, 0, __ATOMIC_RELEASE);
    *missed = 0;
    if (__atomic_fetch_add(&g->n, 1, __ATOMIC_ACQ_REL) >= per_minute) {
        (void)__atomic_add_fetch(&g->missed, 1, __ATOMIC_ACQ_REL);
        return 0;
    }
    *missed = __atomic_exchange_n(&g->missed, 0, __ATOMIC_ACQ_REL);
    return 1;
}

int log_gate(log_gate_t *g, int per_minute, int *missed) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return log_gate_at(g, per_minute, (long long)ts.tv_sec * 1000 + ts.tv_nsec / 1000000 + 1, missed);
}
