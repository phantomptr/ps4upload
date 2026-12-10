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
    if (fails) {
        printf("wake selftest: %d failure(s)\n", fails);
        return 1;
    }
    printf("wake selftest: ok\n");
    return 0;
}
