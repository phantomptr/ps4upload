/* The "still running" port: see life_port.h. */
#include "life_port.h"

#include <errno.h>
#include <fcntl.h>
#include <netinet/in.h>
#include <poll.h>
#include <pthread.h>
#include <stdio.h>
#include <string.h>
#include <sys/socket.h>
#include <time.h>
#include <unistd.h>

#include "ava1_glue.h"
#include "ava1_server.h"
#include "config.h"
#include "log_files.h"
#include "start_trace.h"
#include "tailnet_node.h"
#include "mesh.h"
#include "rest_quiet.h"
#include "wake.h"

/* How long a start-up keeps trying to take the port from a helper that is still exiting. */
#define LIFE_PORT_TRY_MS 90000
#define LIFE_PORT_STEP_MS 500
#define LIFE_PORT_POLL_MS 200
/* The clocks are looked at this often (wake.h). */
#define LIFE_PORT_LOOK_MS 1000
/* A listener failing this long is bound again. */
#define LIFE_PORT_BROKEN_MS 3000
/* How long a stop waits for the thread to close the port. */
#define LIFE_PORT_STOP_MS 3000

static int g_stop, g_running; /* __atomic */

static int stopping(void) { return __atomic_load_n(&g_stop, __ATOMIC_ACQUIRE); }

static int life_port_bind(void) {
    struct sockaddr_in a;
    int one = 1, fl, fd = socket(AF_INET, SOCK_STREAM, 0);
    if (fd < 0) return -1;
    (void)fcntl(fd, F_SETFD, FD_CLOEXEC);
    /* accept after poll must never block: a connection can go away in between */
    fl = fcntl(fd, F_GETFL, 0);
    if (fl >= 0) (void)fcntl(fd, F_SETFL, fl | O_NONBLOCK);
    /* Never SO_REUSEPORT: two helpers must not hold it at once, that is the point. */
    (void)setsockopt(fd, SOL_SOCKET, SO_REUSEADDR, &one, sizeof one);
    memset(&a, 0, sizeof a);
    a.sin_family = AF_INET;
    a.sin_port = htons(LIFE_PORT);
    a.sin_addr.s_addr = htonl(INADDR_ANY);
    if (bind(fd, (struct sockaddr *)&a, sizeof a) != 0 || listen(fd, 16) != 0) {
        int e = errno;
        close(fd);
        errno = e;
        return -1;
    }
    return fd;
}

static long long now_ms(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (long long)ts.tv_sec * 1000 + ts.tv_nsec / 1000000;
}

/* The clocks, and what goes by them. */
static void look(void) {
    (void)wake_look();
    rest_quiet_tick(now_ms() / 1000, wake_falling_asleep());
    tailnet_node_tick();
}

/* A nap that keeps looking at the clocks and ends early on a stop. */
static void nap(int ms) {
    for (; ms > 0 && !stopping(); ms -= LIFE_PORT_POLL_MS) {
        usleep((useconds_t)(ms < LIFE_PORT_POLL_MS ? ms : LIFE_PORT_POLL_MS) * 1000u);
        look();
    }
}

/* Takes the port: every LIFE_PORT_STEP_MS for LIFE_PORT_TRY_MS (a predecessor still exiting holds
 * it), then every LIFE_PORT_RETRY_MS: a port that stays closed makes the app take a running helper
 * for a stopped one. -1 only when the helper stops. */
static int life_port_take(void) {
    long long last_log = 0;
    int waited = 0, fd;
    while (!stopping()) {
        if ((fd = life_port_bind()) >= 0) return fd;
        if (waited < LIFE_PORT_TRY_MS) {
            nap(LIFE_PORT_STEP_MS);
            waited += LIFE_PORT_STEP_MS;
            continue;
        }
        if (life_port_log_due(now_ms(), &last_log)) start_tracef("LIFE_PORT_FAILED port=%d errno=%d; trying again", LIFE_PORT, errno);
        nap(LIFE_PORT_RETRY_MS);
    }
    return -1;
}

