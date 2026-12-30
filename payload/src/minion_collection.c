/* Minion on the PS4: the Collection screen, after the engine's Minion (pages.rs collection,
 * collection_install, coll_state_key) and its grouping (collection/group.rs), with folders the
 * owner adds here: on this PS4 or a USB drive (under Install's roots), or on a saved network share
 * ("smb://<id>/<path>"). They are kept in MINION_DATA_DIR/folders.json.
 *
 * A scan reads every .pkg in those folders (the folder, its folders and theirs: two levels down; at
 * most SCAN_MAX packages, and the page says so when there are more) on a thread of its own, groups
 * them by title id (minion_pkg.h mpk_group), and keeps the result for CACHE_MS so the page is fast; "Look again" scans again. Each title shows
 * its state next to what this PS4 has (minion_games.h), and "Install next" puts what is missing in
 * the queue: the game first, then the newest update, then the add-ons it lacks (mpk_next), leaving out
 * what already waits there. Only the scan's own list is used for
 * that, never a path from the form. */
#include "minion_page.h"

#include <fcntl.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>

#include "minion_conf.h"
#include "minion_games.h"
#include "minion_pkg.h"
#include "minion_queue.h"
#include "minion_server.h"
#include "minion_smb.h"

#define FOLDERS_FILE MINION_DATA_DIR "/folders.json"
#define FOLDERS_MAX 16
/* A game can have hundreds of add-ons, each in a folder of its own. */
#define SCAN_MAX 1000
#define DIRS_MAX 1500
#define DIR_LIST 500
#define CACHE_MS (5 * 60 * 1000)
#define LIST_MAX 300

static pthread_mutex_t g_mu = PTHREAD_MUTEX_INITIALIZER;
static char g_folders[FOLDERS_MAX][MPK_SRC_CAP];
static int g_nfolders = -1; /* -1: not read yet */

static struct {
    mpk_copy_t *c; /* SCAN_MAX */
    int n;
    int valid;     /* a finished scan is there */
    int64_t at;
    int running;
    int found;     /* while it runs */
    int unread;    /* packages or folders that could not be read */
    int more;      /* there are more than a scan takes */
    int generation; /* a change of folders makes a running scan's result stale */
} g_scan;

static int g_scanning; /* __atomic: the scan's thread runs, to its last line */

static int64_t mono_ms(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (int64_t)ts.tv_sec * 1000 + ts.tv_nsec / 1000000;
}

/* ---- folders.json ---- */

static void folders_load_locked(void) {
    char *buf;
    const char *el[FOLDERS_MAX];
    size_t ell[FOLDERS_MAX];
    int fd, k, i;
    ssize_t n = 0, r;
    if (g_nfolders >= 0) return;
    g_nfolders = 0;
    fd = open(FOLDERS_FILE, O_RDONLY);
    if (fd < 0) return;
    buf = malloc(64 * 1024 + 1);
    if (!buf) {
        close(fd);
        return;
    }
    while (n < 64 * 1024 && (r = read(fd, buf + n, 64 * 1024 - (size_t)n)) > 0) n += r;
    close(fd);
    buf[n > 0 ? n : 0] = 0;
    k = n > 0 ? mpk_json_array(buf, (size_t)n, "folders", el, ell, FOLDERS_MAX) : -1;
    for (i = 0; i < k; i++) {
        char *f = g_folders[g_nfolders];
        char id[9], rel[MPK_SRC_CAP];
        if (mpk_json_strval(el[i], ell[i], f, MPK_SRC_CAP) != 1) continue;
        if (mpk_local_ok(f, 1) || mpk_smb_ok(f, 1, id, rel, sizeof rel)) g_nfolders++;
    }
    free(buf);
}

static int folders_save_locked(void) {
    mb_t b;
    char tmp[sizeof FOLDERS_FILE + 8];
    int fd, ok, i;
    (void)mkdir("/data/ps4upload", 0777);
    (void)mkdir(MINION_DATA_DIR, 0777);
    mb_init(&b);
    mb_put(&b, "{\"folders\":[");
    for (i = 0; i < g_nfolders; i++) {
        if (i) mb_put(&b, ",");
        mb_json(&b, g_folders[i]);
    }
    mb_put(&b, "]}\n");
    snprintf(tmp, sizeof tmp, "%s.tmp", FOLDERS_FILE);
    fd = b.bad ? -1 : open(tmp, O_WRONLY | O_CREAT | O_TRUNC, 0644);
    if (fd < 0) {
        mb_free(&b);
        return -1;
    }
    ok = write(fd, b.p, b.len) == (ssize_t)b.len;
    ok = fsync(fd) == 0 && ok;
    close(fd);
    mb_free(&b);
    if (!ok || rename(tmp, FOLDERS_FILE) != 0) {
        unlink(tmp);
        return -1;
    }
    return 0;
}

