/* proc.list, proc.kill and net.ports (proc_list.h).
 *
 * The process list is the PS4 Payload SDK's own `ps` sample: sysctl(KERN_PROC_PROC) and
 * sceKernelGetAppInfo per process. Read-only; no kernel memory is touched.
 *
 * proc.kill sends SIGKILL only to a game or app (a title id from sceKernelGetAppInfo) or a homebrew
 * payload (proc_rules.h), checked here against the process as the kernel describes it now (the
 * app's list may be old): the pid's name, flags and app info are read again before the kill. Every
 * other process is refused.
 *
 * net.ports checks a fixed list of ports that matter for PS4 homebrew and this app (PORTS below),
 * TCP and UDP, by trying to bind each one (the bind fails with EADDRINUSE when it is taken) and
 * closing the socket at once: socket, bind and close only. Nothing is connected to or sent. */
#include "proc_list.h"

#include <arpa/inet.h>
#include <errno.h>
#include <netinet/in.h>
#include <signal.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/sysctl.h>
#include <sys/types.h>
#include <sys/user.h>
#include <time.h>
#include <unistd.h>

#include "apps.h"
#include "config.h"
#include "proc_rules.h"
#include "start_trace.h"

typedef struct proc_app_info {
    uint32_t app_id;
    uint64_t unknown1;
    char title_id[14];
    char unknown2[0x3c];
} proc_app_info_t;

int sceKernelGetAppInfo(pid_t pid, proc_app_info_t *info);

/* A kinfo_proc must reach every field read below. */
#define KI_NEED (offsetof(struct kinfo_proc, ki_numthreads) + sizeof(int))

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

/* The kernel's process table, malloc'd (the caller frees), its size in *len; NULL on failure. */
static uint8_t *proc_table(size_t *len) {
    int mib[4] = { CTL_KERN, KERN_PROC, KERN_PROC_PROC, 0 };
    size_t want = 0, alloc;
    uint8_t *buf;
    if (sysctl(mib, 4, NULL, &want, NULL, 0) != 0 || want == 0) return NULL;
    alloc = want + want / 4 + 4096; /* it can grow between the two calls */
    if (!(buf = malloc(alloc))) return NULL;
    *len = alloc;
    if (sysctl(mib, 4, buf, len, NULL, 0) != 0) {
        free(buf);
        return NULL;
    }
    return buf;
}

int proc_title_running(const char *title_id) {
    size_t len = 0, off;
    uint8_t *tab = proc_table(&len);
    int found = 0;
    if (!tab) return -1;
    for (off = 0; off + sizeof(int) <= len && !found;) {
        const struct kinfo_proc *ki = (const struct kinfo_proc *)(tab + off);
        int size = ki->ki_structsize;
        proc_app_info_t ai;
        if (size <= 0 || off + (size_t)size > len || (size_t)size < KI_NEED) break;
        off += (size_t)size;
        memset(&ai, 0, sizeof ai);
        if (sceKernelGetAppInfo(ki->ki_pid, &ai) != 0) continue;
        found = proc_rules_runs_title(ai.app_id, ai.title_id, (unsigned)sizeof ai.title_id, title_id);
    }
    free(tab);
    return found;
}

int proc_app_title(uint32_t app_id, char *title, size_t cap) {
    size_t len = 0, off;
    uint8_t *tab;
    int found = 0;
    if (cap) title[0] = 0;
    if (!app_id || !cap) return 0;
    if (!(tab = proc_table(&len))) return -1;
    for (off = 0; off + sizeof(int) <= len && !found;) {
        const struct kinfo_proc *ki = (const struct kinfo_proc *)(tab + off);
        int size = ki->ki_structsize;
        proc_app_info_t ai;
        if (size <= 0 || off + (size_t)size > len || (size_t)size < KI_NEED) break;
        off += (size_t)size;
        memset(&ai, 0, sizeof ai);
        if (sceKernelGetAppInfo(ki->ki_pid, &ai) != 0 || (uint32_t)ai.app_id != app_id) continue;
        snprintf(title, cap, "%.*s", (int)sizeof ai.title_id, ai.title_id);
        found = title[0] != 0;
    }
    free(tab);
    return found;
}

