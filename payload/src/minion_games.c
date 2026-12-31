/* Minion on the PS4: Games (minion_games.h), after the engine's Minion games, uninstall_ask,
 * uninstall and icon_game (engine/crates/ps4upload-engine/src/minion/pages.rs).
 *
 * The list is read from the folders, without the home screen's database: each title folder in
 * /user/app (and /mnt/ext0/user/app, extended storage) is a game; its param.sfo comes from
 * /system_data/priv/appmeta[/external]/<title id>/ (where a PS4 Pro on 9.00 keeps it), else
 * /user/appmeta/<title id>/ (or /user/appmeta/external/<title id>/ for extended storage, or the
 * game folder's sce_sys/ when neither has one). On a PS4 the appmeta copy is the one the home
 * screen shows: an installed patch replaces it, so its APP_VER is already the version that runs
 * (the engine reads the same field, APP_VER of tbl_appinfo, games.rs). When a patch folder
 * /user/patch/<title id> has a readable sce_sys/param.sfo too, the higher APP_VER of the two is
 * shown. The size is the bytes of the game folder and its patch folder (a short, bounded walk).
 *
 * Uninstall asks first, then goes through install_rpc {"op":"uninstall","what":"game"} (the game
 * with its patch and add-ons, as the engine's page does); a running game is refused there
 * (game_running) and said in words here. The icon route serves only
 * /user/appmeta[/external]/<valid title id>/icon0.png. */
#include "minion_games.h"
#include "minion_page.h"

#include <dirent.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <strings.h>
#include <sys/stat.h>
#include <unistd.h>

#ifndef MG_HOST_TEST
#include "apps.h"
#include "install.h"
#include "minion_saves.h"
#include "minion_server.h"
#endif

#ifndef MG_ROOT
#define MG_ROOT "" /* a host test points the folders below at a temporary folder */
#endif

#define SFO_MAX (64u * 1024u)
#define ICON_MAX (8u << 20)
#define LIST_MAX 300
#define SIZE_DEPTH 4
#define SIZE_ENTRIES 4000

/* ---- pure parts ---- */

static uint32_t le32(const uint8_t *p) { return (uint32_t)p[0] | (uint32_t)p[1] << 8 | (uint32_t)p[2] << 16 | (uint32_t)p[3] << 24; }
static uint16_t le16(const uint8_t *p) { return (uint16_t)(p[0] | p[1] << 8); }

int mg_sfo_field(const uint8_t *sfo, size_t n, const char *key, char *out, size_t cap) {
    uint32_t keys, data, count, i;
    size_t klen;
    if (!out || !cap) return 0;
    out[0] = 0;
    if (!sfo || !key || n < 20 || memcmp(sfo, "\0PSF", 4) != 0) return 0;
    keys = le32(sfo + 8);
    data = le32(sfo + 12);
    count = le32(sfo + 16);
    if (keys > n || data > n || count > 4096 || 20u + (size_t)count * 16u > n) return 0;
    klen = strlen(key);
    for (i = 0; i < count; i++) {
        const uint8_t *e = sfo + 20 + (size_t)i * 16;
        size_t ko = (size_t)keys + le16(e), dlen = le32(e + 4), doff = (size_t)data + le32(e + 12);
        uint16_t fmt = le16(e + 2);
        if (ko >= n || n - ko < klen + 1 || memcmp(sfo + ko, key, klen + 1) != 0) continue;
        if (doff > n || dlen > n - doff) return 0;
        if (fmt == 0x0404) { /* int32 */
            if (dlen < 4) return 0;
            if ((size_t)snprintf(out, cap, "%u", (unsigned)le32(sfo + doff)) >= cap) {
                out[0] = 0;
                return 0;
            }
            return 1;
        }
        if (fmt == 0x0204 || fmt == 0x0004) { /* UTF-8, NUL-ended or not */
            size_t len = 0, j;
            while (len < dlen && sfo[doff + len]) len++;
            if (len >= cap) len = cap - 1;
            /* never cut a UTF-8 character in two */
            while (len > 0 && len < dlen && (sfo[doff + len] & 0xC0) == 0x80) len--;
            for (j = 0; j < len; j++) {
                unsigned char c = sfo[doff + j];
                out[j] = (char)(c < 0x20 || c == 0x7f ? ' ' : c);
            }
            out[len] = 0;
            return 1;
        }
        return 0;
    }
    return 0;
}

