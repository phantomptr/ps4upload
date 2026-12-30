/* Host self-test for log_files.c and start_trace.c: a log that grows while the helper runs is rolled,
 * a line anybody can cause is written a few times a minute, and rolling startup.log keeps its history. */
#include "log_files.h"

#include <fcntl.h>
#include <pthread.h>
#include <stdio.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

#include "config.h"
#include "start_trace.h"

static int failures;
#define CHECK(c)                                                    \
    do {                                                            \
        if (!(c)) {                                                 \
            printf("FAIL %s:%d: %s\n", __FILE__, __LINE__, #c);     \
            failures++;                                             \
        }                                                           \
    } while (0)

static long long size_of(const char *p) {
    struct stat st;
    return stat(p, &st) == 0 ? (long long)st.st_size : -1;
}

static void stderr_log(const char *dir) {
    char p[300], old[310];
    int out = dup(STDOUT_FILENO), err = dup(STDERR_FILENO), fd, i, first, second;
    snprintf(p, sizeof p, "%s/log_files_stderr.log", dir);
    snprintf(old, sizeof old, "%s.old", p);
    (void)unlink(p);
    (void)unlink(old);
    fflush(stdout);
    fd = open(p, O_WRONLY | O_CREAT | O_APPEND, 0644);
    dup2(fd, STDERR_FILENO);
    close(fd);
    for (i = 0; i < 100; i++) (void)!write(STDERR_FILENO, "0123456789", 10);
    first = log_stderr_guard(p, 1001);  /* not big enough yet */
    second = log_stderr_guard(p, 1000); /* now it is */
    (void)!write(STDERR_FILENO, "after", 5);
    (void)unlink(p); /* the app took it away: nothing is made in its place */
    i = log_stderr_guard(p, 1);
    dup2(out, STDOUT_FILENO);
    dup2(err, STDERR_FILENO);
    close(out);
    close(err);
    CHECK(first == 0 && second == 1 && i == 0);
    CHECK(size_of(old) == 1000 && size_of(p) == -1);
    (void)unlink(old);
}

static void gate(void) {
    log_gate_t g = { 0, 0, 0 };
    int i, wrote = 0, missed = -1;
    for (i = 0; i < 50; i++) wrote += log_gate_at(&g, 5, 1000 + i, &missed);
    CHECK(wrote == 5);
    CHECK(log_gate_at(&g, 5, 60999, &missed) == 0);
    CHECK(log_gate_at(&g, 5, 61000, &missed) == 1 && missed == 46);
    CHECK(log_gate_at(&g, 5, 61001, &missed) == 1 && missed == 0);
    CHECK(log_gate(&g, 5, &missed) == 1 || log_gate(&g, 5, &missed) == 0); /* the real clock: no crash */
}

/* Many threads trace at once, over many rolls: a roll never puts a nearly empty file in the place of
 * the history. (A lone roll of a file just over the limit leaves an .old at least that big.) */
static int g_done; /* __atomic */
static void *tracer(void *arg) {
    int i;
    (void)arg;
    for (i = 0; i < 400; i++) start_tracef("line %d of a trace that is some eighty characters long, as the real ones are", i);
    (void)__atomic_add_fetch(&g_done, 1, __ATOMIC_ACQ_REL);
    return NULL;
}
static void trace_rolls(void) {
    pthread_t t[8];
    int i, small = 0;
    (void)unlink(PS4UPLOAD_STARTUP_LOG);
    (void)unlink(PS4UPLOAD_STARTUP_LOG ".old");
    for (i = 0; i < 8; i++) pthread_create(&t[i], NULL, tracer, NULL);
    while (__atomic_load_n(&g_done, __ATOMIC_ACQUIRE) < 8) {
        long long n = size_of(PS4UPLOAD_STARTUP_LOG ".old");
        if (n >= 0 && n <= START_TRACE_MAX) small++;
        usleep(200);
    }
    for (i = 0; i < 8; i++) pthread_join(t[i], NULL);
    CHECK(size_of(PS4UPLOAD_STARTUP_LOG ".old") > START_TRACE_MAX);
    CHECK(small == 0);
    (void)unlink(PS4UPLOAD_STARTUP_LOG);
    (void)unlink(PS4UPLOAD_STARTUP_LOG ".old");
}

int main(int argc, char **argv) {
    stderr_log(argc > 1 ? argv[1] : ".");
    gate();
    trace_rolls();
    if (failures) {
        printf("log_files selftest: %d failure(s)\n", failures);
        return 1;
    }
    puts("log_files selftest: ok");
    return 0;
}
