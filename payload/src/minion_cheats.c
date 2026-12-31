/* Minion on the PS4: Cheats, after the engine's Minion cheats and cheats_add
 * (engine/crates/ps4upload-engine/src/minion/pages.rs), done by the PS4 alone.
 *
 *   /cheats            the installed games (minion_games.h), each with how many cheat files it has on
 *                      the PS4, and a way to its own page
 *   /cheats/game       one game: its cheat files on the PS4, and the files the public cheat
 *                      repositories have for it (the engine's two, cheat_repos.rs), the installed
 *                      version's first, each with Add
 *   /cheats/remove     asks before one file of a game goes (GET), and deletes it from each place it
 *                      is in (POST); not while its game runs: its cheats may be on
 *   /cheats/add (POST) one file from its repository to where GoldHEN reads it:
 *                      /data/GoldHEN/cheats/<json|shn|mc4>/<file>, and /data/nexHEN/cheats/<file> too
 *                      when the PS4 has a /data/nexHEN folder (the engine's cheats.rs queue does the
 *                      same). Written to a temporary name and renamed; at most 8 MiB.
 *
 * The repositories' listings (index files, or GitHub's tree listing) are kept an hour, as the
 * engine keeps them: only the file names of PS4 games. Turning cheats on is GoldHEN's own menu in
 * the game; the engine's Minion page does not turn them on either. */
#include "minion_catalog.h"
#include "minion_games.h"
#include "minion_page.h"

#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>

#include "minion_server.h"
#include "net_fetch.h"
#include "proc_list.h"

#define GAMES_MAX 300
#define ON_PS4_MAX 2048    /* cheat file names read from the PS4's folders */
#define FOUND_MAX 60       /* repository files shown for one game */
#define INDEX_MAX (8u << 20)
#define TREE_MAX (16u << 20)
#define LISTING_MAX (4u << 20) /* the PS4 file names kept of one repository */
#define FETCH_MS 20000u

static const char *const FORMATS[3] = { "json", "shn", "mc4" };

static uint64_t now_ms(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (uint64_t)ts.tv_sec * 1000u + (uint64_t)ts.tv_nsec / 1000000u;
}

static int is_dir(const char *p) {
    struct stat st;
    return stat(p, &st) == 0 && S_ISDIR(st.st_mode);
}

static void bad_request(mpg_t *pg, const char *why, const char *back) {
    mb_t t;
    const char *vars[] = { "error", why, NULL };
    mb_init(&t);
    mp_tf(&t, pg, "minion_error", "That didn't work: {error}", vars);
    mp_result(pg, NAV_CHEATS, "bad", mb_str(&t), back);
    mb_free(&t);
}

/* A download's error token in words (net_fetch.h). */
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
    else {
        const char *vars[] = { "error", err, NULL };
        mp_tf(b, pg, "minion_error", "That didn't work: {error}", vars);
    }
}

/* ---- what the PS4 has ---- */

typedef struct {
    char name[104];
    char tid[10];
} onps4_t;

static int have_name(const onps4_t *l, int n, const char *name) {
    int i;
    for (i = 0; i < n; i++)
        if (!strcmp(l[i].name, name)) return 1;
    return 0;
}

static void read_dir(const char *dir, onps4_t *l, int *n, const char *only_tid) {
    DIR *d = opendir(dir);
    struct dirent *e;
    if (!d) return;
    while ((e = readdir(d)) != NULL && *n < ON_PS4_MAX) {
        char tid[10], ver[8], fmt[5];
        if (!mcheat_name_ok(e->d_name, tid, ver, fmt)) continue;
        if (only_tid && strcmp(tid, only_tid) != 0) continue;
        if (have_name(l, *n, e->d_name)) continue; /* in GoldHEN's and nexHEN's: shown once */
        snprintf(l[*n].name, sizeof l[*n].name, "%s", e->d_name);
        memcpy(l[*n].tid, tid, 10);
        (*n)++;
    }
    closedir(d);
}

/* The cheat files on the PS4 (GoldHEN's three folders, then nexHEN's): how many. */
static int on_ps4(onps4_t *l, const char *only_tid) {
    int n = 0, i;
    for (i = 0; i < 3; i++) {
        char dir[96];
        snprintf(dir, sizeof dir, MCHEAT_GOLDHEN_ROOT "/cheats/%s", FORMATS[i]);
        read_dir(dir, l, &n, only_tid);
    }
    read_dir(MCHEAT_NEXHEN_DIR, l, &n, only_tid);
    return n;
}

