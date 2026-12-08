/* PS4Upload helper: start-up and stop.
 *
 *  1. folders, the startup log (one fsynced line per step)
 *  2. privileges (elevate.c), firmware
 *  3. single instance (takeover.c): ask a running helper on 9130 to stop, or exit cleanly
 *  4. the "still running" port 9131 (life_port.c)
 *  5. the AVA1 server on 9130 (ava1_glue.c), then a "ready" notification
 *  6. wait until node.shutdown or a newer helper asks this one to stop; stop cleanly and return
 *
 * The helper never ends the process: GoldHEN's loader runs payloads inside one process shared with
 * other payloads (pid 45 for every payload on the owner's Pro), so exit() would end those too.
 * stdout/stderr go to /data/ps4upload/stderr.log (AVA1's own messages). Ran on a PS4 Pro (9.00). */
#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>

#include "ava1_app_gen.h"
#include "ava1_glue.h"
#include "config.h"
#include "elevate.h"
#include "heap.h"
#include "life_port.h"
#include "notify.h"
#include "proc_self.h"
#include "start_trace.h"
#include "takeover.h"

/* `strings ps4upload.elf | grep 'PS4Upload helper'` shows which version an ELF is. */
__attribute__((used)) const char ps4upload_helper_version[] = PS4UPLOAD_HELPER_VERSION;

/* The stop must end even if a session or the data layer hangs. */
#define STOP_WAIT_MS 5000
#define STOP_WATCHDOG_S 15

static pthread_mutex_t g_mu = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t g_cv = PTHREAD_COND_INITIALIZER;
static int g_stop;
static const char *g_stop_why = "";

static void request_stop_why(const char *why) {
    pthread_mutex_lock(&g_mu);
    if (!g_stop) {
        g_stop = 1;
        g_stop_why = why;
    }
    pthread_cond_signal(&g_cv);
    pthread_mutex_unlock(&g_mu);
}

/* A fatal signal leaves its name in startup.log (open/write only: async-signal-safe), then the
 * default action runs as before. A kill -9 leaves nothing; the SONY lines show the last call. */
static void on_fatal(int sig) {
    static const char hdr[] = "FATAL signal ";
    char num[4];
    int fd = open(PS4UPLOAD_STARTUP_LOG, O_WRONLY | O_CREAT | O_APPEND, 0644);
    num[0] = (char)('0' + (sig / 10) % 10);
    num[1] = (char)('0' + sig % 10);
    num[2] = '\n';
    if (fd >= 0) {
        (void)write(fd, hdr, sizeof hdr - 1);
        (void)write(fd, num, 3);
        (void)fsync(fd);
        close(fd);
    }
    signal(sig, SIG_DFL);
    raise(sig);
}

static void catch_fatal(void) {
    static const int sigs[] = { SIGSEGV, SIGBUS, SIGILL, SIGFPE, SIGABRT, SIGSYS, SIGTERM };
    size_t i;
    for (i = 0; i < sizeof sigs / sizeof sigs[0]; i++) signal(sigs[i], on_fatal);
}

/* stdout and stderr into PS4UPLOAD_STDERR_LOG (the loader gives a payload no console to print
 * to), rolled to .old past 512 KB at each start; stdin from /dev/null. Unbuffered (stderr's
 * default), so the last lines before a hang are on disk. The bug report collects both files. */
static void redirect_stdio_to_file(void) {
    struct stat st;
    int fd;
    if (stat(PS4UPLOAD_STDERR_LOG, &st) == 0 && st.st_size > 512 * 1024)
        (void)rename(PS4UPLOAD_STDERR_LOG, PS4UPLOAD_STDERR_LOG ".old");
    fd = open("/dev/null", O_RDONLY);
    if (fd >= 0) {
        dup2(fd, STDIN_FILENO);
        if (fd != STDIN_FILENO) close(fd);
    }
    fd = open(PS4UPLOAD_STDERR_LOG, O_WRONLY | O_CREAT | O_APPEND, 0644);
    if (fd < 0) {
        start_tracef("STDERR_LOG open failed errno=%d", errno);
        return;
    }
    dup2(fd, STDOUT_FILENO);
    dup2(fd, STDERR_FILENO);
    if (fd != STDOUT_FILENO && fd != STDERR_FILENO) close(fd);
    setvbuf(stdout, NULL, _IONBF, 0);
    fprintf(stderr, "\n=== %s start %lld pid %d ===\n", PS4UPLOAD_HELPER_VERSION, (long long)time(NULL), (int)getpid());
}

static void stop_by_shutdown(void) { request_stop_why("node.shutdown"); }
static void stop_by_takeover(void) { request_stop_why("a newer helper took over"); }

