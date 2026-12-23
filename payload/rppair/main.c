/* The helper's pairing program (src/rp_pair_wire.h): asks the PS4 for a Remote Play pairing number,
 * in a process of its own, so a call that crashes or never comes back does not take the helper
 * along. Never sent by hand: without the helper's slot filled in it does nothing.
 *
 * The calls, as PS5Upload's helper makes them on a PS5 (its remoteplay.c and rp_pair.c). Seen to work
 * on a PS4 Pro (9.00, 2026-12-23), after this one, which this process has to make itself: without it
 * sceRemoteplayInitialize never comes back (2026-12-11):
 *   int sceUserServiceInitialize(void *params)            (NULL); 0x80960003: it was already
 *   int sceRemoteplayInitialize(void *opt, size_t size)   (0, 0); 0x80FC0003: it was already
 *   int sceRemoteplayNotifyPinCodeError(int code)         1: a number made before is of no use now
 *   int sceRemoteplayGeneratePinCode(uint32_t *pin)
 *   int sceRemoteplayConfirmDeviceRegist(uint32_t *status, uint32_t *error)   2 paired, 3 failed, 4 over
 * The last one ends a pairing for the PS4, one that was called off too: until it is asked, Remote Play
 * takes no session (port 9295 stays closed; seen on 9.00).
 * Nothing in the registry is read or written. Each call is logged in startup.log before it runs;
 * the number never is. */
#include <arpa/inet.h>
#include <fcntl.h>
#include <netinet/in.h>
#include <poll.h>
#include <pthread.h>
#include <signal.h>
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <sys/socket.h>
#include <time.h>
#include <unistd.h>

#include "rp_pair_wire.h"
#include "start_trace.h"

int sceKernelLoadStartModule(const char *path, size_t argc, const void *argv, uint32_t flags, void *opt, int *res);
int sceKernelDlsym(int handle, const char *symbol, void **addr);

/* Linked, as apps.c links it: looked up in a copy loaded by hand, it crashed on 9.00. */
int sceUserServiceInitialize(void *params);

#define ALREADY_INITIALIZED ((int)0x80FC0003)
#define USER_ALREADY_INITIALIZED ((int)0x80960003)

__attribute__((used)) volatile rpp_slot_t rpp_slot = { RPP_MAGIC, 0, 0, "", "" };

static int g_fd = -1;

/* When the call in progress began (monotonic seconds), 0 for none. */
static volatile long long g_began;

static long long now_s(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (long long)ts.tv_sec + 1; /* never 0 */
}

static void say(const char *fmt, ...) __attribute__((format(printf, 1, 2)));
static void say(const char *fmt, ...) {
    char line[128];
    size_t at = 0, n;
    va_list ap;
    va_start(ap, fmt);
    vsnprintf(line, sizeof line - 1, fmt, ap);
    va_end(ap);
    n = strlen(line);
    line[n++] = '\n';
    while (at < n) {
        ssize_t w = send(g_fd, line + at, n - at, 0);
        if (w <= 0) return;
        at += (size_t)w;
    }
}

static void begin(const char *what) {
    start_tracef("PAIR %s begin", what);
    say("begin %s", what);
    g_began = now_s();
}

static int ended(const char *what, int rc) {
    g_began = 0;
    start_tracef("PAIR %s end rc=0x%08x", what, (unsigned)rc);
    say("rc %s %08x", what, (unsigned)rc);
    return rc;
}

/* Ends the process when a call does not come back. */
static void *watch(void *arg) {
    (void)arg;
    for (;;) {
        long long b = g_began;
        if (b != 0 && now_s() - b > RPP_CALL_S) {
            start_trace("PAIR that call did not come back: ending this process");
            _exit(70);
        }
        usleep(250 * 1000);
    }
    return NULL;
}

static void *find(int lib, const char *name) {
    void *p = NULL;
    if (sceKernelDlsym(lib, name, &p) != 0) p = NULL;
    if (!p) start_tracef("PAIR %s is not on this PS4", name);
    return p;
}

/* Waits for the helper's word: 1 paired, 0 the number is to be made unusable. */
static int wait_word(void) {
    long long until = now_s() + RPP_PIN_S;
    char buf[64];
    size_t have = 0;
    while (now_s() < until) {
        struct pollfd p = { g_fd, POLLIN, 0 };
        ssize_t n;
        if (poll(&p, 1, 500) <= 0) continue;
        n = recv(g_fd, buf + have, sizeof buf - 1 - have, 0);
        if (n <= 0) return 0;
        have += (size_t)n;
        buf[have] = 0;
        if (strncmp(buf, "done\n", 5) == 0) return 1;
        if (strchr(buf, '\n') || have >= sizeof buf - 1) return 0;
    }
    return 0;
}

/* Asks until the PS4 says the pairing is over (5 s at most). */
static void finish(int (*confirm)(uint32_t *, uint32_t *)) {
    uint32_t status[8] = { 0 }, error[8] = { 0 }; /* room around, as for the number */
    int rc = 0, i;
    begin("confirm");
    for (i = 0; i < 20; i++) {
        rc = confirm(status, error);
        if (rc != 0 || status[0] >= 2) break;
        usleep(250 * 1000);
    }
    (void)ended("confirm", rc);
    start_tracef("PAIR over: status %u error 0x%08x", (unsigned)status[0], (unsigned)error[0]);
}

