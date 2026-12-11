/* PS4Upload Minion - the PS4 app (title FAKE99266): opens the PS4's own Internet Browser on
 * Minion's address, then closes back to the home screen. The address comes from a file PS4Upload
 * keeps on this PS4 while Minion is on (minion.h: /data/ps4upload-minion/url.txt). No file:
 * Minion is off, and the PS4's notification says how to turn it on. The app has no network code
 * of its own and changes nothing on the PS4 but its own log.
 *
 * The system calls are declared here (the OpenOrbis toolchain's stubs link them):
 *   sceSystemServiceLaunchWebBrowser(uri, param) - libSceSystemService; param NULL, as the PS4
 *       Payload SDK's browser sample calls it.
 *   sceKernelSendNotificationRequest - libkernel; the request layout the PS4Upload helper uses
 *       (payload/src/notify.c).
 * SPDX-License-Identifier: GPL-3.0-or-later */
#include <fcntl.h>
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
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

int main(void) {
    char raw[MINION_URL_MAX + 64], url[MINION_URL_MAX + 1], msg[1024];
    const minion_words *w;
    int lang = -1, r, rc;
    long n;

    mkdir(MINION_DIR, 0777);
    g_log = open(MINION_DIR "/log.txt", O_WRONLY | O_CREAT | O_TRUNC, 0666);
    say("PS4Upload Minion %s", MINION_VERSION);
    say("user service: %#x", sceUserServiceInitialize(NULL));
    if (sceSystemServiceParamGetInt(1 /* SCE_SYSTEM_SERVICE_PARAM_ID_LANG */, &lang) != 0) lang = -1;
    w = minion_words_for(lang);
    say("language: %d (%s)", lang, w->code);

    n = read_file(MINION_URL_FILE, raw, sizeof raw);
    r = minion_read_url(raw, n, url, sizeof url);
    say("address file: %ld bytes, %s", n, r == MINION_URL_OK ? url : r == MINION_URL_NONE ? "none" : "not usable");
    if (r != MINION_URL_OK) {
        notify(r == MINION_URL_NONE ? w->off : w->bad);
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
