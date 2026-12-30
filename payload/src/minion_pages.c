/* Minion on the PS4: the page frame, sessions and tokens, the router, Home and Language
 * (minion_page.h). After the engine's minion/html.rs and pages.rs: the same top bar, footer, style
 * and script, so the two look and behave alike. */
#include "minion_page.h"

#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#ifdef __linux__
#include <sys/vfs.h> /* statfs on a Linux host (the engine's tests build this file) */
#else
#include <sys/mount.h>
#include <sys/param.h>
#endif
#include <sys/stat.h>
#include <unistd.h>

#include "config.h"
#include "minion_conf.h"
#include "minion_queue.h"
#include "minion_server.h"
#include "minion_tr.h"
#include "monocypher.h"

#ifndef MINION_HOST_TEST
#include "apps.h"
int ava1_platform_random(uint8_t *buf, size_t n);
#endif

#define SID_COOKIE "minion_sid"
#define LANG_COOKIE "minion_lang"
/* Where PS4Upload keeps the engine's Minion address on this PS4 (apps/minion/src/minion.h). */
#define ENGINE_URL_FILE "/data/ps4upload-minion/url.txt"
/* The PS4Upload Minion app shows the pages in a window of its own: it opens "/?app=1", which sets
 * this cookie for as long as the window is open (the PS4's Internet Browser keeps other cookies).
 * Such a window has no bar and no way out, so the pages give it one: "Close Minion" creates
 * APP_CLOSE_FILE and the app ends (apps/minion/src/minion.h: MINION_CLOSE_FILE). */
#define APP_COOKIE "minionapp"
#ifndef APP_CLOSE_FILE
#define APP_CLOSE_FILE "/data/ps4upload-minion/close"
#endif

static uint8_t g_secret[32];
static pthread_once_t g_secret_once = PTHREAD_ONCE_INIT;
static char g_firmware[16];

void minion_set_firmware(const char *fw) { snprintf(g_firmware, sizeof g_firmware, "%s", fw ? fw : ""); }

static void make_secret(void) {
#ifdef MINION_HOST_TEST
    size_t i;
    for (i = 0; i < sizeof g_secret; i++) g_secret[i] = (uint8_t)(i * 37 + 11);
#else
    if (ava1_platform_random(g_secret, sizeof g_secret) != 0) {
        /* Never a fixed key: the time and an address when the kernel gives no randomness. */
        struct timespec ts;
        uint64_t mix[3];
        clock_gettime(CLOCK_REALTIME, &ts);
        mix[0] = (uint64_t)ts.tv_sec;
        mix[1] = (uint64_t)ts.tv_nsec;
        mix[2] = (uint64_t)(uintptr_t)&ts;
        crypto_blake2b(g_secret, sizeof g_secret, (const uint8_t *)mix, sizeof mix);
    }
#endif
}

static void hex16(const uint8_t *b, char out[33]) {
    static const char hx[] = "0123456789abcdef";
    int i;
    for (i = 0; i < 16; i++) {
        out[i * 2] = hx[b[i] >> 4];
        out[i * 2 + 1] = hx[b[i] & 15];
    }
    out[32] = 0;
}

/* The token of session sid. */
static void token_of(const char *sid, char out[33]) {
    uint8_t h[16];
    crypto_blake2b_ctx c;
    pthread_once(&g_secret_once, make_secret);
    crypto_blake2b_keyed_init(&c, sizeof h, g_secret, sizeof g_secret);
    crypto_blake2b_update(&c, (const uint8_t *)"minion-form", 11);
    crypto_blake2b_update(&c, (const uint8_t *)sid, strlen(sid));
    crypto_blake2b_final(&c, h);
    hex16(h, out);
}

static void new_sid(char out[33]) {
    uint8_t r[16];
#ifdef MINION_HOST_TEST
    static unsigned n;
    memset(r, 0, sizeof r);
    r[0] = (uint8_t)++n;
#else
    if (ava1_platform_random(r, sizeof r) != 0) {
        struct timespec ts;
        clock_gettime(CLOCK_MONOTONIC, &ts);
        crypto_blake2b(r, sizeof r, (const uint8_t *)&ts, sizeof ts);
    }
#endif
    hex16(r, out);
}

static int is_hex32(const char *s) {
    int i;
    for (i = 0; i < 32; i++) {
        char c = s[i];
        if (!((c >= '0' && c <= '9') || (c >= 'a' && c <= 'f'))) return 0;
    }
    return s[32] == 0;
}

/* ---- words ---- */

const char *mp_tr(const mpg_t *pg, const char *key, const char *fallback) { return minion_tr(pg->lang, key, fallback); }

void mp_t(mb_t *b, const mpg_t *pg, const char *key, const char *fallback) { mb_esc(b, mp_tr(pg, key, fallback)); }

