/* Minion on the PS4: Payloads, after the engine's Minion payloads, payload_get, payload_ask and
 * payload_send (engine/crates/ps4upload-engine/src/minion/pages.rs), done by the PS4 alone.
 *
 *   /payloads            the payload files on this PS4 (.elf/.bin in MINION_DATA_DIR/payloads,
 *                        /data/payloads and /mnt/usb0..7/payloads), each with Send, and the known
 *                        PS4 payloads (minion_catalog.h, the engine's catalog) with Download
 *   /payloads/get (POST) the newest release's PS4 file of a known payload into
 *                        MINION_DATA_DIR/payloads (the releases list from GitHub's or Gitea's API,
 *                        the file picked as the engine picks it; its listed size and SHA-256 must
 *                        match, a .elf must be an ELF; at most 32 MiB)
 *   /payloads/send       asks first (the engine's warnings, the port: 9021 or 9090), then
 *          (POST)        sends the file's bytes to 127.0.0.1:<port> (never another address), one
 *                        send at a time. The helper itself is never sent (its name or the marks
 *                        in it): a second helper would take this one's place.
 *
 * A file is named by its folder's number and its name, both checked; links and folders are not
 * followed. */
#include "minion_catalog.h"
#include "minion_conf.h"
#include "minion_page.h"

#include <arpa/inet.h>
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <netinet/in.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/time.h>
#include <unistd.h>

#include "minion_server.h"
#include "net_fetch.h"

#define ROOTS 10        /* 0: Minion's downloads, 1: /data/payloads, 2..9: /mnt/usb0..7/payloads */
#define LIST_MAX 64     /* files shown */
#define DIR_SCAN_MAX 512
#define RELEASES_MAX (4u << 20)
#define CHUNK (64u * 1024u)
#define PORT_ELF 9021
#define PORT_SHARED 9090

static pthread_mutex_t g_send = PTHREAD_MUTEX_INITIALIZER;
static pthread_mutex_t g_get = PTHREAD_MUTEX_INITIALIZER;

static int root_path(int r, char *out, size_t cap) {
    int n;
    if (r == 0) n = snprintf(out, cap, "%s/payloads", MINION_DATA_DIR);
    else if (r == 1) n = snprintf(out, cap, "/data/payloads");
    else if (r >= 2 && r < ROOTS) n = snprintf(out, cap, "/mnt/usb%d/payloads", r - 2);
    else return 0;
    return n > 0 && (size_t)n < cap;
}

static void bad_request(mpg_t *pg, const char *why) {
    mb_t t;
    const char *vars[] = { "error", why, NULL };
    mb_init(&t);
    mp_tf(&t, pg, "minion_error", "That didn't work: {error}", vars);
    mp_result(pg, NAV_PAYLOADS, "bad", mb_str(&t), "/payloads");
    mb_free(&t);
}

/* A result page with raw words (escaped here). */
static void say(mpg_t *pg, const char *kind, const char *raw) {
    mb_t t;
    mb_init(&t);
    mb_esc(&t, raw);
    mp_result(pg, NAV_PAYLOADS, kind, mb_str(&t), "/payloads");
    mb_free(&t);
}

static void warnings(mb_t *b, const mpg_t *pg) {
    mb_put(b, "<div class=\"card\"><b>");
    mp_t(b, pg, "payloads_warn_title", "Before you send");
    mb_put(b, "</b><ul class=\"list\"><li>");
    mp_t(b, pg, "payloads_warn_one",
         "The loader takes one payload per connection. Send one file, then wait for it to start on the PS4 before you "
         "send the next one.");
    mb_put(b, "</li><li>");
    mp_t(b, pg, "payloads_warn_9090",
         "On port 9090 (GoldHEN's own loader) every payload runs inside one shared process, so one payload that crashes "
         "can take the others down with it. Port 9021 runs each payload in its own process.");
    mb_put(b, "</li><li>");
    mp_t(b, pg, "payloads_warn_bin",
         "Port 9021 takes ELF files only. A .bin file that is not an ELF needs a loader that takes raw payloads, such as "
         "port 9090.");
    mb_put(b, "</li><li>");
    mp_t(b, pg, "payloads_warn_trust", "Send only files you trust: a payload runs with full access to the PS4.");
    mb_put(b, "</li></ul></div>");
}

/* The file named by a form or query (r, name): 1 with its path and size; else 0. Only a regular
 * file directly in one of the folders, never through a link. */