/* ---- the repositories' listings ---- */

typedef struct {
    char *names; /* "file\n" lines, PS4 titles only */
    size_t len;
    uint64_t at;
    int have;
    int reading;    /* a page downloads it now, without the lock */
    int failed;     /* the last download failed, at failed_at, with err */
    uint64_t failed_at;
    char err[48];
} listing_t;

static pthread_mutex_t g_lock = PTHREAD_MUTEX_INITIALIZER;
static listing_t g_list[MCHEAT_REPOS];

typedef struct {
    mb_t out;
} collect_t;

static void keep_name(const char *file, void *arg) {
    collect_t *c = arg;
    char tid[10], ver[16];
    if (c->out.len >= LISTING_MAX) return;
    if (!mcheat_parse_filename(file, tid, ver) || !mcheat_ps4_title(tid) || strchr(file, '\n')) return;
    mb_put(&c->out, file);
    mb_put(&c->out, "\n");
}

/* A download ends when Minion stops. */
static int stopping(void *arg) {
    (void)arg;
    return minion_server_stopping();
}

static int fetch(const char *url, size_t max, const char *headers, char **body, size_t *len, char *err, size_t ecap) {
    net_fetch_opts_t o;
    memset(&o, 0, sizeof o);
    o.headers = headers;
    o.timeout_ms = FETCH_MS;
    o.cancelled = stopping;
    minion_extend_deadline(FETCH_MS + 10000u);
    return net_fetch_mem(url, max, body, len, &o, err, ecap);
}

/* Reads one repository's listing into l, a new one of the caller's: 0, or -1 with err. */
static int read_listing(const mcheat_repo_t *r, listing_t *l, char *err, size_t ecap) {
    collect_t c;
    char *body = NULL;
    size_t len = 0;
    int read = 0, i;
    mb_init(&c.out);
    if (!r->index[0]) {
        if (fetch(r->tree_api, TREE_MAX, NULL, &body, &len, err, ecap) != 0) {
            mb_free(&c.out);
            return -1;
        }
        if (mcheat_tree_each(body, len, r->tree_prefix, keep_name, &c) < 0) {
            free(body);
            mb_free(&c.out);
            snprintf(err, ecap, "not a listing");
            return -1;
        }
        free(body);
        read = 1;
    } else {
        for (i = 0; i < 3 && r->index[i]; i++) {
            char url[256];
            const char *p, *e;
            snprintf(url, sizeof url, "%s%s", r->index_base, r->index[i]);
            if (fetch(url, INDEX_MAX, NULL, &body, &len, err, ecap) != 0) continue;
            read++;
            for (p = body, e = body + len; p < e;) {
                const char *nl = memchr(p, '\n', (size_t)(e - p));
                size_t n = nl ? (size_t)(nl - p) : (size_t)(e - p);
                char file[160];
                if (mcheat_index_line(p, n, file, sizeof file)) keep_name(file, &c);
                p += n + 1;
            }
            free(body);
            body = NULL;
        }
    }
    if (!read || c.out.bad) {
        if (c.out.bad) snprintf(err, ecap, "no_memory");
        mb_free(&c.out);
        return -1;
    }
    l->names = c.out.p; /* the caller's now */
    l->len = c.out.len;
    l->at = now_ms();
    l->have = 1;
    return 0;
}

typedef struct {
    char file[104];
    const char *repo;
    char ver[8];
    int matches;
} found_t;

/* One repository's listing, read again when it is time to (mcheat_listing_plan). g_lock is held, and
 * let go for the download: other pages answer meanwhile. NULL when there is one to look through, else why
 * there is none. */
static const char *listing_ready(int r) {
    listing_t *l = &g_list[r], got;
    int rc;
    switch (mcheat_listing_plan(l->have, l->at, l->reading, l->failed, l->failed_at, now_ms())) {
    case MCHEAT_USE: return NULL;
    case MCHEAT_BEING_READ: return "being read now: open this page again in a moment";
    case MCHEAT_FAILED: return l->err;
    default: break;
    }
    l->reading = 1;
    pthread_mutex_unlock(&g_lock);
    memset(&got, 0, sizeof got);
    snprintf(got.err, sizeof got.err, "failed");
    rc = read_listing(&mcheat_repos[r], &got, got.err, sizeof got.err);
    pthread_mutex_lock(&g_lock);
    l->reading = 0;
    l->failed = rc != 0;
    if (rc != 0) {
        l->failed_at = now_ms();
        snprintf(l->err, sizeof l->err, "%s", got.err);
        return l->have ? NULL : l->err; /* an old listing is better than none */
    }
    free(l->names);
    *l = got;
    return NULL;
}

