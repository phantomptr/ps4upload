/* Single instance: see takeover.h. */
#include "takeover.h"

#include <arpa/inet.h>
#include <errno.h>
#include <fcntl.h>
#include <inttypes.h>
#include <netinet/in.h>
#include <poll.h>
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

int takeover_holder_silent(int life_port) {
    struct sockaddr_in a;
    struct pollfd p;
    char c;
    int fd = socket(AF_INET, SOCK_STREAM, 0), fl, silent = 0;
    if (fd < 0) return 0;
    fl = fcntl(fd, F_GETFL, 0);
    if (fl < 0 || fcntl(fd, F_SETFL, fl | O_NONBLOCK) != 0) {
        close(fd);
        return 0;
    }
    memset(&a, 0, sizeof a);
    a.sin_family = AF_INET;
    a.sin_port = htons((uint16_t)life_port);
    a.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    if (connect(fd, (struct sockaddr *)&a, sizeof a) == 0 || errno == EINPROGRESS) {
        /* The line, the end, or a refusal: any of them is an answer. */
        p.fd = fd;
        p.events = POLLIN;
        p.revents = 0;
        silent = poll(&p, 1, TAKEOVER_SILENT_MS) == 0 && recv(fd, &c, 1, MSG_DONTWAIT) < 0;
    }
    close(fd);
    return silent;
}

static int id_write(const char *path, uint64_t id) {
    char tmp[128], buf[32];
    int n = snprintf(buf, sizeof buf, "%" PRIu64 "\n", id), fd;
    /* (Its own name for each helper: two that start at once never write into one file.) */
    snprintf(tmp, sizeof tmp, "%s.%" PRIu64 ".tmp", path, id);
    fd = open(tmp, O_WRONLY | O_CREAT | O_TRUNC, 0644);
    if (fd < 0) return -1;
    if (write(fd, buf, (size_t)n) != n) {
        close(fd);
        (void)unlink(tmp);
        return -1;
    }
    (void)fsync(fd);
    close(fd);
    if (rename(tmp, path) == 0) return 0; /* same folder */
    (void)unlink(tmp);
    return -1;
}

/* 1 and the id when the file exists and reads. */
static int id_read(const char *path, uint64_t *id) {
    char buf[32];
    ssize_t n;
    int fd = open(path, O_RDONLY);
    if (fd < 0) return 0;
    n = read(fd, buf, sizeof buf - 1);
    close(fd);
    if (n <= 0) return 0;
    buf[n] = 0;
    *id = strtoull(buf, NULL, 10);
    return *id != 0;
}

static int flag_write(uint64_t id) { return id_write(PS4UPLOAD_TAKEOVER_FLAG, id); }
static int flag_read(uint64_t *id) { return id_read(PS4UPLOAD_TAKEOVER_FLAG, id); }

/* Which helper started last, 0 when none said so (a helper from before 14.0.0 never does). */
static uint64_t owner_read(void) {
    uint64_t id = 0;
    return id_read(PS4UPLOAD_TAKEOVER_OWNER, &id) ? id : 0;
}

int takeover_claim(uint64_t my_id, int port) {
    int waited;
    uint64_t before = owner_read(), now;
    if (!takeover_port_answers(port)) {
        /* Nothing serves: a flag left by a crash or a reboot is not a request. */
        (void)unlink(PS4UPLOAD_TAKEOVER_FLAG);
        (void)id_write(PS4UPLOAD_TAKEOVER_OWNER, my_id);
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
            /* (Another new helper's flag says nothing about ours: ours was taken, and nobody takes that
             * one away any more. Both giving up would leave no helper.) */
            if (flag_read(&seen) && seen == my_id) break;
            start_trace("TAKEOVER the other helper is stopping: waiting for it");
        }
        usleep(TAKEOVER_STEP_MS * 1000);
        /* Another helper sent at the same time was faster: it runs now, and there is nothing to wait
         * for. (Its port looks like the old one's that is still stopping.) */
        now = owner_read();
        if (now != before && now != 0) {
            start_tracef("TAKEOVER another new helper %" PRIu64 " took over first", now);
            if (flag_read(&seen) && seen == my_id) (void)unlink(PS4UPLOAD_TAKEOVER_FLAG);
            return -1;
        }
        if (!takeover_port_answers(port)) {
            (void)id_write(PS4UPLOAD_TAKEOVER_OWNER, my_id);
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