void mp_tf(mb_t *b, const mpg_t *pg, const char *key, const char *fallback, const char *const *vars) {
    mb_fill_esc(b, mp_tr(pg, key, fallback), vars);
}

int mp_query(const mpg_t *pg, const char *key, char *out, size_t cap) {
    return mh_field(pg->req->query, strlen(pg->req->query), key, out, cap);
}

int mp_form(const mpg_t *pg, const char *key, char *out, size_t cap) {
    return mh_field(pg->body ? pg->body : "", pg->body_len, key, out, cap);
}

int mp_form_nth(const mpg_t *pg, const char *key, int nth, char *out, size_t cap) {
    return mh_field_nth(pg->body ? pg->body : "", pg->body_len, key, nth, out, cap);
}

/* The controller's button symbols drawn as small pictures: the PS4's browser has no font with
 * them and showed an empty box (#156). */
static const struct {
    const char *glyph, *svg;
} PAD_GLYPHS[] = {
    { "\xe2\x9c\x95""", "<svg class=\"pb\" viewBox=\"0 0 20 20\" role=\"img\" aria-label=\"\xe2\x9c\x95""\"><path d=\"M5 5L15 15M15 5L5 15\" stroke=\"#8fc4ff\" stroke-width=\"3\" stroke-linecap=\"round\"/></svg>" },
    { "\xe2\x97\x8b""", "<svg class=\"pb\" viewBox=\"0 0 20 20\" role=\"img\" aria-label=\"\xe2\x97\x8b""\"><circle cx=\"10\" cy=\"10\" r=\"6\" fill=\"none\" stroke=\"#ff7b7b\" stroke-width=\"3\"/></svg>" },
    { "\xe2\x96\xb3""", "<svg class=\"pb\" viewBox=\"0 0 20 20\" role=\"img\" aria-label=\"\xe2\x96\xb3""\"><path d=\"M10 4L16.5 15H3.5Z\" fill=\"none\" stroke=\"#5fd3a0\" stroke-width=\"2.5\" stroke-linejoin=\"round\"/></svg>" },
    { "\xe2\x96\xa1""", "<svg class=\"pb\" viewBox=\"0 0 20 20\" role=\"img\" aria-label=\"\xe2\x96\xa1""\"><rect x=\"4.5\" y=\"4.5\" width=\"11\" height=\"11\" fill=\"none\" stroke=\"#f3a0d6\" stroke-width=\"2.5\"/></svg>" },
};

void mp_t_glyphs(mb_t *b, const mpg_t *pg, const char *key, const char *fallback) {
    mb_t t;
    const char *p;
    size_t i;
    mb_init(&t);
    mb_esc(&t, mp_tr(pg, key, fallback));
    for (p = mb_str(&t); *p;) {
        for (i = 0; i < sizeof PAD_GLYPHS / sizeof PAD_GLYPHS[0]; i++) {
            size_t n = strlen(PAD_GLYPHS[i].glyph);
            if (strncmp(p, PAD_GLYPHS[i].glyph, n) == 0) {
                mb_put(b, PAD_GLYPHS[i].svg);
                p += n;
                break;
            }
        }
        if (i == sizeof PAD_GLYPHS / sizeof PAD_GLYPHS[0]) mb_putn(b, p++, 1);
    }
    mb_free(&t);
}

/* ---- pieces ---- */

void mp_token_field(mb_t *b, const mpg_t *pg) {
    mb_put(b, "<input type=\"hidden\" name=\"t\" value=\"");
    mb_esc(b, pg->token);
    mb_put(b, "\">");
}

void mp_post_button(mb_t *b, const mpg_t *pg, const char *action, const char *const *fields, const char *label,
                    const char *cls) {
    size_t i;
    mb_put(b, "<form method=\"post\" action=\"");
    mb_esc(b, action);
    mb_put(b, "\">");
    mp_token_field(b, pg);
    for (i = 0; fields && fields[i] && fields[i + 1]; i += 2) {
        mb_put(b, "<input type=\"hidden\" name=\"");
        mb_esc(b, fields[i]);
        mb_put(b, "\" value=\"");
        mb_esc(b, fields[i + 1]);
        mb_put(b, "\">");
    }
    mb_put(b, "<button type=\"submit\" class=\"");
    mb_esc(b, cls ? cls : "");
    mb_put(b, "\">");
    mb_esc(b, label);
    mb_put(b, "</button></form>");
}

void mp_link_button(mb_t *b, const char *href, const char *label, const char *cls) {
    mb_put(b, "<a class=\"btn ");
    mb_esc(b, cls ? cls : "");
    mb_put(b, "\" href=\"");
    mb_esc(b, href);
    mb_put(b, "\">");
    mb_esc(b, label);
    mb_put(b, "</a>");
}

