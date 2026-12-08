/* System notifications through libkernel's sceKernelSendNotificationRequest, the call the PS4
 * Payload SDK's hello_world sample uses. */
#include "notify.h"

#include <stdarg.h>
#include <stdio.h>
#include <string.h>

typedef struct notify_request {
    char useless1[45];
    char message[3075];
} notify_request_t;

int sceKernelSendNotificationRequest(int, notify_request_t *, size_t, int);

void notify(const char *msg) {
    static notify_request_t req; /* 3 KB: off the (small) thread stacks; calls are rare */
    static volatile int busy;
    if (__atomic_exchange_n(&busy, 1, __ATOMIC_ACQUIRE)) return; /* one at a time; a clash drops one */
    memset(&req, 0, sizeof req);
    snprintf(req.message, sizeof req.message, "%s", msg ? msg : "");
    (void)sceKernelSendNotificationRequest(0, &req, sizeof req, 0);
    __atomic_store_n(&busy, 0, __ATOMIC_RELEASE);
}

void notifyf(const char *fmt, ...) {
    char msg[512];
    va_list ap;
    va_start(ap, fmt);
    (void)vsnprintf(msg, sizeof msg, fmt, ap);
    va_end(ap);
    notify(msg);
}