/* A folder Collection takes: a local folder (a root too) or a saved share's folder. */
static int folder_ok(const char *f) {
    char id[9], rel[MPK_SRC_CAP];
    if (f[0] == '/') {
        struct stat st;
        return mpk_local_ok(f, 1) && stat(f, &st) == 0 && S_ISDIR(st.st_mode);
    }
    if (mpk_smb_ok(f, 1, id, rel, sizeof rel)) {
        msmb_share_t sh;
        return msrc_share(id, &sh);
    }
    return 0;
}

/* ---- the scan ---- */

typedef struct {
    int n, dirs, unread, more;
    mpk_copy_t *c;
} scan_t;

static void add_pkg(scan_t *s, const char *src) {
    mpk_info_t info;
    uint64_t size = 0;
    char err[96];
    mpk_copy_t *c;
    if (s->n >= SCAN_MAX) {
        s->more = 1;
        return;
    }
    if (msrc_info(src, &info, &size, err, sizeof err) != 0) {
        s->unread++;
        return;
    }
    c = &s->c[s->n];
    memset(c, 0, sizeof *c);
    snprintf(c->src, sizeof c->src, "%s", src);
    memcpy(c->title_id, info.h.title_id, sizeof c->title_id);
    snprintf(c->content_id, sizeof c->content_id, "%s", info.h.content_id);
    snprintf(c->title, sizeof c->title, "%s", info.title);
    snprintf(c->version, sizeof c->version, "%s", info.version);
    c->kind = info.kind;
    c->has_icon = info.icon_len > 0;
    c->size = size;
    s->n++;
    pthread_mutex_lock(&g_mu);
    g_scan.found = s->n;
    pthread_mutex_unlock(&g_mu);
}

/* One folder: its packages, then (above depth 2) its folders. */
static void scan_dir(scan_t *s, const char *dir, int depth) {
    mi_entry_t *e = malloc(DIR_LIST * sizeof *e);
    int n = 0, i, more = 0;
    char id[9], rel[MPK_SRC_CAP];
    int smb = dir[0] != '/';
    if (!e) return;
    if (++s->dirs > DIRS_MAX || minion_server_stopping()) {
        s->more = 1;
        free(e);
        return;
    }
    if (!smb) {
        n = mi_list_local(dir, e, DIR_LIST, &more);
    } else if (mpk_smb_ok(dir, 1, id, rel, sizeof rel)) {
        msmb_entry_t *m = malloc(DIR_LIST * sizeof *m);
        char err[64];
        int k = m ? msmb_list(id, rel, m, DIR_LIST, &more, err, sizeof err) : -1;
        for (i = 0; i < k; i++) {
            if (!mpk_name_ok(m[i].name) || (!m[i].is_dir && !mpk_is_pkg_name(m[i].name))) continue;
            snprintf(e[n].name, sizeof e[n].name, "%s", m[i].name);
            e[n].is_dir = m[i].is_dir;
            e[n].size = m[i].size;
            n++;
        }
        if (k < 0) n = -1;
        free(m);
    } else {
        n = -1;
    }
    if (n < 0) s->unread++;
    if (more) s->more = 1;
    for (i = 0; i < n && !minion_server_stopping(); i++) {
        char child[MPK_SRC_CAP + 260];
        if (e[i].is_dir) continue;
        snprintf(child, sizeof child, "%s%s%s", dir, dir[strlen(dir) - 1] == '/' ? "" : "/", e[i].name);
        if (strlen(child) < MPK_SRC_CAP) add_pkg(s, child);
    }
    for (i = 0; i < n && depth < 2 && !minion_server_stopping(); i++) {
        char child[MPK_SRC_CAP + 260];
        if (!e[i].is_dir) continue;
        snprintf(child, sizeof child, "%s%s%s", dir, dir[strlen(dir) - 1] == '/' ? "" : "/", e[i].name);
        if (strlen(child) < MPK_SRC_CAP) scan_dir(s, child, depth + 1);
    }
    free(e);
}

static void *scan_thread(void *arg) {
    scan_t s;
    char (*f)[MPK_SRC_CAP] = malloc(sizeof g_folders);
    int nf, i, gen;
    (void)arg;
    memset(&s, 0, sizeof s);
    s.c = malloc(SCAN_MAX * sizeof *s.c);
    pthread_mutex_lock(&g_mu);
    gen = g_scan.generation;
    nf = g_nfolders > 0 ? g_nfolders : 0;
    if (f) memcpy(f, g_folders, sizeof g_folders);
    pthread_mutex_unlock(&g_mu);
    for (i = 0; f && s.c && i < nf && !minion_server_stopping(); i++) scan_dir(&s, f[i], 0);
    pthread_mutex_lock(&g_mu);
    if (s.c && gen == g_scan.generation && !minion_server_stopping()) {
        mpk_copy_t *fit = realloc(s.c, (size_t)(s.n ? s.n : 1) * sizeof *s.c);
        free(g_scan.c);
        g_scan.c = fit ? fit : s.c;
        s.c = NULL;
        g_scan.n = s.n;
        g_scan.unread = s.unread;
        g_scan.more = s.more;
        g_scan.valid = 1;
        g_scan.at = mono_ms();
    }
    g_scan.running = 0;
    pthread_mutex_unlock(&g_mu);
    free(s.c);
    free(f);
    __atomic_store_n(&g_scanning, 0, __ATOMIC_RELEASE);
    return NULL;
}

