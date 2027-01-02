/* Games and the console: app.launch, app.lifecycle, fs.volumes, power.control (apps.h).
 *
 * All four are MgmtText methods: a small JSON object in, one out. Sony calls are serialized by
 * one lock, as in PS5Upload's helper (concurrent user-service/launcher calls took its host
 * process down).
 *
 * Launch and close use the PS4 launcher as PS4 payload launchers do: sceLncUtilInitialize once,
 * sceLncUtilLaunchApp(title, NULL, 24-byte parameter with the foreground user) -> app id 0x6000xxxx,
 * sceLncUtilKillApp(app id) then a wait of up to 5 s for the game to be gone. One game at a time.
 * The first version (2026-12-08) used sceSystemServiceLaunchApp with a 32-byte PS5-style
 * parameter: the game started, ShellUI wrote core dumps, the close never returned and the PS4
 * went down. The likely cause is that call treating the helper as an app asking for a launch.
 * This route is NOT tried on a PS4 yet: the app keeps Launch/Close hidden. */
#include "apps.h"

#include <errno.h>
#include <pthread.h>
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mount.h>
#include <sys/param.h>
#include <sys/sysctl.h>
#include <sys/time.h>
#include <sys/ucred.h>
#include <time.h>
#include <unistd.h>

#include "config.h"
#include "cpu_usage.h"
#include "drive_ids.h"
#include "mounts.h"
#include "path_policy.h"
#include "plog.h"
#include "proc_list.h"
#include "power_tick.h"
#include "start_trace.h"
#include "rest_quiet.h"
#include "wake.h"

int sceUserServiceInitialize(void *params);
int sceUserServiceGetForegroundUser(int32_t *user_id);
int sceSystemServiceGetAppIdOfBigApp(void);
int sceSystemServiceRequestReboot(void);
int sceSystemServiceRequestPowerOff(void);
int sceSystemStateMgrEnterStandby(void);
int sceKernelGetCpuTemperature(int *celsius);
int sceKernelGetSocSensorTemperature(int sensor, int *celsius);

static pthread_mutex_t g_sony = PTHREAD_MUTEX_INITIALIZER;

/* The PS4 launcher's parameter: 24 bytes, a 64-bit check flag at 0x10 (as PS4 payload
 * launchers use it). 0.0.1's first try used a 32-byte PS5-style layout with
 * sceSystemServiceLaunchApp, and ShellUI crashed after the game started (2026-12-08). */
typedef struct lnc_param {
    uint32_t size;          /* 24 */
    int32_t user_id;        /* the foreground user */
    uint32_t app_attr;      /* 0 */
    uint32_t crash_report;  /* 0 */
    uint64_t check_flag;    /* 2: skip the system update check */
} lnc_param_t;
_Static_assert(sizeof(lnc_param_t) == 24, "the PS4 launcher's parameter is 24 bytes");

typedef struct app_info {
    uint32_t app_id;
    uint64_t unknown1;
    char title_id[14];
    char unknown2[0x3c];
} app_info_t;

int sceLncUtilInitialize(void);
int sceLncUtilLaunchApp(const char *title_id, const char **argv, lnc_param_t *param);
int sceLncUtilKillApp(uint32_t app_id);
int sceLncUtilGetAppId(const char *title_id);
int sceKernelGetAppInfo(pid_t pid, app_info_t *info);

/* Under g_sony. Once: the launcher library, and what identity this process carries (logged). */
static void lnc_ready(void) {
    static int done;
    app_info_t ai;
    int rc;
    if (done) return;
    done = 1;
    memset(&ai, 0, sizeof ai);
    rc = sceKernelGetAppInfo(getpid(), &ai);
    ai.title_id[sizeof ai.title_id - 1] = 0;
    start_tracef("SONY own app info rc=0x%x app_id=0x%x title=%s", (unsigned)rc, ai.app_id, ai.title_id);
    start_trace("SONY lnc init begin");
    rc = sceLncUtilInitialize();
    start_tracef("SONY lnc init end rc=0x%x", (unsigned)rc);
}

