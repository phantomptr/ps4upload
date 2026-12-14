/* PS4Upload Minion - the PS4 app (title FAKE99266): shows Minion in a window of its own (the
 * system's web browser dialog), so the PS4's Internet Browser keeps the page it had: that is often
 * a jailbreak page, which has to open first after a restart (issue #141). Which address
 * (minion_pick in minion.c):
 *   1. The PS4Upload helper's own Minion pages on this PS4, http://127.0.0.1:9133/, when a TCP
 *      connect to 127.0.0.1:9133 succeeds within 1.5 s (on by default while the helper runs;
 *      the app turns it off per PS4 in Settings › This PS4 › Minion).
 *   2. Otherwise the computer's Minion, from the address file the PS4Upload app keeps on this PS4
 *      while "Minion from this computer" is on (minion.h: /data/ps4upload-minion/url.txt).
 *   3. Otherwise the PS4's notification says, in the PS4's language, to start the helper and
 *      check that Minion is on.
 * The app runs while the window is open. It ends when the window closes, or when the helper's
 * pages ask for it ("Close Minion": they create MINION_CLOSE_FILE). Only when the system refuses
 * the window is the Internet Browser opened instead.
 * That connect asks one thing (GET /window) and is the app's only network use of its own. The app
 * changes nothing on the PS4 but its own log.
 *
 * The system calls are declared here (the OpenOrbis toolchain's stubs link them; socket,
 * setsockopt, connect, poll and getsockopt are libkernel's):
 *   sceSystemServiceLaunchWebBrowser(uri, param) - libSceSystemService; param NULL, as the PS4
 *       Payload SDK's browser sample calls it.
 *   sceWebBrowserDialog* - libSceWebBrowserDialog (a system module, loaded first); the parameter
 *       block is web_dialog_param below.
 *   sceKernelSendNotificationRequest - libkernel; the request layout the PS4Upload helper uses
 *       (payload/src/notify.c).
 * SPDX-License-Identifier: GPL-3.0-or-later */
#include <arpa/inet.h>
#include <errno.h>
#include <fcntl.h>
#include <netinet/in.h>
#include <poll.h>
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <unistd.h>

#include "minion.h"

#ifndef MINION_VERSION
#define MINION_VERSION "0.0.0"
#endif

int sceUserServiceInitialize(const void *params);
int sceSystemServiceLaunchWebBrowser(const char *uri, void *param);
int sceSystemServiceLoadExec(const char *path, const char *const *argv);
int sceSystemServiceParamGetInt(int param, int *value);
int sceSystemServiceHideSplashScreen(void);
int sceUserServiceGetInitialUser(int32_t *user);
int sceKernelUsleep(uint32_t us);
int sceSysmoduleLoadModule(uint16_t id);
int sceCommonDialogInitialize(void);
int sceWebBrowserDialogInitialize(void);
int sceWebBrowserDialogOpen(const void *param);
int sceWebBrowserDialogUpdateStatus(void);
int sceWebBrowserDialogClose(void);
int sceWebBrowserDialogTerminate(void);

#define MODULE_WEB_BROWSER_DIALOG 0x00AB
#define DIALOG_MAGIC 0xC0D1A109u /* plus the low half of the block's own address */
enum { DIALOG_NONE = 0, DIALOG_INITIALIZED = 1, DIALOG_RUNNING = 2, DIALOG_FINISHED = 3 };
enum { WINDOW_WITH_BAR = 1, WINDOW_FULL = 2 };

/* What sceWebBrowserDialogOpen takes: 328 bytes, checked by the system. */
typedef struct {
    uint64_t base_size; /* 48: this and the next two */
    uint8_t base_reserved[36];
    uint32_t magic;
    uint64_t size; /* 328 */
    int32_t mode;  /* WINDOW_WITH_BAR: the system's layout; WINDOW_FULL: the rectangle below */
    int32_t user;
    const char *url;
    const void *callback;
    uint16_t width, height, x, y;
    uint32_t parts;
    uint16_t header_width, header_x, header_y, pad;
    uint32_t control;
    const void *ime;
    const void *view;
    uint32_t animation;
    uint8_t reserved[204];
} web_dialog_param;
_Static_assert(sizeof(web_dialog_param) == 328, "the web browser dialog's block is 328 bytes");

typedef struct notify_request {
    char useless1[45];
    char message[3075];
} notify_request_t;
int sceKernelSendNotificationRequest(int device, notify_request_t *req, size_t size, int blocking);

static int g_log = -1;

