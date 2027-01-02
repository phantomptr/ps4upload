/* power.control {op:"tick"}: keeps the PS4 from resting by itself while the app works with it, by
 * telling the system that someone is there. It only starts the PS4's idle time again: putting it
 * to rest by hand still works.
 *
 * The app asks every two minutes during uploads, installs and copies, from every device that works
 * with this PS4. The call has NEVER run on a PS4 yet, so:
 *   - it is looked up at the first ask (nothing at helper start, no import): without it the answer
 *     is not_available and nothing else changes;
 *   - it runs at most once in TICK_EVERY_S;
 *   - a file marks the first call of a helper's run while it lasts. Found at the next start's first
 *     ask, that call ended the helper (or the PS4): the tick then stays off, and the log says so.
 * The caller holds the helper's one lock for Sony calls (apps.c).
 *
 * The app that asked can go away (its window is closed, the computer sleeps) while a job goes on here
 * by itself: a copy, a move, an unzip, a backup, Minion's installs, an upload the engine sends. So the
 * helper asks itself from then on, until its work is over (tick_carry_t). Only for an owner who chose
 * to keep this PS4 awake: nobody asked, nothing is carried on. */
#ifndef PS4UPLOAD_POWER_TICK_H
#define PS4UPLOAD_POWER_TICK_H

#include <stdint.h>

#define TICK_EVERY_S 45

typedef int (*power_tick_fn)(void);

typedef struct power_tick_ops {
    power_tick_fn (*find)(void); /* NULL: this PS4 has no such call */
    int64_t (*now_s)(void);      /* a clock that never goes back */
    const char *marker;          /* the first call's file */
} power_tick_ops_t;

typedef struct power_tick_state {
    power_tick_fn fn;
    int looked;       /* looked for the call already */
    int called;       /* it ran at least once */
    int64_t last_s;
} power_tick_state_t;

typedef enum { TICK_DONE, TICK_SKIPPED, TICK_NOT_AVAILABLE, TICK_REFUSED } power_tick_result_t;

/* `code`: what the PS4 answered (TICK_REFUSED only). */
power_tick_result_t power_tick(power_tick_state_t *st, const power_tick_ops_t *ops, int *code);

#define TICK_CARRY_EVERY_S 60
/* This long without an ask and without work, and the wish is over. (The app asks every 2 minutes.) */
#define TICK_CARRY_GAP_S 300
/* An install that got no further for this long does not keep the PS4 on. */
#define TICK_STUCK_S 900

typedef struct tick_carry {
    int on;
    int64_t seen_s;   /* the last ask, or the last look that found work */
    int64_t ticked_s;
} tick_carry_t;

/* An app asked for a tick. */
void tick_carry_asked(tick_carry_t *c, int64_t now_s);
/* Looked at every now and then: 1 when the helper should tick by itself now. `busy`: work runs here;
 * `resting`: the PS4 is on its way to rest or off, which is never held up. */
int tick_carry_due(tick_carry_t *c, int64_t now_s, int busy, int resting);

#endif
