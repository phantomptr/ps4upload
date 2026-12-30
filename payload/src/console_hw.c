/* The Console screen's smaller parts: see console_hw.h. */
#include "console_hw.h"

#include <string.h>

int time_set_ok(long long unix_s) { return unix_s >= 1356998400LL && unix_s < 4102444800LL; } /* 2013 .. 2100 */

int periph_call(const char *action, const char **sym, int *arg, int *then) {
    static const struct {
        const char *action, *sym;
        int arg, then;
    } calls[] = {
        { "beep", "sceKernelIccSetBuzzer", 1, -1 },
        { "bd_power_off", "sceKernelIccControlBDPowerState", 0, -1 },
        { "bd_power_on", "sceKernelIccControlBDPowerState", 1, -1 },
        /* 2 is "eject"; a drive that does not know it gets its power taken and given back */
        { "eject_disc", "sceKernelIccControlBDPowerState", 2, 0 },
    };
    size_t i;
    for (i = 0; i < sizeof calls / sizeof calls[0]; i++) {
        if (strcmp(action, calls[i].action) != 0) continue;
        *sym = calls[i].sym;
        *arg = calls[i].arg;
        *then = calls[i].then;
        return 0;
    }
    return -1;
}

#ifndef CONSOLE_HW_HOST_TEST
#include <sys/types.h>
#include <sys/socket.h>
#include <sys/sysctl.h>
#include <sys/time.h>
#include <net/if.h>
#include <net/if_dl.h>
#include <net/route.h>
#include <netinet/in.h>
#include <errno.h>
#include <pthread.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>

#include "apps.h"
#include "json_lite.h"
#include "start_trace.h"

int sceKernelDlsym(int handle, const char *symbol, void **addr);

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

/* A libkernel function, looked up (its module handle differs by the kind of process: apps.c's
 * usage_lookup), or NULL: this firmware has none. */
static void *kernel_fn(const char *name) {
    static const int handles[2] = { 0x2001, 1 };
    void *p;
    int i;
    for (i = 0; i < 2; i++) {
        p = NULL;
        if (sceKernelDlsym(handles[i], name, &p) == 0 && p) return p;
    }
    return NULL;
}

/* The routing sockets' sockaddrs sit one after another, each padded to a long. */
static size_t sa_step(const struct sockaddr *sa) {
    return sa->sa_len ? (1 + ((sa->sa_len - 1u) | (sizeof(long) - 1))) : sizeof(long);
}

typedef struct {
    int index, up, mtu;
    char name[IFNAMSIZ], mac[18], ip[16];
} net_if_t;

#define NET_IFS 16

/* The interface list the kernel gives (sysctl NET_RT_IFLIST): a message for each interface, and
 * one for each of its addresses. Nothing outside a message is read. */
