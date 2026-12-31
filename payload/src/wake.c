/* Noticing a wake from rest mode: see wake.h. */
#include "wake.h"

#include <stdio.h>
#include <time.h>

static unsigned g_wakes;       /* __atomic */
static int64_t g_rest_asked_s; /* __atomic: wall clock, 0 = never */
static int g_have;
static void (*g_on_wake)(int64_t mono_s);
static int64_t g_real, g_mono;
static int64_t g_owed, g_woke_mono; /* wake_catches_up */

static int64_t clock_s(clockid_t id) {
    struct timespec ts;
    if (clock_gettime(id, &ts) != 0) return 0;
    return (int64_t)ts.tv_sec;
}

void wake_on_wake(void (*fn)(int64_t mono_s)) { g_on_wake = fn; }

unsigned wake_count(void) { return __atomic_load_n(&g_wakes, __ATOMIC_ACQUIRE); }

void wake_note_rest(void) { __atomic_store_n(&g_rest_asked_s, clock_s(CLOCK_REALTIME), __ATOMIC_RELEASE); }

void wake_rest_refused(void) { __atomic_store_n(&g_rest_asked_s, (int64_t)0, __ATOMIC_RELEASE); }

int wake_falling_asleep_at(int64_t real_s) {
    int64_t asked = wake_rest_asked();
    /* (A clock set back since: nothing can be said, so nothing is held back.) */
    return asked != 0 && real_s >= asked && real_s - asked < WAKE_FALLING_S;
}

int wake_falling_asleep(void) { return wake_falling_asleep_at(clock_s(CLOCK_REALTIME)); }

int64_t wake_rest_asked(void) { return __atomic_load_n(&g_rest_asked_s, __ATOMIC_ACQUIRE); }

int wake_look_at(int64_t real_s, int64_t mono_s) {
    int64_t dr = real_s - g_real, dm = mono_s - g_mono;
    int64_t asked = __atomic_load_n(&g_rest_asked_s, __ATOMIC_ACQUIRE);
    int sign = asked != 0 && g_real - asked <= WAKE_REST_SIGN_S, saw = WAKE_STEADY;
    if (g_have) saw = wake_classify(dr, dm, sign);
    g_have = 1;
    g_real = real_s;
    g_mono = mono_s;
    if (wake_catches_up(saw, dr, dm, g_owed, mono_s - g_woke_mono)) {
        g_owed = 0;
        fprintf(stderr, "[power] the clock caught up %lld s with the rest just over\n", (long long)(dr - dm));
        return WAKE_STEADY;
    }
    if (saw == WAKE_REST || saw == WAKE_REST_UNSURE) {
        g_owed = dm > dr ? dm - dr : 0;
        g_woke_mono = mono_s;
        if (g_on_wake) g_on_wake(mono_s);
        unsigned n = __atomic_add_fetch(&g_wakes, 1, __ATOMIC_ACQ_REL);
        __atomic_store_n(&g_rest_asked_s, (int64_t)0, __ATOMIC_RELEASE);
        fprintf(stderr, "[power] woke from rest after %lld s%s (wake %u)\n", (long long)(dr > dm ? dr : dm),
                saw == WAKE_REST ? "" : " (unsure: the clock may have been set forward)", n);
    } else if (saw == WAKE_CLOCK_BACK) {
        fprintf(stderr, "[power] the clock was set back %lld s\n", (long long)(dm - dr));
    }
    return saw;
}

int wake_look(void) { return wake_look_at(clock_s(CLOCK_REALTIME), clock_s(CLOCK_MONOTONIC)); }
