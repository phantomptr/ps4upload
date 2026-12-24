/* Host test for wake.c: what the two clocks' movement says, and that each wake is counted once. */
#include <stdio.h>
#include <time.h>

#include "wake.h"

static int fails;
#define CHECK(cond)                                                    \
    do {                                                               \
        if (!(cond)) {                                                 \
            printf("FAIL %s:%d: %s\n", __FILE__, __LINE__, #cond);    \
            fails++;                                                   \
        }                                                              \
    } while (0)

int main(void) {
    int64_t r = (int64_t)time(NULL), m = 500;
    CHECK(wake_classify(1, 1, 0) == WAKE_STEADY);
    CHECK(wake_classify(8, 8, 0) == WAKE_STEADY); /* a busy console: both clocks alike */
    CHECK(wake_classify(600, 1, 0) == WAKE_REST_UNSURE);
    CHECK(wake_classify(600, 1, 1) == WAKE_REST);
    CHECK(wake_classify(5, 284, 0) == WAKE_REST); /* the monotonic clock counted the rest */
    CHECK(wake_classify(-3600, 1, 1) == WAKE_CLOCK_BACK);
    CHECK(wake_classify(1 + WAKE_GAP_S, 1, 0) == WAKE_STEADY);

    /* The first look has nothing to compare with. */
    CHECK(wake_look_at(r, m) == WAKE_STEADY && wake_count() == 0);
    CHECK(wake_look_at(r += 1, m += 1) == WAKE_STEADY && wake_count() == 0);
    CHECK(wake_look_at(r += 3600, m += 1) == WAKE_REST_UNSURE && wake_count() == 1);
    CHECK(wake_look_at(r += 1, m += 1) == WAKE_STEADY && wake_count() == 1);
    /* Set back: not a wake. */
    CHECK(wake_look_at(r -= 3600, m += 1) == WAKE_CLOCK_BACK && wake_count() == 1);
    /* Asked for by the app: sure, once. */
    wake_note_rest();
    CHECK(wake_look_at(r += 900, m += 1) == WAKE_REST && wake_count() == 2);
    CHECK(wake_look_at(r += 900, m += 1) == WAKE_REST_UNSURE && wake_count() == 3);

    /* One wake whose clocks jump one after the other counts once; a rest of its own counts. */
    CHECK(wake_look_at(r += 5, m += 167) == WAKE_REST && wake_count() == 4);
    CHECK(wake_look_at(r += 1, m += 1) == WAKE_STEADY);
    CHECK(wake_look_at(r += 171, m += 8) == WAKE_STEADY && wake_count() == 4);
    CHECK(wake_look_at(r += 171, m += 8) == WAKE_REST_UNSURE && wake_count() == 5); /* paid already */
    CHECK(wake_look_at(r += 5, m += 167) == WAKE_REST && wake_count() == 6);
    CHECK(wake_look_at(r += 900, m += 1) == WAKE_REST_UNSURE && wake_count() == 7); /* another length */

    /* Falling asleep: from the ask until the wake is seen, never for good. */
    {
        int64_t t;
        CHECK(!wake_falling_asleep()); /* the wake above ended the one before */
        wake_note_rest();
        t = wake_rest_asked();
        CHECK(wake_falling_asleep() && wake_falling_asleep_at(t) && wake_falling_asleep_at(t + 17));
        CHECK(wake_falling_asleep_at(t + WAKE_FALLING_S - 1) && !wake_falling_asleep_at(t + WAKE_FALLING_S));
        CHECK(!wake_falling_asleep_at(t - 5)); /* the clock was set back */
        wake_rest_refused();                   /* the PS4 said no */
        CHECK(!wake_falling_asleep() && !wake_falling_asleep_at(t));
        wake_note_rest();
        /* It woke (unsure only because this test's clock is far ahead of the ask's). */
        CHECK(wake_look_at(r += 900, m += 1) == WAKE_REST_UNSURE && !wake_falling_asleep());
    }
    if (fails) {
        printf("wake selftest: %d failure(s)\n", fails);
        return 1;
    }
    printf("wake selftest: ok\n");
    return 0;
}