int mg_title_id_ok(const char *t) {
    int i;
    if (!t) return 0;
    for (i = 0; i < 4; i++)
        if (t[i] < 'A' || t[i] > 'Z') return 0;
    for (i = 4; i < 9; i++)
        if (t[i] < '0' || t[i] > '9') return 0;
    return t[9] == 0;
}

/* The next number of a version ("01.05": 1, then 5); *p moves past it and its dot. */
static unsigned long ver_part(const char **p) {
    unsigned long v = 0;
    while (**p >= '0' && **p <= '9') {
        if (v < 100000000ul) v = v * 10 + (unsigned long)(**p - '0');
        (*p)++;
    }
    while (**p && !(**p >= '0' && **p <= '9')) (*p)++;
    return v;
}

int mg_version_cmp(const char *a, const char *b) {
    const char *x = a ? a : "", *y = b ? b : "";
    while (*x == ' ') x++;
    while (*y == ' ') y++;
    while (*x || *y) {
        unsigned long u = ver_part(&x), v = ver_part(&y);
        if (u != v) return u < v ? -1 : 1;
    }
    return 0;
}

/* ---- reading the PS4's folders ---- */

static int read_small(const char *path, uint8_t *buf, size_t cap, size_t *got) {
    struct stat st;
    int fd = open(path, O_RDONLY);
    *got = 0;
    if (fd < 0) return 0;
    if (fstat(fd, &st) != 0 || !S_ISREG(st.st_mode) || (uint64_t)st.st_size > cap) {
        close(fd);
        return 0;
    }
    while (*got < (size_t)st.st_size) {
        ssize_t r = read(fd, buf + *got, (size_t)st.st_size - *got);
        if (r <= 0) break;
        *got += (size_t)r;
    }
    close(fd);
    return *got > 0;
}

static int is_dir(const char *p) {
    struct stat st;
    return stat(p, &st) == 0 && S_ISDIR(st.st_mode);
}

/* The bytes of the regular files under path (not following links), bounded. */
static void size_walk(const char *path, int depth, uint64_t *sum, int *left) {
    DIR *d;
    struct dirent *e;
    if (depth > SIZE_DEPTH || *left <= 0 || !(d = opendir(path))) return;
    while ((e = readdir(d)) != NULL && *left > 0) {
        char p[512];
        struct stat st;
        if (e->d_name[0] == '.' && (e->d_name[1] == 0 || (e->d_name[1] == '.' && e->d_name[2] == 0))) continue;
        (*left)--;
        if ((size_t)snprintf(p, sizeof p, "%s/%s", path, e->d_name) >= sizeof p) continue;
        if (lstat(p, &st) != 0) continue;
        if (S_ISREG(st.st_mode)) *sum += (uint64_t)st.st_size;
        else if (S_ISDIR(st.st_mode)) size_walk(p, depth + 1, sum, left);
    }
    closedir(d);
}

/* The param.sfo that describes `tid` (see the top of the file) into buf. */
static int game_sfo(const char *tid, int extended, uint8_t *buf, size_t cap, size_t *got) {
    char p[256];
    /* A PS4 Pro on 9.00 keeps it only here: /user/appmeta/<id> has the pictures, no param.sfo. */
    snprintf(p, sizeof p, MG_ROOT "/system_data/priv/appmeta/%s/param.sfo", tid);
    if (read_small(p, buf, cap, got)) return 1;
    snprintf(p, sizeof p, MG_ROOT "/system_data/priv/appmeta/external/%s/param.sfo", tid);
    if (read_small(p, buf, cap, got)) return 1;
    snprintf(p, sizeof p, MG_ROOT "/user/appmeta/%s/param.sfo", tid);
    if (read_small(p, buf, cap, got)) return 1;
    snprintf(p, sizeof p, MG_ROOT "/user/appmeta/external/%s/param.sfo", tid);
    if (read_small(p, buf, cap, got)) return 1;
    snprintf(p, sizeof p, MG_ROOT "%s/user/app/%s/sce_sys/param.sfo", extended ? "/mnt/ext0" : "", tid);
    return read_small(p, buf, cap, got);
}