int proc_game_runs(void) {
    size_t len = 0, off;
    uint8_t *tab = proc_table(&len);
    int found = 0;
    if (!tab) return -1;
    for (off = 0; off + sizeof(int) <= len && !found;) {
        const struct kinfo_proc *ki = (const struct kinfo_proc *)(tab + off);
        int size = ki->ki_structsize;
        proc_app_info_t ai;
        char tid[sizeof ai.title_id + 1];
        if (size <= 0 || off + (size_t)size > len || (size_t)size < KI_NEED) break;
        off += (size_t)size;
        memset(&ai, 0, sizeof ai);
        if (sceKernelGetAppInfo(ki->ki_pid, &ai) != 0 || !apps_is_app_id((int)ai.app_id)) continue;
        memcpy(tid, ai.title_id, sizeof ai.title_id);
        tid[sizeof ai.title_id] = 0;
        found = strcmp(proc_rules_kind("", ai.app_id, tid), "app") == 0 && strcmp(tid, MINION_APP_TITLE_ID) != 0;
    }
    free(tab);
    return found;
}

int proc_game_in_front(int *pid, char *title, size_t cap) {
    uint32_t big;
    size_t len = 0, off;
    uint8_t *tab;
    int found = 0, st = apps_front_app(&big);
    if (st != 1) return st;
    if (!(tab = proc_table(&len))) return -1;
    for (off = 0; off + sizeof(int) <= len;) {
        const struct kinfo_proc *ki = (const struct kinfo_proc *)(tab + off);
        int size = ki->ki_structsize;
        proc_app_info_t ai;
        char comm[48], tid[sizeof ai.title_id + 1];
        if (size <= 0 || off + (size_t)size > len || (size_t)size < KI_NEED) break;
        off += (size_t)size;
        memset(&ai, 0, sizeof ai);
        if (sceKernelGetAppInfo(ki->ki_pid, &ai) != 0 || ai.app_id != big) continue;
        proc_rules_escape(ki->ki_comm, (unsigned)sizeof ki->ki_comm, comm, (unsigned)sizeof comm);
        memcpy(tid, ai.title_id, sizeof ai.title_id);
        tid[sizeof ai.title_id] = 0;
        if (strcmp(comm, "eboot.bin") != 0 || !apps_title_id_ok(tid) ||
            strcmp(proc_rules_kind(comm, ai.app_id, tid), "app") != 0)
            continue;
        found++;
        *pid = (int)ki->ki_pid;
        snprintf(title, cap, "%s", tid);
    }
    free(tab);
    return found == 1 ? 1 : found == 0 ? 0 : -1; /* two of them: which one is not known */
}

