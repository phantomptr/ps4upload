#ifndef PS4UPLOAD_CPU_USAGE_H
#define PS4UPLOAD_CPU_USAGE_H

#include <stddef.h>
#include <stdint.h>

/* CPU usage from the kernel's per-thread run times, with no ptrace and no probing.
 *
 * sceKernelGetCpuUsage fills an array of {state, tid, user time, system time} for the threads it
 * reports. Each logical CPU has an idle thread named "SceIdleCpu<N>": the share of a time window
 * that thread did NOT run is how busy CPU N was. A read takes one snapshot and compares it with the
 * one the read before took, so it never waits: the first read of a run only starts the count, and
 * reads closer together than CPUU_MIN_WINDOW_US get the last answer again. The answer is the average
 * over every idle thread found.
 *
 * Whether a payload process sees other processes' (and the kernel's) threads is not
 * known for every firmware: when the first read finds no idle thread, or a getter fails,
 * the method is switched off until the helper restarts and the caller keeps its old answer
 * (unavailable). After one good read a later failure is reported for that read only.
 *
 * One reader at a time (a second caller gets CPUU_BUSY at once). Not tested on a PS4 yet. */

#define CPUU_MAX_THREADS 3072   /* what the getter is told the array holds */
#define CPUU_SLACK       512    /* spare entries past that, in case it writes more than it is told */
#define CPUU_CPUS        16     /* logical CPUs */
#define CPUU_NAME_BYTES  256    /* zeroed buffer for a thread name (the name itself is < 32) */
#define CPUU_MIN_WINDOW_US 1000000  /* a shorter window is no new measurement */
#define CPUU_MAX_WINDOW_US 60000000 /* nor is one this old "now": the count starts over */
/* The idle-thread look-up stops (and the method is off for the session) after this many name
 * calls in a row that failed while no idle thread was found yet: never thousands of calls. */
#define CPUU_NAME_MAX_MISSES 32

/* One entry as the getter writes it (40 bytes). */
typedef struct {
    int32_t state;
    uint32_t tid;
    int64_t user_sec;
    int64_t user_usec;
    int64_t sys_sec;
    int64_t sys_usec;
} cpuu_thread_time_t;

_Static_assert(sizeof(cpuu_thread_time_t) == 40, "the getter's entry is 40 bytes");

/* How the read reaches the kernel; the helper passes the real calls, the host test a fake.
 * sample: fill `out` (cap entries) and set *count to how many it wrote; 0 = ok.
 * thread_name: the name of thread `tid` into `name` (CPUU_NAME_BYTES, zeroed); 0 = ok.
 * now_us: monotonic microseconds. */
typedef struct {
    int (*sample)(void *ctx, cpuu_thread_time_t *out, int cap, int *count);
    int (*thread_name)(void *ctx, uint32_t tid, char *name);
    int64_t (*now_us)(void *ctx);
    void *ctx;
} cpuu_ops_t;

enum {
    CPUU_OK = 0,
    CPUU_STARTED = 1,      /* the count just started: the next read has an answer */
    CPUU_UNSUPPORTED = -1, /* switched off for this helper session */
    CPUU_FAILED = -2,      /* this read gave nothing; the next one tries again */
    CPUU_BUSY = -3,        /* another read is running */
};

typedef struct {
    int state;                 /* CPUU_* */
    int avg_pct;               /* 0..100, or -1 */
    int cpus;                  /* idle threads measured */
    int cpu_pct[CPUU_CPUS];    /* by logical CPU; -1 = not measured */
} cpuu_result_t;

/* One usage read. Fills *out, returns out->state. */
int cpu_usage_read(const cpuu_ops_t *ops, cpuu_result_t *out);

/* "SceIdleCpu12" -> 12; anything else (or a CPU past CPUU_CPUS) -> -1. */
int cpuu_idle_cpu(const char *name);

/* A thread's user + system run time in microseconds; a negative or absurd field counts as 0. */
uint64_t cpuu_thread_us(const cpuu_thread_time_t *t);

/* Busy percent of one CPU whose idle thread ran (idle_after - idle_before) us in `elapsed_us`:
 * 0..100, or -1 when the numbers cannot be a measurement. */
int cpuu_busy_pct(uint64_t idle_before_us, uint64_t idle_after_us, uint64_t elapsed_us);

/* Host tests only: forget the idle threads found and switch the method back on. */
void cpu_usage_reset(void);

#endif /* PS4UPLOAD_CPU_USAGE_H */