/* Fills g for the title folder `tid`; buf is scratch of SFO_MAX bytes. */
static void fill_game(mg_game_t *g, const char *tid, int extended, uint8_t *buf) {
    size_t n = 0;
    char p[256], v[sizeof g->version];
    uint64_t sum = 0;
    int left = SIZE_ENTRIES;
    memset(g, 0, sizeof *g);
    memcpy(g->title_id, tid, 10);
    g->extended = extended;
    if (buf && game_sfo(tid, extended, buf, SFO_MAX, &n)) {
        if (!mg_sfo_field(buf, n, "TITLE", g->name, sizeof g->name)) g->name[0] = 0;
        (void)mg_sfo_field(buf, n, "CONTENT_ID", g->content_id, sizeof g->content_id);
        (void)mg_sfo_field(buf, n, "CATEGORY", g->category, sizeof g->category);
        if (!mg_sfo_field(buf, n, "APP_VER", g->version, sizeof g->version))
            (void)mg_sfo_field(buf, n, "VERSION", g->version, sizeof g->version);
    }
    /* A patch's own param.sfo, when the PS4 keeps one readable: the higher version runs. */
    snprintf(p, sizeof p, MG_ROOT "/user/patch/%s/sce_sys/param.sfo", tid);
    if (buf && read_small(p, buf, SFO_MAX, &n) && mg_sfo_field(buf, n, "APP_VER", v, sizeof v) &&
        mg_version_cmp(v, g->version) > 0)
        snprintf(g->version, sizeof g->version, "%s", v);
    if (!g->name[0]) snprintf(g->name, sizeof g->name, "%s", tid);
    snprintf(p, sizeof p, MG_ROOT "%s/user/app/%s", extended ? "/mnt/ext0" : "", tid);
    size_walk(p, 0, &sum, &left);
    snprintf(p, sizeof p, MG_ROOT "/user/patch/%s", tid);
    size_walk(p, 0, &sum, &left);
    g->size = sum;
}

static int by_name(const void *a, const void *b) {
    const mg_game_t *x = a, *y = b;
    int c = strcasecmp(x->name, y->name);
    return c ? c : strcmp(x->title_id, y->title_id);
}

static int have(const mg_game_t *out, int n, const char *tid) {
    int i;
    for (i = 0; i < n; i++)
        if (!strcmp(out[i].title_id, tid)) return 1;
    return 0;
}

int mg_list(mg_game_t *out, int max) {
    static const char *const ROOTS[2] = { MG_ROOT "/user/app", MG_ROOT "/mnt/ext0/user/app" };
    uint8_t *buf;
    int n = 0, r, any = 0;
    if (!out || max <= 0) return 0;
    buf = malloc(SFO_MAX);
    for (r = 0; r < 2; r++) {
        DIR *d = opendir(ROOTS[r]);
        struct dirent *e;
        if (!d) continue;
        any = 1;
        while ((e = readdir(d)) != NULL && n < max) {
            char p[320]; /* a root and a whole d_name (up to 255) */
            if (!mg_title_id_ok(e->d_name) || have(out, n, e->d_name)) continue;
            snprintf(p, sizeof p, "%s/%s", ROOTS[r], e->d_name);
            if (!is_dir(p)) continue;
            fill_game(&out[n++], e->d_name, r == 1, buf);
#ifndef MG_HOST_TEST
            minion_extend_deadline(20000);
#endif
        }
        closedir(d);
    }
    free(buf);
    if (!any) return -1;
    qsort(out, (size_t)n, sizeof *out, by_name);
    return n;
}

int mg_find(const char *title_id, mg_game_t *out) {
    char p[256];
    int ext;
    uint8_t *buf;
    if (!out || !mg_title_id_ok(title_id)) return 0;
    snprintf(p, sizeof p, MG_ROOT "/user/app/%s", title_id);
    if (is_dir(p)) ext = 0;
    else {
        snprintf(p, sizeof p, MG_ROOT "/mnt/ext0/user/app/%s", title_id);
        if (!is_dir(p)) return 0;
        ext = 1;
    }
    buf = malloc(SFO_MAX);
    fill_game(out, title_id, ext, buf);
    free(buf);
    return 1;
}

int mg_addon_installed(const char *title_id, const char *content_id) {
    static const char *const ROOTS[] = { "/user/addcont", "/mnt/ext0/user/addcont", "/mnt/ext1/user/addcont" };
    const char *label = content_id ? strrchr(content_id, '-') : NULL;
    char p[256];
    struct stat st;
    size_t i;
    if (!label || !mg_title_id_ok(title_id)) return 0;
    label++;
    if (strlen(label) != 16 || strspn(label, "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789") != 16) return 0;
    for (i = 0; i < sizeof ROOTS / sizeof *ROOTS; i++) {
        snprintf(p, sizeof p, MG_ROOT "%s/%s/%s/ac.pkg", ROOTS[i], title_id, label);
        if (stat(p, &st) == 0 && S_ISREG(st.st_mode)) return 1;
    }
    return 0;
}

