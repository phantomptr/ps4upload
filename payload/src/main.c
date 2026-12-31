/* PS4Upload helper: start-up and stop.
 *
 *  1. folders, the startup log (one fsynced line per step)
 *  2. privileges (elevate.c), firmware
 *  3. single instance (takeover.c): ask a running helper on 9130 to stop, or exit cleanly
 *  4. the "still running" port 9131 (life_port.c)
 *  5. the AVA1 server on 9130 (ava1_glue.c), PS4Upload Play's app API on 127.0.0.1:9132
 *     (app_api_server.c), then a "ready" notification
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
#include "drive_ids.h"
#include "elevate.h"
#include "heap.h"
#include "app_api.h"
#include "minion_queue.h"
#include "minion_saves.h"
#include "minion_server.h"
#include "minion_smb.h"
#include "data_root.h"
#include "klog_relay.h"
#include "life_port.h"
#include "log_files.h"
#include "notify.h"
#include "pkg_serve.h"
#include "proc_self.h"
#include "rest_quiet.h"
#include "start_trace.h"
#include "tailnet_node.h"
#include "takeover.h"

/* `strings ps4upload.elf | grep 'PS4Upload helper'` shows which version an ELF is. */
__attribute__((used)) const char ps4upload_helper_version[] = PS4UPLOAD_HELPER_VERSION;

/* The stop must end even if a session or the data layer hangs (a console call in flight is waited
 * for longer: STOP_SONY_WAIT_MS). */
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

/* The signal dispositions are the whole process's, and in GoldHEN's shared process other payloads
 * live there too: what was set before is kept and put back before main returns (a handler left
 * pointing into this payload's code after it is gone would crash whoever gets the signal next).
 * SIGTERM is not caught: stopping the process is its owner's business. */
static const int FATAL_SIGS[] = { SIGSEGV, SIGBUS, SIGILL, SIGFPE, SIGABRT, SIGSYS };
#define N_FATAL (sizeof FATAL_SIGS / sizeof FATAL_SIGS[0])
static struct sigaction g_old_fatal[N_FATAL];
static int g_fatal_set[N_FATAL];
static struct sigaction g_old_pipe;
static int g_pipe_set;

/* A fatal signal leaves its name in startup.log (open/write only: async-signal-safe), then what
 * was there before this helper (another payload's handler, or the default) gets it. A kill -9
 * leaves nothing; the SONY lines show the last call. */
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
    {
        size_t i;
        for (i = 0; i < N_FATAL; i++)
            if (FATAL_SIGS[i] == sig) break;
        if (i < N_FATAL && g_fatal_set[i]) (void)sigaction(sig, &g_old_fatal[i], NULL);
        else signal(sig, SIG_DFL);
    }
    raise(sig);
}

static void catch_fatal(void) {
    size_t i;
    for (i = 0; i < N_FATAL; i++) {
        struct sigaction sa;
        memset(&sa, 0, sizeof sa);
        sa.sa_handler = on_fatal;
        sigemptyset(&sa.sa_mask);
        g_fatal_set[i] = sigaction(FATAL_SIGS[i], &sa, &g_old_fatal[i]) == 0;
    }
}

/* Puts back what was there before, where it is still this helper's (a payload that set its own
 * since keeps it). SIGPIPE stays ignored when the stop did not finish (`clean` 0): a session
 * still writing to a closed socket must not end the shared process. */
static void release_signals(int clean) {
    size_t i;
    struct sigaction cur;
    for (i = 0; i < N_FATAL; i++) {
        if (!g_fatal_set[i]) continue;
        if (sigaction(FATAL_SIGS[i], NULL, &cur) == 0 && cur.sa_handler == on_fatal)
            (void)sigaction(FATAL_SIGS[i], &g_old_fatal[i], NULL);
        g_fatal_set[i] = 0;
    }
    if (g_pipe_set && clean) {
        if (sigaction(SIGPIPE, NULL, &cur) == 0 && cur.sa_handler == SIG_IGN) (void)sigaction(SIGPIPE, &g_old_pipe, NULL);
        g_pipe_set = 0;
    }
}

/* stdout and stderr into PS4UPLOAD_STDERR_LOG (the loader gives a payload no console to print
 * to), rolled to .old past LOG_STDERR_MAX at a start and while it runs (life_port.c); stdin from /dev/null. Unbuffered (stderr's
 * default), so the last lines before a hang are on disk. The bug report collects both files. */
