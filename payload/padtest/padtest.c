/* PS4Upload pad test: the guest-pad spike's console test (payload/padtest/README.md, "Test plan").
 * Run on a 9.00 PS4 Pro: the pad is added as Player 2 (README.md, Status).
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
 *                 The set-up order is the letter in /data/ps4upload/debug/padtest-variant (0, A, B
 *                 or C; see vpad_set_init_variant in src/vpad_ps4.h), C when there is none.
 * A crash logs its signal and the step it was in. A watchdog thread logs "still in <step>" while one console call has not come back,
 * and after 25 s logs "stuck in <step>" and ends the process, so a hang never needs a kill.
 * Everything goes to /data/ps4upload/padtest.log (the sender's connection is closed by then); a
 * notification marks the start and the end. */
#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <signal.h>
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/ucontext.h>
#include <time.h>
#include <unistd.h>

#include "config.h"
#include "notify.h"
#include "vpad_ps4.h"

int sceKernelLoadStartModule(const char *path, size_t argc, const void *argv, uint32_t flags, void *opt, int *res);
int sceKernelDlsym(int handle, const char *symbol, void **addr);
int sceUserServiceInitialize(void *params);

static FILE *g_log;

/* The probe's own console call in progress (the vpad code keeps its own: vpad_current_step). */
static const char *volatile g_pt_step;
static volatile long long g_pt_since;

static void say(const char *fmt, ...) __attribute__((format(printf, 1, 2)));
static void say(const char *fmt, ...) {
    va_list ap;
    if (g_log) {
        va_start(ap, fmt);
        vfprintf(g_log, fmt, ap);
        va_end(ap);
        fflush(g_log);
    }
}