void mp_note(mb_t *b, const char *kind, const char *html) {
    mb_put(b, "<div class=\"note ");
    mb_esc(b, kind ? kind : "");
    mb_put(b, "\">");
    mb_put(b, html);
    mb_put(b, "</div>");
}

void mp_bar(mb_t *b, const char *id, unsigned pct) {
    mb_put(b, "<div class=\"bar\"><div class=\"fill\"");
    if (id && id[0]) {
        mb_put(b, " id=\"p-");
        mb_esc(b, id);
        mb_put(b, "\"");
    }
    mb_printf(b, " style=\"width:%u%%\"></div></div>", pct > 100 ? 100 : pct);
}

/* ---- answers ---- */

static const char *reason(int status) {
    switch (status) {
    case 200: return "OK";
    case 206: return "Partial Content";
    case 303: return "See Other";
    case 400: return "Bad Request";
    case 403: return "Forbidden";
    case 404: return "Not Found";
    case 405: return "Method Not Allowed";
    case 413: return "Payload Too Large";
    case 500: return "Internal Server Error";
    case 503: return "Service Unavailable";
    default: return "OK";
    }
}

#define CSP                                                                                                            \
    "Content-Security-Policy: default-src 'self'; img-src 'self'; style-src 'self' 'unsafe-inline'; script-src "       \
    "'self'; form-action 'self'; frame-ancestors 'none'; base-uri 'none'\r\n"

void mp_send(mpg_t *pg, int status, const char *ctype, const void *body, size_t len, const char *extra) {
    mb_t h;
    if (pg->answered) return;
    pg->answered = 1;
    mb_init(&h);
    mb_printf(&h, "HTTP/1.1 %d %s\r\nContent-Type: %s\r\nContent-Length: %lu\r\nConnection: close\r\n", status,
              reason(status), ctype, (unsigned long)len);
    if (!extra || !strstr(extra, "Cache-Control:")) mb_put(&h, "Cache-Control: no-store\r\n");
    /* same-origin, not no-referrer: with no-referrer a browser sends "Origin: null" on the pages'
     * own form posts, which the Origin rule refuses (WebKit, 2026-12-11 host test). */
    mb_put(&h, "X-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\nReferrer-Policy: same-origin\r\n" CSP);
    if (pg->new_sid)
        mb_printf(&h, "Set-Cookie: " SID_COOKIE "=%s; Path=/; HttpOnly; SameSite=Strict\r\n", pg->sid);
    if (pg->app) mb_put(&h, "Set-Cookie: " APP_COOKIE "=1; Path=/; HttpOnly; SameSite=Strict\r\n");
    mb_put(&h, pg->keep);
    if (extra) mb_put(&h, extra);
    mb_put(&h, "\r\n");
    if (!h.bad) {
        if (minion_send_all(pg->fd, h.p, h.len) && len) (void)minion_send_all(pg->fd, body, len);
    }
    mb_free(&h);
}

void mp_send_json(mpg_t *pg, int status, mb_t *json) {
    mp_send(pg, status, "application/json", mb_str(json), json->bad ? 0 : json->len, NULL);
}

void mp_not_found(mpg_t *pg) {
    static const char t[] = "Not found";
    mp_send(pg, 404, "text/plain; charset=utf-8", t, sizeof t - 1, NULL);
}

void mp_redirect(mpg_t *pg, const char *path) {
    mb_t x;
    mb_init(&x);
    mb_put(&x, "Location: ");
    /* A path of our own: only printable bytes, never a line break. */
    {
        const char *p;
        for (p = path; *p; p++)
            if ((unsigned char)*p > 0x20 && *p != 0x7f) mb_putn(&x, p, 1);
    }
    mb_put(&x, "\r\n");
    mp_send(pg, 303, "text/plain; charset=utf-8", "", 0, mb_str(&x));
    mb_free(&x);
}

void mp_send_file(mpg_t *pg, const char *path, const char *ctype, size_t max) {
    struct stat st;
    int fd = open(path, O_RDONLY);
    char *buf;
    size_t got = 0;
    if (fd < 0) {
        mp_not_found(pg);
        return;
    }
    if (fstat(fd, &st) != 0 || !S_ISREG(st.st_mode) || (uint64_t)st.st_size > max || !(buf = malloc((size_t)st.st_size + 1))) {
        close(fd);
        mp_not_found(pg);
        return;
    }
    while (got < (size_t)st.st_size) {
        ssize_t r = read(fd, buf + got, (size_t)st.st_size - got);
        if (r <= 0) break;
        got += (size_t)r;
    }
    close(fd);
    mp_send(pg, 200, ctype, buf, got, "Cache-Control: max-age=300\r\n");
    free(buf);
}