/* One line in /data/ps4upload-minion/log.txt (new each start). */
static void say(const char *fmt, ...) {
    char line[700];
    va_list ap;
    int n;
    if (g_log < 0) return;
    va_start(ap, fmt);
    n = vsnprintf(line, sizeof line - 1, fmt, ap);
    va_end(ap);
    if (n < 0) return;
    if ((size_t)n > sizeof line - 2) n = (int)(sizeof line - 2);
    line[n++] = '\n';
    (void)write(g_log, line, (size_t)n);
}

static void notify(const char *msg) {
    static notify_request_t req;
    memset(&req, 0, sizeof req);
    snprintf(req.message, sizeof req.message, "%s", msg);
    say("notify: %#x", sceKernelSendNotificationRequest(0, &req, sizeof req, 0));
}

/* Back to the home screen. */
static void leave(void) {
    int i;
    say("exit");
    if (g_log >= 0) close(g_log);
    g_log = -1;
    sceSystemServiceLoadExec("exit", NULL);
    /* The system ends the app within moments; if it never does, end here. */
    for (i = 0; i < 30; i++) sceKernelUsleep(100000);
    _exit(0);
}

/* The file's bytes (at most cap), or -1 when there is no file. */
static long read_file(const char *path, char *buf, size_t cap) {
    long got = 0;
    int fd = open(path, O_RDONLY);
    if (fd < 0) return -1;
    while ((size_t)got < cap) {
        ssize_t n = read(fd, buf + got, cap - (size_t)got);
        if (n <= 0) break;
        got += n;
    }
    close(fd);
    return got;
}

/* The PS4's sockets take non-blocking mode as this socket option (SO_NBIO), as PS4Upload Play
 * sets it (apps/play/src/net/net.cpp); fcntl's O_NONBLOCK is not what its network stack reads. */
#define MINION_SO_NBIO 0x1200

/* The question on an open connection: 2 for a 200, else 1. */
static int asks_window(int fd) {
    static const char ask[] = "GET /window HTTP/1.1\r\nHost: 127.0.0.1:9133\r\nConnection: close\r\n\r\n";
    char got[16];
    size_t n = 0;
    struct pollfd p;
    if (write(fd, ask, sizeof ask - 1) != (ssize_t)(sizeof ask - 1)) return 1;
    while (n < 12) {
        ssize_t r;
        memset(&p, 0, sizeof p);
        p.fd = fd;
        p.events = POLLIN;
        if (poll(&p, 1, MINION_HELPER_WAIT_MS) <= 0) return 1;
        r = read(fd, got + n, 12 - n);
        if (r <= 0) return 1;
        n += (size_t)r;
    }
    return memcmp(got + 8, " 200", 4) == 0 ? 2 : 1;
}

/* 0 when nothing takes a TCP connection on 127.0.0.1:9133 within MINION_HELPER_WAIT_MS. 2 when
 * the helper's pages also have a way out of a window without a bar (GET /window answers 200),
 * 1 when they do not (a helper older than this app). */
static int helper_answers(void) {
    struct sockaddr_in a;
    struct pollfd p;
    socklen_t len;
    int fd, rc, on = 1, err = 0;

    fd = socket(AF_INET, SOCK_STREAM, 0);
    if (fd < 0) {
        say("helper: socket failed (%d)", errno);
        return 0;
    }
    if (setsockopt(fd, SOL_SOCKET, MINION_SO_NBIO, &on, sizeof on) != 0) say("helper: no non-blocking mode (%d)", errno);
    memset(&a, 0, sizeof a);
    a.sin_len = (uint8_t)sizeof a;
    a.sin_family = AF_INET;
    a.sin_port = htons(MINION_HELPER_PORT);
    a.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    rc = connect(fd, (struct sockaddr *)&a, sizeof a);
    if (rc != 0) {
        if (errno != EINPROGRESS && errno != EWOULDBLOCK && errno != EALREADY && errno != EINTR) {
            say("helper: connect failed (%d)", errno);
            close(fd);
            return 0;
        }
        memset(&p, 0, sizeof p);
        p.fd = fd;
        p.events = POLLOUT;
        rc = poll(&p, 1, MINION_HELPER_WAIT_MS);
        len = sizeof err;
        if (rc <= 0 || (p.revents & (POLLERR | POLLHUP | POLLNVAL)) || !(p.revents & POLLOUT) ||
            getsockopt(fd, SOL_SOCKET, SO_ERROR, &err, &len) != 0 || err != 0) {
            say("helper: no answer (poll %d, events %#x, error %d)", rc, (unsigned)p.revents, err);
            close(fd);
            return 0;
        }
    }
    rc = asks_window(fd);
    close(fd);
    say("helper: answered on port %d (%d)", MINION_HELPER_PORT, rc);
    return rc;
}

