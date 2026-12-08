/* The "still running" port (9131), as in PS5Upload's helper. Open from start-up until the stop has
 * finished: the app waits for it to close before it sends a new helper, because the AVA1 port
 * (9130) closes when the stop begins, seconds before the helper is really done. The helper may run
 * inside a process it shares with other payloads (GoldHEN's loader), where the process never ends,
 * so the stop closes it explicitly (life_port_stop). */
#ifndef PS4UPLOAD_LIFE_PORT_H
#define PS4UPLOAD_LIFE_PORT_H

#include "config.h"

#define LIFE_PORT PS4UPLOAD_LIFE_PORT

/* Binds and serves the port on its own thread. A predecessor still holding it (a helper that is
 * still exiting) is waited for in the background; nothing else waits on this. */
void life_port_start(void);
/* Closes the port and ends its thread (the last step of a stop). */
void life_port_stop(void);

#endif
