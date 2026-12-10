/* PS4Upload pad test: the guest-pad spike's console test (payload/padtest/README.md, "Test plan").
 * SPIKE: not run on a PS4 yet.
 *
 * Two builds from this file (payload/Makefile):
 *   padprobe.elf  (read only) loads libSceMbus and libScePad, looks up the virtual-pad calls,
 *                 writes the first bytes of each (to read their arguments off the 9.00 code later),
 *                 lists the signed-in users and says whether the kernel log can be read. It adds no
 *                 pad, changes no credentials and calls nothing in libScePad.
 *   padtest.elf   the probe, then the helper's own vpad code (src/vpad_ps4.c, same calls, same
 *                 order) adds ONE virtual pad as Player 2 for about 60 s:
 *                   t=2 s  PS pressed (the console asks "Who's using this controller?")
 *                   t=6 s  Cross pressed (picks the highlighted user in that question)
 *                   t=10 s on: Cross every second, the left stick round in circles
 *                 Every 2 s it prints what libScePad reads for each signed-in user (scePadOpen +
 *                 scePadReadState) and what the console asked of the pad (rumble, light bar).
 *                 At the end the pad is removed. The device type is 3, or the number in
 *                 /data/ps4upload/debug/padtest-type (1, 2 or 3).
 * Everything goes to stdout (the loader's connection) and /data/ps4upload/padtest.log; a
 * notification marks the start and the end. */
#include <errno.h>
#include <fcntl.h>
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>

#include "config.h"
#include "notify.h"
#include "vpad_ps4.h"

int sceKernelLoadStartModule(const char *path, size_t argc, const void *argv, uint32_t flags, void *opt, int *res);
int sceKernelDlsym(int handle, const char *symbol, void **addr);

static FILE *g_log;

static void say(const char *fmt, ...) __attribute__((format(printf, 1, 2)));
static void say(const char *fmt, ...) {
    va_list ap;
    va_start(ap, fmt);
    vprintf(fmt, ap);
    va_end(ap);
    fflush(stdout);
    if (g_log) {
        va_start(ap, fmt);
        vfprintf(g_log, fmt, ap);
        va_end(ap);
        fflush(g_log);
    }
}

static __attribute__((unused)) long long mono_ms(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (long long)ts.tv_sec * 1000LL + ts.tv_nsec / 1000000LL;
}

/* ── What the helper's vpad code needs from apps.c, for this standalone test ──────────────────── */

void apps_sony_lock(void) {}
void apps_sony_unlock(void) {}
int apps_foreground_user(int32_t *user) {
    *user = -1;
    return -1;
}

/* ── Probe (read only) ────────────────────────────────────────────────────────────────────────── */

typedef struct {
    int32_t ids[4];
} login_list_t;

static int (*p_login_list)(login_list_t *);
static int (*p_pad_open)(int32_t uid, int32_t type, int32_t index, const void *param);
static int (*p_pad_read_state)(int32_t handle, vpad_pad_data_t *d);

static int load(const char *a, const char *b) {
    int h = sceKernelLoadStartModule(a, 0, NULL, 0, NULL, NULL);
    if (h < 0) h = sceKernelLoadStartModule(b, 0, NULL, 0, NULL, NULL);
    return h;
}

static void dump_fn(int h, const char *name, FILE *bin) {
    void *p = NULL;
    const uint8_t *c;
    int i;
    if (sceKernelDlsym(h, name, &p) != 0 || !p) {
        say("  %-44s not on this PS4\n", name);
        return;
    }
    c = (const uint8_t *)p;
    say("  %-44s %p:", name, p);
    for (i = 0; i < 16; i++) say(" %02x", c[i]);
    say("\n");
    if (bin) {
        uint32_t len = 256;
        uint64_t addr = (uint64_t)(uintptr_t)p;
        fprintf(bin, "%s", name);
        fputc(0, bin);
        fwrite(&addr, sizeof addr, 1, bin);
        fwrite(&len, sizeof len, 1, bin);
        fwrite(c, 1, len, bin);
    }
}