/* The repositories' files for `tid` (the installed version `ver`): how many into f; the
 * repositories that could not be read go into failed ("goldhen (unreachable), ..."). */
static int find_files(const char *tid, const char *ver, found_t *f, int max, char *failed, size_t fcap) {
    int n = 0, r;
    failed[0] = 0;
    pthread_mutex_lock(&g_lock);
    for (r = 0; r < MCHEAT_REPOS; r++) {
        listing_t *l = &g_list[r];
        const char *p, *e;
        const char *err = listing_ready(r);
        if (err) {
            size_t k = strlen(failed);
            snprintf(failed + k, fcap - k, "%s%s (%s)", k ? ", " : "", mcheat_repos[r].id, err);
            continue;
        }
        for (p = l->names, e = l->names + l->len; p && p < e && n < max;) {
            const char *nl = memchr(p, '\n', (size_t)(e - p));
            size_t len = nl ? (size_t)(nl - p) : (size_t)(e - p);
            char name[104], t[10], v[8], fmt[5];
            int i, seen = 0;
            if (len < sizeof name && !memcmp(p, tid, 9)) {
                memcpy(name, p, len);
                name[len] = 0;
                if (mcheat_name_ok(name, t, v, fmt) && !strcmp(t, tid)) {
                    for (i = 0; i < n; i++)
                        if (!strcmp(f[i].file, name)) seen = 1; /* credited to its first repository */
                    if (!seen) {
                        snprintf(f[n].file, sizeof f[n].file, "%s", name);
                        f[n].repo = mcheat_repos[r].id;
                        memcpy(f[n].ver, v, sizeof v);
                        f[n].matches = mcheat_version_matches(v, ver);
                        n++;
                    }
                }
            }
            p += len + 1;
        }
    }
    pthread_mutex_unlock(&g_lock);
    return n;
}

/* ---- saving ---- */

static int mkdir_p(const char *path) {
    char p[160];
    size_t i, n = strlen(path);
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
    return is_dir(path) ? 0 : -1;
}

/* data into dir/name, through a temporary name: 0, or -1. */
static int save_into(const char *dir, const char *name, const char *data, size_t n) {
    char tmp[256], path[256];
    size_t off = 0;
    int fd;
    if (mkdir_p(dir) != 0) return -1;
    if ((size_t)snprintf(path, sizeof path, "%s/%s", dir, name) >= sizeof path ||
        (size_t)snprintf(tmp, sizeof tmp, "%s/.%s.part", dir, name) >= sizeof tmp)
        return -1;
    fd = open(tmp, O_WRONLY | O_CREAT | O_TRUNC, 0644);
    if (fd < 0) return -1;
    while (off < n) {
        ssize_t w = write(fd, data + off, n - off);
        if (w < 0 && errno == EINTR) continue;
        if (w <= 0) break;
        off += (size_t)w;
    }
    if (off != n || close(fd) != 0) {
        if (off != n) close(fd);
        unlink(tmp);
        return -1;
    }
    if (rename(tmp, path) != 0) {
        unlink(tmp);
        return -1;
    }
    return 0;
}

/* ---- pages ---- */

static void untested(mb_t *b, const mpg_t *pg) {
    mb_put(b, "<p class=\"muted\">");
    mp_t(b, pg, "minion_cheats_untested", "Adding cheats from these pages has not been tested on a PS4 yet.");
    mb_put(b, "</p>");
}

static void game_head(mb_t *b, const mpg_t *pg, const mg_game_t *g) {
    mb_put(b, "<div class=\"row\"><img class=\"icon\" alt=\"\" src=\"/icon/game?title_id=");
    mb_enc(b, g->title_id);
    mb_put(b, "\"><div class=\"grow\"><div class=\"name\">");
    mb_esc(b, g->name);
    mb_put(b, "</div><div class=\"muted\">");
    mb_esc(b, g->title_id);
    if (g->version[0]) {
        const char *vars[] = { "version", g->version, NULL };
        mb_put(b, " \xc2\xb7 ");
        mp_tf(b, pg, "minion_game_version", "Version {version}", vars);
    }
}