/* The calls; the word that says how it went. */
static const char *pair(const char *stop_after) {
    /* The number's own place, with room around it: a PS4 that writes more than 4 bytes there
     * writes over nothing. */
    static union {
        uint32_t pin;
        uint8_t raw[256];
    } box;
    int (*init)(void *, size_t) = NULL;
    int (*make)(uint32_t *) = NULL;
    int (*spoil)(int) = NULL;
    int (*confirm)(uint32_t *, uint32_t *) = NULL;
    void *p;
    int lib, rc, i, more = 0;

    begin("user");
    rc = ended("user", sceUserServiceInitialize(NULL));
    if (rc != 0 && rc != USER_ALREADY_INITIALIZED) return "init_failed";

    begin("load");
    lib = ended("load", sceKernelLoadStartModule("/system/common/lib/libSceRemoteplay.sprx", 0, NULL, 0, NULL, NULL));
    if (lib < 0) return "load_failed";
    if ((p = find(lib, "sceRemoteplayInitialize"))) memcpy(&init, &p, sizeof p);
    if ((p = find(lib, "sceRemoteplayGeneratePinCode"))) memcpy(&make, &p, sizeof p);
    if ((p = find(lib, "sceRemoteplayNotifyPinCodeError"))) memcpy(&spoil, &p, sizeof p);
    if ((p = find(lib, "sceRemoteplayConfirmDeviceRegist"))) memcpy(&confirm, &p, sizeof p);
    if (!init || !make || !spoil || !confirm) return "not_there";
    if (strcmp(stop_after, "load") == 0) return "ok";

    begin("init");
    rc = ended("init", init(NULL, 0));
    if (rc != 0 && rc != ALREADY_INITIALIZED) return "init_failed";
    if (strcmp(stop_after, "init") == 0) return "ok";

    begin("clear");
    (void)ended("clear", spoil(1));
    if (strcmp(stop_after, "clear") == 0) return "ok";
    if (strcmp(stop_after, "pin") != 0) return "ok"; /* not a word this knows: no further */

    memset(&box, 0xA5, sizeof box);
    begin("pin");
    rc = ended("pin", make(&box.pin));
    if (rc != 0) return "pin_failed";
    for (i = (int)sizeof box.pin; i < (int)sizeof box.raw; i++) more += box.raw[i] != 0xA5;
    if (more) start_tracef("PAIR the PS4 wrote more than the number (%d bytes)", more);
    if (box.pin <= 99999999u) {
        say("pin %08u", (unsigned)box.pin);
        rc = wait_word();
        start_tracef("PAIR the helper said %s", rc ? "paired" : "no more");
        if (rc) {
            finish(confirm);
            return "ok";
        }
    } else {
        start_trace("PAIR what it wrote is not a number of 8 digits");
        rc = -1;
    }
    begin("clear");
    (void)ended("clear", spoil(1));
    finish(confirm);
    return rc < 0 ? "bad_pin" : "ok";
}

int main(void) {
    struct sockaddr_in a;
    struct timeval to = { 3, 0 };
    char token[RPP_TOKEN + 1], stop_after[sizeof rpp_slot.stop_after + 1];
    const char *how;
    pthread_t t;
    size_t i;
    int null, shared = (uint32_t)getpid() == rpp_slot.helper_pid;

    if (rpp_slot.port == 0 || rpp_slot.port > 65535) return 0;
    for (i = 0; i < RPP_TOKEN; i++) token[i] = rpp_slot.token[i];
    token[RPP_TOKEN] = 0;
    for (i = 0; i < sizeof rpp_slot.stop_after; i++) stop_after[i] = rpp_slot.stop_after[i];
    stop_after[i] = 0;

    if (!shared) {
        signal(SIGPIPE, SIG_IGN);
        /* The loader gives its connection as stdin and stdout: let it go. */
        null = open("/dev/null", O_RDWR);
        if (null >= 0) {
            dup2(null, STDIN_FILENO);
            dup2(null, STDOUT_FILENO);
            dup2(null, STDERR_FILENO);
            if (null > STDERR_FILENO) close(null);
        }
    }
    g_fd = socket(AF_INET, SOCK_STREAM, 0);
    if (g_fd < 0) return 0;
    memset(&a, 0, sizeof a);
    a.sin_len = sizeof a;
    a.sin_family = AF_INET;
    a.sin_port = htons((uint16_t)rpp_slot.port);
    a.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    (void)setsockopt(g_fd, SOL_SOCKET, SO_SNDTIMEO, &to, sizeof to);
    if (connect(g_fd, (struct sockaddr *)&a, sizeof a) != 0) {
        close(g_fd); /* the helper is gone */
        return 0;
    }
    say("hello %s %d", token, (int)getpid());
    if (shared) {
        say("shared");
        close(g_fd);
        return 0;
    }
    if (pthread_create(&t, NULL, watch, NULL) != 0) {
        say("end no_thread");
        close(g_fd);
        return 0;
    }
    pthread_detach(t);
    how = pair(stop_after);
    start_tracef("PAIR end: %s", how);
    say("end %s", how);
    close(g_fd);
    return 0;
}