static int reply(uint8_t *out, size_t cap, size_t *out_len, const char *fmt, ...) __attribute__((format(printf, 4, 5)));
static int reply(uint8_t *out, size_t cap, size_t *out_len, const char *fmt, ...) {
    va_list ap;
    int n;
    va_start(ap, fmt);
    n = vsnprintf((char *)out, cap, fmt, ap);
    va_end(ap);
    if (n < 0 || (size_t)n >= cap) return -1;
    *out_len = (size_t)n;
    return 0;
}

static int foreground_user(void) {
    static int inited;
    int32_t u = -1;
    if (!inited) {
        int rc = sceUserServiceInitialize(NULL);
        /* 0x80960003: already initialized (by the loader or another payload): fine. */
        inited = rc == 0 || (unsigned)rc == 0x80960003u;
        if (!inited) PLOG(PLOG_WARN, PLOG_GAMES, "sceUserServiceInitialize rc=0x%x", (unsigned)rc);
    }
    if (sceUserServiceGetForegroundUser(&u) != 0) return -1;
    return (u > 0 && (uint32_t)u != 0xFFFFFFFFu) ? u : -1;
}

void apps_sony_lock(void) { pthread_mutex_lock(&g_sony); }
void apps_sony_unlock(void) { pthread_mutex_unlock(&g_sony); }

int apps_sony_busy(void) {
    if (pthread_mutex_trylock(&g_sony) != 0) return 1;
    pthread_mutex_unlock(&g_sony);
    return 0;
}

/* The PS4's answer to "which app is in front", under g_sony. */
static int front_code(void) {
    int app;
    pthread_mutex_lock(&g_sony);
    app = sceSystemServiceGetAppIdOfBigApp();
    pthread_mutex_unlock(&g_sony);
    return app;
}

/* What it means (apps_front_state). An answer that had to be settled from the process table is
 * logged once per code: what a PS4 says then was never seen. */
static int front_state(int code) {
    static pthread_mutex_t mu = PTHREAD_MUTEX_INITIALIZER;
    static int seen[8], n;
    int st = apps_front_state(code, proc_game_runs), i;
    if (apps_is_app_id(code) || code == 0 || code == -1) return st;
    pthread_mutex_lock(&mu);
    for (i = 0; i < n && seen[i] != code; i++) {}
    if (i == n && n < (int)(sizeof seen / sizeof seen[0])) seen[n++] = code;
    else i = -1;
    pthread_mutex_unlock(&mu);
    if (i >= 0)
        start_tracef("SONY the app in front: the PS4 answered 0x%x, by its processes %s", (unsigned)code,
                     st == 0 ? "no game runs" : "a game may run");
    return st;
}

int apps_front_app(uint32_t *app) {
    int code = front_code(), st = front_state(code);
    *app = st == 1 ? (uint32_t)code : 0;
    return st;
}

int apps_foreground_user(int32_t *user) {
    int u;
    pthread_mutex_lock(&g_sony);
    u = foreground_user();
    pthread_mutex_unlock(&g_sony);
    *user = u;
    return u > 0 ? 0 : -1;
}

int apps_launch(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len) {
    char tid[16];
    lnc_param_t p;
    int user, rc, big;
    if (apps_json_str(body, len, "title_id", tid, sizeof tid) != 0 || !apps_title_id_ok(tid))
        return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"bad_request\"}");
    pthread_mutex_lock(&g_sony);
    lnc_ready();
    big = sceSystemServiceGetAppIdOfBigApp();
    if (apps_is_app_id(big)) { /* one game at a time: close the running one first */
        pthread_mutex_unlock(&g_sony);
        return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"game_running\",\"app_id\":%d}", big);
    }
    user = foreground_user();
    memset(&p, 0, sizeof p);
    p.size = (uint32_t)sizeof p;
    p.user_id = user > 0 ? user : -1;
    p.check_flag = 2;
    start_tracef("SONY lnc launch %s begin (user %d)", tid, user);
    rc = sceLncUtilLaunchApp(tid, NULL, &p);
    start_tracef("SONY lnc launch %s end rc=0x%x", tid, (unsigned)rc);
    pthread_mutex_unlock(&g_sony);
    fprintf(stderr, "[games] launch %s: rc=0x%x (user %d)\n", tid, (unsigned)rc, user);
    if (apps_is_app_id(rc)) return reply(out, cap, out_len, "{\"ok\":true,\"app_id\":%d}", rc);
    return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"refused\",\"code\":\"0x%08x\",\"no_user\":%s}",
                 (unsigned)rc, user > 0 ? "false" : "true");
}