static const char *const NAV_PATH[NAV_COUNT] = { "/",      "/install", "/collection", "/queue", "/games",
                                                 "/cheats", "/payloads", "/saves",     "/power", "/language" };
static const char *const NAV_KEY[NAV_COUNT] = { "minion_nav_home",     "minion_nav_install", "minion_nav_collection",
                                                "minion_nav_queue",    "minion_nav_games",   "minion_nav_cheats",
                                                "minion_nav_payloads", "minion_nav_saves",   "minion_nav_power",
                                                "minion_nav_language" };
static const char *const NAV_EN[NAV_COUNT] = { "Home",  "Install",  "Collection", "Queue", "Games",
                                               "Cheats", "Payloads", "Saves",      "Power", "Language" };

void mp_page(mpg_t *pg, mnav_t nav, const char *title, mb_t *body, const char *poll_sig) {
    mb_t b;
    int i;
    mb_init(&b);
    mb_put(&b, "<!DOCTYPE html>\n<html lang=\"");
    mb_esc(&b, pg->lang);
    mb_printf(&b, "\" dir=\"%s\"><head><meta charset=\"utf-8\">", minion_lang_rtl(pg->lang) ? "rtl" : "ltr");
    mb_put(&b, "<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\"><title>");
    mb_esc(&b, title);
    mb_put(&b, " · ");
    mp_t(&b, pg, "minion_title", "PS4Upload Minion");
    mb_put(&b, "</title><link rel=\"icon\" type=\"image/svg+xml\" href=\"/minion.svg\"><style>");
    mb_putn(&b, minion_css, minion_css_len);
    mb_put(&b, "</style></head><body");
    if (pg->app) mb_put(&b, nav == NAV_HOME ? " data-app=\"home\"" : " data-app=\"1\"");
    if (poll_sig) {
        mb_put(&b, " data-poll=\"/queue.json\" data-sig=\"");
        mb_esc(&b, poll_sig);
        mb_put(&b, "\"");
    }
    mb_put(&b, "><div class=\"top\"><div class=\"brand\">");
    mb_putn(&b, minion_icon_svg, minion_icon_svg_len);
    mp_t(&b, pg, "minion_title", "PS4Upload Minion");
    mb_put(&b, "</div><div class=\"nav\">");
    for (i = 0; i < NAV_COUNT; i++) {
        mb_put(&b, "<a href=\"");
        mb_put(&b, NAV_PATH[i]);
        mb_put(&b, i == (int)nav ? "\" class=\"on\">" : "\">");
        mp_t(&b, pg, NAV_KEY[i], NAV_EN[i]);
        mb_put(&b, "</a>");
    }
    if (pg->app) mp_post_button(&b, pg, "/close", NULL, mp_tr(pg, "minion_close_app", "Close Minion"), "alt");
    mb_put(&b, "</div></div><div class=\"main\" id=\"main\"><h1>");
    mb_esc(&b, title);
    mb_put(&b, "</h1>");
    mb_putn(&b, mb_str(body), body->bad ? 0 : body->len);
    mb_put(&b, "</div><div class=\"foot\">");
    mp_t_glyphs(&b, pg, "minion_controls", "Move the pointer onto a choice with the left stick, then press \xe2\x9c\x95.");
    if (!pg->app) {
        mb_put(&b, "<br>");
        mp_t(&b, pg, "minion_helper_footer_tip",
             "Tip: press OPTIONS \xe2\x80\xba Add Bookmark to come back in one press, or open the PS4Upload Minion app "
             "on the home screen.");
    }
    mb_put(&b, "<br>");
    {
        const char *vars[] = { "version", PS4UPLOAD_VERSION, NULL };
        mp_tf(&b, pg, "minion_footer", "PS4Upload Minion {version}.", vars);
    }
    mb_put(&b, "</div><script src=\"/minion.js\"></script></body></html>");
    if (b.bad) {
        static const char t[] = "This page is too big to show.";
        mp_send(pg, 500, "text/plain; charset=utf-8", t, sizeof t - 1, NULL);
    } else {
        mp_send(pg, 200, "text/html; charset=utf-8", b.p, b.len, NULL);
    }
    mb_free(&b);
}