static void cheats(mpg_t *pg) {
    mb_t b, href;
    int n, i, k, m;
    mg_game_t *games = calloc(GAMES_MAX, sizeof *games);
    onps4_t *have = calloc(ON_PS4_MAX, sizeof *have);
    if (!games || !have) {
        free(games);
        free(have);
        mp_fail(pg, NAV_CHEATS, "out of memory", "/");
        return;
    }
    minion_extend_deadline(20000);
    n = mg_list(games, GAMES_MAX);
    if (n < 0) {
        free(games);
        free(have);
        mp_fail(pg, NAV_CHEATS, "the PS4's game folder can't be read", "/");
        return;
    }
    m = on_ps4(have, NULL);
    mb_init(&b);
    mb_init(&href);
    mb_put(&b, "<p class=\"muted\">");
    mp_t(&b, pg, "minion_cheats_intro_ps4",
         "Cheat files for the games on this PS4, from the public cheat repositories. GoldHEN reads them on the PS4: "
         "turn them on in its menu while the game runs.");
    mb_put(&b, "</p>");
    untested(&b, pg);
    if (n == 0) {
        mb_put(&b, "<p class=\"muted\">");
        mp_t(&b, pg, "minion_games_empty", "No games found on the PS4.");
        mb_put(&b, "</p>");
    }
    for (i = 0; i < n; i++) {
        const mg_game_t *g = &games[i];
        int count = 0;
        char num[16];
        for (k = 0; k < m; k++)
            if (!strcmp(have[k].tid, g->title_id)) count++;
        snprintf(num, sizeof num, "%d", count);
        game_head(&b, pg, g);
        mb_put(&b, " \xc2\xb7 ");
        if (count) {
            const char *vars[] = { "count", num, NULL };
            mb_put(&b, "<span class=\"state-ok\">");
            mp_tf(&b, pg, "minion_cheats_count", "Cheat files on the PS4: {count}", vars);
            mb_put(&b, "</span>");
        } else {
            mp_t(&b, pg, "minion_cheats_none_added", "None added yet.");
        }
        mb_put(&b, "</div></div>");
        href.len = 0;
        mb_put(&href, "/cheats/game?title_id=");
        mb_enc(&href, g->title_id);
        mp_link_button(&b, mb_str(&href), mp_tr(pg, "minion_cheats_find", "Add cheats"), "alt");
        mb_put(&b, "</div>");
    }
    free(games);
    free(have);
    mp_page(pg, NAV_CHEATS, mp_tr(pg, "minion_nav_cheats", "Cheats"), &b, NULL);
    mb_free(&href);
    mb_free(&b);
}