int apps_lifecycle(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len) {
    char op[16];
    int app, rc, st;
    if (apps_json_str(body, len, "op", op, sizeof op) != 0)
        return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"bad_request\"}");
    app = front_code();
    st = front_state(app);
    if (strcmp(op, "stop") == 0) start_tracef("SONY big app id 0x%x", (unsigned)app);
    if (strcmp(op, "running") == 0) {
        /* PS4Upload Minion's own window is an app the PS4 puts in front, but no game: saves can
         * be put back and games started while it shows (#157). */
        char tid[16] = "";
        if (apps_is_app_id(app) && proc_app_title((uint32_t)app, tid, sizeof tid) == 1 && strcmp(tid, MINION_APP_TITLE_ID) == 0)
            return reply(out, cap, out_len, "{\"ok\":true,\"running\":false,\"app_id\":0,\"front\":\"%s\"}", tid);
        return reply(out, cap, out_len, "{\"ok\":true,\"running\":%s,\"app_id\":%d}",
                     st == 1 ? "true" : st == 0 ? "false" : "null", st == 1 ? app : 0);
    }
    if (strcmp(op, "stop") != 0) return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"bad_request\"}");
    if (st != 1) return reply(out, cap, out_len, "{\"ok\":true,\"stopped\":%s}", st == 0 ? "false" : "null");
    pthread_mutex_lock(&g_sony);
    lnc_ready();
    start_tracef("SONY lnc kill app 0x%x begin", (unsigned)app);
    rc = sceLncUtilKillApp((uint32_t)app);
    start_tracef("SONY lnc kill app 0x%x end rc=0x%x", (unsigned)app, (unsigned)rc);
    pthread_mutex_unlock(&g_sony);
    fprintf(stderr, "[games] stop app 0x%x: rc=0x%x\n", (unsigned)app, (unsigned)rc);
    if (rc != 0) return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"refused\",\"code\":\"0x%08x\"}", (unsigned)rc);
    /* The close finishes in the background: wait up to 5 s for the game to be gone. */
    {
        int i2;
        for (i2 = 0; i2 < 50 && st != 0; i2++) {
            usleep(100 * 1000);
            st = front_state(front_code());
        }
        start_tracef("SONY lnc kill app 0x%x: %s", (unsigned)app,
                     st == 0 ? "gone" : st == 1 ? "still there after 5 s" : "the PS4 did not say whether it is gone");
        return reply(out, cap, out_len, "{\"ok\":true,\"stopped\":%s}", st == 0 ? "true" : st == 1 ? "false" : "null");
    }
}

/* Mounts a user cares about: the internal drive, USB drives, extended storage. */
static int volume_wanted(const char *on) {
    return strcmp(on, "/user") == 0 || strcmp(on, "/data") == 0 || strncmp(on, "/mnt/usb", 8) == 0 ||
           strncmp(on, "/mnt/ext", 8) == 0;
}

/* A kernel string as JSON-safe text. */
static void json_plain(char *s) {
    for (; *s; s++)
        if (*s == '"' || *s == '\\' || (unsigned char)*s < 0x20) *s = '?';
}

#define VOLUMES_MAX 24