uint64_t mg_app_pkg_size(const char *title_id) {
    static const char *const ROOTS[] = { "", "/mnt/ext0", "/mnt/ext1" };
    char p[256];
    struct stat st;
    uint64_t most = 0;
    size_t i;
    if (!mg_title_id_ok(title_id)) return 0;
    for (i = 0; i < sizeof ROOTS / sizeof *ROOTS; i++) {
        snprintf(p, sizeof p, MG_ROOT "%s/user/app/%s/app.pkg", ROOTS[i], title_id);
        if (stat(p, &st) == 0 && S_ISREG(st.st_mode) && (uint64_t)st.st_size > most) most = (uint64_t)st.st_size;
    }
    return most;
}

int mg_icon_path(const char *title_id, char *out, size_t cap) {
    struct stat st;
    if (!out || !cap) return 0;
    out[0] = 0;
    if (!mg_title_id_ok(title_id)) return 0;
    if ((size_t)snprintf(out, cap, MG_ROOT "/user/appmeta/%s/icon0.png", title_id) < cap && stat(out, &st) == 0 &&
        S_ISREG(st.st_mode))
        return 1;
    if ((size_t)snprintf(out, cap, MG_ROOT "/user/appmeta/external/%s/icon0.png", title_id) < cap && stat(out, &st) == 0 &&
        S_ISREG(st.st_mode))
        return 1;
    out[0] = 0;
    return 0;
}

/* ---- pages ---- */
#ifndef MG_HOST_TEST

/* The game's name for a page: its title, else the title id. */
static void name_of(const char *tid, char *out, size_t cap) {
    mg_game_t g;
    if (mg_find(tid, &g)) snprintf(out, cap, "%s", g.name);
    else snprintf(out, cap, "%s", tid);
}

static void bad_tid(mpg_t *pg) {
    mb_t t;
    const char *vars[] = { "error", "not a title ID", NULL };
    mb_init(&t);
    mp_tf(&t, pg, "minion_error", "That didn't work: {error}", vars);
    mp_result(pg, NAV_GAMES, "bad", mb_str(&t), "/games");
    mb_free(&t);
}

static void games(mpg_t *pg) {
    mb_t b, href;
    int n, i;
    char count[16];
    mg_game_t *list = calloc(LIST_MAX, sizeof *list);
    if (!list) {
        mp_fail(pg, NAV_GAMES, "out of memory", "/");
        return;
    }
    minion_extend_deadline(20000);
    n = mg_list(list, LIST_MAX);
    if (n < 0) {
        free(list);
        mp_fail(pg, NAV_GAMES, "the PS4's game folder can't be read", "/");
        return;
    }
    mb_init(&b);
    mb_init(&href);
    snprintf(count, sizeof count, "%d", n);
    {
        const char *vars[] = { "count", count, NULL };
        mb_put(&b, "<p class=\"muted\">");
        mp_tf(&b, pg, "minion_games_count", "{count} installed", vars);
        mb_put(&b, "</p>");
    }
    if (n == 0) {
        mb_put(&b, "<p class=\"muted\">");
        mp_t(&b, pg, "minion_games_empty", "No games found on the PS4.");
        mb_put(&b, "</p>");
    }
    for (i = 0; i < n; i++) {
        const mg_game_t *g = &list[i];
        mb_put(&b, "<div class=\"row\"><img class=\"icon\" alt=\"\" src=\"/icon/game?title_id=");
        mb_enc(&b, g->title_id);
        mb_put(&b, "\"><div class=\"grow\"><div class=\"name\">");
        mb_esc(&b, g->name);
        mb_put(&b, "</div><div class=\"muted\">");
        mb_esc(&b, g->title_id);
        if (g->version[0]) {
            const char *vars[] = { "version", g->version, NULL };
            mb_put(&b, " \xc2\xb7 ");
            mp_tf(&b, pg, "minion_game_version", "Version {version}", vars);
        }
        if (g->size) {
            char s[32];
            mh_size_text(g->size, s);
            mb_put(&b, " \xc2\xb7 ");
            mb_esc(&b, s);
        }
        if (g->extended) {
            mb_put(&b, " \xc2\xb7 ");
            mp_t(&b, pg, "minion_home_drive_extended", "Extended storage");
        }
        mb_put(&b, "</div></div>");
        href.len = 0;
        if (href.p) href.p[0] = 0;
        mb_put(&href, "/games/uninstall?title_id=");
        mb_enc(&href, g->title_id);
        mp_link_button(&b, mb_str(&href), mp_tr(pg, "minion_game_uninstall", "Uninstall"), "bad");
        mb_put(&b, "</div>");
    }
    free(list);
    mp_page(pg, NAV_GAMES, mp_tr(pg, "minion_games_title", "Games on the PS4"), &b, NULL);
    mb_free(&href);
    mb_free(&b);
}