static void cheats_game(mpg_t *pg) {
    char tid[16], failed[256];
    mg_game_t g;
    mb_t b;
    int n_have, n_found, i, k;
    onps4_t *have;
    found_t *found;
    if (mp_query(pg, "title_id", tid, sizeof tid) != 1 || !mg_title_id_ok(tid)) {
        bad_request(pg, "not a title ID", "/cheats");
        return;
    }
    if (!mg_find(tid, &g)) {
        bad_request(pg, "this game is not installed", "/cheats");
        return;
    }
    have = calloc(ON_PS4_MAX, sizeof *have);
    found = calloc(FOUND_MAX, sizeof *found);
    if (!have || !found) {
        free(have);
        free(found);
        mp_fail(pg, NAV_CHEATS, "out of memory", "/cheats");
        return;
    }
    n_have = on_ps4(have, tid);
    n_found = find_files(tid, g.version, found, FOUND_MAX, failed, sizeof failed);
    mb_init(&b);
    if (failed[0]) {
        mb_t t;
        const char *vars[] = { "names", failed, NULL };
        mb_init(&t);
        mp_tf(&t, pg, "minion_cheats_failed", "Some repositories could not be read: {names}", vars);
        mp_note(&b, "warn", mb_str(&t));
        mb_free(&t);
    }
    mb_put(&b, "<div class=\"card\">");
    game_head(&b, pg, &g);
    mb_put(&b, "</div></div></div><p><b>");
    mp_t(&b, pg, "minion_cheats_added", "On the PS4");
    mb_put(&b, "</b></p>");
    if (!n_have) {
        mb_put(&b, "<p class=\"muted\">");
        mp_t(&b, pg, "minion_cheats_none_added", "None added yet.");
        mb_put(&b, "</p>");
    } else {
        mb_t href;
        mb_init(&href);
        for (i = 0; i < n_have; i++) {
            mb_put(&b, "<div class=\"row\"><div class=\"grow\" dir=\"ltr\">");
            mb_esc(&b, have[i].name);
            mb_put(&b, "</div>");
            href.len = 0;
            mb_put(&href, "/cheats/remove?file=");
            mb_enc(&href, have[i].name);
            mp_link_button(&b, mb_str(&href), mp_tr(pg, "remove", "Remove"), "alt");
            mb_put(&b, "</div>");
        }
        mb_free(&href);
    }
    mb_put(&b, "<p><b>");
    mp_t(&b, pg, "minion_cheats_available", "In your repositories");
    mb_put(&b, "</b></p>");
    if (!n_found) {
        mb_put(&b, "<p class=\"muted\">");
        mp_t(&b, pg, "minion_cheats_none_available", "None found for this game.");
        mb_put(&b, "</p>");
    }
    /* the installed version's files first */
    for (k = 1; k >= 0; k--) {
        for (i = 0; i < n_found; i++) {
            const found_t *f = &found[i];
            if (f->matches != k) continue;
            mb_put(&b, "<div class=\"row\"><div class=\"grow\"><div class=\"name\">");
            mb_esc(&b, f->file);
            mb_put(&b, "</div><div class=\"muted\">");
            mb_esc(&b, f->repo);
            mb_put(&b, " \xc2\xb7 ");
            if (f->matches) {
                mp_t(&b, pg, "minion_cheats_matches", "for the installed version");
            } else {
                const char *vars[] = { "version", f->ver, NULL };
                mp_tf(&b, pg, "minion_cheats_other_version", "for version {version}", vars);
            }
            mb_put(&b, "</div></div>");
            if (have_name(have, n_have, f->file)) {
                mb_put(&b, "<span class=\"state-ok\">");
                mp_t(&b, pg, "minion_cheats_added", "On the PS4");
                mb_put(&b, "</span>");
            } else {
                const char *fields[] = { "repo_id", f->repo, "filename", f->file, NULL };
                mp_post_button(&b, pg, "/cheats/add", fields, mp_tr(pg, "minion_cheats_add", "Add"), "");
            }
            mb_put(&b, "</div>");
        }
    }
    mb_put(&b, "</div>");
    mp_link_button(&b, "/cheats", mp_tr(pg, "minion_back", "Back"), "alt");
    free(have);
    free(found);
    mp_page(pg, NAV_CHEATS, g.name, &b, NULL);
    mb_free(&b);
}

static void cheats_add(mpg_t *pg) {
    char repo_id[16], file[104], tid[10], ver[8], fmt[5], err[48], url[320], dir[96], back[64];
    const mcheat_repo_t *r;
    char *body = NULL;
    size_t len = 0;
    int i, got = 0;
    if (!mp_check(pg)) return;
    if (mp_form(pg, "repo_id", repo_id, sizeof repo_id) != 1 || !(r = mcheat_repo(repo_id))) {
        bad_request(pg, "no such repository", "/cheats");
        return;
    }
    if (mp_form(pg, "filename", file, sizeof file) != 1 || !mcheat_name_ok(file, tid, ver, fmt) ||
        !mcheat_ps4_title(tid)) {
        bad_request(pg, "not a cheat file name GoldHEN reads", "/cheats");
        return;
    }
    snprintf(back, sizeof back, "/cheats/game?title_id=%s", tid);
    /* its own format's folder first, then the others (as the engine asks) */
    for (i = -1; i < 3 && !got; i++) {
        const char *f = i < 0 ? fmt : FORMATS[i];
        if (i >= 0 && !strcmp(FORMATS[i], fmt)) continue;
        snprintf(url, sizeof url, "%s%s/%s", r->content_base, f, file);
        if (fetch(url, MCHEAT_FILE_MAX, NULL, &body, &len, err, sizeof err) == 0) {
            if (len > 0) got = 1;
            else {
                free(body);
                body = NULL;
                snprintf(err, sizeof err, "empty");
            }
        }
    }
    if (!got) {
        mb_t t;
        mb_init(&t);
        fetch_words(&t, pg, err);
        mp_result(pg, NAV_CHEATS, "bad", mb_str(&t), back);
        mb_free(&t);
        return;
    }
    snprintf(dir, sizeof dir, MCHEAT_GOLDHEN_ROOT "/cheats/%s", fmt);
    if (save_into(dir, file, body, len) != 0) {
        free(body);
        mp_fail(pg, NAV_CHEATS, "the file could not be saved on the PS4", back);
        return;
    }
    /* nexHEN reads the same files from its own folder: a copy there too when it is set up */
    if (is_dir(MCHEAT_NEXHEN_ROOT) && save_into(MCHEAT_NEXHEN_DIR, file, body, len) != 0) {
        free(body);
        mp_fail(pg, NAV_CHEATS, "the file is in " MCHEAT_GOLDHEN_ROOT "/cheats, but its copy in " MCHEAT_NEXHEN_DIR " could not be saved",
                back);
        return;
    }
    free(body);
    {
        mb_t t;
        const char *vars[] = { "file", file, NULL };
        mb_init(&t);
        mp_tf(&t, pg, "minion_cheats_saved", "Added: {file} is on the PS4. Turn its cheats on in GoldHEN's menu while the game runs.",
              vars);
        mp_result(pg, NAV_CHEATS, "ok", mb_str(&t), back);
        mb_free(&t);
    }
}