int apps_volumes(uint8_t *out, size_t cap, size_t *out_len) {
    struct statfs *all = NULL, *m;
    drive_mount_t d[VOLUMES_MAX];
    char (*ids)[DRIVE_ID_MAX];
    char (*whys)[DRIVE_ID_WHY_MAX];
    int n = mounts_copy(&all), i, k = 0, rc = -1;
    size_t at;
    int w;
    if (n <= 0 || !all) return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"errno %d\"}", errno);
    m = calloc(VOLUMES_MAX, sizeof *m);
    ids = calloc(VOLUMES_MAX, sizeof *ids);
    whys = calloc(VOLUMES_MAX, sizeof *whys);
    if (!m || !ids || !whys) goto done;
    for (i = 0; i < n && k < VOLUMES_MAX; i++)
        if (volume_wanted(all[i].f_mntonname)) m[k++] = all[i];
    n = k;
    for (i = 0; i < n; i++) {
        d[i].on = m[i].f_mntonname;
        d[i].fstype = m[i].f_fstypename;
        d[i].from = m[i].f_mntfromname;
        d[i].fsid0 = (uint32_t)m[i].f_fsid.val[0];
        d[i].fsid1 = (uint32_t)m[i].f_fsid.val[1];
        d[i].blocks = (uint64_t)m[i].f_blocks;
    }
    drive_ids_for(d, n, ids, whys);
    w = snprintf((char *)out, cap, "{\"ok\":true,\"volumes\":[");
    if (w < 0 || (size_t)w >= cap) goto done;
    at = (size_t)w;
    for (i = 0; i < n; i++) {
        const char *on = m[i].f_mntonname;
        uint64_t bs = (uint64_t)m[i].f_bsize;
        char inside[MNAMELEN + 8], disk[32], part[16];
        /* Files can go into it: the helper writes below a drive's root, never the root itself. */
        snprintf(inside, sizeof inside, "%s/x", on);
        if (drive_id_split_dev(m[i].f_mntfromname, disk, sizeof disk, part, sizeof part) != 0) disk[0] = 0;
        json_plain(whys[i]);
        w = snprintf((char *)out + at, cap - at,
                     "%s{\"path\":\"%s\",\"fs\":\"%s\",\"total\":%llu,\"free\":%llu,\"writable\":%s,\"device\":\"%s\","
                     "\"drive\":\"%s\",\"drive_id\":\"%s\",\"drive_id_why\":\"%s\"}",
                     i ? "," : "", on, m[i].f_fstypename, (unsigned long long)(bs * (uint64_t)m[i].f_blocks),
                     /* below zero on a drive filled into its reserve */
                     (unsigned long long)(m[i].f_bavail > 0 ? bs * (uint64_t)m[i].f_bavail : 0),
                     (m[i].f_flags & MNT_RDONLY) || !path_may_write(inside) ? "false" : "true", m[i].f_mntfromname, disk,
                     ids[i], whys[i]);
        if (w < 0 || (size_t)w >= cap - at) goto done;
        at += (size_t)w;
    }
    w = snprintf((char *)out + at, cap - at, "]}");
    if (w < 0 || (size_t)w >= cap - at) goto done;
    *out_len = at + (size_t)w;
    rc = 0;
done:
    free(all);
    free(m);
    free(ids);
    free(whys);
    return rc;
}

/* The call's module is one the helper is linked with: loading it again answers its handle. */
int sceKernelLoadStartModule(const char *path, size_t argc, const void *argv, uint32_t flags, void *opt, int *res);
int sceKernelDlsym(int handle, const char *symbol, void **addr);
static power_tick_fn tick_find(void) {
    power_tick_fn fn = NULL;
    void *p = NULL;
    int h = sceKernelLoadStartModule("/system/common/lib/libSceSystemService.sprx", 0, NULL, 0, NULL, NULL);
    if (h < 0) {
        start_tracef("SONY power tick: the system service library did not answer (0x%x)", (unsigned)h);
        return NULL;
    }
    if (sceKernelDlsym(h, "sceSystemServicePowerTick", &p) == 0 && p) memcpy(&fn, &p, sizeof p);
    return fn;
}
static int64_t tick_now_s(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (int64_t)ts.tv_sec;
}

/* power.control {op:"tick"} (power_tick.h). A Sony call that takes its time is not waited for: the
 * next ask comes soon enough. */
static power_tick_result_t tick_once(int *code) {
    static const power_tick_ops_t ops = { tick_find, tick_now_s, PS4UPLOAD_ROOT "/power-tick-first" };
    static power_tick_state_t st; /* under g_sony */
    power_tick_result_t r = TICK_SKIPPED;
    *code = 0;
    if (pthread_mutex_trylock(&g_sony) == 0) {
        r = power_tick(&st, &ops, code);
        pthread_mutex_unlock(&g_sony);
    }
    return r;
}