static void page_status(mpg_t *pg, int status, mnav_t nav, const char *title, mb_t *body) {
    /* mp_page always answers 200: a refusal page is the same page with another status. */
    if (status == 200) {
        mp_page(pg, nav, title, body, NULL);
        return;
    }
    {
        /* A plain page (no top bar: nothing on it should be pressed but Back). */
        mb_t page;
        mb_init(&page);
        mb_put(&page, "<!DOCTYPE html>\n<html lang=\"");
        mb_esc(&page, pg->lang);
        mb_printf(&page, "\" dir=\"%s\"><head><meta charset=\"utf-8\"><title>", minion_lang_rtl(pg->lang) ? "rtl" : "ltr");
        mb_esc(&page, title);
        mb_put(&page, "</title><style>");
        mb_putn(&page, minion_css, minion_css_len);
        mb_put(&page, "</style></head><body><div class=\"main\" id=\"main\"><h1>");
        mb_esc(&page, title);
        mb_put(&page, "</h1>");
        mb_putn(&page, mb_str(body), body->bad ? 0 : body->len);
        mb_put(&page, "</div><script src=\"/minion.js\"></script></body></html>");
        mp_send(pg, status, "text/html; charset=utf-8", mb_str(&page), page.bad ? 0 : page.len, NULL);
        mb_free(&page);
    }
}

void mp_result(mpg_t *pg, mnav_t nav, const char *kind, const char *html, const char *back) {
    mb_t b;
    /* The one place every page's failure passes: the bug report has it then. */
    if (!strcmp(kind, "bad")) minion_log_failed(pg->req->path, html);
    mb_init(&b);
    mp_note(&b, kind, html);
    mp_link_button(&b, back ? back : "/", mp_tr(pg, "minion_back", "Back"), "");
    mp_page(pg, nav, mp_tr(pg, NAV_KEY[nav], NAV_EN[nav]), &b, NULL);
    mb_free(&b);
}

void mp_fail(mpg_t *pg, mnav_t nav, const char *error, const char *back) {
    mb_t t;
    const char *vars[] = { "error", error ? error : "", NULL };
    mb_init(&t);
    mp_tf(&t, pg, "minion_error", "That didn't work: {error}", vars);
    mp_result(pg, nav, "bad", mb_str(&t), back);
    mb_free(&t);
}

int mp_check(mpg_t *pg) {
    char t[40];
    int ok = 0;
    if (!pg->new_sid && mp_form(pg, "t", t, sizeof t) == 1 && strlen(t) == 32) {
        unsigned diff = 0;
        int i;
        for (i = 0; i < 32; i++) diff |= (unsigned)(t[i] ^ pg->token[i]);
        ok = diff == 0;
    }
    if (!ok) {
        mb_t b;
        minion_log_refused(pg->req->path, "a form without its page's token");
        mb_init(&b);
        mb_put(&b, "<div class=\"note bad\">");
        mp_t(&b, pg, "minion_stale", "This page is out of date. Go back, reload the page and try again.");
        mb_put(&b, "</div>");
        mp_link_button(&b, "/", mp_tr(pg, "minion_back", "Back"), "");
        page_status(pg, 403, NAV_HOME, mp_tr(pg, "minion_title", "PS4Upload Minion"), &b);
        mb_free(&b);
    }
    return ok;
}

/* ---- the engine's Minion, for what only the computer has ---- */

void mp_computer_button(mb_t *b, const mpg_t *pg, const char *engine, const char *label) {
    mb_t u;
    mb_init(&u);
    mb_put(&u, engine);
    if (pg->app) mb_put(&u, strchr(engine, '?') ? "&app=1" : "?app=1");
    mp_link_button(b, mb_str(&u), label, "alt");
    mb_free(&u);
}

int minion_engine_url(char *out, size_t cap) {
    char raw[520];
    int fd = open(ENGINE_URL_FILE, O_RDONLY);
    ssize_t n;
    size_t s = 0, e;
    if (cap) out[0] = 0;
    if (fd < 0) return 0;
    n = read(fd, raw, sizeof raw - 1);
    close(fd);
    if (n <= 0) return 0;
    raw[n] = 0;
    e = (size_t)n;
    while (s < e && (raw[s] == ' ' || raw[s] == '\n' || raw[s] == '\r' || raw[s] == '\t')) s++;
    while (e > s && (raw[e - 1] == ' ' || raw[e - 1] == '\n' || raw[e - 1] == '\r' || raw[e - 1] == '\t')) e--;
    raw[e] = 0;
    if (strncmp(raw + s, "http://", 7) != 0 && strncmp(raw + s, "https://", 8) != 0) return 0;
    {
        size_t i;
        for (i = s; i < e; i++)
            if ((unsigned char)raw[i] <= 0x20 || raw[i] == '"' || raw[i] == '<' || raw[i] == '>' || raw[i] == 0x7f) return 0;
    }
    if (e - s >= cap) return 0;
    memcpy(out, raw + s, e - s + 1);
    return 1;
}

/* ---- Home ---- */