static int file_of(int r, const char *name, char *path, size_t cap, uint64_t *size) {
    char dir[64];
    struct stat st;
    if (!mpay_name_ok(name) || !root_path(r, dir, sizeof dir)) return 0;
    if ((size_t)snprintf(path, cap, "%s/%s", dir, name) >= cap) return 0;
    if (lstat(path, &st) != 0 || !S_ISREG(st.st_mode)) return 0;
    *size = (uint64_t)st.st_size;
    return 1;
}

static int read_choice(mpg_t *pg, int post, int *r, char *name, size_t cap) {
    char rs[8];
    int got = post ? mp_form(pg, "r", rs, sizeof rs) : mp_query(pg, "r", rs, sizeof rs);
    if (got != 1 || rs[0] < '0' || rs[0] > '9' || rs[1]) return 0;
    *r = rs[0] - '0';
    got = post ? mp_form(pg, "name", name, cap) : mp_query(pg, "name", name, cap);
    return got == 1 && mpay_name_ok(name);
}

/* ---- the list ---- */

static void list_files(mb_t *b, const mpg_t *pg) {
    int r, shown = 0;
    for (r = 0; r < ROOTS && shown < LIST_MAX; r++) {
        char dir[64], rs[4];
        DIR *d;
        struct dirent *e;
        int scanned = 0;
        if (!root_path(r, dir, sizeof dir) || !(d = opendir(dir))) continue;
        snprintf(rs, sizeof rs, "%d", r);
        while ((e = readdir(d)) != NULL && shown < LIST_MAX && scanned++ < DIR_SCAN_MAX) {
            char path[256], size[32];
            uint64_t sz;
            if (!file_of(r, e->d_name, path, sizeof path, &sz)) continue;
            mh_size_text(sz, size);
            mb_put(b, "<div class=\"row\"><div class=\"grow\"><div class=\"name\">");
            mb_esc(b, e->d_name);
            mb_put(b, "</div><div class=\"muted\">");
            mb_esc(b, dir);
            mb_put(b, " \xc2\xb7 ");
            mb_esc(b, size);
            mb_put(b, "</div></div>");
            if (mpay_name_is_helper(e->d_name)) {
                mb_put(b, "<span class=\"muted\">");
                mp_t(b, pg, "minion_payloads_is_helper", "This is the PS4Upload helper: it is already running.");
                mb_put(b, "</span>");
            } else {
                mb_t href;
                mb_init(&href);
                mb_put(&href, "/payloads/send?r=");
                mb_put(&href, rs);
                mb_put(&href, "&name=");
                mb_enc(&href, e->d_name);
                mp_link_button(b, mb_str(&href), mp_tr(pg, "minion_payloads_send", "Send"), "");
                mb_free(&href);
            }
            mb_put(b, "</div>");
            shown++;
        }
        closedir(d);
    }
    if (!shown) {
        mb_put(b, "<p class=\"muted\">");
        mp_t(b, pg, "minion_payloads_none_ps4",
             "No payload file is on this PS4 yet. Download one below, or put .elf or .bin files in /data/payloads or in "
             "a payloads folder on a USB drive.");
        mb_put(b, "</p>");
    }
}

static void payloads(mpg_t *pg) {
    mb_t b;
    int i;
    mb_init(&b);
    mb_put(&b, "<p class=\"muted\">");
    mp_t(&b, pg, "minion_payloads_intro_ps4", "Payload files on this PS4. Send one to the PS4's loader, or download a known one first.");
    mb_put(&b, "</p><p class=\"muted\">");
    mp_t(&b, pg, "minion_payloads_untested", "Downloading and sending payloads from these pages has not been tested on a PS4 yet.");
    mb_put(&b, "</p>");
    warnings(&b, pg);
    list_files(&b, pg);
    mb_put(&b, "<h2>");
    mp_t(&b, pg, "minion_payloads_catalog", "Known PS4 payloads");
    mb_put(&b, "</h2>");
    for (i = 0; i < MPAY_CATALOG; i++) {
        const mpay_entry_t *e = &mpay_catalog[i];
        mb_put(&b, "<div class=\"row\"><div class=\"grow\"><div class=\"name\">");
        mb_esc(&b, e->name);
        mb_put(&b, "</div><div class=\"muted\">");
        mb_esc(&b, e->owner);
        mb_put(&b, "/");
        mb_esc(&b, e->repo);
        mb_put(&b, "</div></div>");
        if (!e->asset_hint[0]) {
            mb_put(&b, "<span class=\"muted\">");
            mp_t(&b, pg, "minion_payloads_page_only", "Set up from its project page");
            mb_put(&b, "</span>");
        } else {
            const char *f[] = { "catalog_id", e->id, NULL };
            mp_post_button(&b, pg, "/payloads/get", f, mp_tr(pg, "minion_payloads_get", "Download"), "alt");
        }
        mb_put(&b, "</div>");
    }
    mp_page(pg, NAV_PAYLOADS, mp_tr(pg, "minion_nav_payloads", "Payloads"), &b, NULL);
    mb_free(&b);
}