static long long mono_ms(void) {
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

int sceUserServiceGetLoginUserIdList(login_list_t *list);
static int (*p_login_list)(login_list_t *);
static int (*p_pad_open)(int32_t uid, int32_t type, int32_t index, const void *param);
static int (*p_pad_read_state)(int32_t handle, vpad_pad_data_t *d);

static void pt_in(const char *name) {
    g_pt_since = mono_ms();
    g_pt_step = name;
    say("%s ...\n", name);
}

static int pt_out(int rc) {
    say("%s -> 0x%08x\n", g_pt_step ? g_pt_step : "?", (unsigned)rc);
    g_pt_step = NULL;
    return rc;
}

static int load(const char *a, const char *b) {
    int h;
    pt_in(a);
    h = pt_out(sceKernelLoadStartModule(a, 0, NULL, 0, NULL, NULL));
    if (h < 0) {
        pt_in(b);
        h = pt_out(sceKernelLoadStartModule(b, 0, NULL, 0, NULL, NULL));
    }
    return h;
}

/* ── Watchdog: a console call that never comes back ends the test after 25 s ─────────────────── */

#define PT_STUCK_S 25

/* A crash would end the log in the middle of a step, like a hang: say which it was. Only write()
 * and _exit() here. A kill from outside (SIGKILL) cannot be caught and leaves no line. */
static int g_crash_fd = -1;
static volatile int g_crashed;

static void put(const char *s) {
    if (g_crash_fd >= 0) (void)!write(g_crash_fd, s, strlen(s));
}

static void put_hex(uint64_t v) {
    char b[19] = "0x";
    int i;
    for (i = 0; i < 16; i++) b[2 + i] = "0123456789abcdef"[(v >> (60 - 4 * i)) & 15];
    b[18] = 0;
    put(b);
}

static void on_crash(int sig, siginfo_t *si, void *ctx) {
    const char *step = vpad_current_step(NULL);
    g_crashed = 1; /* the watchdog leaves the process to this report */
    if (!step) step = g_pt_step;
    put("CRASH signal ");
    put_hex((uint64_t)sig);
    put(" address ");
    put_hex((uint64_t)(uintptr_t)(si ? si->si_addr : NULL));
    {
        const mcontext_t *m = &((const ucontext_t *)ctx)->uc_mcontext;
        const uint64_t *sp = (const uint64_t *)m->mc_rsp;
        int i;
        put(" rip ");
        put_hex((uint64_t)m->mc_rip);
        put(" err ");
        put_hex((uint64_t)m->mc_err);
        put(" user_init ");
        put_hex((uint64_t)(uintptr_t)sceUserServiceInitialize);
        put(" stack");
        for (i = 0; sp && i < 12; i++) {
            put(" ");
            put_hex(sp[i]);
        }
    }
    put(" in step: ");
    put(step ? step : "(none)");
    put("\n");
    _exit(4);
}

static void catch_crashes(void) {
    static const int sigs[] = {SIGSEGV, SIGBUS, SIGILL, SIGFPE, SIGABRT, SIGTRAP, SIGSYS};
    struct sigaction sa;
    size_t i;
    g_crash_fd = open(PS4UPLOAD_ROOT "/padtest.log", O_WRONLY | O_APPEND | O_CREAT, 0666);
    memset(&sa, 0, sizeof sa);
    sa.sa_sigaction = on_crash;
    sa.sa_flags = SA_SIGINFO;
    for (i = 0; i < sizeof sigs / sizeof sigs[0]; i++)
        if (sigaction(sigs[i], &sa, NULL) != 0) say("no handler for signal %d (errno %d)\n", sigs[i], errno);
}

static void *watchdog(void *arg) {
    long long last_note = 0;
    (void)arg;
    for (;;) {
        long long since = 0, now, secs;
        const char *step;
        sleep(1);
        if (g_crashed) continue;
        step = vpad_current_step(&since);
        if (!step) {
            step = g_pt_step;
            since = g_pt_since;
        }
        if (!step) continue;
        now = mono_ms();
        secs = (now - since) / 1000;
        if (secs >= PT_STUCK_S) {
            say("stuck in %s after %lld s: ending the test (variant %c)\n", step, secs, vpad_init_variant());
            notify("PS4Upload pad test: stuck, ended (see padtest.log)");
            if (g_log) fflush(g_log);
            fflush(stdout);
            _exit(3);
        }
        if (secs >= 2 && now - last_note >= 5000) {
            say("still in %s after %lld s\n", step, secs);
            last_note = now;
        }
    }
    return NULL;
}

static char read_variant(void) {
    FILE *f = fopen(PS4UPLOAD_ROOT "/debug/padtest-variant", "r");
    int c = EOF;
    if (f) {
        do c = fgetc(f);
        while (c == ' ' || c == '\n' || c == '\r' || c == '\t');
        fclose(f);
    }
    if (c >= 'a' && c <= 'z') c -= 'a' - 'A';
    return (c == '0' || c == 'A' || c == 'B' || c == 'C') ? (char)c : VPAD_INIT_DEFAULT;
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
    int hm, hp, fd;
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
    p_login_list = sceUserServiceGetLoginUserIdList;
    if (p_login_list) {
        for (i = 0; i < 4; i++) l.ids[i] = -1;
        pt_in("sceUserServiceGetLoginUserIdList");
        say("signed in: 0x%x ->", (unsigned)pt_out(p_login_list(&l)));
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
        g_pt_since = mono_ms();
        g_pt_step = "scePadOpen + scePadReadState";
        h = p_pad_open(l.ids[i], 0, 0, NULL); /* a second open answers ALREADY_OPENED: fine */
        memset(&d, 0, sizeof d);
        rc = h >= 0 ? p_pad_read_state(h, &d) : h;
        g_pt_step = NULL;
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
    say("== test: one virtual pad as Player 2, type %d, set-up variant %c, about 60 s\n", type,
        vpad_init_variant());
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
    pthread_t wd;
    (void)mkdir(PS4UPLOAD_ROOT, 0777);
    g_log = fopen(PS4UPLOAD_ROOT "/padtest.log", "a");
    vpad_log_fp = g_log;
    (void)signal(SIGPIPE, SIG_IGN);
    catch_crashes();
    vpad_set_init_variant(read_variant());
    say("PS4Upload pad test (%s), pid %d, time %lld, set-up variant %c\n", PS4UPLOAD_VERSION, (int)getpid(),
        (long long)time(NULL), vpad_init_variant());
    if (pthread_create(&wd, NULL, watchdog, NULL) == 0) pthread_detach(wd);
    else say("no watchdog thread: a hang will need a kill\n");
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
