/* Single instance. A new helper that finds port 9130 answering writes its instance id to
 * /data/ps4upload/takeover; the running helper's watch thread reads the flag once a second and,
 * seeing an id that is not its own, stops cleanly (the same path as node.shutdown). The new helper
 * waits up to TAKEOVER_WAIT_MS for 9130 to go quiet and, if it does not, exits without touching
 * anything (it never kills the other process). */
#ifndef PS4UPLOAD_TAKEOVER_H
#define PS4UPLOAD_TAKEOVER_H

#include <stdint.h>

#define TAKEOVER_WAIT_MS 15000
/* The same once the running helper has said it is stopping (it removes the flag): a slow network
 * share or an uninstall can hold it that long. */
#define TAKEOVER_STOPPING_MS 90000

/* A fresh, nonzero id for this process. */
uint64_t takeover_instance_id(void);
/* 1 when something accepts a TCP connection on 127.0.0.1:port. */
int takeover_port_answers(int port);
/* 0: the port is free (or became free after asking); -1: another helper still holds it. */
int takeover_claim(uint64_t my_id, int port);
/* Starts the watch thread: a flag naming another id calls on_replaced() once. */
void takeover_watch_start(uint64_t my_id, void (*on_replaced)(void));
/* Ends the watch thread and waits for it to be gone (at most 2 s; part of a stop). */
void takeover_watch_stop(void);

#endif
