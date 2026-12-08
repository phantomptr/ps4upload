/* System notifications through libkernel's sceKernelSendNotificationRequest, the call the PS4
 * Payload SDK's hello_world sample uses (and the helper's pairing code has used from the start).
 * Each one shown is also kept in the helper's own list (notify_ring.h) for notif.list. */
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

int notify(const char *msg) {
    static notify_request_t req; /* 3 KB: off the (small) thread stacks; one call at a time */
    int rc;
    pthread_mutex_lock(&g_mu);
    memset(&req, 0, sizeof req);
    snprintf(req.message, sizeof req.message, "%s", msg ? msg : "");
    rc = sceKernelSendNotificationRequest(0, &req, sizeof req, 0);
    pthread_mutex_unlock(&g_mu);
    notify_ring_add(msg ? msg : "", (uint64_t)time(NULL));
    return rc;
}

void notifyf(const char *fmt, ...) {
    char msg[512];
    va_list ap;
    va_start(ap, fmt);
    (void)vsnprintf(msg, sizeof msg, fmt, ap);
    va_end(ap);
    (void)notify(msg);
}
