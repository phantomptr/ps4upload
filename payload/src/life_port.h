/* The "still running" port (9121), as in PS5Upload's helper. Open from start-up until the process
 * is gone: nothing closes it, the kernel does when the process ends. The app waits for it to close
 * before it sends a new helper, because the AVA1 port (9120) closes when the stop begins, seconds
 * before the process is really gone. */
#ifndef PS4UPLOAD_LIFE_PORT_H
#define PS4UPLOAD_LIFE_PORT_H

#include "config.h"

#define LIFE_PORT PS4UPLOAD_LIFE_PORT

/* Binds and serves the port on its own thread. A predecessor still holding it (a helper that is
 * still exiting) is waited for in the background; nothing else waits on this. */
void life_port_start(void);

#endif