static pthread_mutex_t g_carry_mu = PTHREAD_MUTEX_INITIALIZER;
static tick_carry_t g_carry;

void apps_tick_carry(int busy) {
    int due, code;
    pthread_mutex_lock(&g_carry_mu);
    due = tick_carry_due(&g_carry, tick_now_s(), busy, wake_falling_asleep());
    pthread_mutex_unlock(&g_carry_mu);
    if (due) (void)tick_once(&code);
}

static int apps_tick(uint8_t *out, size_t cap, size_t *out_len) {
    int code;
    pthread_mutex_lock(&g_carry_mu);
    tick_carry_asked(&g_carry, tick_now_s());
    pthread_mutex_unlock(&g_carry_mu);
    switch (tick_once(&code)) {
    case TICK_DONE: return reply(out, cap, out_len, "{\"ok\":true,\"ticked\":true}");
    case TICK_SKIPPED: return reply(out, cap, out_len, "{\"ok\":true,\"ticked\":false}");
    case TICK_NOT_AVAILABLE: return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"not_available\"}");
    case TICK_REFUSED: break;
    }
    return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"refused\",\"code\":\"0x%08x\"}", (unsigned)code);
}

int apps_power(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len) {
    char op[16];
    int rc;
    if (apps_json_str(body, len, "op", op, sizeof op) != 0)
        return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"bad_request\"}");
    if (strcmp(op, "tick") == 0) return apps_tick(out, cap, out_len);
    if (strcmp(op, "rest") == 0 || strcmp(op, "reboot") == 0 || strcmp(op, "off") == 0) wake_note_rest();
    pthread_mutex_lock(&g_sony);
    start_tracef("SONY power %s begin", op);
    if (strcmp(op, "rest") == 0) rest_quiet_begin(); /* from here on nothing of ours goes to the drive */
    if (strcmp(op, "reboot") == 0) rc = sceSystemServiceRequestReboot();
    else if (strcmp(op, "off") == 0) rc = sceSystemServiceRequestPowerOff();
    else if (strcmp(op, "rest") == 0) rc = sceSystemStateMgrEnterStandby();
    else {
        pthread_mutex_unlock(&g_sony);
        return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"bad_request\"}");
    }
    pthread_mutex_unlock(&g_sony);
    if (rc != 0) wake_rest_refused();
    start_tracef("SONY power %s end rc=0x%x", op, (unsigned)rc);
    fprintf(stderr, "[power] %s: rc=0x%x\n", op, (unsigned)rc);
    if (rc == 0) return reply(out, cap, out_len, "{\"ok\":true}");
    return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"refused\",\"code\":\"0x%08x\"}", (unsigned)rc);
}

/* A sysctl string as JSON-safe text, or "" when it can't be read. */
static void sysctl_text(const char *name, char *buf, size_t cap) {
    size_t len = cap - 1, i;
    if (sysctlbyname(name, buf, &len, NULL, 0) != 0) len = 0;
    if (len >= cap) len = cap - 1;
    buf[len] = 0;
    for (i = 0; buf[i]; i++)
        if (buf[i] == '"' || buf[i] == '\\' || (unsigned char)buf[i] < 0x20) buf[i] = ' ';
}

/* A numeric sysctl (an int or a 64-bit value, whichever size it answers with), or -1. */
static long long sysctl_num(const char *name) {
    union { int32_t i; int64_t l; } v;
    size_t len = sizeof v;
    memset(&v, 0, sizeof v);
    if (sysctlbyname(name, &v, &len, NULL, 0) != 0) return -1;
    return len == sizeof(int32_t) ? (long long)v.i : (long long)v.l;
}

/* hw.info {} -> {ok, model, cpus, memory, sdk_version, uptime_s}. Plain sysctls: the CPU's name,
 * its cores, the memory in bytes, kern.sdk_version (the system software as 0xMMmm0000, e.g. 9.00
 * is 0x09000000) and the seconds since it booted. Any that do not answer are null. */