int minion_collection_wait(int ms) {
    int on;
    while ((on = __atomic_load_n(&g_scanning, __ATOMIC_ACQUIRE)) && ms > 0) {
        usleep(50 * 1000);
        ms -= 50;
    }
    return !on;
}

/* Under g_mu: starts a scan unless one runs. */
static void scan_start_locked(void) {
    pthread_t t;
    pthread_attr_t a;
    if (g_scan.running || __atomic_load_n(&g_scanning, __ATOMIC_ACQUIRE)) return;
    g_scan.running = 1;
    __atomic_store_n(&g_scanning, 1, __ATOMIC_RELEASE);
    g_scan.found = 0;
    pthread_attr_init(&a);
    pthread_attr_setstacksize(&a, 256 * 1024);
    pthread_attr_setdetachstate(&a, PTHREAD_CREATE_DETACHED);
    if (pthread_create(&t, &a, scan_thread, NULL) != 0) {
        g_scan.running = 0;
        __atomic_store_n(&g_scanning, 0, __ATOMIC_RELEASE);
    }
    pthread_attr_destroy(&a);
}

/* The folders changed: what was found is old. */
static void scan_drop_locked(void) {
    g_scan.valid = 0;
    g_scan.n = 0;
    g_scan.generation++;
}

/* ---- the page ---- */

static int ver_cmp(const char *a, const char *b) {
    if (mpk_ver_cmp(a, b) == MPK_VER_UNKNOWN) return MPK_VER_UNKNOWN;
    return mg_version_cmp(a, b);
}

static const char *state_key(int st, const char **en) {
    switch (st) {
    case MPK_ST_UP_TO_DATE: *en = "Up to date"; return "minion_coll_up_to_date";
    case MPK_ST_UPDATE: *en = "Update available"; return "minion_coll_update";
    case MPK_ST_NOT_INSTALLED: *en = "Not installed"; return "minion_coll_not_installed";
    default: *en = "Update or add-on only: the game is not on the PS4"; return "minion_coll_needs_game";
    }
}

static void folder_label(const mpg_t *pg, const char *f, char *out, size_t cap) {
    char id[9], rel[MPK_SRC_CAP];
    msmb_share_t sh;
    if (f[0] == '/') {
        snprintf(out, cap, "%s", f);
        (void)pg;
        return;
    }
    if (mpk_smb_ok(f, 1, id, rel, sizeof rel) && msrc_share(id, &sh))
        snprintf(out, cap, "%s%s%s", sh.name[0] ? sh.name : sh.share, rel[0] ? " / " : "", rel);
    else
        snprintf(out, cap, "%s", f);
}

static void href1(mb_t *h, const char *path, const char *k, const char *v) {
    mb_put(h, path);
    mb_put(h, "?");
    mb_put(h, k);
    mb_put(h, "=");
    mb_enc(h, v);
}

typedef struct {
    int t;    /* index in titles */
    int st;
    int n_next;
    uint64_t next_size;
    int installed;
    char inst_ver[12];
} row_t;

static int rows_cmp(const void *x, const void *y) {
    const row_t *a = x, *b = y;
    if ((a->n_next > 0) != (b->n_next > 0)) return b->n_next > 0 ? 1 : -1;
    return a->t - b->t;
}

/* What "Install next" adds for a title: what the PS4 lacks and the queue doesn't have yet, into
 * `next` (room for n). Returns its state. */
static int title_next(const mpk_copy_t *c, int n, const mpk_title_t *t, int installed, const char *inst_ver, int *next,
                      int *n_next) {
    int i, k = 0, st = mpk_next(c, n, t, installed, inst_ver, ver_cmp, mg_addon_installed, next, n, n_next);
    for (i = 0; i < *n_next; i++)
        if (!mq_has_open(c[next[i]].src)) next[k++] = next[i];
    *n_next = k;
    return st;
}