/* The stop runs on its own thread so main can give up waiting on it (STOP_WATCHDOG_S) and still
 * return. */
static pthread_mutex_t g_stop_mu = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t g_stop_cv = PTHREAD_COND_INITIALIZER;
static int g_stop_done;

static void *stopper_main(void *arg) {
    (void)arg;
    ava1_payload_stop(STOP_WAIT_MS);
    pthread_mutex_lock(&g_stop_mu);
    g_stop_done = 1;
    pthread_cond_signal(&g_stop_cv);
    pthread_mutex_unlock(&g_stop_mu);
    return NULL;
}

int main(void) {
    glue_cfg_t gc;
    uint64_t id;
    int rc, bad;

    /* A peer that closes a socket mid-write must not end the process. */
    signal(SIGPIPE, SIG_IGN);

    (void)mkdir(PS4UPLOAD_ROOT, 0777);
    start_trace("START " PS4UPLOAD_HELPER_VERSION);
    {
        unsigned pool = heap_init(); /* before anything allocates */
        start_tracef("HEAP pool %u MiB%s", pool, pool ? "" : " (none: libc's heap only)");
    }
    {
        char name[32];
        proc_self_name(name, sizeof name);
        start_tracef("PROC name=%s ppid=%d uid=%d", name, (int)getppid(), (int)getuid());
    }

    bad = elevate_self();
    /* /data may only be writable after elevation: try again, and log where it lands now. */
    if (mkdir(PS4UPLOAD_ROOT, 0777) != 0 && errno != EEXIST) start_tracef("MKDIR " PS4UPLOAD_ROOT " errno=%d", errno);
    redirect_stdio_to_file();
    catch_fatal();
    if (bad) start_tracef("ELEVATE incomplete (mask 0x%x): continuing with what took", (unsigned)bad);

    memset(&gc, 0, sizeof gc);
    firmware_string(gc.firmware, sizeof gc.firmware);
    start_tracef("FIRMWARE %s", gc.firmware[0] ? gc.firmware : "unknown");

    id = takeover_instance_id();
    gc.instance_id = id;
    gc.started_at_unix = (uint64_t)time(NULL);
    gc.elevated = bad == 0;
    gc.request_stop = stop_by_shutdown;
    gc.startup_reason = takeover_port_answers((int)PS4UPLOAD_AVA1_PORT) ? STARTUP_TAKEOVER : STARTUP_FRESH;
    if (takeover_claim(id, (int)PS4UPLOAD_AVA1_PORT) != 0) {
        notify("PS4Upload helper is already running");
        start_trace("EXIT another helper keeps port 9130");
        return 0;
    }
    takeover_watch_start(id, stop_by_takeover);
    life_port_start();

    rc = ava1_payload_start(&gc);
    if (rc != 0) {
        start_tracef("EXIT AVA1 server did not start (%d: %s)", rc, strerror(rc < 0 ? -rc : rc));
        notifyf("PS4Upload helper could not start (error %d)", rc);
        takeover_watch_stop();
        life_port_stop();
        return 1;
    }
    start_tracef("READY port %d instance %llu", (int)PS4UPLOAD_AVA1_PORT, (unsigned long long)id);
    notify(PS4UPLOAD_HELPER_VERSION " ready");

    pthread_mutex_lock(&g_mu);
    while (!g_stop) pthread_cond_wait(&g_cv, &g_mu);
    pthread_mutex_unlock(&g_mu);

    start_tracef("STOP_BEGIN (%s)", g_stop_why);
    takeover_watch_stop();
    {
        pthread_t t;
        struct timespec until;
        int timed_out = 0;
        if (pthread_create(&t, NULL, stopper_main, NULL) == 0) {
            pthread_detach(t);
            clock_gettime(CLOCK_REALTIME, &until);
            until.tv_sec += STOP_WATCHDOG_S;
            pthread_mutex_lock(&g_stop_mu);
            while (!g_stop_done && !timed_out)
                timed_out = pthread_cond_timedwait(&g_stop_cv, &g_stop_mu, &until) == ETIMEDOUT;
            pthread_mutex_unlock(&g_stop_mu);
        } else {
            ava1_payload_stop(STOP_WAIT_MS);
        }
        if (timed_out) start_tracef("STOP_WATCHDOG: the stop still runs after %d s; returning anyway", STOP_WATCHDOG_S);
    }
    life_port_stop();
    start_trace("STOP_END");
    /* Never exit() or _exit() here: GoldHEN's loader runs payloads inside a process it shares with
     * other payloads (FTP, DNS...), and ending the process ends them too (2026-12-07, PS4 Pro). The
     * SDK's start code returns from a shared process and exits only a process of our own. */
    return 0;
}