static void *life_port_main(void *arg) {
    unsigned wakes;
    int fd, failing_ms = 0;
    long long looked, alive_last = 0;
    (void)arg;
    rest_quiet_tell(mesh_hold_saves);
    wake_on_wake(rest_quiet_woke);
    (void)wake_look(); /* what the next looks compare with */
    rest_quiet_watched(1);
    fd = life_port_take();
    if (fd >= 0) start_tracef("LIFE_PORT_OPEN port=%d", LIFE_PORT);
    wakes = wake_count();
    looked = now_ms();
    /* Accept, say the line and drop at once, so a full queue never looks like a closed port. */
    while (fd >= 0 && !stopping()) {
        struct pollfd p;
        unsigned w;
        int r, c, failing = 0, wait_ms;
        if (now_ms() - looked >= LIFE_PORT_LOOK_MS) {
            look();
            looked = now_ms();
            if (!rest_quiet() && log_stderr_guard(PS4UPLOAD_STDERR_LOG, LOG_STDERR_MAX))
                fprintf(stderr, "stderr.log reached %d KiB: the earlier part is stderr.log.old\n", LOG_STDERR_MAX / 1024);
            /* A timed "still running" line in startup.log (fsynced, kept over a restart of the
             * PS4) every LIFE_PORT_LOG_EVERY_MS: when the PS4 stops answering mid-upload, the next
             * Bug Report shows when the helper last ran and what it was busy with. */
            if (life_port_log_due(looked, &alive_last))
                start_tracef("still running: mono=%llds conns=%d rpcs=%d sony_busy=%d wakes=%u",
                             looked / 1000, ava1_server_conns(), ava1_server_rpc_inflight(),
                             ava1_payload_sony_busy(), wake_count());
        }
        /* After rest mode a listener can be deaf while the helper runs: bind it again, or the app
         * would take this helper for gone. */
        w = wake_count();
        if (w != wakes || failing_ms >= LIFE_PORT_BROKEN_MS) {
            fprintf(stderr, "[life] %s; binding :%d again\n",
                    w != wakes ? "the console woke from rest" : "the listener keeps failing", LIFE_PORT);
            wakes = w;
            failing_ms = 0;
            close(fd);
            fd = life_port_take();
            looked = now_ms();
            continue;
        }
        p.fd = fd;
        p.events = POLLIN;
        p.revents = 0;
        r = poll(&p, 1, LIFE_PORT_POLL_MS);
        if (r == 0) {
            failing_ms = 0;
            continue;
        }
        if (r < 0 || (p.revents & (POLLERR | POLLNVAL))) {
            if (r < 0 && errno == EINTR) continue;
            failing_ms += 100;
            usleep(100 * 1000);
            continue;
        }
        c = accept(fd, NULL, NULL);
        if (c >= 0) {
            /* a fresh connection always has room for it: never waits */
            (void)send(c, LIFE_PORT_LINE, sizeof LIFE_PORT_LINE - 1, MSG_DONTWAIT);
            close(c);
            failing_ms = 0;
            continue;
        }
        wait_ms = life_port_accept_backoff_ms(errno, &failing);
        if (failing) failing_ms += wait_ms;
        if (wait_ms > 0) usleep((useconds_t)wait_ms * 1000u);
    }
    if (fd >= 0) close(fd);
    rest_quiet_watched(0);
    __atomic_store_n(&g_running, 0, __ATOMIC_RELEASE);
    return NULL;
}

void life_port_start(void) {
    pthread_t t;
    pthread_attr_t attr;
    pthread_attr_init(&attr);
    pthread_attr_setdetachstate(&attr, PTHREAD_CREATE_DETACHED);
    __atomic_store_n(&g_running, 1, __ATOMIC_RELEASE);
    if (pthread_create(&t, &attr, life_port_main, NULL) != 0) {
        __atomic_store_n(&g_running, 0, __ATOMIC_RELEASE);
        start_trace("LIFE_PORT_NO_THREAD");
    }
    pthread_attr_destroy(&attr);
}

void life_port_stop(void) {
    int waited;
    if (!__atomic_load_n(&g_running, __ATOMIC_ACQUIRE)) return;
    __atomic_store_n(&g_stop, 1, __ATOMIC_RELEASE);
    for (waited = 0; waited < LIFE_PORT_STOP_MS && __atomic_load_n(&g_running, __ATOMIC_ACQUIRE); waited += 20) usleep(20 * 1000);
    start_tracef("LIFE_PORT_CLOSED port=%d%s", LIFE_PORT,
                 __atomic_load_n(&g_running, __ATOMIC_ACQUIRE) ? " (its thread still runs)" : "");
}