static void collection(mpg_t *pg) {
    mb_t b, t;
    int i, nf, running, valid, found, n = 0, unread, more, nt = 0, *next = NULL;
    int64_t at;
    mpk_copy_t *c = NULL;
    mpk_title_t *titles = NULL;
    row_t *rows = NULL;
    mb_init(&b);
    mb_init(&t);
    mb_put(&b, "<p class=\"muted\">");
    mp_t(&b, pg, "minion_coll_intro_ps4",
         "The games in the folders you add here, on this PS4, a USB drive or a network share, next to what this PS4 "
         "has. Install next puts what the PS4 is missing into the queue, game first.");
    mb_put(&b, "</p>");

    pthread_mutex_lock(&g_mu);
    folders_load_locked();
    nf = g_nfolders;
    /* Old or missing results are looked for again; the old ones show meanwhile. */
    if (nf > 0 && (!g_scan.valid || mono_ms() - g_scan.at > CACHE_MS)) scan_start_locked();
    running = g_scan.running;
    valid = g_scan.valid;
    found = g_scan.found;
    at = g_scan.at;
    unread = g_scan.unread;
    more = g_scan.more;
    if (valid && g_scan.n > 0 && (c = malloc((size_t)g_scan.n * sizeof *c)) != NULL) {
        memcpy(c, g_scan.c, (size_t)g_scan.n * sizeof *c);
        n = g_scan.n;
    }
    /* The folders, under the lock (a copy of their labels below). */
    mb_put(&b, "<h2>");
    mp_t(&b, pg, "minion_coll_folders", "Your game folders");
    mb_put(&b, "</h2>");
    if (!nf) {
        mb_put(&b, "<p class=\"muted\">");
        mp_t(&b, pg, "minion_coll_no_folders", "No folder yet. Add the folders with your packages.");
        mb_put(&b, "</p>");
    }
    for (i = 0; i < nf; i++) {
        char label[MPK_SRC_CAP + 200];
        mb_t h;
        folder_label(pg, g_folders[i], label, sizeof label);
        mb_init(&h);
        href1(&h, "/collection/remove", "src", g_folders[i]);
        mb_put(&b, "<div class=\"row\"><div class=\"grow\"><div class=\"name\">");
        mb_esc(&b, label);
        mb_put(&b, "</div></div>");
        mp_link_button(&b, mb_str(&h), mp_tr(pg, "minion_queue_remove", "Remove"), "alt");
        mb_put(&b, "</div>");
        mb_free(&h);
    }
    pthread_mutex_unlock(&g_mu);
    if (nf < FOLDERS_MAX) mp_link_button(&b, "/collection/add", mp_tr(pg, "minion_coll_add", "Add a folder"), "");
    if (nf > 0) mp_post_button(&b, pg, "/collection/scan", NULL, mp_tr(pg, "minion_coll_rescan", "Look again"), "alt");

    if (running) {
        char cnt[16];
        const char *vars[] = { "count", cnt, NULL };
        snprintf(cnt, sizeof cnt, "%d", found);
        mp_tf(&t, pg, "minion_coll_scanning", "Looking at your folders: {count} packages so far. This page refreshes on its own.",
              vars);
        mp_note(&b, "", mb_str(&t));
        mb_put(&b, "<meta http-equiv=\"refresh\" content=\"4\">");
        mp_link_button(&b, "/collection", mp_tr(pg, "minion_coll_refresh", "Refresh"), "alt");
    }
    if (valid && unread > 0) {
        char cnt[16];
        const char *vars[] = { "count", cnt, NULL };
        t.len = 0;
        if (t.p) t.p[0] = 0;
        snprintf(cnt, sizeof cnt, "%d", unread);
        mp_tf(&t, pg, "minion_coll_unread", "{count} packages or folders could not be read.", vars);
        mp_note(&b, "warn", mb_str(&t));
    }
    if (valid && more && n > 0) {
        char cnt[16];
        const char *vars[] = { "count", cnt, NULL };
        t.len = 0;
        if (t.p) t.p[0] = 0;
        snprintf(cnt, sizeof cnt, "%d", n);
        mp_tf(&t, pg, "minion_install_truncated", "Only the first {count} are shown.", vars);
        mp_note(&b, "warn", mb_str(&t));
    }
    (void)at;

    if (valid) {
        titles = n ? malloc((size_t)n * sizeof *titles) : NULL;
        rows = n ? malloc((size_t)n * sizeof *rows) : NULL;
        next = n ? malloc((size_t)n * sizeof *next) : NULL;
        nt = titles && rows && next ? mpk_group(c, n, titles, n) : 0;
        for (i = 0; i < nt; i++) {
            mg_game_t g;
            int k;
            row_t *r = &rows[i];
            memset(r, 0, sizeof *r);
            r->t = i;
            r->installed = mg_find(titles[i].title_id, &g) == 1;
            if (r->installed) snprintf(r->inst_ver, sizeof r->inst_ver, "%s", g.version);
            r->st = title_next(c, n, &titles[i], r->installed, r->inst_ver, next, &r->n_next);
            for (k = 0; k < r->n_next; k++) r->next_size += c[next[k]].size;
        }
        if (nt) qsort(rows, (size_t)nt, sizeof *rows, rows_cmp);
        if (!nt && !running) {
            mb_put(&b, "<p class=\"muted\">");
            mp_t(&b, pg, "minion_coll_empty_ps4", "No games yet. Add the folders with your packages.");
            mb_put(&b, "</p>");
        }
        if (nt) {
            mb_put(&b, "<h2>");
            mp_t(&b, pg, "minion_nav_games", "Games");
            mb_put(&b, "</h2>");
        }
        for (i = 0; i < nt && i < LIST_MAX; i++) {
            const row_t *r = &rows[i];
            const mpk_title_t *ti = &titles[r->t];
            const char *en, *key = state_key(r->st, &en);
            mb_t h, facts;
            int k, icon = -1;
            mb_init(&h);
            mb_init(&facts);
            mp_t(&facts, pg, key, en);
            if (r->installed) {
                const char *vars[] = { "version", r->inst_ver, NULL };
                mb_put(&facts, " \xc2\xb7 ");
                mp_tf(&facts, pg, "minion_pkg_installed", "On the PS4: version {version}", vars);
            }
            if (ti->newest[0] && strcmp(ti->newest, r->inst_ver) != 0) {
                const char *vars[] = { "version", ti->newest, NULL };
                mb_put(&facts, " \xc2\xb7 ");
                mp_tf(&facts, pg, "minion_coll_newest", "Newest here: version {version}", vars);
            }
            /* The PS4's own icon when it has the game; else a copy's. */
            if (r->installed) {
                href1(&h, "/icon/game", "title_id", ti->title_id);
            } else {
                for (k = 0; k < n && icon < 0; k++)
                    if (c[k].has_icon && !strcmp(c[k].title_id, ti->title_id) && c[k].src[0] != 'h') icon = k;
                if (icon >= 0) href1(&h, "/icon/pkg", "src", c[icon].src);
            }
            mb_put(&b, "<div class=\"row\">");
            if (h.len) {
                mb_put(&b, "<img class=\"icon\" alt=\"\" src=\"");
                mb_esc(&b, mb_str(&h));
                mb_put(&b, "\">");
            } else {
                mb_put(&b, "<div class=\"icon\"></div>");
            }
            mb_put(&b, "<div class=\"grow\"><div class=\"name\">");
            mb_esc(&b, ti->name);
            mb_put(&b, "</div><div class=\"muted\">");
            mb_esc(&b, ti->title_id);
            mb_put(&b, " \xc2\xb7 ");
            mb_put(&b, mb_str(&facts));
            mb_put(&b, "</div></div>");
            if (r->n_next > 0) {
                char cnt[8], sz[32];
                const char *f[] = { "title_id", ti->title_id, NULL };
                snprintf(cnt, sizeof cnt, "%d", r->n_next);
                mh_size_text(r->next_size, sz);
                /* mp_post_button escapes the label itself: it gets the raw words. */
                {
                    char raw[200];
                    const char *tm = mp_tr(pg, "minion_coll_install_next", "Install next: {count} ({size})");
                    const char *a = strstr(tm, "{count}"), *z;
                    if (a && (z = strstr(a, "{size}")) != NULL)
                        snprintf(raw, sizeof raw, "%.*s%s%.*s%s%s", (int)(a - tm), tm, cnt, (int)(z - a - 7), a + 7, sz, z + 6);
                    else
                        snprintf(raw, sizeof raw, "%s", tm);
                    mp_post_button(&b, pg, "/collection/install", f, raw, "");
                }
            }
            mb_put(&b, "</div>");
            mb_free(&facts);
            mb_free(&h);
        }
        if (nt > LIST_MAX) {
            char cnt[16];
            const char *vars[] = { "count", cnt, NULL };
            t.len = 0;
            if (t.p) t.p[0] = 0;
            snprintf(cnt, sizeof cnt, "%d", LIST_MAX);
            mp_tf(&t, pg, "minion_install_truncated", "Only the first {count} are shown.", vars);
            mp_note(&b, "warn", mb_str(&t));
        }
    }
    free(next);
    free(rows);
    free(titles);
    free(c);
    mp_page(pg, NAV_COLLECTION, mp_tr(pg, "minion_nav_collection", "Collection"), &b, NULL);
    mb_free(&t);
    mb_free(&b);
}