/* ---- download ---- */

/* A download ends when Minion stops. */
static int stopping(void *arg) {
    (void)arg;
    return minion_server_stopping();
}

static void fetch_words(mb_t *b, const mpg_t *pg, const char *err) {
    if (!strcmp(err, "unreachable") || !strcmp(err, "timeout"))
        mp_t(b, pg, "minion_net_unreachable",
             "The PS4 could not reach the server. Check the PS4's internet connection and try again.");
    else if (!strcmp(err, "tls"))
        mp_t(b, pg, "minion_net_tls", "The server's certificate could not be checked, so nothing was downloaded.");
    else if (!strcmp(err, "http_404"))
        mp_t(b, pg, "minion_net_not_found", "The server does not have that file.");
    else if (!strcmp(err, "http_403") || !strcmp(err, "http_429"))
        mp_t(b, pg, "minion_net_limited", "The server turned the request away for now. Try again in an hour.");
    else if (!strcmp(err, "too_big"))
        mp_t(b, pg, "minion_net_too_big", "The file is bigger than allowed, so it was not kept.");
    else if (!strcmp(err, "cut_short"))
        mp_t(b, pg, "payloads_err_cut_short", "The download stopped before the end. Try again.");
    else if (!strcmp(err, "checksum"))
        mp_t(b, pg, "payloads_err_checksum", "The download didn't match its release's checksum, so it was not kept.");
    else if (!strcmp(err, "not_payload"))
        mp_t(b, pg, "payloads_err_not_payload", "The release's file isn't a payload, so it was not kept.");
    else if (!strcmp(err, "none"))
        mp_t(b, pg, "payloads_versions_none", "Its project lists no file to download.");
    else {
        const char *vars[] = { "error", err, NULL };
        mp_tf(b, pg, "minion_error", "That didn't work: {error}", vars);
    }
}

static int mkdir_p(const char *path) {
    char p[128];
    size_t i, n = strlen(path);
    struct stat st;
    if (n >= sizeof p) return -1;
    memcpy(p, path, n + 1);
    for (i = 1; i <= n; i++) {
        if (p[i] == '/' || p[i] == 0) {
            char c = p[i];
            p[i] = 0;
            if (mkdir(p, 0777) != 0 && errno != EEXIST) return -1;
            p[i] = c;
        }
    }
    return stat(path, &st) == 0 && S_ISDIR(st.st_mode) ? 0 : -1;
}

/* The downloaded file at tmp is the release's: "" when it is, else the reason. */
static const char *check_file(const char *tmp, const mpay_asset_t *a) {
    uint8_t *buf = malloc(CHUNK);
    mpay_sha256_t h;
    char hex[65];
    uint64_t total = 0;
    int fd, first = 1, elf = 0;
    if (!buf) return "no_memory";
    fd = open(tmp, O_RDONLY);
    if (fd < 0) {
        free(buf);
        return "write";
    }
    mpay_sha256_init(&h);
    for (;;) {
        ssize_t r = read(fd, buf, CHUNK);
        if (r < 0 && errno == EINTR) continue;
        if (r <= 0) break;
        if (first) elf = mpay_is_elf(buf, (size_t)r);
        first = 0;
        mpay_sha256_feed(&h, buf, (size_t)r);
        total += (uint64_t)r;
    }
    close(fd);
    free(buf);
    mpay_sha256_hex(&h, hex);
    if (!total || (a->size && a->size != total)) return "cut_short";
    if (a->sha256[0] && strcmp(a->sha256, hex) != 0) return "checksum";
    if (!mpay_is_bin(a->name) && !elf) return "not_payload";
    return "";
}

