/* Host test for takeover.c: two new helpers sent at once. One takes over, the other ends at once instead
 * of waiting for the winner's port to go quiet. */
#include "takeover.h"

#include <arpa/inet.h>
#include <pthread.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <time.h>
#include <unistd.h>

#include "config.h"

static int fails, g_port;
#define CHECK(c) do { if (!(c)) { printf("FAIL %s:%d: %s\n", __FILE__, __LINE__, #c); fails++; } } while (0)

void start_trace(const char *s) { printf("  %s\n", s); }
void start_tracef(const char *f, ...) {
    va_list a;
    va_start(a, f);
    printf("  ");
    vprintf(f, a);
    printf("\n");
    va_end(a);
}
int ava1_platform_random(uint8_t *b, size_t n) { while (n--) *b++ = (uint8_t)rand(); return 0; }

static int64_t ms(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (int64_t)t.tv_sec * 1000 + t.tv_nsec / 1000000;
}
static int serve(void) {
    struct sockaddr_in a;
    socklen_t l = sizeof a;
    int one = 1, fd = socket(AF_INET, SOCK_STREAM, 0);
    memset(&a, 0, sizeof a);
    a.sin_family = AF_INET;
    a.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    a.sin_port = htons((uint16_t)g_port);
    setsockopt(fd, SOL_SOCKET, SO_REUSEADDR, &one, sizeof one);
    if (bind(fd, (struct sockaddr *)&a, sizeof a) != 0 || listen(fd, 64) != 0) { close(fd); return -1; }
    getsockname(fd, (struct sockaddr *)&a, &l);
    g_port = ntohs(a.sin_port);
    return fd;
}

typedef struct { uint64_t id; int rc, fd; int64_t took; } newer_t;
static void *newer(void *p) {
    newer_t *n = p;
    int64_t t = ms();
    n->rc = takeover_claim(n->id, g_port);
    n->took = ms() - t;
    n->fd = n->rc == 0 ? serve() : -1; /* the winner serves at once, as the real one does */
    return NULL;
}
static int g_old;
/* A stop that takes longer than a new helper waits for one that says nothing. */
static void *old_ends(void *p) {
    (void)p;
    usleep(5000 * 1000);
    close(g_old);
    return NULL;
}
static void old_stops_slowly(void) {
    pthread_t t;
    if (pthread_create(&t, NULL, old_ends, NULL) == 0) pthread_detach(t);
}

/* A helper's "still running" port: 0 hangs up at once, 1 says its line first. */
static void *life(void *p) {
    int fd = *(int *)p, line = *((int *)p + 1), c = accept(fd, NULL, NULL);
    if (line) (void)!write(c, "PS4Upload 1\n", 12);
    close(c);
    return NULL;
}

/* A helper that the PS4 stopped where it stood: its port takes connections, nobody serves them. */
static void silent_holder(void) {
    int keep = g_port, i, a[2];
    pthread_t t;
    g_port = 0;
    a[0] = serve();
    CHECK(a[0] >= 0 && takeover_port_answers(g_port)); /* what made it look like a running one */
    CHECK(takeover_holder_silent(g_port) == 1);
    close(a[0]);
    CHECK(takeover_holder_silent(g_port) == 0); /* closed: nothing is known */
    for (i = 0; i < 2; i++) {
        g_port = 0;
        a[0] = serve();
        a[1] = i;
        pthread_create(&t, NULL, life, a);
        CHECK(takeover_holder_silent(g_port) == 0);
        pthread_join(t, NULL);
        close(a[0]);
    }
    g_port = keep;
}

static void old_stops(void) { usleep(300 * 1000); close(g_old); }

int main(void) {
    newer_t a = { .id = 22 }, b = { .id = 33 };
    pthread_t ta, tb;
    (void)unlink(PS4UPLOAD_TAKEOVER_FLAG);
    (void)unlink(PS4UPLOAD_TAKEOVER_OWNER);
    g_old = serve();
    CHECK(g_old >= 0);
    takeover_watch_start(11, old_stops);
    pthread_create(&ta, NULL, newer, &a);
    usleep(2000);
    pthread_create(&tb, NULL, newer, &b);
    pthread_join(ta, NULL);
    pthread_join(tb, NULL);
    /* Exactly one serves (when both saw the port free in the same moment, only one could bind it). */
    CHECK((a.fd >= 0) + (b.fd >= 0) == 1);
    CHECK(a.took < 6000 && b.took < 6000);
    CHECK(takeover_port_answers(g_port));
    /* One alone, with nothing running: at once. */
    close(a.fd >= 0 ? a.fd : b.fd);
    CHECK(takeover_claim(44, g_port) == 0);
    /* The same helper file sent again later takes over from it. */
    g_old = serve();
    takeover_watch_start(44, old_stops);
    CHECK(takeover_claim(55, g_port) == 0);
    /* Two sent during a long stop: the first one's request is what the old helper stops for, the second
     * one's stays unread. One of them takes over; never both giving up. */
    a = (newer_t){ .id = 66 };
    b = (newer_t){ .id = 77 };
    (void)unlink(PS4UPLOAD_TAKEOVER_FLAG);
    g_old = serve();
    takeover_watch_start(55, old_stops_slowly);
    pthread_create(&ta, NULL, newer, &a);
    usleep(1700 * 1000);
    pthread_create(&tb, NULL, newer, &b);
    pthread_join(ta, NULL);
    pthread_join(tb, NULL);
    CHECK((a.fd >= 0) + (b.fd >= 0) == 1);
    silent_holder();
    if (fails) { printf("takeover selftest: %d failure(s)\n", fails); return 1; }
    printf("takeover selftest: ok\n");
    return 0;
}