static void coll_scan(mpg_t *pg) {
    if (!mp_check(pg)) return;
    pthread_mutex_lock(&g_mu);
    folders_load_locked();
    g_scan.valid = 0;
    g_scan.generation++;
    if (g_nfolders > 0) scan_start_locked();
    pthread_mutex_unlock(&g_mu);
    mp_redirect(pg, "/collection");
}

/* Install next: the scan's own list for that title, onto the queue in its order. */
static void coll_install(mpg_t *pg) {
    char tid[16], label[256];
    mpk_copy_t *c = NULL;
    mpk_title_t *titles = NULL;
    int n = 0, nt, i, k, *next = NULL, n_next = 0, added = 0;
    mg_game_t g;
    if (!mp_check(pg)) return;
    if (mp_form(pg, "title_id", tid, sizeof tid) != 1 || !mg_title_id_ok(tid)) {
        mp_fail(pg, NAV_COLLECTION, "not a title ID", "/collection");
        return;
    }
    pthread_mutex_lock(&g_mu);
    if (g_scan.valid && g_scan.n > 0 && (c = malloc((size_t)g_scan.n * sizeof *c)) != NULL) {
        memcpy(c, g_scan.c, (size_t)g_scan.n * sizeof *c);
        n = g_scan.n;
    }
    pthread_mutex_unlock(&g_mu);
    titles = n ? malloc((size_t)n * sizeof *titles) : NULL;
    next = n ? malloc((size_t)n * sizeof *next) : NULL;
    nt = titles && next ? mpk_group(c, n, titles, n) : 0;
    for (i = 0; i < nt && strcmp(titles[i].title_id, tid); i++) {
    }
    if (i >= nt) {
        free(next);
        free(titles);
        free(c);
        mp_redirect(pg, "/collection");
        return;
    }
    {
        int installed = mg_find(tid, &g) == 1;
        (void)title_next(c, n, &titles[i], installed, installed ? g.version : "", next, &n_next);
    }
    mq_hold(1);
    for (k = 0; k < n_next; k++) {
        const mpk_copy_t *p = &c[next[k]];
        char err[64];
        const char *kw = p->kind == MPK_GAME ? mp_tr(pg, "minion_pkg_kind_game", "Game")
                         : p->kind == MPK_UPDATE ? mp_tr(pg, "minion_pkg_kind_update", "Update")
                         : p->kind == MPK_ADDON  ? mp_tr(pg, "minion_pkg_kind_addon", "Add-on")
                                                 : mp_tr(pg, "minion_pkg_kind_other", "Other");
        snprintf(label, sizeof label, "%s \xc2\xb7 %s%s%s", titles[i].name, kw, p->version[0] ? " " : "", p->version);
        if (!mq_add(p->src, label, 0, err, sizeof err)) {
            if (added) break; /* a full queue: what did not fit is offered again */
            mq_hold(0);
            free(next);
            free(titles);
            free(c);
            mp_fail(pg, NAV_COLLECTION, mi_err(pg, err), "/collection");
            return;
        }
        added++;
    }
    mq_hold(0);
    {
        mb_t t;
        char cnt[8];
        const char *vars[] = { "name", titles[i].name, "count", cnt, NULL };
        snprintf(cnt, sizeof cnt, "%d", added);
        mb_init(&t);
        mp_tf(&t, pg, "minion_coll_added", "{name}: {count} added to the queue.", vars);
        mp_result(pg, NAV_COLLECTION, "ok", mb_str(&t), "/queue");
        mb_free(&t);
    }
    free(next);
    free(titles);
    free(c);
}

