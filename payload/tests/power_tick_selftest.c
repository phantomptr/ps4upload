/* Host self-test for power_tick.c: looked up once and only when asked, at most one call in a
 * while, and off for good when the first call once ended the helper. */
#include "power_tick.h"

#include <stdio.h>
#include <unistd.h>

static int failures;
#define CHECK(c)                                                         \
    do {                                                                 \
        if (!(c)) {                                                      \
            fprintf(stderr, "FAIL %s:%d: %s\n", __FILE__, __LINE__, #c); \
            failures++;                                                  \
        }                                                                \
    } while (0)

void start_trace(const char *stage) { (void)stage; }
void start_tracef(const char *fmt, ...) { (void)fmt; }

static int64_t g_now = 1000;
static int64_t now_s(void) { return g_now; }

static int calls, finds, answer, marked;
/* Run from payload/, as the Makefile does. */
static const char marker[] = "build/host/power-tick-first";
static int tick(void) {
    calls++;
    marked = access(marker, F_OK) == 0;
    return answer;
}
static power_tick_fn find_it(void) { finds++; return tick; }
static power_tick_fn find_none(void) { finds++; return NULL; }

int main(void) {
    power_tick_ops_t ops = { find_it, now_s, marker };
    power_tick_ops_t none = { find_none, now_s, marker };
    power_tick_state_t st = { 0 }, st2 = { 0 }, st3 = { 0 };
    int code = -1;
    FILE *f;
    (void)unlink(marker);

    /* The first call is marked while it runs, and only then. */
    CHECK(power_tick(&st, &ops, &code) == TICK_DONE && code == 0);
    CHECK(calls == 1 && marked && access(marker, F_OK) != 0);
    /* Several devices ask: one call. */
    g_now += TICK_EVERY_S - 1;
    CHECK(power_tick(&st, &ops, &code) == TICK_SKIPPED && calls == 1);
    g_now += 1;
    CHECK(power_tick(&st, &ops, &code) == TICK_DONE && calls == 2 && !marked);
    CHECK(finds == 1);
    g_now += TICK_EVERY_S;
    answer = (int)0x80a10001;
    CHECK(power_tick(&st, &ops, &code) == TICK_REFUSED && code == answer);
    answer = 0;

    /* Not on this PS4: asked for once, nothing made. */
    finds = 0;
    CHECK(power_tick(&st2, &none, &code) == TICK_NOT_AVAILABLE);
    CHECK(power_tick(&st2, &none, &code) == TICK_NOT_AVAILABLE && finds == 1);
    CHECK(access(marker, F_OK) != 0);

    /* The helper ended in an earlier run's first call: never called again. */
    f = fopen(marker, "w");
    CHECK(f != NULL);
    if (f) fclose(f);
    calls = 0;
    CHECK(power_tick(&st3, &ops, &code) == TICK_NOT_AVAILABLE);
    g_now += 1000;
    CHECK(power_tick(&st3, &ops, &code) == TICK_NOT_AVAILABLE && calls == 0);
    CHECK(access(marker, F_OK) == 0);

    /* The helper goes on by itself for an app that went away, as long as its work lasts. */
    {
        tick_carry_t c = { 0 };
        int64_t t = 5000;
        int n = 0, i;
        for (i = 0; i < 600; i++) n += tick_carry_due(&c, t + i, 1, 0);
        CHECK(n == 0); /* nobody asked for it: never */
        tick_carry_asked(&c, t);
        for (i = 0; i < 6 * 3600; i++) n += tick_carry_due(&c, t + i, 1, 0); /* six hours of a copy, no app */
        CHECK(n >= 6 * 59 && n <= 6 * 60);
        t += i;
        CHECK(!tick_carry_due(&c, t + 100, 0, 0) && tick_carry_due(&c, t + 200, 1, 0)); /* the next job soon after */
        t += 200;
        CHECK(!tick_carry_due(&c, t + TICK_CARRY_GAP_S + 1, 0, 0)); /* the work is over, and so is the wish */
        CHECK(!tick_carry_due(&c, t + TICK_CARRY_GAP_S + 100, 1, 0));
        tick_carry_asked(&c, t);
        CHECK(!tick_carry_due(&c, t + 100, 1, 1) && !tick_carry_due(&c, t + 200, 1, 0)); /* rest was asked for */
    }

    (void)unlink(marker);
    if (failures) return 1;
    printf("power_tick_selftest: OK\n");
    return 0;
}