static int read_ifs(const unsigned char *buf, size_t len, net_if_t *ifs) {
    size_t at = 0;
    int count = 0, i, bit;
    while (at + sizeof(struct ifa_msghdr) <= len) {
        struct ifa_msghdr h; /* both messages start alike */
        const unsigned char *m = buf + at;
        memcpy(&h, m, sizeof h);
        if (h.ifam_msglen < sizeof h || at + h.ifam_msglen > len) break;
        at += h.ifam_msglen;
        if (h.ifam_type == RTM_IFINFO && h.ifam_msglen >= sizeof(struct if_msghdr) &&
            count < NET_IFS) {
            struct if_msghdr f;
            struct sockaddr_dl dl;
            net_if_t *n = &ifs[count];
            size_t k;
            memcpy(&f, m, sizeof f);
            /* The link address follows the header, whose size is the kernel's own (its interface
             * data differs between system versions): found by what it is, not by an offset. */
            {
                size_t o;
                dl.sdl_family = 0;
                for (o = 4; o + sizeof dl <= h.ifam_msglen; o += 4) {
                    memcpy(&dl, m + o, sizeof dl);
                    if (dl.sdl_family == AF_LINK && dl.sdl_len >= 8 && dl.sdl_index == f.ifm_index) break;
                    dl.sdl_family = 0;
                }
            }
            if (dl.sdl_family != AF_LINK || dl.sdl_nlen == 0 || dl.sdl_nlen >= IFNAMSIZ || dl.sdl_nlen > sizeof dl.sdl_data) continue;
            memset(n, 0, sizeof *n);
            for (k = 0; k < dl.sdl_nlen; k++) {
                char c = dl.sdl_data[k];
                n->name[k] = c > 0x20 && c < 0x7f && c != '"' && c != '\\' ? c : '?';
            }
            n->index = f.ifm_index;
            n->up = (f.ifm_flags & IFF_UP) != 0;
            n->mtu = (int)f.ifm_data.ifi_mtu;
            if (dl.sdl_alen == 6 && dl.sdl_nlen + 6u <= sizeof dl.sdl_data) {
                const unsigned char *x = (const unsigned char *)dl.sdl_data + dl.sdl_nlen;
                snprintf(n->mac, sizeof n->mac, "%02x:%02x:%02x:%02x:%02x:%02x", x[0], x[1], x[2], x[3], x[4], x[5]);
            }
            count++;
        } else if (h.ifam_type == RTM_NEWADDR) {
            size_t o = sizeof h;
            for (bit = 0; bit < RTAX_MAX && o + sizeof(struct sockaddr) <= h.ifam_msglen; bit++) {
                struct sockaddr sa;
                if (!(h.ifam_addrs & (1 << bit))) continue;
                memcpy(&sa, m + o, sizeof sa);
                if (bit == RTAX_IFA && sa.sa_family == AF_INET) {
                    const unsigned char *x = (const unsigned char *)sa.sa_data + 2; /* past the port */
                    for (i = 0; i < count; i++)
                        if (ifs[i].index == h.ifam_index && !ifs[i].ip[0])
                            snprintf(ifs[i].ip, sizeof ifs[i].ip, "%u.%u.%u.%u", x[0], x[1], x[2], x[3]);
                }
                o += sa_step(&sa);
            }
        }
    }
    return count;
}

int net_interfaces_rpc(uint8_t *out, size_t cap, size_t *out_len) {
    int mib[6] = { CTL_NET, PF_ROUTE, 0, 0, NET_RT_IFLIST, 0 };
    net_if_t ifs[NET_IFS];
    unsigned char *buf;
    size_t len = 0, at;
    int n, i, count, shown = 0;
    if (sysctl(mib, 6, NULL, &len, NULL, 0) != 0) return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"errno %d\"}", errno);
    len += len / 4 + 1024;
    if (len > 256 * 1024 || !(buf = malloc(len))) return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"no_memory\"}");
    if (sysctl(mib, 6, buf, &len, NULL, 0) != 0) {
        free(buf);
        return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"errno %d\"}", errno);
    }
    count = read_ifs(buf, len, ifs);
    free(buf);
    n = snprintf((char *)out, cap, "{\"ok\":true,\"interfaces\":[");
    if (n < 0 || (size_t)n >= cap) return -1;
    at = (size_t)n;
    for (i = 0; i < count; i++) {
        if (!ifs[i].ip[0] && !ifs[i].mac[0]) continue;
        n = snprintf((char *)out + at, cap - at, "%s{\"name\":\"%s\",\"up\":%s,\"mtu\":%d,\"mac\":\"%s\",\"ipv4\":\"%s\"}",
                     shown ? "," : "", ifs[i].name, ifs[i].up ? "true" : "false", ifs[i].mtu, ifs[i].mac, ifs[i].ip);
        if (n < 0 || (size_t)n >= cap - at) return -1;
        at += (size_t)n;
        shown++;
    }
    n = snprintf((char *)out + at, cap - at, "]}");
    if (n < 0 || (size_t)n >= cap - at) return -1;
    *out_len = at + (size_t)n;
    return 0;
}