int proc_list_rpc(uint8_t *out, size_t cap, size_t *out_len) {
    size_t len = 0, at, off;
    uint8_t *tab = proc_table(&len);
    int w, count = 0, truncated = 0;
    pid_t self = getpid();
    if (!tab) return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"unavailable\",\"errno\":%d}", errno);
    w = snprintf((char *)out, cap, "{\"ok\":true,\"procs\":[");
    if (w < 0 || (size_t)w >= cap) {
        free(tab);
        return -1;
    }
    at = (size_t)w;
    for (off = 0; off + sizeof(int) <= len;) {
        const struct kinfo_proc *ki = (const struct kinfo_proc *)(tab + off);
        int size = ki->ki_structsize;
        proc_app_info_t ai;
        char comm[48], tid[32];
        const char *kind, *why;
        double mib;
        if (size <= 0 || off + (size_t)size > len || (size_t)size < KI_NEED) break;
        off += (size_t)size;
        memset(&ai, 0, sizeof ai);
        if (sceKernelGetAppInfo(ki->ki_pid, &ai) != 0) memset(&ai, 0, sizeof ai);
        proc_rules_escape(ki->ki_comm, (unsigned)sizeof ki->ki_comm, comm, (unsigned)sizeof comm);
        proc_rules_escape(ai.title_id, (unsigned)sizeof ai.title_id, tid, (unsigned)sizeof tid);
        kind = proc_rules_kind(comm, ai.app_id, tid);
        why = proc_rules_refusal(ki->ki_pid, self, comm, ki->ki_flag, kind);
        mib = (double)ki->ki_rssize * (double)getpagesize() / (1024.0 * 1024.0);
        if (at + 400 >= cap) { /* room for this entry and the tail */
            truncated = 1;
            break;
        }
        w = snprintf((char *)out + at, cap - at,
                     "%s{\"pid\":%d,\"ppid\":%d,\"name\":\"%s\",\"title_id\":\"%s\",\"app_id\":%u,\"memory_mib\":%.1f,"
                     "\"threads\":%d,\"kind\":\"%s\",\"is_self\":%s,\"protected\":%s%s%s}",
                     count ? "," : "", (int)ki->ki_pid, (int)ki->ki_ppid, comm, tid, ai.app_id, mib, ki->ki_numthreads,
                     kind, ki->ki_pid == self ? "true" : "false", why ? "\"" : "", why ? why : "null", why ? "\"" : "");
        if (w < 0 || (size_t)w >= cap - at) {
            truncated = 1;
            break;
        }
        at += (size_t)w;
        count++;
    }
    free(tab);
    w = snprintf((char *)out + at, cap - at, "],\"self\":%d,\"truncated\":%s}", (int)self, truncated ? "true" : "false");
    if (w < 0 || (size_t)w >= cap - at) return -1;
    *out_len = at + (size_t)w;
    return 0;
}

/* The process `pid` now: its name and flags. 0, or -1 when it is gone. */
static int proc_now(int pid, char *comm, size_t cap, long *flags) {
    int mib[4] = { CTL_KERN, KERN_PROC, KERN_PROC_PID, pid };
    struct kinfo_proc *ki;
    size_t len = sizeof *ki + 1024;
    int rc = -1;
    if (!(ki = malloc(len))) return -1;
    if (sysctl(mib, 4, ki, &len, NULL, 0) == 0 && len >= KI_NEED && (size_t)ki->ki_structsize >= KI_NEED &&
        ki->ki_pid == pid) {
        proc_rules_escape(ki->ki_comm, (unsigned)sizeof ki->ki_comm, comm, (unsigned)cap);
        *flags = ki->ki_flag;
        rc = 0;
    }
    free(ki);
    return rc;
}

int proc_kill_rpc(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len) {
    long long pid;
    char comm[48], name[32];
    long flags = 0;
    const char *why;
    if (apps_json_int(body, len, "pid", &pid) != 0 || pid <= 0 || pid > 0x7fffffff)
        return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"bad_request\"}");
    if (proc_now((int)pid, comm, sizeof comm, &flags) != 0)
        return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"not_found\"}");
    /* The app names the process it showed: a pid reused since by another one is not killed. */
    if (apps_json_str(body, len, "name", name, sizeof name) == 0 && name[0] && strncmp(name, comm, sizeof name - 1) != 0)
        return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"changed\",\"name\":\"%s\"}", comm);
    {
        proc_app_info_t ai;
        char tid[32];
        memset(&ai, 0, sizeof ai);
        if (sceKernelGetAppInfo((pid_t)pid, &ai) != 0) memset(&ai, 0, sizeof ai);
        proc_rules_escape(ai.title_id, (unsigned)sizeof ai.title_id, tid, (unsigned)sizeof tid);
        why = proc_rules_refusal((int)pid, (int)getpid(), comm, flags, proc_rules_kind(comm, ai.app_id, tid));
    }
    if (why) {
        fprintf(stderr, "[proc] kill %lld (%s) refused: %s\n", pid, comm, why);
        return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"protected\",\"why\":\"%s\",\"name\":\"%s\"}", why, comm);
    }
    start_tracef("PROC kill %lld (%s)", pid, comm);
    if (kill((pid_t)pid, SIGKILL) != 0) {
        int e = errno;
        fprintf(stderr, "[proc] kill %lld (%s): errno %d\n", pid, comm, e);
        if (e == ESRCH) return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"not_found\"}");
        return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"refused\",\"code\":\"errno %d\"}", e);
    }
    fprintf(stderr, "[proc] killed %lld (%s)\n", pid, comm);
    return reply(out, cap, out_len, "{\"ok\":true,\"pid\":%lld,\"name\":\"%s\"}", pid, comm);
}