int apps_hw_info(uint8_t *out, size_t cap, size_t *out_len) {
    char model[128], cpus[24], mem[24], sdk[24], up[24], load[64];
    struct { /* FreeBSD's struct loadavg (vm.loadavg) */
        uint32_t ldavg[3];
        long fscale;
    } avg;
    size_t alen = sizeof avg;
    struct timeval boot;
    size_t blen = sizeof boot;
    long long n;
    sysctl_text("hw.model", model, sizeof model);
    n = sysctl_num("hw.ncpu");
    if (n > 0) snprintf(cpus, sizeof cpus, "%lld", n);
    else snprintf(cpus, sizeof cpus, "null");
    n = sysctl_num("hw.physmem");
    if (n > 0) snprintf(mem, sizeof mem, "%lld", n);
    else snprintf(mem, sizeof mem, "null");
    n = sysctl_num("kern.sdk_version");
    if (n > 0) snprintf(sdk, sizeof sdk, "%lld", n);
    else snprintf(sdk, sizeof sdk, "null");
    if (sysctlbyname("kern.boottime", &boot, &blen, NULL, 0) == 0 && boot.tv_sec > 0) {
        struct timeval now;
        gettimeofday(&now, NULL);
        snprintf(up, sizeof up, "%lld", (long long)(now.tv_sec - boot.tv_sec));
    } else {
        snprintf(up, sizeof up, "null");
    }
    if (sysctlbyname("vm.loadavg", &avg, &alen, NULL, 0) == 0 && alen == sizeof avg && avg.fscale > 0) {
        double f = (double)avg.fscale;
        snprintf(load, sizeof load, "[%.2f,%.2f,%.2f]", (double)avg.ldavg[0] / f, (double)avg.ldavg[1] / f, (double)avg.ldavg[2] / f);
    } else {
        snprintf(load, sizeof load, "null");
    }
    PLOG(PLOG_DEBUG, PLOG_HELPER, "hw.info: model '%s' cpus %s mem %s sdk %s up %s", model, cpus, mem, sdk, up);
    if (model[0])
        return reply(out, cap, out_len, "{\"ok\":true,\"model\":\"%s\",\"cpus\":%s,\"memory\":%s,\"sdk_version\":%s,\"uptime_s\":%s,\"load\":%s}",
                     model, cpus, mem, sdk, up, load);
    return reply(out, cap, out_len, "{\"ok\":true,\"model\":null,\"cpus\":%s,\"memory\":%s,\"sdk_version\":%s,\"uptime_s\":%s,\"load\":%s}",
                 cpus, mem, sdk, up, load);
}

/* CPU usage (cpu_usage.h): the calls are looked up at run time, so a firmware without them only
 * answers "unsupported". */
static int (*g_thread_times)(cpuu_thread_time_t *, int *);
static int (*g_thread_name)(uint32_t, char *);

static int usage_sample(void *ctx, cpuu_thread_time_t *t, int cap, int *count) {
    (void)ctx;
    *count = cap;
    return g_thread_times(t, count);
}
static int usage_name(void *ctx, uint32_t tid, char *name) {
    (void)ctx;
    return g_thread_name(tid, name);
}
static int64_t usage_now_us(void *ctx) {
    struct timespec ts;
    (void)ctx;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (int64_t)ts.tv_sec * 1000000 + ts.tv_nsec / 1000;
}
/* libkernel's module handle differs by the kind of process on a PS4: the SDK's own start code asks
 * handle 1 and then 0x2001 for its first symbol (crt1.o, __rtld_init) on every start. Asking only
 * 0x2001 is why 0.0.7 logged "cpu usage calls not found" on a 9.00 PS4. Both are asked here, and
 * the log says what each answered. A look-up is the same call the start code makes: it runs nothing.
 *
 * The two calls themselves have never run on a PS4. Found under 0x2001 they are used, as before.
 * Found only under handle 1 (the case no helper has been in yet) they stay off until the owner
 * asks for the test by making the empty file USAGE_TRY_FLAG and starting the helper again; the
 * log's "SONY cpu usage begin" and "end" lines then say how the first call went. */
