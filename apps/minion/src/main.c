/* PS4Upload Minion - the PS4 app (title FAKE99266): opens the PS4's own Internet Browser on
 * Minion, then closes back to the home screen. Which address (minion_pick in minion.c):
 *   1. The PS4Upload helper's own Minion pages on this PS4, http://127.0.0.1:9133/, when a TCP
 *      connect to 127.0.0.1:9133 succeeds within 1.5 s (on by default while the helper runs;
 *      the app turns it off per PS4 in Settings › This PS4 › Minion).
 *   2. Otherwise the computer's Minion, from the address file the PS4Upload app keeps on this PS4
 *      while "Minion from this computer" is on (minion.h: /data/ps4upload-minion/url.txt).
 *   3. Otherwise the PS4's notification says, in the PS4's language, to start the helper and
 *      check that Minion is on.
 * The connect is the app's only network use: it sends nothing and closes at once. The app
 * changes nothing on the PS4 but its own log.
 *
 * The system calls are declared here (the OpenOrbis toolchain's stubs link them; socket,
 * setsockopt, connect, poll and getsockopt are libkernel's):
 *   sceSystemServiceLaunchWebBrowser(uri, param) - libSceSystemService; param NULL, as the PS4
 *       Payload SDK's browser sample calls it.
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
int sceKernelUsleep(uint32_t us);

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

/* 1 when something takes a TCP connection on 127.0.0.1:9133 within MINION_HELPER_WAIT_MS.
 * Nothing is sent; the connection closes at once. */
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
    close(fd);
    say("helper: answered on port %d", MINION_HELPER_PORT);
    return 1;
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