/* 1 when something holds `port` at `addr` (network order), 0 when it is free, -1 when the bind
 * failed for another reason. */
static int held(int type, uint32_t addr, int port) {
    struct sockaddr_in sa;
    int s = socket(AF_INET, type, 0), rc, e;
    if (s < 0) return -1;
    memset(&sa, 0, sizeof sa);
    sa.sin_len = sizeof sa;
    sa.sin_family = AF_INET;
    sa.sin_port = htons((uint16_t)port);
    sa.sin_addr.s_addr = addr;
    rc = bind(s, (struct sockaddr *)&sa, sizeof sa);
    e = rc ? errno : 0;
    close(s);
    if (rc == 0) return 0;
    return e == EADDRINUSE ? 1 : -1;
}

static long long mono_ms(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (long long)ts.tv_sec * 1000 + ts.tv_nsec / 1000000;
}

/* The ports that matter for PS4 homebrew and this app: FTP (21, 2121), SSH (22), web (80, 443,
 * 8080), Remote Play's discovery and session (987, 9295-9297), payload loaders (9020, 9021, 9090),
 * GoldHEN's klog and other debug servers (3232, 1337), homebrew enablers (9028), the helper (9130,
 * 9131), and 12800. */
static const int PORTS[] = { 21, 22, 80, 443, 987, 1337, 2121, 3232, 8080, 9020, 9021, 9028, 9090, 9130, 9131, 9295, 9296, 9297, 12800 };

int net_ports_rpc(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len) {
    static const int types[2] = { SOCK_STREAM, SOCK_DGRAM };
    long long t0 = mono_ms();
    size_t at, i;
    int w, count = 0, t;
    (void)body;
    (void)len;
    w = snprintf((char *)out, cap, "{\"ok\":true,\"ports\":[");
    if (w < 0 || (size_t)w >= cap) return -1;
    at = (size_t)w;
    for (i = 0; i < sizeof PORTS / sizeof PORTS[0]; i++) {
        for (t = 0; t < 2; t++) {
            /* The wildcard bind conflicts with a socket on any address: one call finds every holder. */
            if (held(types[t], htonl(INADDR_ANY), PORTS[i]) != 1) continue;
            w = snprintf((char *)out + at, cap - at, "%s{\"port\":%d,\"proto\":\"%s\"}", count ? "," : "", PORTS[i],
                         t == 0 ? "tcp" : "udp");
            if (w < 0 || (size_t)w >= cap - at) return -1;
            at += (size_t)w;
            count++;
        }
    }
    w = snprintf((char *)out + at, cap - at, "],\"checked\":[");
    if (w < 0 || (size_t)w >= cap - at) return -1;
    at += (size_t)w;
    for (i = 0; i < sizeof PORTS / sizeof PORTS[0]; i++) {
        w = snprintf((char *)out + at, cap - at, "%s%d", i ? "," : "", PORTS[i]);
        if (w < 0 || (size_t)w >= cap - at) return -1;
        at += (size_t)w;
    }
    w = snprintf((char *)out + at, cap - at, "],\"next\":-1,\"elapsed_ms\":%lld}", mono_ms() - t0);
    if (w < 0 || (size_t)w >= cap - at) return -1;
    *out_len = at + (size_t)w;
    return 0;
}