static void drive_card(mb_t *b, const mpg_t *pg, const char *path, const char *label) {
    struct statfs st;
    char free_t[32], total_t[32];
    uint64_t total, avail;
    if (statfs(path, &st) != 0) return;
    total = (uint64_t)st.f_blocks * (uint64_t)st.f_bsize;
    /* (below zero on a drive filled into its reserve) */
    avail = (int64_t)st.f_bavail > 0 ? (uint64_t)st.f_bavail * (uint64_t)st.f_bsize : 0;
    if (!total) return;
    mh_size_text(avail, free_t);
    mh_size_text(total, total_t);
    mb_put(b, "<div class=\"card\"><div class=\"name\">");
    mb_esc(b, label);
    mb_put(b, "</div><div class=\"muted\">");
    {
        const char *vars[] = { "free", free_t, "total", total_t, NULL };
        mp_tf(b, pg, "minion_home_drive_free", "{free} free of {total}", vars);
    }
    mb_put(b, "</div>");
    mp_bar(b, "", mh_percent(total - avail, total));
    mb_put(b, "</div>");
}

static int mounted(const char *path) {
    struct stat a, parent;
    char up[64];
    snprintf(up, sizeof up, "%s/..", path);
    if (stat(path, &a) != 0 || stat(up, &parent) != 0) return 0;
    return a.st_dev != parent.st_dev;
}

static void temps(mb_t *b, const mpg_t *pg) {
#ifndef MINION_HOST_TEST
    uint8_t out[512];
    size_t n = 0;
    long long cpu = -1000, soc = -1000;
    const char *v;
    int parts = 0;
    if (apps_temps(out, sizeof out - 1, &n) != 0 || n >= sizeof out) return;
    out[n] = 0;
    /* {"ok":true,"cpu":52,"soc":60,...}: a number, or null when the PS4 did not say. */
    if ((v = strstr((const char *)out, "\"cpu\":")) && v[6] != 'n') cpu = strtoll(v + 6, NULL, 10);
    if ((v = strstr((const char *)out, "\"soc\":")) && v[6] != 'n') soc = strtoll(v + 6, NULL, 10);
    if (cpu <= -1000 && soc <= -1000) return;
    mb_put(b, "<h2>");
    mp_t(b, pg, "minion_home_temps", "Temperatures");
    mb_put(b, "</h2><div class=\"card\">");
    if (cpu > -1000) {
        char d[24];
        const char *vars[] = { "degrees", d, NULL };
        snprintf(d, sizeof d, "%lld", cpu);
        mp_tf(b, pg, "minion_home_temp_cpu", "CPU {degrees} \xc2\xb0" "C", vars);
        parts++;
    }
    if (soc > -1000) {
        char d[24];
        const char *vars[] = { "degrees", d, NULL };
        snprintf(d, sizeof d, "%lld", soc);
        if (parts) mb_put(b, " \xc2\xb7 ");
        mp_tf(b, pg, "minion_home_temp_soc", "Chip {degrees} \xc2\xb0" "C", vars);
    }
    mb_put(b, "</div>");
#else
    (void)b;
    (void)pg;
#endif
}