static void redirect_stdio_to_file(void) {
    struct stat st;
    int fd;
    if (stat(PS4UPLOAD_STDERR_LOG, &st) == 0 && st.st_size > LOG_STDERR_MAX)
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
    int rc, bad, timed_out = 0;

    /* A peer that closes a socket mid-write must not end the process (put back on return). */
    {
        struct sigaction sa;
        memset(&sa, 0, sizeof sa);
        sa.sa_handler = SIG_IGN;
        sigemptyset(&sa.sa_mask);
        g_pipe_set = sigaction(SIGPIPE, &sa, &g_old_pipe) == 0;
    }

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
    {
        /* A damaged folder, or a file in its place, is moved aside once (data_root.h). What still fails
         * is in the log, and ends the start where the folder is needed. */
        static const data_dir_t needed[] = { { PS4UPLOAD_AVA1_DIR, 0700 }, { PS4UPLOAD_JOBS_DIR, 0777 } };
        (void)data_root_ensure(PS4UPLOAD_ROOT, needed, sizeof needed / sizeof needed[0]);
    }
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
        if (takeover_holder_silent((int)PS4UPLOAD_LIFE_PORT)) {
            notify("The PS4Upload helper that was running has stopped answering. Restart the PS4, then send it again");
            start_trace("EXIT a helper that no longer runs keeps port 9130: restart the PS4");
        } else {
            notify("PS4Upload helper is already running");
            start_trace("EXIT another helper keeps port 9130");
        }
        release_signals(1);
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
        release_signals(1);
        return 1;
    }
    /* PS4Upload Play's app API (127.0.0.1:9132): optional, the helper runs on without it. */
    if (app_api_start() != 0) start_trace("APP_API did not start");
    /* Minion on the PS4 (minion_server.h, :9133): on unless the owner turned it off; never fatal. */
    minion_set_firmware(gc.firmware);
    if (mq_start() != 0) start_trace("MINION queue did not start");
    if (minion_server_start() != 0) start_trace("MINION did not start");
    /* "Put this PS4 on Tailscale", when the owner turned it on (tailnet_node.h); never fatal. */
    if (tailnet_node_boot() != 0) start_trace("TAILNET did not start");
    start_tracef("READY port %d instance %llu", (int)PS4UPLOAD_AVA1_PORT, (unsigned long long)id);
    notify(PS4UPLOAD_HELPER_VERSION " ready");

    pthread_mutex_lock(&g_mu);
    while (!g_stop) pthread_cond_wait(&g_cv, &g_mu);
    pthread_mutex_unlock(&g_mu);

    rest_quiet_watched(0); /* none begins from here on */
    rest_quiet_end();      /* nobody else would write what waits */
    start_trace_stopping();
    start_tracef("STOP_BEGIN (%s)", g_stop_why);
    takeover_watch_stop();
    app_api_stop();
    minion_server_stop(); /* the pages first, then what they use */
    mq_shutdown();
    if (!minion_collection_wait(15000)) start_trace("MINION collection scan still busy at the stop; left to finish");
    {
        /* A backup or put-back sees the stop between two pieces: waited for, so that a save's image
         * and key are never left from two different times. */
        int i;
        for (i = 0; i < 150 && ms_busy(); i++) usleep(100 * 1000);
        if (ms_busy()) start_trace("MINION saves still busy at the stop; left to finish");
    }
    msmb_shutdown();
    if (!pkg_serve_shutdown(5000)) start_trace("PARTS server still busy at the stop; left to finish");
    tailnet_node_shutdown(); /* its threads end here, before this code can go away */
    {
        pthread_t t;
        pthread_attr_t attr, *ap = NULL;
        struct timespec until;
        int extra_s = 0;
        /* The stop goes some 22 KiB deep (AVA1's teardown): never on whatever a thread gets by itself. */
        if (pthread_attr_init(&attr) == 0) ap = pthread_attr_setstacksize(&attr, 256 * 1024) == 0 ? &attr : NULL;
        if (pthread_create(&t, ap, stopper_main, NULL) == 0) {
            pthread_detach(t);
            clock_gettime(CLOCK_REALTIME, &until);
            until.tv_sec += STOP_WATCHDOG_S;
            pthread_mutex_lock(&g_stop_mu);
            while (!g_stop_done && !timed_out) {
                timed_out = pthread_cond_timedwait(&g_stop_cv, &g_stop_mu, &until) == ETIMEDOUT;
                if (timed_out && extra_s < STOP_SONY_WAIT_MS / 1000 && ava1_payload_sony_busy()) {
                    until.tv_sec += 5;
                    extra_s += 5;
                    timed_out = 0;
                }
            }
            pthread_mutex_unlock(&g_stop_mu);
        } else {
            ava1_payload_stop(STOP_WAIT_MS);
        }
        if (timed_out) start_tracef("STOP_WATCHDOG: the stop still runs after %d s; returning anyway", STOP_WATCHDOG_S);
    }
    mq_shutdown_wait(3000);
    klog_relay_stop();
    drive_ids_stop();
    life_port_stop();
    release_signals(!timed_out);
    start_trace("STOP_END");
    /* Never exit() or _exit() here: GoldHEN's loader runs payloads inside a process it shares with
     * other payloads (FTP, DNS...), and ending the process ends them too (2026-12-07, PS4 Pro). The
     * SDK's start code returns from a shared process and exits only a process of our own. */
    return 0;
}