/* ---- adding and removing folders ---- */

static void coll_add_page(mpg_t *pg) {
    mb_t b;
    msmb_share_t *sh = calloc(MSMB_MAX_SHARES, sizeof *sh);
    int i, n;
    mb_init(&b);
    mb_put(&b, "<p class=\"muted\">");
    mp_t(&b, pg, "minion_coll_add_intro", "Open the folder with your packages, then pick it.");
    mb_put(&b, "</p><h2>");
    mp_t(&b, pg, "minion_install_on_ps4", "On this PS4 and its drives");
    mb_put(&b, "</h2>");
    for (i = 0; i < mpk_n_roots; i++) {
        mb_t h;
        if (!mi_mounted(mpk_roots[i])) continue;
        mb_init(&h);
        href1(&h, "/collection/pick", "src", mpk_roots[i]);
        mb_put(&b, "<div class=\"row\"><div class=\"grow\"><div class=\"name\">");
        mb_esc(&b, mi_root_label(pg, mpk_roots[i]));
        mb_put(&b, "</div></div>");
        mp_link_button(&b, mb_str(&h), mp_tr(pg, "minion_install_open", "Open"), "");
        mb_put(&b, "</div>");
        mb_free(&h);
    }
    mb_put(&b, "<h2>");
    mp_t(&b, pg, "minion_install_shares", "Network shares");
    mb_put(&b, "</h2>");
    n = sh ? msmb_shares(sh, MSMB_MAX_SHARES) : 0;
    if (n <= 0) {
        mb_put(&b, "<p class=\"muted\">");
        mp_t(&b, pg, "minion_install_no_shares", "No network share is saved yet.");
        mb_put(&b, "</p>");
    }
    for (i = 0; i < n; i++) {
        mb_t h;
        char src[MPK_SRC_CAP + 16];
        snprintf(src, sizeof src, "smb://%s/%s", sh[i].id, sh[i].start);
        mb_init(&h);
        href1(&h, "/collection/pick", "src", src);
        mb_put(&b, "<div class=\"row\"><div class=\"grow\"><div class=\"name\">");
        mb_esc(&b, sh[i].name[0] ? sh[i].name : sh[i].share);
        mb_put(&b, "</div></div>");
        mp_link_button(&b, mb_str(&h), mp_tr(pg, "minion_install_open", "Open"), "");
        mb_put(&b, "</div>");
        mb_free(&h);
    }
    free(sh);
    mp_link_button(&b, "/shares", mp_tr(pg, "minion_shares_manage", "Network shares: add or change"), "alt");
    mp_link_button(&b, "/collection", mp_tr(pg, "minion_back", "Back"), "alt");
    mp_page(pg, NAV_COLLECTION, mp_tr(pg, "minion_coll_add", "Add a folder"), &b, NULL);
    mb_free(&b);
}

