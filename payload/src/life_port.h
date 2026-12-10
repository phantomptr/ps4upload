/* The "still running" port (9131), as in PS5Upload's helper. Open from start-up until the stop has
 * finished: the app waits for it to close before it sends a new helper, because the AVA1 port
 * (9130) closes when the stop begins, seconds before the helper is really done. The helper may run
 * inside a process it shares with other payloads (GoldHEN's loader), where the process never ends,
 * so the stop closes it explicitly (life_port_stop). After a wake from rest mode (wake.h) it is
 * closed and bound again at once: its listener can come back deaf.
 *
 * Each connection gets one line, LIFE_PORT_LINE, and is closed: the app's search of the network
 * reads the version from it, and an app this helper has not let in yet learns that it can be
 * allowed (a helper from before the device list says nothing, and has to be sent again). */
#ifndef PS4UPLOAD_LIFE_PORT_H
#define PS4UPLOAD_LIFE_PORT_H

#include <errno.h>

#include "config.h"

#define LIFE_PORT PS4UPLOAD_LIFE_PORT
#define LIFE_PORT_LINE "PS4Upload " PS4UPLOAD_VERSION "\n"

/* Binds and serves the port on its own thread. A predecessor still holding it (a helper that is
 * still exiting) is waited for in the background; nothing else waits on this. */
void life_port_start(void);
/* Closes the port and ends its thread (the last step of a stop). */
void life_port_stop(void);

/* When the port cannot be taken it is tried again this often for as long as the helper runs, with a
 * line in the log at most every LIFE_PORT_LOG_EVERY_MS. */
#define LIFE_PORT_RETRY_MS 5000
#define LIFE_PORT_LOG_EVERY_MS (5 * 60 * 1000)
/* poll said a connection waits but accept found none: wait this long before polling again, so a
 * listener that keeps saying "ready" never spins. */
#define LIFE_PORT_EMPTY_ACCEPT_MS 50

/* Host-tested: whether to log a failure now (now_ms monotonic, *last_ms the last line's, 0 none). */
static inline int life_port_log_due(long long now_ms, long long *last_ms) {
    if (*last_ms != 0 && now_ms - *last_ms < LIFE_PORT_LOG_EVERY_MS) return 0;
    *last_ms = now_ms != 0 ? now_ms : 1;
    return 1;
}

/* Host-tested: after accept failed with errno e, how long to wait (ms), and whether it counts
 * toward a listener that keeps failing. A connection gone in between or a signal does not. */
static inline int life_port_accept_backoff_ms(int e, int *failing) {
    *failing = 0;
    if (e == EINTR) return 0;
    if (e == EAGAIN || e == EWOULDBLOCK || e == ECONNABORTED) return LIFE_PORT_EMPTY_ACCEPT_MS;
    *failing = 1;
    return 100;
}

#endif