/* The one file a page or form names (its name says whose it is), and the way back to its game: 1, or
 * 0 when a page said it is not one. */
static int remove_field(mpg_t *pg, int form, char file[104], char tid[10], char back[64]) {
    char ver[8], fmt[5];
    if ((form ? mp_form(pg, "file", file, 104) : mp_query(pg, "file", file, 104)) != 1 ||
        !mcheat_name_ok(file, tid, ver, fmt)) {
        bad_request(pg, "no such cheat file", "/cheats");
        return 0;
    }
    snprintf(back, 64, "/cheats/game?title_id=%s", tid);
    return 1;
}

static void cheats_remove_ask(mpg_t *pg) {
    char file[104], tid[10], back[64];
    const char *fields[] = { "file", file, NULL }, *vars[] = { "name", file, NULL };
    mb_t b, t;
    if (!remove_field(pg, 0, file, tid, back)) return;
    mb_init(&b);
    mb_init(&t);
    mp_tf(&t, pg, "cheats_file_remove_title", "Remove {name}?", vars);
    mb_put(&t, "<br>");
    mp_t(&t, pg, "cheats_file_remove_body",
         "This deletes the cheat file from the PS4. The cheats from your other files stay as they are.");
    mp_note(&b, "warn", mb_str(&t));
    mp_post_button(&b, pg, "/cheats/remove", fields, mp_tr(pg, "remove", "Remove"), "bad");
    mp_link_button(&b, back, mp_tr(pg, "minion_no", "No, go back"), "alt");
    mp_page(pg, NAV_CHEATS, mp_tr(pg, "minion_nav_cheats", "Cheats"), &b, NULL);
    mb_free(&t);
    mb_free(&b);
}

static void cheats_remove(mpg_t *pg) {
    char file[104], tid[10], back[64], path[256];
    int i, gone = 0;
    if (!mp_check(pg) || !remove_field(pg, 1, file, tid, back)) return;
    /* The helper does not know which cheats are on: the app keeps that, and GoldHEN's menu its own.
     * When the PS4 does not say what runs, it may be this game. */
    if (proc_title_running(tid) != 0) {
        mb_t t;
        mb_init(&t);
        mp_t(&t, pg, "minion_cheats_close_game", "Close the game first: its cheat files can't be removed while it runs.");
        mp_result(pg, NAV_CHEATS, "warn", mb_str(&t), back);
        mb_free(&t);
        return;
    }
    /* In whichever folder it lies (GoldHEN's three, nexHEN's): the list shows it once. */
    for (i = 0; i < 4; i++) {
        if (i < 3) snprintf(path, sizeof path, MCHEAT_GOLDHEN_ROOT "/cheats/%s/%s", FORMATS[i], file);
        else snprintf(path, sizeof path, MCHEAT_NEXHEN_DIR "/%s", file);
        if (unlink(path) == 0) gone++;
        else if (errno != ENOENT && errno != ENOTDIR) {
            mp_fail(pg, NAV_CHEATS, "the file could not be deleted", back);
            return;
        }
    }
    if (!gone) {
        bad_request(pg, "no such cheat file", back);
        return;
    }
    mp_redirect(pg, back);
}

const mroute_t minion_routes_cheats[] = {
    { MR_GET, "/cheats", cheats },
    { MR_GET, "/cheats/game", cheats_game },
    { MR_POST, "/cheats/add", cheats_add },
    { MR_GET, "/cheats/remove", cheats_remove_ask },
    { MR_POST, "/cheats/remove", cheats_remove },
    { 0, "", NULL },
};