/* The magic holds the block's address, so the block never moves. */
static web_dialog_param g_window __attribute__((aligned(16)));

static int open_window(const char *url, int mode) {
    int32_t user = -1;
    int rc = sceUserServiceGetInitialUser(&user);
    if (rc != 0) say("user: %#x", rc);
    memset(&g_window, 0, sizeof g_window);
    g_window.base_size = 48;
    g_window.magic = (uint32_t)(DIALOG_MAGIC + (uint64_t)(uintptr_t)&g_window);
    g_window.size = sizeof g_window;
    g_window.mode = mode;
    g_window.user = user;
    g_window.url = url;
    if (mode == WINDOW_FULL) {
        g_window.width = 1920;
        g_window.height = 1080;
        g_window.header_width = 1920;
    }
    rc = sceWebBrowserDialogOpen(&g_window);
    say("window (layout %d): %#x", mode, rc);
    return rc;
}

/* Shows `url` in the app's own window until it closes. 0 when it was shown, -1 when the system
 * refused it. `full`: pages with their own way out fill the screen; others get the system's
 * layout, where ○ closes. */
static int show(const char *url, int full) {
    int rc, status, last = -1, ticks = 0, closing = 0;
    unlink(MINION_CLOSE_FILE); /* one left from before */
    rc = sceSysmoduleLoadModule(MODULE_WEB_BROWSER_DIALOG);
    say("window module: %#x", rc);
    rc = sceCommonDialogInitialize();
    say("dialogs: %#x", rc);
    rc = sceWebBrowserDialogInitialize();
    say("window init: %#x", rc);
    if (rc < 0) return -1;
    if ((!full || open_window(url, WINDOW_FULL) != 0) && open_window(url, WINDOW_WITH_BAR) != 0) {
        sceWebBrowserDialogTerminate();
        return -1;
    }
    for (;;) {
        status = sceWebBrowserDialogUpdateStatus();
        if (status != last) say("window status: %d", status);
        last = status;
        if (status != DIALOG_INITIALIZED && status != DIALOG_RUNNING) break;
        sceKernelUsleep(16000);
        if (++ticks % 15) continue;
        /* About four times a second: did the pages ask to close? A window that does not go within
         * five seconds goes with the app. */
        if (closing && ++closing > 20) {
            say("the window did not close");
            break;
        }
        /* (A file this app may not delete counts too: the helper clears it at the next start.) */
        if (!closing && full && (unlink(MINION_CLOSE_FILE) == 0 || access(MINION_CLOSE_FILE, F_OK) == 0)) {
            say("close: %#x", sceWebBrowserDialogClose());
            closing = 1;
        }
    }
    sceWebBrowserDialogTerminate();
    return 0;
}

int main(void) {
    char raw[MINION_URL_MAX + 64], url[MINION_URL_MAX + 1], msg[1024];
    const minion_words *w;
    int lang = -1, pick, rc, helper;
    long n = -1;

    mkdir(MINION_DIR, 0777);
    g_log = open(MINION_DIR "/log.txt", O_WRONLY | O_CREAT | O_TRUNC, 0666);
    say("PS4Upload Minion %s", MINION_VERSION);
    say("user service: %#x", sceUserServiceInitialize(NULL));
    if (sceSystemServiceParamGetInt(1 /* SCE_SYSTEM_SERVICE_PARAM_ID_LANG */, &lang) != 0) lang = -1;
    w = minion_words_for(lang);
    say("language: %d (%s)", lang, w->code);

    helper = helper_answers();
    /* The computer's address file only matters when the helper's pages do not answer. */
    if (!helper) {
        n = read_file(MINION_URL_FILE, raw, sizeof raw);
        say("address file: %ld bytes", n);
    }
    pick = minion_pick(helper, raw, n, url, sizeof url);
    say("open: %s", pick == MINION_OPEN_NONE ? "nothing" : url);
    if (pick == MINION_OPEN_NONE) {
        notify(w->not_running);
        leave();
    }
    sceSystemServiceHideSplashScreen();
    if (show(helper == 2 ? MINION_HELPER_APP_URL : url, helper == 2) == 0) leave();
    rc = sceSystemServiceLaunchWebBrowser(url, NULL);
    say("browser: %#x", rc);
    if (rc != 0) {
        minion_fill(msg, sizeof msg, w->no_browser, url);
        notify(msg);
    }
    /* A moment for the browser to come up before this app goes. */
    sceKernelUsleep(1500000);
    leave();
    return 0;
}