static int probe(void) {
    static const char *const pad_calls[] = {
        "scePadInit", "scePadSetProcessPrivilege", "scePadVirtualDeviceAddDevice", "scePadVertualDeviceAddDevice",
        "scePadVirtualDeviceInsertData", "scePadVirtualDeviceDeleteDevice", "scePadVirtualDeviceGetRemoteSetting",
        "scePadVirtualDeviceDisableButtonRemapping", "scePadOpen", "scePadReadState", "scePadGetHandle"};
    static const char *const mbus_calls[] = {"sceMbusBindDeviceWithUserId", "sceMbusGetDeviceInfo",
                                             "sceMbusDisconnectDevice"};
    int hm, hp, hu, fd;
    size_t i;
    void *p;
    FILE *bin;
    login_list_t l;
    say("== probe (read only)\n");
    hm = load("/system/common/lib/libSceMbus.sprx", "libSceMbus.sprx");
    say("libSceMbus: 0x%x\n", (unsigned)hm);
    if (hm < 0) return -1;
    hp = load("/system/common/lib/libScePad.sprx", "libScePad.sprx");
    say("libScePad: 0x%x\n", (unsigned)hp);
    if (hp < 0) return -1;
    (void)mkdir(PS4UPLOAD_ROOT "/debug", 0777);
    bin = fopen(PS4UPLOAD_ROOT "/debug/pad-calls.bin", "wb");
    for (i = 0; i < sizeof pad_calls / sizeof pad_calls[0]; i++) dump_fn(hp, pad_calls[i], bin);
    for (i = 0; i < sizeof mbus_calls / sizeof mbus_calls[0]; i++) dump_fn(hm, mbus_calls[i], bin);
    if (bin) fclose(bin);
    say("(256 bytes of each call in %s/debug/pad-calls.bin)\n", PS4UPLOAD_ROOT);
    p = NULL;
    if (sceKernelDlsym(hp, "scePadOpen", &p) == 0) memcpy(&p_pad_open, &p, sizeof p);
    p = NULL;
    if (sceKernelDlsym(hp, "scePadReadState", &p) == 0) memcpy(&p_pad_read_state, &p, sizeof p);
    hu = load("/system/common/lib/libSceUserService.sprx", "libSceUserService.sprx");
    p = NULL;
    if (hu >= 0 && sceKernelDlsym(hu, "sceUserServiceGetLoginUserIdList", &p) == 0)
        memcpy(&p_login_list, &p, sizeof p);
    if (p_login_list) {
        for (i = 0; i < 4; i++) l.ids[i] = -1;
        say("signed in: 0x%x ->", (unsigned)p_login_list(&l));
        for (i = 0; i < 4; i++) say(" 0x%08x", (unsigned)l.ids[i]);
        say("\n");
    }
    fd = open("/dev/klog", O_RDONLY | O_NONBLOCK);
    say("/dev/klog: %s (errno %d); the HEN's log server on 3232 is tried first by the helper\n",
        fd >= 0 ? "opened" : "not opened", fd >= 0 ? 0 : errno);
    if (fd >= 0) close(fd);
    {
        struct stat st;
        say("/dev/hid: %s\n", stat("/dev/hid", &st) == 0 ? "present" : "absent");
    }
    return 0;
}

/* ── Test (adds one pad) ──────────────────────────────────────────────────────────────────────── */

#ifdef PADTEST_ADD

#define TOK "70ad7e57000000000000000000000002"

static char out[2048];
static size_t out_len;

static void rpc(int (*fn)(const vpad_env_t *, const char *, size_t, char *, size_t, size_t *), const char *what,
                const char *body, int quiet) {
    out_len = 0;
    if (fn(vpad_console_env(), body, strlen(body), out, sizeof out - 1, &out_len) != 0) out_len = 0;
    out[out_len] = 0;
    if (!quiet || strstr(out, "\"ok\":false")) say("%s %s -> %s\n", what, body, out);
}

