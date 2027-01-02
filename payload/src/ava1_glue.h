/* AVA1 on the PS4: the server on 9130, its trust store under /data/ps4upload/ava, and the RPC
 * table of this helper. */
#ifndef PS4UPLOAD_AVA1_GLUE_H
#define PS4UPLOAD_AVA1_GLUE_H

#include <stdint.h>

#define STARTUP_FRESH 1    /* same numbers as PS5Upload's NodeStatus.startup_reason */
#define STARTUP_TAKEOVER 2

typedef struct {
    uint64_t instance_id;
    uint64_t started_at_unix;
    uint16_t startup_reason;
    int elevated;
    char firmware[16];
    /* node.shutdown: called on its own thread ~300 ms after the reply went out. */
    void (*request_stop)(void);
} glue_cfg_t;

/* Starts the AVA1 server (and its data layer). 0, or a negative errno (-EADDRINUSE: another
 * process holds 9130). */
int ava1_payload_start(const glue_cfg_t *cfg);
/* The longest a stop waits for a console call in flight (a game launch, an installer call). */
#define STOP_SONY_WAIT_MS 60000
/* Whether such a call runs right now. */
int ava1_payload_sony_busy(void);
/* Whether work goes on here that a PS4 at rest would stop: a transfer, a copy, a job of job.run, a package
 * served to the installer, Minion's save backups. */
int ava1_payload_working(void);
/* Stops accepting, lets sessions and RPC workers finish (wait_ms, and up to STOP_SONY_WAIT_MS for
 * one in a console call), flushes and stops the data layer. Safe to call once. */
void ava1_payload_stop(int wait_ms);

#endif
