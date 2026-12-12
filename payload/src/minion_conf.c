/* Minion on the PS4: the owner's switches (minion_conf.h). */
#include "minion_conf.h"

#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <stdio.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

#include "config.h"
#include "json_lite.h"
#include "minion_tr.h"

#ifndef MINION_HOST_TEST
#include "minion_server.h"
#include "start_trace.h"
#endif

static pthread_mutex_t g_mu = PTHREAD_MUTEX_INITIALIZER;
static int g_loaded;
static minion_conf_t g_conf;
static const char *g_file = MINION_CONF_FILE;

#ifdef MINION_HOST_TEST
void minion_conf_test_file(const char *path) {
    pthread_mutex_lock(&g_mu);
    g_file = path;
    g_loaded = 0;
    pthread_mutex_unlock(&g_mu);
}
#endif

static void defaults(minion_conf_t *c) {
    memset(c, 0, sizeof *c);
    c->enabled = 1; /* on by default, as PS5Upload's */
    c->lan = 0;
}

void minion_conf_parse(const char *text, size_t n, minion_conf_t *c) {
    int b;
    char lang[16];
    const char *known;
    defaults(c);
    if (!text) return;
    if (json_lite_bool(text, n, "enabled", &b) == 1) c->enabled = b;
    if (json_lite_bool(text, n, "lan", &b) == 1) c->lan = b;
    if (json_lite_str(text, n, "lang", lang, sizeof lang) == 1 && (known = minion_lang_known(lang)) != NULL)
        snprintf(c->lang, sizeof c->lang, "%s", known);
}

int minion_conf_format(const minion_conf_t *c, char *out, size_t cap) {
    int n = snprintf(out, cap, "{\"enabled\":%s,\"lan\":%s,\"lang\":\"%s\"}\n", c->enabled ? "true" : "false",
                     c->lan ? "true" : "false", c->lang);
    return n < 0 || (size_t)n >= cap ? -1 : n;
}

static void load_locked(void) {
    char buf[1024];
    int fd;
    ssize_t n = -1;
    if (g_loaded) return;
    g_loaded = 1;
    fd = open(g_file, O_RDONLY);
    if (fd >= 0) {
        n = read(fd, buf, sizeof buf - 1);
        close(fd);
    }
    if (n > 0) {
        buf[n] = 0;
        minion_conf_parse(buf, (size_t)n, &g_conf);
    } else {
        defaults(&g_conf);
    }
}

void minion_conf_get(minion_conf_t *out) {
    pthread_mutex_lock(&g_mu);
    load_locked();
    *out = g_conf;
    pthread_mutex_unlock(&g_mu);
}

/* Written through a temporary file and renamed, so a stop halfway keeps the old choice. */
static int save_locked(const minion_conf_t *c) {
    char text[256], tmp[300];
    int fd, n = minion_conf_format(c, text, sizeof text), ok;
    if (n < 0) return -1;
    snprintf(tmp, sizeof tmp, "%s.tmp", g_file);
    fd = open(tmp, O_WRONLY | O_CREAT | O_TRUNC, 0644);
    if (fd < 0) return -1;
    ok = write(fd, text, (size_t)n) == n;
    ok = fsync(fd) == 0 && ok;
    close(fd);
    if (!ok || rename(tmp, g_file) != 0) {
        unlink(tmp);
        return -1;
    }
    return 0;
}

static int reply(uint8_t *out, size_t cap, size_t *out_len, const char *text) {
    size_t n = strlen(text);
    if (n >= cap) return -1;
    memcpy(out, text, n);
    *out_len = n;
    return 0;
}

int minion_tile_rpc(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len) {
    minion_conf_t next;
    int b, changed = 0, running = 0, n_addr = 0, i;
    char lang[16], addrs[4][16], list[96] = "";
    pthread_mutex_lock(&g_mu);
    load_locked();
    next = g_conf;
    if (body && len) {
        int r = json_lite_bool(body, len, "enabled", &b);
        if (r < 0) goto bad;
        if (r == 1) next.enabled = b, changed = 1;
        r = json_lite_bool(body, len, "lan", &b);
        if (r < 0) goto bad;
        if (r == 1) next.lan = b, changed = 1;
        r = json_lite_str(body, len, "lang", lang, sizeof lang);
        if (r < 0) goto bad;
        if (r == 1) {
            const char *known = minion_lang_known(lang);
            if (lang[0] && !known) goto bad;
            snprintf(next.lang, sizeof next.lang, "%s", known ? known : "");
            changed = 1;
        }
    }
    if (changed && memcmp(&next, &g_conf, sizeof next) != 0) {
        if (save_locked(&next) != 0) {
            pthread_mutex_unlock(&g_mu);
            return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"save_failed\"}");
        }
        g_conf = next;
    }
    pthread_mutex_unlock(&g_mu);
#ifndef MINION_HOST_TEST
    if (changed) {
        start_tracef("MINION enabled=%d lan=%d lang=%s", next.enabled, next.lan, next.lang);
        minion_server_apply();
    }
    running = minion_server_running();
    n_addr = minion_own_addrs(addrs, 4);
#else
    (void)addrs;
#endif
    for (i = 0; i < n_addr; i++) {
        size_t at = strlen(list);
        snprintf(list + at, sizeof list - at, "%s\"%s\"", i ? "," : "", addrs[i]);
    }
    {
        int k = snprintf((char *)out, cap,
                         "{\"ok\":true,\"supported\":true,\"enabled\":%s,\"lan\":%s,\"lang\":\"%s\",\"port\":%d,"
                         "\"running\":%s,\"addrs\":[%s]}",
                         next.enabled ? "true" : "false", next.lan ? "true" : "false", next.lang, PS4UPLOAD_MINION_PORT,
                         running ? "true" : "false", list);
        if (k < 0 || (size_t)k >= cap) return -1;
        *out_len = (size_t)k;
    }
    return 0;
bad:
    pthread_mutex_unlock(&g_mu);
    return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"bad_request\"}");
}
