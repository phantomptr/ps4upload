/* The "still running" port: see life_port.h. */
#include "life_port.h"

#include <errno.h>
#include <fcntl.h>
#include <netinet/in.h>
#include <pthread.h>
#include <stdio.h>
#include <string.h>
#include <sys/socket.h>
#include <unistd.h>

#include "start_trace.h"

/* How long a start-up keeps trying to take the port from a helper that is still exiting. */
#define LIFE_PORT_TRY_MS 90000
#define LIFE_PORT_STEP_MS 500

static volatile int g_stop;
static volatile int g_fd = -1;

static int life_port_bind(void) {
    struct sockaddr_in a;
    int one = 1, fd = socket(AF_INET, SOCK_STREAM, 0);
    if (fd < 0) return -1;
    (void)fcntl(fd, F_SETFD, FD_CLOEXEC);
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

static void *life_port_main(void *arg) {
    int fd = -1, waited;
    (void)arg;
    for (waited = 0; waited <= LIFE_PORT_TRY_MS && !g_stop; waited += LIFE_PORT_STEP_MS) {
        fd = life_port_bind();
        if (fd >= 0) break;
        usleep(LIFE_PORT_STEP_MS * 1000);
    }
    if (fd < 0) {
        start_tracef("LIFE_PORT_FAILED port=%d errno=%d", LIFE_PORT, errno);
        return NULL;
    }
    g_fd = fd;
    if (g_stop) { /* stopped while binding */
        g_fd = -1;
        close(fd);
        return NULL;
    }
    start_tracef("LIFE_PORT_OPEN port=%d", LIFE_PORT);
    /* Accept and drop at once, so a full queue never looks like a closed port. */
    while (!g_stop) {
        int c = accept(fd, NULL, NULL);
        if (c >= 0) close(c);
        else if (errno != EINTR && errno != ECONNABORTED) usleep(100 * 1000);
    }
    return NULL;
}

void life_port_start(void) {
    pthread_t t;
    pthread_attr_t attr;
    pthread_attr_init(&attr);
    pthread_attr_setdetachstate(&attr, PTHREAD_CREATE_DETACHED);
    if (pthread_create(&t, &attr, life_port_main, NULL) != 0) start_trace("LIFE_PORT_NO_THREAD");
    pthread_attr_destroy(&attr);
}

void life_port_stop(void) {
    int fd = g_fd;
    g_stop = 1;
    if (fd >= 0) {
        g_fd = -1;
        (void)shutdown(fd, SHUT_RDWR); /* wakes the accept */
        close(fd);
        start_tracef("LIFE_PORT_CLOSED port=%d", LIFE_PORT);
    }
}
