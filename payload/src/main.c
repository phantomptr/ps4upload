/* PS4Upload helper: start-up and stop.
 *
 *  1. folders, the startup log (one fsynced line per step)
 *  2. privileges (elevate.c), firmware
 *  3. single instance (takeover.c): ask a running helper on 9120 to stop, or exit cleanly
 *  4. the "still running" port 9121 (life_port.c)
 *  5. the AVA1 server on 9120 (ava1_glue.c), then a "ready" notification
 *  6. wait until node.shutdown or a newer helper asks this one to stop; stop cleanly
 *
 * Not tested on a PS4 yet. */
#include <errno.h>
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

static void stop_by_shutdown(void) { request_stop_why("node.shutdown"); }
static void stop_by_takeover(void) { request_stop_why("a newer helper took over"); }

static void *watchdog_main(void *arg) {
    (void)arg;
    sleep(STOP_WATCHDOG_S);
    start_trace("STOP_WATCHDOG fired: exiting now");
    _exit(0);
    return NULL;
}

int main(void) {
    glue_cfg_t gc;
    uint64_t id;
    int rc, bad;
    pthread_t t;

    /* A peer that closes a socket mid-write must not end the process. */
    signal(SIGPIPE, SIG_IGN);

    (void)mkdir(PS4UPLOAD_ROOT, 0777);
    start_trace("START " PS4UPLOAD_HELPER_VERSION);
    {
        char name[32];
        proc_self_name(name, sizeof name);
        start_tracef("PROC name=%s ppid=%d uid=%d", name, (int)getppid(), (int)getuid());
    }

    bad = elevate_self();
    /* /data may only be writable after elevation: try again, and log where it lands now. */
    if (mkdir(PS4UPLOAD_ROOT, 0777) != 0 && errno != EEXIST) start_tracef("MKDIR " PS4UPLOAD_ROOT " errno=%d", errno);
    if (bad) start_tracef("ELEVATE incomplete (mask 0x%x): continuing with what took", (unsigned)bad);

    memset(&gc, 0, sizeof gc);
    firmware_string(gc.firmware, sizeof gc.firmware);
    start_tracef("FIRMWARE %s", gc.firmware[0] ? gc.firmware : "unknown");

    id = takeover_instance_id();
    gc.instance_id = id;
    gc.started_at_unix = (uint64_t)time(NULL);
    gc.elevated = bad == 0;
    gc.request_stop = stop_by_shutdown;
    gc.startup_reason = takeover_port_answers((int)AVA1_DEFAULT_PORT) ? STARTUP_TAKEOVER : STARTUP_FRESH;
    if (takeover_claim(id, (int)AVA1_DEFAULT_PORT) != 0) {
        notify("PS4Upload helper is already running");
        start_trace("EXIT another helper keeps port 9120");
        return 0;
    }
    takeover_watch_start(id, stop_by_takeover);
    life_port_start();

    rc = ava1_payload_start(&gc);
    if (rc != 0) {
        start_tracef("EXIT AVA1 server did not start (%d: %s)", rc, strerror(rc < 0 ? -rc : rc));
        notifyf("PS4Upload helper could not start (error %d)", rc);
        return 1;
    }
    start_tracef("READY port %d instance %llu", (int)AVA1_DEFAULT_PORT, (unsigned long long)id);
    notify(PS4UPLOAD_HELPER_VERSION " ready");

    pthread_mutex_lock(&g_mu);
    while (!g_stop) pthread_cond_wait(&g_cv, &g_mu);
    pthread_mutex_unlock(&g_mu);

    start_tracef("STOP_BEGIN (%s)", g_stop_why);
    if (pthread_create(&t, NULL, watchdog_main, NULL) == 0) pthread_detach(t);
    ava1_payload_stop(STOP_WAIT_MS);
    start_trace("STOP_END");
    _exit(0); /* past every thread still parked in accept or a poll */
}