/* A folder to pick from: its folders, "Add this folder", up. */
static void coll_pick(mpg_t *pg) {
    char src[MPK_SRC_CAP], id[9], rel[MPK_SRC_CAP], err[64] = "no_memory", label[MPK_SRC_CAP + 200];
    mi_entry_t *e = NULL;
    int n = -1, i, more = 0, shown = 0, root = 0;
    mb_t b, h;
    if (mp_query(pg, "src", src, sizeof src) != 1) src[0] = 0;
    /* "smb://<id>/" and "/data/x/" as "smb://<id>" and "/data/x". */
    while (strlen(src) > 3 && src[strlen(src) - 1] == '/' && strncmp(src + strlen(src) - 3, "://", 3)) src[strlen(src) - 1] = 0;
    if (!folder_ok(src)) {
        mb_t t;
        mb_init(&t);
        mp_t(&t, pg, "minion_install_bad_folder", "Minion can't open this folder.");
        mp_result(pg, NAV_COLLECTION, "bad", mb_str(&t), "/collection/add");
        mb_free(&t);
        return;
    }
    e = malloc(DIR_LIST * sizeof *e);
    if (!e) {
        mp_fail(pg, NAV_COLLECTION, "no memory", "/collection/add");
        return;
    }
    minion_extend_deadline(30000);
    if (src[0] == '/') {
        n = mi_list_local(src, e, DIR_LIST, &more);
        for (i = 0; i < mpk_n_roots; i++)
            if (!strcmp(src, mpk_roots[i])) root = 1;
    } else if (mpk_smb_ok(src, 1, id, rel, sizeof rel)) {
        msmb_entry_t *m = malloc(DIR_LIST * sizeof *m);
        int k = m ? msmb_list(id, rel, m, DIR_LIST, &more, err, sizeof err) : -1;
        n = k < 0 ? -1 : 0;
        for (i = 0; i < k; i++) {
            if (!m[i].is_dir || !mpk_name_ok(m[i].name)) continue;
            snprintf(e[n].name, sizeof e[n].name, "%s", m[i].name);
            e[n].is_dir = 1;
            n++;
        }
        free(m);
        root = !rel[0];
        if (k < 0) {
            free(e);
            mp_fail(pg, NAV_COLLECTION, mi_err(pg, err), "/collection/add");
            return;
        }
    }
    if (n < 0) {
        free(e);
        mp_fail(pg, NAV_COLLECTION, mi_err(pg, "not_found"), "/collection/add");
        return;
    }
    folder_label(pg, src, label, sizeof label);
    mb_init(&b);
    mb_init(&h);
    mb_put(&b, "<p class=\"muted\">");
    mb_esc(&b, label);
    mb_put(&b, "</p>");
    {
        const char *f[] = { "src", src, NULL };
        mp_post_button(&b, pg, "/collection/add", f, mp_tr(pg, "minion_coll_pick", "Add this folder"), "");
    }
    if (root) {
        mb_put(&h, "/collection/add");
    } else {
        char up[MPK_SRC_CAP];
        snprintf(up, sizeof up, "%s", src);
        if (strrchr(up, '/')) *strrchr(up, '/') = 0;
        href1(&h, "/collection/pick", "src", up);
    }
    mp_link_button(&b, mb_str(&h), mp_tr(pg, "minion_install_up", "Up one folder"), "alt");
    for (i = 0; i < n && shown < LIST_MAX; i++) {
        char child[MPK_SRC_CAP + 260];
        mb_t c;
        if (!e[i].is_dir) continue;
        snprintf(child, sizeof child, "%s%s%s", src, src[strlen(src) - 1] == '/' ? "" : "/", e[i].name);
        if (strlen(child) >= MPK_SRC_CAP) continue;
        mb_init(&c);
        href1(&c, "/collection/pick", "src", child);
        mb_put(&b, "<div class=\"row\"><div class=\"grow\"><div class=\"name\">");
        mb_esc(&b, e[i].name);
        mb_put(&b, "/</div></div>");
        mp_link_button(&b, mb_str(&c), mp_tr(pg, "minion_install_open", "Open"), "");
        mb_put(&b, "</div>");
        mb_free(&c);
        shown++;
    }
    (void)more;
    free(e);
    mp_page(pg, NAV_COLLECTION, mp_tr(pg, "minion_coll_add", "Add a folder"), &b, NULL);
    mb_free(&h);
    mb_free(&b);
}

