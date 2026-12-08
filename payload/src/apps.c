/* Games and the console: app.launch, app.lifecycle, fs.volumes, power.control (apps.h).
 *
 * All four are MgmtText methods: a small JSON object in, one out. Sony calls are serialized by
 * one lock, as in PS5Upload's helper (concurrent user-service/launcher calls took its host
 * process down).
 *
 * Launch is in-process through sceSystemServiceLaunchApp, the route PS5Upload measured as safe
 * (its ptrace-into-the-system-UI route restarted the UI). The launch context is the 32-byte,
 * unpacked layout with the foreground user; success is a non-negative return (the new app id),
 * negative is the launcher's refusal. Stop closes the running game: the big app's id, then
 * sceSystemServiceKillApp. Every Sony call is bracketed in startup.log (fsynced), so a call the
 * PS4 never returns from is named there.
 *
 * PS4 Pro 9.00, 2026-12-08 (elfldr): launch returned an app id and the game ran, but ShellUI
 * wrote a core dump 10 s later; the stop's KillApp did not return (the helper died). Both are
 * under investigation: the app hides Launch/Stop until they are understood. */
#include "apps.h"

#include <errno.h>
#include <pthread.h>
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <sys/mount.h>
#include <sys/param.h>
#include <sys/ucred.h>
#include <unistd.h>

#include "path_policy.h"
#include "plog.h"
#include "start_trace.h"

int sceUserServiceInitialize(void *params);
int sceUserServiceGetForegroundUser(int32_t *user_id);
int sceSystemServiceLaunchApp(const char *title_id, const char **argv, void *param);
int sceSystemServiceGetAppIdOfBigApp(void);
int sceSystemServiceKillApp(int app_id, int how, int reason, int core_dump);
int sceSystemServiceRequestReboot(void);
int sceSystemServiceRequestPowerOff(void);
int sceSystemStateMgrEnterStandby(void);
int sceKernelGetCpuTemperature(int *celsius);
int sceKernelGetSocSensorTemperature(int sensor, int *celsius);

static pthread_mutex_t g_sony = PTHREAD_MUTEX_INITIALIZER;

typedef struct launch_ctx {
    uint32_t structsize;
    uint32_t user_id;
    uint32_t app_opt;
    uint64_t crash_report;
    uint32_t check_flag;
} launch_ctx_t;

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

int apps_launch(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len) {
    char tid[16];
    launch_ctx_t ctx;
    const char *argv[1] = { NULL };
    int user, rc;
    if (apps_json_str(body, len, "title_id", tid, sizeof tid) != 0 || !apps_title_id_ok(tid))
        return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"bad_request\"}");
    pthread_mutex_lock(&g_sony);
    user = foreground_user();
    memset(&ctx, 0, sizeof ctx);
    if (user > 0) {
        ctx.structsize = (uint32_t)sizeof ctx;
        ctx.user_id = (uint32_t)user;
        ctx.check_flag = 2; /* skip the system update check */
    }
    start_tracef("SONY launch %s begin (user %d)", tid, user);
    rc = sceSystemServiceLaunchApp(tid, argv, user > 0 ? &ctx : NULL);
    start_tracef("SONY launch %s end rc=0x%x", tid, (unsigned)rc);
    usleep(100 * 1000);
    pthread_mutex_unlock(&g_sony);
    fprintf(stderr, "[games] launch %s: rc=0x%x (user %d)\n", tid, (unsigned)rc, user);
    if (rc >= 0) return reply(out, cap, out_len, "{\"ok\":true,\"app_id\":%d}", rc);
    return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"refused\",\"code\":\"0x%08x\",\"no_user\":%s}",
                 (unsigned)rc, user > 0 ? "false" : "true");
}

int apps_lifecycle(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len) {
    char op[16];
    int app, rc;
    if (apps_json_str(body, len, "op", op, sizeof op) != 0)
        return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"bad_request\"}");
    pthread_mutex_lock(&g_sony);
    app = sceSystemServiceGetAppIdOfBigApp();
    pthread_mutex_unlock(&g_sony);
    if (strcmp(op, "stop") == 0) start_tracef("SONY big app id 0x%x", (unsigned)app);
    if (strcmp(op, "running") == 0)
        return reply(out, cap, out_len, "{\"ok\":true,\"running\":%s,\"app_id\":%d}", app > 0 ? "true" : "false",
                     app > 0 ? app : 0);
    if (strcmp(op, "stop") != 0) return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"bad_request\"}");
    if (app <= 0) return reply(out, cap, out_len, "{\"ok\":true,\"stopped\":false}");
    pthread_mutex_lock(&g_sony);
    start_tracef("SONY kill app 0x%x begin", (unsigned)app);
    rc = sceSystemServiceKillApp(app, -1, 0, 0);
    start_tracef("SONY kill app 0x%x end rc=0x%x", (unsigned)app, (unsigned)rc);
    usleep(100 * 1000);
    pthread_mutex_unlock(&g_sony);
    fprintf(stderr, "[games] stop app 0x%x: rc=0x%x\n", (unsigned)app, (unsigned)rc);
    if (rc == 0) return reply(out, cap, out_len, "{\"ok\":true,\"stopped\":true}");
    return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"refused\",\"code\":\"0x%08x\"}", (unsigned)rc);
}