#define USAGE_TRY_FLAG "/data/ps4upload/debug/cpu-usage-try"
static void usage_lookup(void) {
    static const int handles[2] = { 0x2001, 1 };
    static const char *const names[2] = { "sceKernelGetCpuUsage", "sceKernelGetThreadName" };
    void *p[2] = { NULL, NULL };
    int rc[2] = { -1, -1 }, i, h, found = 0;
    for (h = 0; h < 2 && !found; h++) {
        for (i = 0; i < 2; i++) {
            p[i] = NULL;
            rc[i] = sceKernelDlsym(handles[h], names[i], &p[i]);
            if (rc[i] != 0) p[i] = NULL;
        }
        found = p[0] && p[1];
        start_tracef("SONY cpu usage look-up in module 0x%x: usage rc=0x%x, thread name rc=0x%x", (unsigned)handles[h],
                     (unsigned)rc[0], (unsigned)rc[1]);
        if (found && handles[h] != 0x2001 && access(USAGE_TRY_FLAG, F_OK) != 0) {
            start_trace("SONY cpu usage calls found, left off: never run on a PS4 (make " USAGE_TRY_FLAG " to try them)");
            return;
        }
    }
    if (found) {
        memcpy(&g_thread_times, &p[0], sizeof p[0]);
        memcpy(&g_thread_name, &p[1], sizeof p[1]);
    }
    start_tracef("SONY cpu usage calls %s", found ? "found" : "not found");
}

/* How busy the CPU was since the last look, in percent, or -1. */
static int usage_read(void) {
    static const cpuu_ops_t ops = { usage_sample, usage_name, usage_now_us, NULL };
    static pthread_once_t once = PTHREAD_ONCE_INIT;
    static int traced;
    cpuu_result_t r;
    int first;
    (void)pthread_once(&once, usage_lookup);
    if (!g_thread_times || !g_thread_name) return -1;
    first = !__atomic_exchange_n(&traced, 1, __ATOMIC_RELAXED);
    if (first) start_trace("SONY cpu usage begin");
    (void)cpu_usage_read(&ops, &r);
    if (first) start_tracef("SONY cpu usage end state=%d", r.state);
    return r.state == CPUU_OK && r.avg_pct >= 0 && r.avg_pct <= 100 ? r.avg_pct : -1;
}

/* hw.temps {} -> {ok, cpu, soc, cpu_usage_pct}: degrees Celsius, and how busy the CPU was since the
 * call before (null when the PS4 does not say, and for the usage the first time). Read-only. */
int apps_temps(uint8_t *out, size_t cap, size_t *out_len) {
    int cpu = -1, soc = -1, rc_cpu, rc_soc;
    char cpu_s[12], soc_s[12];
    char use_s[12] = "null";
    int usage = usage_read(); /* before the lock: it touches nothing the lock guards */
    if (usage >= 0) snprintf(use_s, sizeof use_s, "%d", usage);
    pthread_mutex_lock(&g_sony);
    rc_cpu = sceKernelGetCpuTemperature(&cpu);
    rc_soc = sceKernelGetSocSensorTemperature(0, &soc);
    pthread_mutex_unlock(&g_sony);
    PLOG(PLOG_DEBUG, PLOG_HELPER, "temps: cpu rc=0x%x %d, soc rc=0x%x %d", (unsigned)rc_cpu, cpu, (unsigned)rc_soc, soc);
    if (rc_cpu == 0 && cpu > 0 && cpu < 150) snprintf(cpu_s, sizeof cpu_s, "%d", cpu);
    else snprintf(cpu_s, sizeof cpu_s, "null");
    if (rc_soc == 0 && soc > 0 && soc < 150) snprintf(soc_s, sizeof soc_s, "%d", soc);
    else snprintf(soc_s, sizeof soc_s, "null");
    return reply(out, cap, out_len, "{\"ok\":true,\"cpu\":%s,\"soc\":%s,\"cpu_usage_pct\":%s}", cpu_s, soc_s, use_s);
}
