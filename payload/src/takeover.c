/* Single instance: see takeover.h. */
#include "takeover.h"

#include <arpa/inet.h>
#include <errno.h>
#include <fcntl.h>
#include <inttypes.h>
#include <netinet/in.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <time.h>
#include <unistd.h>

#include "ava1_platform.h"
#include "config.h"
#include "start_trace.h"

#define TAKEOVER_STEP_MS 200

uint64_t takeover_instance_id(void) {
    uint64_t id = 0;
    if (ava1_platform_random((uint8_t *)&id, sizeof id) != 0) id = ((uint64_t)time(NULL) << 20) ^ (uint64_t)getpid();
    return id ? id : 1;
}

int takeover_port_answers(int port) {
    struct sockaddr_in a;
    int fd = socket(AF_INET, SOCK_STREAM, 0), rc;
    if (fd < 0) return 0;
    memset(&a, 0, sizeof a);
    a.sin_family = AF_INET;
    a.sin_port = htons((uint16_t)port);
    a.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    rc = connect(fd, (struct sockaddr *)&a, sizeof a);
    close(fd);
    return rc == 0;
}

static int flag_write(uint64_t id) {
    char tmp[] = PS4UPLOAD_TAKEOVER_FLAG ".tmp", buf[32];
    int n = snprintf(buf, sizeof buf, "%" PRIu64 "\n", id), fd;
    fd = open(tmp, O_WRONLY | O_CREAT | O_TRUNC, 0644);
    if (fd < 0) return -1;
    if (write(fd, buf, (size_t)n) != n) {
        close(fd);
        (void)unlink(tmp);
        return -1;
    }
    (void)fsync(fd);
    close(fd);
    return rename(tmp, PS4UPLOAD_TAKEOVER_FLAG) == 0 ? 0 : -1; /* same folder */
}

/* 1 and the id when the flag exists and reads. */
static int flag_read(uint64_t *id) {
    char buf[32];
    ssize_t n;
    int fd = open(PS4UPLOAD_TAKEOVER_FLAG, O_RDONLY);
    if (fd < 0) return 0;
    n = read(fd, buf, sizeof buf - 1);
    close(fd);
    if (n <= 0) return 0;
    buf[n] = 0;
    *id = strtoull(buf, NULL, 10);
    return *id != 0;
}

int takeover_claim(uint64_t my_id, int port) {
    int waited;
    if (!takeover_port_answers(port)) {
        /* Nothing serves: a flag left by a crash or a reboot is not a request. */
        (void)unlink(PS4UPLOAD_TAKEOVER_FLAG);
        start_tracef("TAKEOVER port %d free", port);
        return 0;
    }
    start_tracef("TAKEOVER port %d busy: asking the running helper to stop", port);
    if (flag_write(my_id) != 0) {
        start_tracef("TAKEOVER cannot write the flag (errno %d)", errno);
        return -1;
    }
    for (waited = 0; waited < TAKEOVER_STOPPING_MS; waited += TAKEOVER_STEP_MS) {
        uint64_t seen;
        /* The running helper takes the flag away once it stops for it: from then on it is past
         * turning back, and giving up here would leave the PS4 with no helper at all. One that
         * never does (it hangs, or is an older helper) gets TAKEOVER_WAIT_MS. */
        if (waited == TAKEOVER_WAIT_MS) {
            if (flag_read(&seen)) break;
            start_trace("TAKEOVER the other helper is stopping: waiting for it");
        }
        usleep(TAKEOVER_STEP_MS * 1000);
        if (!takeover_port_answers(port)) {
            start_tracef("TAKEOVER port %d released after %d ms", port, waited + TAKEOVER_STEP_MS);
            return 0;
        }
    }
    /* Not ours to force: take the request back so the other helper keeps running. */
    {
        uint64_t seen;
        if (flag_read(&seen) && seen == my_id) (void)unlink(PS4UPLOAD_TAKEOVER_FLAG);
    }
    start_tracef("TAKEOVER timed out: port %d still busy", port);
    return -1;
}

typedef struct {
    uint64_t my_id;
    void (*on_replaced)(void);
} watch_t;

static int g_watch_stop, g_watch_live; /* __atomic */

/* Waits for the thread to be gone: main returns after the stop, and in a process shared with other
 * payloads a thread that woke up later would run in this helper's code after it has left. */
void takeover_watch_stop(void) {
    int i;
    __atomic_store_n(&g_watch_stop, 1, __ATOMIC_RELEASE);
    for (i = 0; i < 100 && __atomic_load_n(&g_watch_live, __ATOMIC_ACQUIRE); i++) usleep(20 * 1000);
}

static void *watch_main(void *p) {
    watch_t w = *(watch_t *)p;
    int i;
    free(p);
    while (!__atomic_load_n(&g_watch_stop, __ATOMIC_ACQUIRE)) {
        uint64_t id;
        /* a second, in steps: a stop is seen within one of them */
        for (i = 0; i < 10 && !__atomic_load_n(&g_watch_stop, __ATOMIC_ACQUIRE); i++) usleep(100 * 1000);
        if (__atomic_load_n(&g_watch_stop, __ATOMIC_ACQUIRE)) break;
        if (flag_read(&id) && id != w.my_id) {
            start_tracef("TAKEOVER newer helper %" PRIu64 " asked this one to stop", id);
            w.on_replaced();
            (void)unlink(PS4UPLOAD_TAKEOVER_FLAG); /* "stopping": see takeover_claim */
            break;
        }
    }
    __atomic_store_n(&g_watch_live, 0, __ATOMIC_RELEASE);
    return NULL;
}

void takeover_watch_start(uint64_t my_id, void (*on_replaced)(void)) {
    pthread_t t;
    pthread_attr_t attr;
    watch_t *w = malloc(sizeof *w);
    if (!w) return;
    w->my_id = my_id;
    w->on_replaced = on_replaced;
    pthread_attr_init(&attr);
    pthread_attr_setdetachstate(&attr, PTHREAD_CREATE_DETACHED);
    __atomic_store_n(&g_watch_live, 1, __ATOMIC_RELEASE);
    if (pthread_create(&t, &attr, watch_main, w) != 0) {
        __atomic_store_n(&g_watch_live, 0, __ATOMIC_RELEASE);
        free(w);
        start_trace("TAKEOVER_WATCH_NO_THREAD");
    }
    pthread_attr_destroy(&attr);
}