static void payload_get(mpg_t *pg) {
    char cid[48], url[256], err[48], dir[96], name[128], tmp[256], path[256];
    const mpay_entry_t *e;
    mpay_asset_t *a;
    char *json = NULL;
    size_t len = 0;
    const char *why;
    net_fetch_opts_t o;
    int r;
    if (!mp_check(pg)) return;
    if (mp_form(pg, "catalog_id", cid, sizeof cid) != 1 || !(e = mpay_find(cid)) || !e->asset_hint[0]) {
        bad_request(pg, "not a known payload");
        return;
    }
    if (!mpay_releases_url(e, url, sizeof url) || !(a = calloc(1, sizeof *a))) {
        bad_request(pg, "not a known payload");
        return;
    }
    if (pthread_mutex_trylock(&g_get) != 0) {
        free(a);
        say(pg, "warn", mp_tr(pg, "minion_payloads_get_busy", "Another download is running: wait for it to finish."));
        return;
    }
    memset(&o, 0, sizeof o);
    o.timeout_ms = 30000;
    o.cancelled = stopping;
    minion_extend_deadline(40000);
    err[0] = 0;
    if (net_fetch_mem(url, RELEASES_MAX, &json, &len, &o, err, sizeof err) != 0) {
        why = err;
        goto fail;
    }
    r = mpay_pick_release(json, len, e->asset_hint, a);
    free(json);
    if (r != 1) {
        why = r < 0 ? "not a list of releases" : "none";
        goto fail;
    }
    if (a->size > MPAY_MAX_BYTES) {
        why = "too_big";
        goto fail;
    }
    mpay_safe_name(a->name, name, sizeof name);
    if (!mpay_name_ok(name) || mpay_name_is_helper(name)) {
        why = "not_payload";
        goto fail;
    }
    if (!root_path(0, dir, sizeof dir) || mkdir_p(dir) != 0) {
        why = "the download folder could not be made";
        goto fail;
    }
    snprintf(tmp, sizeof tmp, "%s/.dl-%s", dir, name);
    snprintf(path, sizeof path, "%s/%s", dir, name);
    memset(&o, 0, sizeof o);
    o.timeout_ms = 5u * 60u * 1000u;
    o.cancelled = stopping;
    minion_extend_deadline(o.timeout_ms + 10000u);
    if (net_fetch_file(a->url, tmp, MPAY_MAX_BYTES, &o, err, sizeof err) != 0) {
        unlink(tmp);
        why = err;
        goto fail;
    }
    why = check_file(tmp, a);
    if (why[0] || rename(tmp, path) != 0) {
        unlink(tmp);
        if (!why[0]) why = "write";
        goto fail;
    }
    pthread_mutex_unlock(&g_get);
    {
        mb_t t;
        char shown[160];
        const char *vars[] = { "name", shown, NULL };
        snprintf(shown, sizeof shown, "%s %s", e->name, a->tag);
        mb_init(&t);
        mp_tf(&t, pg, "minion_payloads_got", "{name} is downloaded and ready to send.", vars);
        mp_result(pg, NAV_PAYLOADS, "ok", mb_str(&t), "/payloads");
        mb_free(&t);
    }
    free(a);
    return;
fail:
    pthread_mutex_unlock(&g_get);
    free(a);
    {
        mb_t t;
        mb_init(&t);
        fetch_words(&t, pg, why);
        mp_result(pg, NAV_PAYLOADS, "bad", mb_str(&t), "/payloads");
        mb_free(&t);
    }
}

/* ---- send ---- */

static int port_of(const char *raw) { return raw && !strcmp(raw, "9090") ? PORT_SHARED : PORT_ELF; }