/* Mounts a user cares about: the internal drive, USB drives, extended storage. */
static int volume_wanted(const char *on) {
    return strcmp(on, "/user") == 0 || strcmp(on, "/data") == 0 || strncmp(on, "/mnt/usb", 8) == 0 ||
           strncmp(on, "/mnt/ext", 8) == 0;
}

int apps_volumes(uint8_t *out, size_t cap, size_t *out_len) {
    struct statfs *m = NULL;
    int n = getmntinfo(&m, MNT_NOWAIT), i;
    size_t at;
    int w;
    if (n <= 0 || !m) return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"errno %d\"}", errno);
    w = snprintf((char *)out, cap, "{\"ok\":true,\"volumes\":[");
    if (w < 0 || (size_t)w >= cap) return -1;
    at = (size_t)w;
    for (i = 0; i < n; i++) {
        const char *on = m[i].f_mntonname;
        uint64_t bs = (uint64_t)m[i].f_bsize;
        char inside[MNAMELEN + 8];
        if (!volume_wanted(on)) continue;
        /* Files can go into it: the helper writes below a drive's root, never the root itself. */
        snprintf(inside, sizeof inside, "%s/x", on);
        w = snprintf((char *)out + at, cap - at,
                     "%s{\"path\":\"%s\",\"fs\":\"%s\",\"total\":%llu,\"free\":%llu,\"writable\":%s,\"device\":\"%s\"}",
                     at > 24 ? "," : "", on, m[i].f_fstypename, (unsigned long long)(bs * (uint64_t)m[i].f_blocks),
                     (unsigned long long)(bs * (uint64_t)m[i].f_bavail),
                     (m[i].f_flags & MNT_RDONLY) || !path_may_write(inside) ? "false" : "true", m[i].f_mntfromname);
        if (w < 0 || (size_t)w >= cap - at) return -1;
        at += (size_t)w;
    }
    w = snprintf((char *)out + at, cap - at, "]}");
    if (w < 0 || (size_t)w >= cap - at) return -1;
    *out_len = at + (size_t)w;
    return 0;
}

int apps_power(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len) {
    char op[16];
    int rc;
    if (apps_json_str(body, len, "op", op, sizeof op) != 0)
        return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"bad_request\"}");
    pthread_mutex_lock(&g_sony);
    start_tracef("SONY power %s begin", op);
    if (strcmp(op, "reboot") == 0) rc = sceSystemServiceRequestReboot();
    else if (strcmp(op, "off") == 0) rc = sceSystemServiceRequestPowerOff();
    else if (strcmp(op, "rest") == 0) rc = sceSystemStateMgrEnterStandby();
    else {
        pthread_mutex_unlock(&g_sony);
        return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"bad_request\"}");
    }
    pthread_mutex_unlock(&g_sony);
    start_tracef("SONY power %s end rc=0x%x", op, (unsigned)rc);
    fprintf(stderr, "[power] %s: rc=0x%x\n", op, (unsigned)rc);
    if (rc == 0) return reply(out, cap, out_len, "{\"ok\":true}");
    return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"refused\",\"code\":\"0x%08x\"}", (unsigned)rc);
}

/* hw.temps {} -> {ok, cpu, soc} in degrees Celsius (null when the PS4 does not say). Read-only. */
int apps_temps(uint8_t *out, size_t cap, size_t *out_len) {
    int cpu = -1, soc = -1, rc_cpu, rc_soc;
    char cpu_s[12], soc_s[12];
    pthread_mutex_lock(&g_sony);
    rc_cpu = sceKernelGetCpuTemperature(&cpu);
    rc_soc = sceKernelGetSocSensorTemperature(0, &soc);
    pthread_mutex_unlock(&g_sony);
    PLOG(PLOG_DEBUG, PLOG_HELPER, "temps: cpu rc=0x%x %d, soc rc=0x%x %d", (unsigned)rc_cpu, cpu, (unsigned)rc_soc, soc);
    if (rc_cpu == 0 && cpu > 0 && cpu < 150) snprintf(cpu_s, sizeof cpu_s, "%d", cpu);
    else snprintf(cpu_s, sizeof cpu_s, "null");
    if (rc_soc == 0 && soc > 0 && soc < 150) snprintf(soc_s, sizeof soc_s, "%d", soc);
    else snprintf(soc_s, sizeof soc_s, "null");
    return reply(out, cap, out_len, "{\"ok\":true,\"cpu\":%s,\"soc\":%s}", cpu_s, soc_s);
}