static void read_users(void) {
    login_list_t l;
    int i;
    if (!p_login_list || !p_pad_open || !p_pad_read_state) return;
    for (i = 0; i < 4; i++) l.ids[i] = -1;
    if (p_login_list(&l) != 0) return;
    for (i = 0; i < 4; i++) {
        vpad_pad_data_t d;
        int h, rc;
        if (l.ids[i] <= 0) continue;
        h = p_pad_open(l.ids[i], 0, 0, NULL); /* a second open answers ALREADY_OPENED: fine */
        memset(&d, 0, sizeof d);
        rc = h >= 0 ? p_pad_read_state(h, &d) : h;
        say("  user 0x%08x handle 0x%x read 0x%x connected %u buttons 0x%08x lx %u ly %u count %u\n",
            (unsigned)l.ids[i], (unsigned)h, (unsigned)rc, d.connected, (unsigned)d.buttons, d.lx, d.ly, d.count);
    }
}

static int device_type(void) {
    FILE *f = fopen(PS4UPLOAD_ROOT "/debug/padtest-type", "r");
    int t = VPAD_DEFAULT_TYPE;
    if (f) {
        if (fscanf(f, "%d", &t) != 1 || t < 1 || t > 3) t = VPAD_DEFAULT_TYPE;
        fclose(f);
    }
    return t;
}

static void test(void) {
    char body[256];
    long long start, now, last_print = 0, last_state = 0;
    uint32_t seq = 0;
    int type = device_type();
    say("== test: one virtual pad as Player 2, type %d, about 60 s\n", type);
    snprintf(body, sizeof body, "{\"slot\":2,\"token\":\"%s\",\"type\":%d}", TOK, type);
    rpc(vpad_open_json, "vpad.open", body, 0);
    if (!strstr(out, "\"ok\":true")) return;
    notify("PS4Upload pad test: a pad was added as Player 2");
    start = mono_ms();
    while ((now = mono_ms()) - start < 60000) {
        long long t = now - start;
        if (now - last_state >= 50) {
            uint32_t b = 0;
            int lx = 128, ly = 128;
            if (t >= 2000 && t < 2300) b = VPAD_BTN_PS;
            else if (t >= 6000 && t < 6200) b = VPAD_BTN_CROSS;
            else if (t >= 10000) {
                double a = (double)(t % 2000) / 2000.0 * 6.2831853;
                /* no libm needed: a rough circle from a parabola per quarter */
                double x = a < 3.1416 ? 1.0 - a / 1.5708 : -1.0 + (a - 3.1416) / 1.5708;
                double y = (a < 1.5708 || a > 4.7124) ? 1.0 - x * x : -(1.0 - x * x);
                lx = 128 + (int)(x * 120.0);
                ly = 128 + (int)(y * 120.0);
                if (t % 1000 < 150) b = VPAD_BTN_CROSS;
            }
            snprintf(body, sizeof body, "{\"slot\":2,\"token\":\"%s\",\"seq\":%u,\"buttons\":%u,\"lx\":%d,\"ly\":%d}",
                     TOK, ++seq, (unsigned)b, lx, ly);
            rpc(vpad_state_json, "vpad.state", body, 1);
            last_state = now;
        }
        vpad_tick(vpad_console_env(), now);
        if (now - last_print >= 2000) {
            say("t=%llds\n", t / 1000);
            read_users();
            rpc(vpad_output_json, "  vpad.output", "{\"slot\":2}", 0);
            last_print = now;
        }
        usleep(VPAD_TICK_MS * 1000);
    }
    out_len = 0;
    if (vpad_status_json(vpad_console_env(), out, sizeof out - 1, &out_len) == 0) {
        out[out_len] = 0;
        say("vpad.status -> %s\n", out);
    }
    snprintf(body, sizeof body, "{\"slot\":2,\"token\":\"%s\"}", TOK);
    rpc(vpad_close_json, "vpad.close", body, 0);
    vpad_console_stop();
}

#endif

int main(void) {
    (void)mkdir(PS4UPLOAD_ROOT, 0777);
    g_log = fopen(PS4UPLOAD_ROOT "/padtest.log", "a");
    say("PS4Upload pad test (%s), pid %d, time %lld\n", PS4UPLOAD_VERSION, (int)getpid(), (long long)time(NULL));
#ifdef PADTEST_ADD
    notify("PS4Upload pad test: starting (about 60 s)");
#else
    notify("PS4Upload pad probe: reading only");
#endif
    if (probe() == 0) {
#ifdef PADTEST_ADD
        test();
#endif
    }
    say("done\n");
    notify("PS4Upload pad test: done");
    if (g_log) fclose(g_log);
    return 0;
}
