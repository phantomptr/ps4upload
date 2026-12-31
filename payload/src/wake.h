/* Noticing that the PS4 woke from rest mode.
 *
 * Nothing tells a payload "the console rested": the helper is frozen with the rest of it, and its
 * listening sockets can come back deaf. What shows is the clocks, looked at every second or so
 * (the "still running" port's thread, life_port.c): after a rest one of them jumped. Whoever holds a
 * listener or a connection compares wake_count() with the count it last saw. Not tested on a PS4 yet. */
#ifndef PS4UPLOAD_WAKE_H
#define PS4UPLOAD_WAKE_H

#include <stdint.h>

/* The wall clock this far ahead of the monotonic one across one look: the process was frozen while
 * the monotonic clock stood still, or the clock was set forward. */
#define WAKE_GAP_S 10
/* The monotonic clock moving this far across one look: frozen, with that clock counting the rest. */
#define WAKE_FROZEN_S 60
/* A rest this helper asked for counts as a sign of rest for this long. */
#define WAKE_REST_SIGN_S 180

enum {
    WAKE_STEADY = 0,
    WAKE_REST = 1,        /* frozen: a rest, for sure */
    WAKE_REST_UNSURE = 2, /* the wall clock ran ahead: a rest, or a clock set forward. Taken as a wake:
                           * binding a listener again after a clock change is harmless */
    WAKE_CLOCK_BACK = 3,  /* the wall clock was set back: never a rest */
};

/* What the clocks' movement across one look (seconds) says. rest_sign: a rest was asked for here. */
static inline int wake_classify(int64_t real_s, int64_t mono_s, int rest_sign) {
    int64_t gap = real_s - mono_s;
    if (mono_s > WAKE_FROZEN_S) return WAKE_REST;
    if (gap > WAKE_GAP_S) return rest_sign ? WAKE_REST : WAKE_REST_UNSURE;
    if (gap < -WAKE_GAP_S) return WAKE_CLOCK_BACK;
    return WAKE_STEADY;
}

/* A wake can show on the monotonic clock at once and on the wall clock only seconds later (seen on a PS5:
 * +167 s, then +171 s six seconds on). `owed_s`: how far the wall clock was behind at that wake,
 * `since_s`: how long ago it was. A wall clock that now runs ahead by the same amount catches up with
 * that rest and is no second one. */
#define WAKE_CATCH_UP_S 60
#define WAKE_CATCH_UP_SLACK_S 15
static inline int wake_catches_up(int saw, int64_t real_s, int64_t mono_s, int64_t owed_s, int64_t since_s) {
    int64_t off = real_s - mono_s - owed_s;
    return saw == WAKE_REST_UNSURE && owed_s > 0 && since_s < WAKE_CATCH_UP_S && off <= WAKE_CATCH_UP_SLACK_S &&
           off >= -WAKE_CATCH_UP_SLACK_S;
}

/* One look at the clocks; from one thread only, every few seconds at most (a minute between two
 * looks would read as a rest). Returns what it saw (WAKE_*). */
int wake_look(void);
/* Called at each wake, before a line about it is written (rest_quiet.h). Set before the first look. */
void wake_on_wake(void (*fn)(int64_t mono_s));
/* [wake_look] with the clocks given (the host test). */
int wake_look_at(int64_t real_s, int64_t mono_s);
/* Wakes seen since the helper started. Any thread. */
unsigned wake_count(void);
/* Rest mode, a restart or power-off was asked for through this helper. Any thread. */
void wake_note_rest(void);
/* The PS4 said no to it: nothing is falling asleep. Any thread. */
void wake_rest_refused(void);
/* After a rest, a restart or power-off was asked for the PS4 shuts down piece by piece for some 20 seconds, with this helper
 * still running and answering. A PS4 Pro (9.00) that was given work then dropped off the network and
 * needed its power button. So from the ask until a wake is seen the helper takes on nothing new
 * (ava1_glue.c, minion_server.c, minion_queue.c); what runs may finish. At most this long: a rest the PS4 never went into must
 * not leave a helper that refuses everything. */
#define WAKE_FALLING_S 90
/* Whether the PS4 is on its way into rest mode, or off. Any thread. */
int wake_falling_asleep(void);
/* [wake_falling_asleep] with the wall clock given (the host test). */
int wake_falling_asleep_at(int64_t real_s);
/* When it did (wall seconds), 0 when it has not or the console has woken since. Any thread. */
int64_t wake_rest_asked(void);

#endif