static void home(mpg_t *pg) {
    mb_t b;
    minion_conf_t conf;
    char addrs[4][16], engine[520], sig[24];
    int n_addr, i, n, paused = 0, shown;
    mq_item_t *q = calloc(MQ_MAX, sizeof *q);
    mb_init(&b);
    minion_conf_get(&conf);
    n_addr = minion_own_addrs(addrs, 4);

    /* The PS4. */
    mb_put(&b, "<div class=\"card\"><h2>");
    mp_t(&b, pg, "minion_home_ps4", "Your PS4");
    mb_put(&b, "</h2>");
    if (n_addr > 0) {
        const char *vars[] = { "addr", addrs[0], NULL };
        mb_put(&b, "<p>");
        mp_tf(&b, pg, "minion_home_address", "Address {addr}", vars);
        mb_put(&b, "</p>");
    }
    if (g_firmware[0]) {
        const char *vars[] = { "firmware", g_firmware, NULL };
        mb_put(&b, "<p>");
        mp_tf(&b, pg, "minion_home_firmware", "Firmware {firmware}", vars);
        mb_put(&b, "</p>");
    }
    {
        const char *vars[] = { "version", PS4UPLOAD_VERSION, NULL };
        mb_put(&b, "<p class=\"state-ok\">");
        mp_tf(&b, pg, "minion_home_helper_ok", "Helper running (version {version})", vars);
        mb_put(&b, "</p>");
    }
    /* Where other devices open these pages. */
    if (conf.lan && n_addr > 0) {
        char url[64];
        const char *vars[] = { "url", url, NULL };
        snprintf(url, sizeof url, "http://%s:%d/", addrs[0], PS4UPLOAD_MINION_PORT);
        mb_put(&b, "<p class=\"muted\">");
        mp_tf(&b, pg, "minion_home_lan_on", "Phones and computers on your network can open these pages at {url}", vars);
        mb_put(&b, "</p>");
    } else {
        mb_put(&b, "<p class=\"muted\">");
        mp_t(&b, pg, "minion_home_lan_off",
             "Only this PS4 opens these pages. To open them from a phone or computer too, turn on \"Open Minion from "
             "other devices on your network\" in the PS4Upload app (Settings \xe2\x80\xba This PS4 \xe2\x80\xba Minion).");
        mb_put(&b, "</p>");
    }
    mb_put(&b, "</div>");

    /* What only the computer has: the engine's own Minion, when PS4Upload turned it on for this PS4. */
    if (minion_engine_url(engine, sizeof engine)) {
        mb_put(&b, "<div class=\"card\"><h2>");
        mp_t(&b, pg, "minion_home_computer_title", "On your computer");
        mb_put(&b, "</h2><p>");
        mp_t(&b, pg, "minion_home_computer_text",
             "Packages made on your computer and the game folders on it are in the Minion pages of the PS4Upload app "
             "on that computer, while it runs.");
        mb_put(&b, "</p>");
        mp_computer_button(&b, pg, engine, mp_tr(pg, "minion_home_computer_open", "Open the computer's pages"));
        mb_put(&b, "</div>");
    }

    /* Drives. */
    mb_put(&b, "<h2>");
    mp_t(&b, pg, "minion_home_drives", "Free space");
    mb_put(&b, "</h2>");
    drive_card(&b, pg, "/user", mp_tr(pg, "minion_home_drive_internal", "Internal storage"));
    if (mounted("/mnt/ext0")) drive_card(&b, pg, "/mnt/ext0", mp_tr(pg, "minion_home_drive_extended", "Extended storage"));
    for (i = 0; i < 8; i++) {
        char p[16];
        snprintf(p, sizeof p, "/mnt/usb%d", i);
        if (mounted(p)) drive_card(&b, pg, p, p);
    }
    temps(&b, pg);

    /* What runs, and what finished. */
    n = q ? mq_snapshot(q, MQ_MAX, &paused) : 0;
    mb_put(&b, "<h2>");
    mp_t(&b, pg, "minion_home_jobs", "Running now");
    mb_put(&b, "</h2>");
    shown = 0;
    for (i = 0; i < n && shown < 20; i++) {
        if (q[i].state == MQ_WAITING || q[i].state == MQ_STARTING || q[i].state == MQ_INSTALLING) {
            mq_row_html(&b, pg, &q[i], 0);
            shown++;
        }
    }
    if (!shown) {
        mb_put(&b, "<p class=\"muted\">");
        mp_t(&b, pg, "minion_home_no_jobs", "Nothing is running.");
        mb_put(&b, "</p>");
    }
    mb_put(&b, "<h2>");
    mp_t(&b, pg, "minion_home_recent", "Recent results");
    mb_put(&b, "</h2>");
    shown = 0;
    for (i = n - 1; i >= 0 && shown < 6; i--) {
        if (q[i].state == MQ_DONE || q[i].state == MQ_FAILED || q[i].state == MQ_STOPPED) {
            mq_row_html(&b, pg, &q[i], 0);
            shown++;
        }
    }
    if (!shown) {
        mb_put(&b, "<p class=\"muted\">");
        mp_t(&b, pg, "minion_home_no_recent", "Nothing has finished yet.");
        mb_put(&b, "</p>");
    }
    free(q);
    mq_sig(sig);
    mp_page(pg, NAV_HOME, mp_tr(pg, "minion_title", "PS4Upload Minion"), &b, sig);
    mb_free(&b);
}

/* ---- Language ---- */

static void language(mpg_t *pg) {
    mb_t b;
    unsigned i;
    mb_init(&b);
    mb_put(&b, "<p>");
    mp_t(&b, pg, "minion_language_intro", "The language of these pages on this PS4.");
    mb_put(&b, "</p>");
    {
        const char *f[] = { "lang", "", NULL };
        mp_post_button(&b, pg, "/language", f, mp_tr(pg, "minion_language_app", "The same as the app"), "alt");
    }
    mb_put(&b, "<br>");
    for (i = 0; i < minion_lang_count; i++) {
        const char *f[] = { "lang", minion_lang_codes[i], NULL };
        mp_post_button(&b, pg, "/language", f, minion_lang_names[i], strcmp(minion_lang_codes[i], pg->lang) ? "alt" : "");
    }
    mp_page(pg, NAV_LANGUAGE, mp_tr(pg, "minion_nav_language", "Language"), &b, NULL);
    mb_free(&b);
}