static void coll_add(mpg_t *pg) {
    char src[MPK_SRC_CAP];
    int i, have = 0, rc = 0;
    if (!mp_check(pg)) return;
    if (mp_form(pg, "src", src, sizeof src) != 1 || !folder_ok(src)) {
        mp_fail(pg, NAV_COLLECTION, mp_tr(pg, "minion_install_bad_folder", "Minion can't open this folder."),
                "/collection");
        return;
    }
    pthread_mutex_lock(&g_mu);
    folders_load_locked();
    for (i = 0; i < g_nfolders; i++)
        if (!strcmp(g_folders[i], src)) have = 1;
    if (!have && g_nfolders < FOLDERS_MAX) {
        snprintf(g_folders[g_nfolders++], MPK_SRC_CAP, "%s", src);
        rc = folders_save_locked();
        if (rc != 0) g_nfolders--;
        scan_drop_locked();
    }
    pthread_mutex_unlock(&g_mu);
    if (rc != 0) {
        mp_fail(pg, NAV_COLLECTION, "the folder could not be kept", "/collection");
        return;
    }
    mp_redirect(pg, "/collection");
}

static void coll_remove_ask(mpg_t *pg) {
    char src[MPK_SRC_CAP], label[MPK_SRC_CAP + 200];
    int i, have = 0;
    mb_t b, t;
    if (mp_query(pg, "src", src, sizeof src) != 1) src[0] = 0;
    pthread_mutex_lock(&g_mu);
    folders_load_locked();
    for (i = 0; i < g_nfolders; i++)
        if (!strcmp(g_folders[i], src)) have = 1;
    pthread_mutex_unlock(&g_mu);
    if (!have) {
        mp_redirect(pg, "/collection");
        return;
    }
    folder_label(pg, src, label, sizeof label);
    mb_init(&b);
    mb_init(&t);
    {
        const char *vars[] = { "name", label, NULL };
        mp_tf(&t, pg, "minion_coll_remove_confirm", "Take {name} off your game folders? Nothing in it is deleted.", vars);
    }
    mp_note(&b, "warn", mb_str(&t));
    {
        const char *f[] = { "src", src, NULL };
        mp_post_button(&b, pg, "/collection/remove", f, mp_tr(pg, "minion_yes", "Yes, do it"), "bad");
    }
    mp_link_button(&b, "/collection", mp_tr(pg, "minion_no", "No, go back"), "alt");
    mp_page(pg, NAV_COLLECTION, label, &b, NULL);
    mb_free(&t);
    mb_free(&b);
}

static void coll_remove(mpg_t *pg) {
    char src[MPK_SRC_CAP];
    int i, k, rc = 0;
    if (!mp_check(pg)) return;
    if (mp_form(pg, "src", src, sizeof src) == 1) {
        pthread_mutex_lock(&g_mu);
        folders_load_locked();
        for (i = k = 0; i < g_nfolders; i++)
            if (strcmp(g_folders[i], src)) memmove(g_folders[k++], g_folders[i], MPK_SRC_CAP);
        if (k != g_nfolders) {
            g_nfolders = k;
            rc = folders_save_locked();
            if (rc != 0) g_nfolders = -1; /* the file still has it: read again */
            scan_drop_locked();
        }
        pthread_mutex_unlock(&g_mu);
    }
    if (rc != 0) {
        mp_fail(pg, NAV_COLLECTION, "the folder could not be taken off the list", "/collection");
        return;
    }
    mp_redirect(pg, "/collection");
}

const mroute_t minion_routes_collection[] = {
    { MR_GET, "/collection", collection },
    { MR_POST, "/collection/scan", coll_scan },
    { MR_POST, "/collection/install", coll_install },
    { MR_GET, "/collection/add", coll_add_page },
    { MR_GET, "/collection/pick", coll_pick },
    { MR_POST, "/collection/add", coll_add },
    { MR_GET, "/collection/remove", coll_remove_ask },
    { MR_POST, "/collection/remove", coll_remove },
    { 0, "", NULL },
};
