#include "power_tick.h"

#include <errno.h>
#include <fcntl.h>
#include <unistd.h>

#include "start_trace.h"

/* 0: the first call may run, and is marked. */
static int mark_first(const char *path) {
    int fd = open(path, O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW, 0600);
    if (fd < 0) {
        if (errno == EEXIST)
            start_tracef("SONY power tick left off: an earlier first one never came back (remove %s to try again)", path);
        else
            start_tracef("SONY power tick left off: %s could not be made", path);
        return -1;
    }
    (void)fsync(fd);
    (void)close(fd);
    return 0;
}

power_tick_result_t power_tick(power_tick_state_t *st, const power_tick_ops_t *ops, int *code) {
    int64_t now = ops->now_s();
    int first, rc;
    *code = 0;
    if (!st->looked) {
        st->looked = 1;
        st->fn = ops->find();
        start_tracef("SONY power tick call %s", st->fn ? "found" : "not found");
    }
    if (!st->fn) return TICK_NOT_AVAILABLE;
    if (st->called && now - st->last_s < TICK_EVERY_S) return TICK_SKIPPED;
    first = !st->called;
    if (first) {
        if (mark_first(ops->marker) != 0) {
            st->fn = 0;
            return TICK_NOT_AVAILABLE;
        }
        start_trace("SONY power tick begin");
    }
    st->called = 1;
    st->last_s = now;
    rc = st->fn();
    if (first) {
        (void)unlink(ops->marker);
        start_tracef("SONY power tick end rc=0x%x", (unsigned)rc);
    }
    *code = rc;
    return rc == 0 ? TICK_DONE : TICK_REFUSED;
}

void tick_carry_asked(tick_carry_t *c, int64_t now_s) {
    c->on = 1;
    c->seen_s = c->ticked_s = now_s;
}

int tick_carry_due(tick_carry_t *c, int64_t now_s, int busy, int resting) {
    if (!c->on) return 0;
    if (resting || (!busy && now_s - c->seen_s > TICK_CARRY_GAP_S)) {
        c->on = 0;
        return 0;
    }
    if (!busy) return 0;
    c->seen_s = now_s;
    if (now_s - c->ticked_s < TICK_CARRY_EVERY_S) return 0;
    c->ticked_s = now_s;
    return 1;
}