static void uninstall_ask(mpg_t *pg) {
    char tid[16], name[128];
    mb_t b, t;
    if (mp_query(pg, "title_id", tid, sizeof tid) != 1 || !mg_title_id_ok(tid)) {
        bad_tid(pg);
        return;
    }
    name_of(tid, name, sizeof name);
    mb_init(&b);
    mb_init(&t);
    {
        const char *vars[] = { "name", name, NULL };
        mp_tf(&t, pg, "minion_uninstall_confirm",
              "Uninstall {name}? The game, its update and add-ons are removed from the PS4. Its save data stays.", vars);
    }
    mp_note(&b, "warn", mb_str(&t));
    {
        const char *f[] = { "title_id", tid, NULL };
        mp_post_button(&b, pg, "/games/uninstall", f, mp_tr(pg, "minion_yes", "Yes, do it"), "bad");
    }
    mp_link_button(&b, "/games", mp_tr(pg, "minion_no", "No, go back"), "alt");
    mp_page(pg, NAV_GAMES, name, &b, NULL);
    mb_free(&t);
    mb_free(&b);
}

static void uninstall(mpg_t *pg) {
    char tid[16], name[128], body[96], err[32] = "", code[16] = "";
    uint8_t out[512];
    size_t n = 0;
    mb_t t;
    if (!mp_check(pg)) return;
    if (mp_form(pg, "title_id", tid, sizeof tid) != 1 || !mg_title_id_ok(tid)) {
        bad_tid(pg);
        return;
    }
    name_of(tid, name, sizeof name);
    snprintf(body, sizeof body, "{\"op\":\"uninstall\",\"title_id\":\"%s\",\"what\":\"game\"}", tid);
    minion_extend_deadline(60000);
    if (install_rpc(body, strlen(body), out, sizeof out - 1, &n) != 0 || n >= sizeof out) {
        mp_fail(pg, NAV_GAMES, "no answer from the PS4's installer", "/games");
        return;
    }
    out[n] = 0;
    mb_init(&t);
    if (strstr((const char *)out, "\"ok\":true")) {
        const char *vars[] = { "name", name, NULL };
        mp_tf(&t, pg, "minion_uninstalled", "{name} was uninstalled.", vars);
        mp_result(pg, NAV_GAMES, "ok", mb_str(&t), "/games");
    } else if (apps_json_str((const char *)out, n, "err", err, sizeof err) == 0 && !strcmp(err, "game_running")) {
        mp_t(&t, pg, "minion_uninstall_close_game", "Close the game first: it can't be uninstalled while it runs.");
        mp_result(pg, NAV_GAMES, "warn", mb_str(&t), "/games");
    } else if (!strcmp(err, "not_installed")) {
        mp_fail(pg, NAV_GAMES, "the PS4 says this game is not installed", "/games");
    } else if (!strcmp(err, "still_there")) {
        mp_fail(pg, NAV_GAMES, "the PS4 took the request, but the game's files are still there: look again later", "/games");
    } else {
        char why[64];
        if (apps_json_str((const char *)out, n, "code", code, sizeof code) != 0) code[0] = 0;
        snprintf(why, sizeof why, "%s%s%s", err[0] ? err : "refused", code[0] ? " " : "", code);
        mp_fail(pg, NAV_GAMES, why, "/games");
    }
    mb_free(&t);
}

static void icon_game(mpg_t *pg) {
    char tid[16], path[256];
    /* a game that is not installed: its saves' own picture (#164) */
    if (mp_query(pg, "title_id", tid, sizeof tid) != 1 ||
        (!mg_icon_path(tid, path, sizeof path) && !ms_save_icon(tid, path, sizeof path))) {
        mp_not_found(pg);
        return;
    }
    mp_send_file(pg, path, "image/png", ICON_MAX);
}

const mroute_t minion_routes_games[] = {
    { MR_GET, "/games", games },
    { MR_GET, "/games/uninstall", uninstall_ask },
    { MR_POST, "/games/uninstall", uninstall },
    { MR_GET, "/icon/game", icon_game },
    { 0, "", NULL },
};

#endif