int power_telemetry_rpc(uint8_t *out, size_t cap, size_t *out_len) {
    static const char *const names[4] = { "sceKernelIccGetPowerOperatingTime", "sceKernelIccGetPowerNumberOfBootShutdown",
                                          "sceKernelIccGetThermalAlert", "sceKernelIccGetPowerUpCause" };
    static const size_t width[4] = { 4, 4, 2, 1 };
    /* Far more room than any of them should write. */
    static _Alignas(16) unsigned char v[4][256];
    static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
    char text[4][16];
    int i, found = 0, read = 0, rc;
    pthread_mutex_lock(&lock);
    memset(v, 0, sizeof v);
    for (i = 0; i < 4; i++) {
        int (*fn)(void *);
        void *p = kernel_fn(names[i]);
        unsigned n = 0;
        snprintf(text[i], sizeof text[i], "null");
        if (!p) continue;
        found++;
        memcpy(&fn, &p, sizeof fn);
        start_tracef("SONY %s begin", names[i]);
        apps_sony_lock();
        rc = fn(v[i]);
        apps_sony_unlock();
        start_tracef("SONY %s end rc=0x%x", names[i], (unsigned)rc);
        if (rc != 0) continue;
        memcpy(&n, v[i], width[i]); /* little-endian: the low bytes are the value */
        /* A PS4 Pro (9.00) answers 0 for the hours and the boots of a years-old console: not read. */
        if (n == 0 && i < 2) continue;
        snprintf(text[i], sizeof text[i], "%u", n);
        read++;
    }
    pthread_mutex_unlock(&lock);
    return reply(out, cap, out_len,
                 "{\"ok\":true,\"status\":\"%s\",\"operating_seconds\":%s,\"boot_cycles\":%s,\"thermal_alert_flags\":%s,\"power_up_cause\":%s}",
                 read == 4   ? "ok"
                 : read      ? "partial"
                 : found     ? "calls_failed"
                             : "unsupported_firmware",
                 text[0], text[1], text[2], text[3]);
}

int time_set_rpc(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len) {
    long long want = 0;
    struct timeval tv, before;
    int (*set)(const struct timeval *, const struct timezone *);
    void *p = kernel_fn("sceKernelSettimeofday");
    int rc;
    if (!body || apps_json_int(body, len, "unix", &want) != 0 || !time_set_ok(want))
        return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"bad_request\"}");
    if (gettimeofday(&before, NULL) != 0) before.tv_sec = 0;
    memset(&tv, 0, sizeof tv);
    tv.tv_sec = (time_t)want;
    if (!p) return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"unavailable\"}");
    memcpy(&set, &p, sizeof set);
    if ((rc = set(&tv, NULL)) != 0) return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"refused\",\"code\":\"0x%08x\"}", (unsigned)rc);
    /* What the clock says now, not what was asked for. */
    if (gettimeofday(&tv, NULL) != 0) tv.tv_sec = (time_t)want;
    if (tv.tv_sec < want - 5 || tv.tv_sec > want + 60)
        return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"refused\",\"code\":\"unchanged\"}");
    start_tracef("TIME set from %lld to %lld", (long long)before.tv_sec, want);
    return reply(out, cap, out_len, "{\"ok\":true,\"before\":%lld,\"unix\":%lld}", (long long)before.tv_sec, (long long)tv.tv_sec);
}

int periph_rpc(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len) {
    char action[32];
    const char *sym;
    int arg, then, rc, cycled = 0;
    int (*fn)(int);
    void *p;
    (void)json_lite_bool;
    if (!body || json_lite_str(body, len, "action", action, sizeof action) != 1 || periph_call(action, &sym, &arg, &then) != 0)
        return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"bad_request\"}");
    if (!(p = kernel_fn(sym))) return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"unavailable\"}");
    memcpy(&fn, &p, sizeof fn);
    start_tracef("SONY %s(%d) begin", sym, arg);
    apps_sony_lock();
    rc = fn(arg);
    if (rc != 0 && then >= 0) {
        (void)fn(then);
        rc = fn(1);
        cycled = 1;
    }
    apps_sony_unlock();
    start_tracef("SONY %s(%d) end rc=0x%x", sym, arg, (unsigned)rc);
    if (rc != 0) return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"refused\",\"code\":\"0x%08x\"}", (unsigned)rc);
    /* Said when the action itself was refused and only the drive's power was taken and given back. */
    return reply(out, cap, out_len, "{\"ok\":true,\"action\":\"%s\"%s}", action, cycled ? ",\"power_cycled\":true" : "");
}
#endif
