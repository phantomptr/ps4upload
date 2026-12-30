/* System notifications through libkernel's sceKernelSendNotificationRequest, the call the PS4
 * Payload SDK's hello_world sample uses (and the helper's pairing code has used from the start).
 * Each one shown is also kept in the helper's own list (notify_ring.h) for notif.list, except the
 * pairing code (notify_pair_code): that one is only shown. */
#include "notify.h"

#include <pthread.h>
#include <stdarg.h>
#include <stdio.h>
#include <string.h>
#include <time.h>

#include "notify_ring.h"

typedef struct notify_request {
    char useless1[45];
    char message[3075];
} notify_request_t;

int sceKernelSendNotificationRequest(int, notify_request_t *, size_t, int);

static pthread_mutex_t g_mu = PTHREAD_MUTEX_INITIALIZER;

/* The toast on the screen, and nothing else. */
static int show(const char *msg) {
    static notify_request_t req; /* 3 KB: off the (small) thread stacks; one call at a time */
    int rc;
    pthread_mutex_lock(&g_mu);
    memset(&req, 0, sizeof req);
    snprintf(req.message, sizeof req.message, "%s", msg ? msg : "");
    rc = sceKernelSendNotificationRequest(0, &req, sizeof req, 0);
    pthread_mutex_unlock(&g_mu);
    return rc;
}

int notify(const char *msg) {
    int rc = show(msg);
    notify_ring_add(msg ? msg : "", (uint64_t)time(NULL));
    return rc;
}

int notify_pair_code(const char *peer_name, uint32_t code) {
    char msg[512];
    snprintf(msg, sizeof msg, "PS4Upload pairing: enter %06u in the app (%s)", (unsigned)code, peer_name ? peer_name : "");
    return show(msg);
}

void notifyf(const char *fmt, ...) {
    char msg[512];
    va_list ap;
    va_start(ap, fmt);
    (void)vsnprintf(msg, sizeof msg, fmt, ap);
    va_end(ap);
    (void)notify(msg);
}