static void payload_ask(mpg_t *pg) {
    char name[128], path[256], rs[4];
    int r;
    uint64_t size;
    mb_t b, t;
    if (!read_choice(pg, 0, &r, name, sizeof name) || !file_of(r, name, path, sizeof path, &size)) {
        bad_request(pg, "no such payload");
        return;
    }
    if (mpay_name_is_helper(name)) {
        say(pg, "warn", mp_tr(pg, "minion_payloads_is_helper", "This is the PS4Upload helper: it is already running."));
        return;
    }
    snprintf(rs, sizeof rs, "%d", r);
    mb_init(&b);
    mb_init(&t);
    warnings(&b, pg);
    mb_put(&b, "<form class=\"block\" method=\"post\" action=\"/payloads/send\">");
    mp_token_field(&b, pg);
    mb_put(&b, "<input type=\"hidden\" name=\"r\" value=\"");
    mb_esc(&b, rs);
    mb_put(&b, "\"><input type=\"hidden\" name=\"name\" value=\"");
    mb_esc(&b, name);
    mb_put(&b, "\"><div class=\"card\"><b>");
    mp_t(&b, pg, "payloads_port", "Loader port");
    mb_put(&b, "</b><label><input type=\"radio\" name=\"port\" value=\"9021\" checked> ");
    mp_t(&b, pg, "payloads_port_9021", "9021: ELF loader (each payload in its own process)");
    mb_put(&b, "</label><label><input type=\"radio\" name=\"port\" value=\"9090\"> ");
    mp_t(&b, pg, "payloads_port_9090", "9090: GoldHEN (one shared process)");
    mb_put(&b, "</label></div>");
    {
        const char *vars[] = { "name", name, "port", "9021", NULL };
        mp_tf(&t, pg, "minion_payloads_confirm", "Send {name} to the PS4 on port {port}?", vars);
        mp_note(&b, "warn", mb_str(&t));
    }
    mb_put(&b, "<button type=\"submit\">");
    mp_t(&b, pg, "minion_yes", "Yes, do it");
    mb_put(&b, "</button></form>");
    mp_link_button(&b, "/payloads", mp_tr(pg, "minion_no", "No, go back"), "alt");
    mp_page(pg, NAV_PAYLOADS, name, &b, NULL);
    mb_free(&t);
    mb_free(&b);
}

/* What is wrong with the open file for `port`: NULL when it may be sent. */
static const char *check_send(int fd, const char *name, uint64_t size, int port, mpg_t *pg) {
    uint8_t *buf;
    mpay_scan_t s;
    int first = 1, elf = 0;
    uint64_t total = 0;
    if (size == 0 || size > MPAY_MAX_BYTES)
        return mp_tr(pg, "minion_payloads_too_big", "This file is empty or bigger than a payload can be (32 MiB).");
    if (!(buf = malloc(CHUNK))) return "out of memory";
    mpay_scan_init(&s);
    for (;;) {
        ssize_t r = read(fd, buf, CHUNK);
        if (r < 0 && errno == EINTR) continue;
        if (r <= 0) break;
        if (first) elf = mpay_is_elf(buf, (size_t)r);
        first = 0;
        mpay_scan_feed(&s, buf, (size_t)r);
        total += (uint64_t)r;
        if (total > MPAY_MAX_BYTES) break;
    }
    free(buf);
    if (total != size) return mp_tr(pg, "payloads_err_file", "This file can't be sent.");
    if (s.found) return mp_tr(pg, "minion_payloads_is_helper", "This is the PS4Upload helper: it is already running.");
    if (!elf && !mpay_is_bin(name))
        return mp_tr(pg, "minion_payloads_not_elf", "This .elf file is not an ELF file, so it is not sent.");
    if (!elf && port == PORT_ELF)
        return mp_tr(pg, "payloads_warn_bin",
                     "Port 9021 takes ELF files only. A .bin file that is not an ELF needs a loader that takes raw "
                     "payloads, such as port 9090.");
    return NULL;
}

/* The file's bytes to 127.0.0.1:port: 0, -1 (nothing answered), -2 (cut off: reset, so the loader
 * never runs part of it). */
