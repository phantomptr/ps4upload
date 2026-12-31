/* Host test for rest_quiet.c with the real startup.log writer and wake watcher: no log line reaches
 * a file from the ask for rest until the PS4 has settled, and none is lost when it all goes well. */
#include <fcntl.h>
#include <pthread.h>
#include <stdio.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

#include "config.h"
#include "rest_quiet.h"
#include "start_trace.h"
#include "wake.h"

static int fails;
#define CHECK(cond)                                                 \
    do {                                                            \
        if (!(cond)) {                                              \
            printf("FAIL %s:%d: %s\n", __FILE__, __LINE__, #cond); \
            fails++;                                                \
        }                                                           \
    } while (0)

static char g_err_path[256];
static int g_told = -1;
static void told(int on) { g_told = on; }

static int in_file(const char *path, const char *what) {
    static char buf[200 * 1024];
    int fd = open(path, O_RDONLY), n = 0;
    ssize_t r = fd < 0 ? 0 : read(fd, buf, sizeof buf - 1);
    const char *p = buf;
    if (fd >= 0) close(fd);
    buf[r > 0 ? r : 0] = 0;
    while ((p = strstr(p, what)) != NULL) n++, p++;
    return n;
}
#define TRACED(w) in_file(PS4UPLOAD_STARTUP_LOG, w)
#define ERRED(w) in_file(g_err_path, w)

static void *talk(void *arg) {
    int i;
    (void)arg;
    for (i = 0; i < 40; i++) {
        start_trace("from-thread;");
        usleep(100);
    }
    return NULL;
}

int main(int argc, char **argv) {
    int64_t r = (int64_t)time(NULL), m = 500;
    int out = dup(STDOUT_FILENO), fd, i;
    pthread_t t[4];
    snprintf(g_err_path, sizeof g_err_path, "%s/rest_quiet_stderr.log", argc > 1 ? argv[1] : ".");
    (void)unlink(g_err_path);
    (void)unlink(PS4UPLOAD_STARTUP_LOG);
    fd = open(g_err_path, O_WRONLY | O_CREAT | O_APPEND, 0644);
    CHECK(fd >= 0 && dup2(fd, STDERR_FILENO) >= 0);

    /* Nobody watches the clocks: nothing would end it, so it does not begin. */
    rest_quiet_begin();
    CHECK(!rest_quiet());

    wake_on_wake(rest_quiet_woke);
    (void)wake_look_at(r, m);
    rest_quiet_tell(told);
    rest_quiet_watched(1);

    /* Asked for through the helper: quiet at once, over the rest, and until 30 s after it. */
    wake_note_rest();
    start_trace("asked");
    rest_quiet_begin();
    CHECK(g_told == 1);
    start_trace("falling");
    fprintf(stderr, "err-falling\n");
    rest_quiet_tick(m += 5, wake_falling_asleep_at(r += 5));
    CHECK(rest_quiet() && TRACED("asked") == 1 && TRACED("falling") == 0 && ERRED("err-falling") == 0);
    (void)wake_look_at(r, m);
    CHECK(wake_look_at(r += 3600, m += 1) == WAKE_REST);
    rest_quiet_tick(m, wake_falling_asleep_at(r));
    start_trace("woken");
    CHECK(rest_quiet() && TRACED("woken") == 0 && ERRED("woke from rest") == 0);
    rest_quiet_tick(m + REST_QUIET_AFTER_S - 1, 0);
    CHECK(rest_quiet());
    rest_quiet_tick(m += REST_QUIET_AFTER_S, 0);
    CHECK(!rest_quiet());
    CHECK(g_told == 0);
    CHECK(TRACED("falling") == 1 && TRACED("woken") == 1 && ERRED("err-falling") == 1 && ERRED("woke from rest") == 1);
    start_trace("after");
    fprintf(stderr, "err-after\n");
    CHECK(TRACED("after") == 1 && ERRED("err-after") == 1);

    /* The PS4 said no: over with the next look. */
    wake_note_rest();
    rest_quiet_begin();
    start_trace("refused");
    wake_rest_refused();
    rest_quiet_tick(m += 1, wake_falling_asleep());
    CHECK(!rest_quiet() && TRACED("refused") == 1);

    /* A rest nobody asked the helper for: the line about the wake waits too. */
    CHECK(wake_look_at(r += REST_QUIET_AFTER_S + 1, m) == WAKE_STEADY); /* the clocks went on meanwhile */
    CHECK(wake_look_at(r += 900, m += 1) != WAKE_STEADY);
    CHECK(rest_quiet() && ERRED("woke from rest") == 1);

    /* More than fits: nothing blocks, and the log says how much is missing. */
    for (i = 0; i < 3000; i++) {
        start_trace("filling the memory that holds the lines");
        fprintf(stderr, "filling the pipe with lines nobody reads yet, one after the other\n");
    }
    /* The helper stops: what waited is written now. */
    rest_quiet_end();
    CHECK(!rest_quiet() && ERRED("woke from rest") == 2 && TRACED("did not fit") == 1);

    /* Lines from several threads while it begins and ends (all of them fit): each written exactly once. */
    for (i = 0; i < 4; i++) CHECK(pthread_create(&t[i], NULL, talk, NULL) == 0);
    for (i = 0; i < 40; i++) {
        rest_quiet_begin();
        usleep(300);
        rest_quiet_end();
        usleep(300);
    }
    for (i = 0; i < 4; i++) pthread_join(t[i], NULL);
    rest_quiet_end();
    CHECK(TRACED("from-thread;") == 160);
    CHECK(dup2(out, STDOUT_FILENO) >= 0);
    if (!fails) printf("rest_quiet selftest ok\n");
    return fails ? 1 : 0;
}