static void language_set(mpg_t *pg) {
    char lang[16];
    const char *known;
    char extra[160];
    if (!mp_check(pg)) return;
    if (mp_form(pg, "lang", lang, sizeof lang) != 1) lang[0] = 0;
    known = minion_lang_known(lang);
    if (known)
        snprintf(extra, sizeof extra, "Set-Cookie: " LANG_COOKIE "=%s; Path=/; Max-Age=31536000; SameSite=Strict\r\nLocation: /\r\n", known);
    else
        snprintf(extra, sizeof extra, "Set-Cookie: " LANG_COOKIE "=; Path=/; Max-Age=0; SameSite=Strict\r\nLocation: /\r\n");
    mp_send(pg, 303, "text/plain; charset=utf-8", "", 0, extra);
}

/* ---- the PS4Upload Minion app's window ---- */

/* The app asks before it opens its window: pages that answer here have a way out of one without a
 * bar (an older helper's 404 gets the system's own layout, which has "Close"). */
static void window_ok(mpg_t *pg) {
    static const char t[] = "ok";
    (void)unlink(APP_CLOSE_FILE); /* one left from before would close the new window */
    mp_send(pg, 200, "text/plain; charset=utf-8", t, sizeof t - 1, NULL);
}

static void close_app(mpg_t *pg) {
    int fd;
    if (!mp_check(pg)) return;
    if (pg->app) {
        fd = open(APP_CLOSE_FILE, O_WRONLY | O_CREAT | O_TRUNC, 0600);
        if (fd >= 0) close(fd);
    }
    mp_redirect(pg, "/");
}

/* ---- files ---- */

static void script(mpg_t *pg) {
    mp_send(pg, 200, "application/javascript; charset=utf-8", minion_js, minion_js_len, "Cache-Control: no-cache\r\n");
}

static void page_icon(mpg_t *pg) {
    mp_send(pg, 200, "image/svg+xml", minion_icon_svg, minion_icon_svg_len, "Cache-Control: no-cache\r\n");
}

static const mroute_t ROUTES_CORE[] = {
    { MR_GET, "/", home },
    { MR_GET, "/minion.js", script },
    { MR_GET, "/minion.svg", page_icon },
    { MR_GET, "/language", language },
    { MR_POST, "/language", language_set },
    { MR_GET, "/window", window_ok },
    { MR_POST, "/close", close_app },
    { 0, "", NULL },
};

static const mroute_t *const TABLES[] = {
    ROUTES_CORE,          minion_routes_games,      minion_routes_saves,  minion_routes_power,
    minion_routes_install, minion_routes_queue,     minion_routes_collection, minion_routes_cheats,
    minion_routes_payloads,
};

void minion_route(const mh_req_t *req, const char *body, size_t body_len, int fd) {
    mpg_t pg;
    minion_conf_t conf;
    char c[40];
    int method = !strcmp(req->method, "GET") ? MR_GET : !strcmp(req->method, "POST") ? MR_POST : 0;
    size_t t, i;
    int path_known = 0;
    memset(&pg, 0, sizeof pg);
    pg.req = req;
    pg.body = body;
    pg.body_len = body_len;
    pg.fd = fd;
    /* The language: the PS4's pick (a cookie), else the app's, else the browser's, else English. */
    minion_conf_get(&conf);
    pg.lang = NULL;
    if (mh_cookie(req->cookie, LANG_COOKIE, c, sizeof c)) pg.lang = minion_lang_known(c);
    if (!pg.lang) pg.lang = minion_lang_known(conf.lang);
    if (!pg.lang) pg.lang = minion_lang_from_accept(req->accept_lang);
    if (!pg.lang) pg.lang = "en";
    /* The session. */
    if (mh_cookie(req->cookie, SID_COOKIE, c, sizeof c) && is_hex32(c)) {
        memcpy(pg.sid, c, 33);
    } else {
        new_sid(pg.sid);
        pg.new_sid = 1;
    }
    token_of(pg.sid, pg.token);
    pg.app = (mh_cookie(req->cookie, APP_COOKIE, c, sizeof c) && !strcmp(c, "1")) ||
             (!strcmp(req->path, "/") && mp_query(&pg, "app", c, sizeof c) == 1 && !strcmp(c, "1"));
    for (t = 0; t < sizeof TABLES / sizeof TABLES[0]; t++) {
        for (i = 0; TABLES[t][i].path[0]; i++) {
            const mroute_t *r = &TABLES[t][i];
            if (strcmp(r->path, req->path) != 0) continue;
            path_known = 1;
            if (r->methods & method) {
                r->fn(&pg);
                if (!pg.answered) mp_not_found(&pg);
                return;
            }
        }
    }
    if (path_known) {
        static const char m[] = "Method not allowed";
        mp_send(&pg, 405, "text/plain; charset=utf-8", m, sizeof m - 1, NULL);
        return;
    }
    mp_not_found(&pg);
}