static int send_file(int fd, int port) {
    struct sockaddr_in a;
    struct timeval to = { 10, 0 };
    uint8_t *buf = malloc(CHUNK);
    char sink[64];
    int s, rc = 0;
    if (!buf) return -2;
    s = socket(AF_INET, SOCK_STREAM, 0);
    if (s < 0) {
        free(buf);
        return -1;
    }
    memset(&a, 0, sizeof a);
#ifndef __linux__
    a.sin_len = sizeof a; /* BSD only; a Linux host (the engine's tests) has no sin_len */
#endif
    a.sin_family = AF_INET;
    a.sin_port = htons((uint16_t)port);
    a.sin_addr.s_addr = htonl(INADDR_LOOPBACK); /* this PS4 only, never another address */
    (void)setsockopt(s, SOL_SOCKET, SO_SNDTIMEO, &to, sizeof to);
    to.tv_sec = 2;
    (void)setsockopt(s, SOL_SOCKET, SO_RCVTIMEO, &to, sizeof to);
#ifdef SO_NOSIGPIPE
    {
        int one = 1;
        (void)setsockopt(s, SOL_SOCKET, SO_NOSIGPIPE, &one, sizeof one);
    }
#endif
    if (connect(s, (struct sockaddr *)&a, sizeof a) != 0) {
        close(s);
        free(buf);
        return -1;
    }
    if (lseek(fd, 0, SEEK_SET) != 0) rc = -2;
    while (rc == 0) {
        ssize_t r = read(fd, buf, CHUNK), off = 0;
        if (r < 0 && errno == EINTR) continue;
        if (r < 0) rc = -2;
        if (r <= 0) break;
        while (off < r) {
            ssize_t w = send(s, buf + off, (size_t)(r - off), 0);
            if (w < 0 && errno == EINTR) continue;
            if (w <= 0) {
                rc = -2;
                break;
            }
            off += w;
        }
        minion_extend_deadline(20000);
    }
    free(buf);
    if (rc != 0) {
        struct linger lg = { 1, 0 };
        (void)setsockopt(s, SOL_SOCKET, SO_LINGER, &lg, sizeof lg);
        close(s);
        return rc;
    }
    (void)shutdown(s, SHUT_WR);
    (void)recv(s, sink, sizeof sink, 0); /* at most two seconds, for the loader's side */
    close(s);
    return 0;
}

static void payload_send(mpg_t *pg) {
    char name[128], path[256], ports[8], size_text[32], port_text[8];
    const char *why;
    uint64_t size;
    struct stat st;
    int r, port, fd, rc;
    if (!mp_check(pg)) return;
    if (!read_choice(pg, 1, &r, name, sizeof name) || !file_of(r, name, path, sizeof path, &size)) {
        bad_request(pg, "no such payload");
        return;
    }
    if (mpay_name_is_helper(name)) {
        say(pg, "warn", mp_tr(pg, "minion_payloads_is_helper", "This is the PS4Upload helper: it is already running."));
        return;
    }
    if (mp_form(pg, "port", ports, sizeof ports) != 1) ports[0] = 0;
    port = port_of(ports);
#ifdef O_NOFOLLOW
    fd = open(path, O_RDONLY | O_NOFOLLOW);
#else
    fd = open(path, O_RDONLY);
#endif
    if (fd < 0 || fstat(fd, &st) != 0 || !S_ISREG(st.st_mode)) {
        if (fd >= 0) close(fd);
        say(pg, "bad", mp_tr(pg, "payloads_err_file", "This file can't be sent."));
        return;
    }
    size = (uint64_t)st.st_size;
    if (pthread_mutex_trylock(&g_send) != 0) {
        close(fd);
        say(pg, "warn", mp_tr(pg, "minion_payloads_busy", "A payload is being sent to this PS4: wait for it to finish."));
        return;
    }
    minion_extend_deadline(30000);
    why = check_send(fd, name, size, port, pg);
    if (why) {
        pthread_mutex_unlock(&g_send);
        close(fd);
        say(pg, "bad", why);
        return;
    }
    rc = send_file(fd, port);
    pthread_mutex_unlock(&g_send);
    close(fd);
    snprintf(port_text, sizeof port_text, "%d", port);
    if (rc == -1) {
        mb_t t;
        const char *vars[] = { "port", port_text, NULL };
        mb_init(&t);
        mp_tf(&t, pg, "minion_payloads_err_loader",
              "Nothing answered on port {port}. Start the loader on the PS4, check the port, and try again.", vars);
        mp_result(pg, NAV_PAYLOADS, "bad", mb_str(&t), "/payloads");
        mb_free(&t);
        return;
    }
    if (rc != 0) {
        mp_fail(pg, NAV_PAYLOADS, "the send was cut off, so the loader did not run it", "/payloads");
        return;
    }
    mh_size_text(size, size_text);
    {
        mb_t t;
        const char *vars[] = { "size", size_text, "port", port_text, NULL };
        mb_init(&t);
        mp_tf(&t, pg, "minion_payloads_sent", "Sent {size} to port {port}. Wait for it to start on the PS4 before you send another one.",
              vars);
        mp_result(pg, NAV_PAYLOADS, "ok", mb_str(&t), "/payloads");
        mb_free(&t);
    }
}

const mroute_t minion_routes_payloads[] = {
    { MR_GET, "/payloads", payloads },
    { MR_POST, "/payloads/get", payload_get },
    { MR_GET, "/payloads/send", payload_ask },
    { MR_POST, "/payloads/send", payload_send },
    { 0, "", NULL },
};
