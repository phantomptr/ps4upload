/* Host test for the cleanup in minion_power.c: the engine's leftover rules on a folder laid out as
 * a PS4's data folder (MC_ROOT, a folder of the build), and the checked delete. */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/time.h>
#include <time.h>
#include <unistd.h>

#include "dir_next.h"
#include "minion_power.h"
#include "path_hold.h"
#include "path_policy.h"

static int fails;
int dir_next_test_after = -1;
#define CHECK(c)                                                                                                       \
    do {                                                                                                               \
        if (!(c)) {                                                                                                    \
            fprintf(stderr, "FAIL %s:%d: %s\n", __FILE__, __LINE__, #c);                                               \
            fails++;                                                                                                   \
        }                                                                                                              \
    } while (0)

static void mkdirs(const char *path) {
    char p[1024];
    size_t i;
    snprintf(p, sizeof p, "%s", path);
    for (i = 1; p[i]; i++) {
        if (p[i] != '/') continue;
        p[i] = 0;
        (void)mkdir(p, 0777);
        p[i] = '/';
    }
    (void)mkdir(p, 0777);
}

/* An old file (or folder) of n bytes under the root. */
static void old(const char *rel, size_t n, int folder) {
    char p[1024];
    struct timeval tv[2];
    snprintf(p, sizeof p, MC_ROOT "/%s", rel);
    if (folder) {
        mkdirs(p);
    } else {
        FILE *f;
        char *z = calloc(1, n + 1), dir[1024], *slash;
        snprintf(dir, sizeof dir, "%s", p);
        if ((slash = strrchr(dir, '/')) != NULL) {
            *slash = 0;
            mkdirs(dir);
        }
        if (!(f = fopen(p, "wb"))) {
            perror(p);
            exit(2);
        }
        fwrite(z, 1, n, f);
        fclose(f);
        free(z);
    }
    tv[0].tv_sec = tv[1].tv_sec = time(NULL) - 3600;
    tv[0].tv_usec = tv[1].tv_usec = 0;
    (void)utimes(p, tv);
}

static int find(const mc_item_t *it, int n, const char *rel, int kind, uint64_t size) {
    char p[1024];
    int i;
    snprintf(p, sizeof p, MC_ROOT "/%s", rel);
    for (i = 0; i < n; i++)
        if (!strcmp(it[i].path, p)) return it[i].kind == kind && it[i].size == size;
    return 0;
}

static int listed(const mc_item_t *it, int n, const char *rel) {
    char p[1024];
    int i;
    snprintf(p, sizeof p, MC_ROOT "/%s", rel);
    for (i = 0; i < n; i++)
        if (!strcmp(it[i].path, p)) return 1;
    return 0;
}

static int exists(const char *rel) {
    char p[1024];
    struct stat st;
    snprintf(p, sizeof p, MC_ROOT "/%s", rel);
    return lstat(p, &st) == 0;
}

/* The file an install of the app's reads (pkg_serve.c, on the PS4). */
static const char *g_installing = "";
int pkg_serve_reads(const char *path) { return !strcmp(path, g_installing); }

int main(void) {
    static mc_item_t it[64];
    mc_stats_t st;
    char p[1024];
    int n, i;
    snprintf(p, sizeof p, "rm -rf '%s'", MC_ROOT);
    if (system(p) != 0) return 2;
    mkdirs(MC_ROOT);
    path_policy_test_root(MC_ROOT);

    CHECK(mc_ends_ci("A.PKG", ".pkg") && mc_ends_ci("x.Ava-Part", ".ava-part") && !mc_ends_ci("pkg", ".pkg"));
    CHECK(mc_keep_empty(MC_ROOT "/pkg") && mc_keep_empty(MC_ROOT "/GoldHEN/plugins") && !mc_keep_empty(MC_ROOT "/pkgs"));
    CHECK(!mc_may_delete(MC_ROOT));
    CHECK(!mc_may_delete(MC_ROOT "/ps4upload/x.pkg"));
    CHECK(!mc_may_delete(MC_ROOT "/../x.pkg"));
    CHECK(!mc_may_delete("/etc/hosts"));
    CHECK(!mc_may_delete("/user/home/1a2b3c4d/savedata/CUSA00001/sdimg_A"));
    CHECK(!mc_may_delete("/data/ps4upload/ava/key"));
    CHECK(mc_may_delete(MC_ROOT "/x.pkg"));

    old("game.pkg", 300, 0);
    old("small.pkg", 10, 0);
    old("pkg", 0, 1);              /* kept even empty */
    old("GoldHEN/plugins", 0, 1);  /* kept even empty */
    old("empty1", 0, 1);
    old("a/b", 0, 1);              /* b is empty, a is not */
    old("up.ava-part", 40, 0);
    old("upd.ava-part/in/x.pkg", 0, 1);
    old("upd.ava-part/f1", 5, 0);
    old("upd.ava-part/in/f2", 7, 0);
    old("upd.ava-part/in", 0, 1); /* the folders' own times, after what went in */
    old("upd.ava-part", 0, 1);
    old("ps4upload/minion/left.pkg", 9, 0); /* the helper's own folder: never */
    {
        /* written to just now: an upload may still run */
        snprintf(p, sizeof p, MC_ROOT "/new.ava-part");
        FILE *f = fopen(p, "wb");
        if (f) fclose(f);
        /* an unfinished folder whose own time is old but a file inside was written just now */
        snprintf(p, sizeof p, MC_ROOT "/busy.ava-part");
        mkdirs(p);
        snprintf(p, sizeof p, MC_ROOT "/busy.ava-part/f");
        f = fopen(p, "wb");
        if (f) fclose(f);
        old("busy.ava-part", 0, 1);
        /* a link is never a leftover */
        snprintf(p, sizeof p, MC_ROOT "/link.pkg");
        CHECK(symlink("/etc/hosts", p) == 0);
    }
    n = mc_scan(it, 64, &st);
    CHECK(n == 6);
    CHECK(find(it, n, "game.pkg", MC_PACKAGE, 300) && find(it, n, "small.pkg", MC_PACKAGE, 10));
    CHECK(find(it, n, "up.ava-part", MC_PARTIAL, 40));
    CHECK(find(it, n, "upd.ava-part", MC_PARTIAL, 12));
    CHECK(find(it, n, "empty1", MC_EMPTY, 0) && find(it, n, "a/b", MC_EMPTY, 0));
    CHECK(!listed(it, n, "upd.ava-part/in/x.pkg") && !listed(it, n, "upd.ava-part/in"));
    CHECK(!listed(it, n, "pkg") && !listed(it, n, "GoldHEN/plugins") && !listed(it, n, "a"));
    CHECK(!listed(it, n, "busy.ava-part"));
    CHECK(!listed(it, n, "new.ava-part") &&!listed(it, n, "link.pkg") && !listed(it, n, "ps4upload/minion/left.pkg"));
    /* the engine's order: packages largest first, then unfinished uploads, then empty folders by name */
    if (n == 6) {
        CHECK(strstr(it[0].path, "/game.pkg") && strstr(it[1].path, "/small.pkg"));
        CHECK(strstr(it[2].path, "/up.ava-part") && strstr(it[3].path, "/upd.ava-part"));
        CHECK(strstr(it[4].path, "/a/b") && strstr(it[5].path, "/empty1"));
    }
    CHECK(!st.stopped_early && st.dirs > 0);
    /* folders that can't be read: none of them counts as empty, and no unfinished upload as left
     * behind (something may have been written to it just now) */
    dir_next_test_after = 0;
    CHECK(mc_scan(it, 64, &st) == 0);
    {
        int k, j, m;
        for (k = 1; k < 60; k++) {
            dir_next_test_after = k;
            m = mc_scan(it, 64, &st);
            for (j = 0; j < m; j++) CHECK(it[j].kind != MC_EMPTY || strstr(it[j].path, "/empty1") || strstr(it[j].path, "/a/b"));
            CHECK(!listed(it, m, "busy.ava-part"));
        }
    }
    dir_next_test_after = -1;
    n = mc_scan(it, 64, &st);
    CHECK(n == 6);
    CHECK(mc_scan(it, 2, &st) == 2 && st.stopped_early); /* never past max */

    /* a package the app is installing: not offered, and not deleted when it began after the look */
    g_installing = MC_ROOT "/game.pkg";
    n = mc_scan(it, 64, &st);
    CHECK(n == 5 && !listed(it, n, "game.pkg"));
    {
        mc_item_t one;
        uint64_t freed;
        char why[200];
        memset(&one, 0, sizeof one);
        snprintf(one.path, sizeof one.path, MC_ROOT "/game.pkg");
        one.kind = MC_PACKAGE;
        CHECK(mc_delete(&one, &freed, why, sizeof why) == -1 && !strcmp(why, "busy") && exists("game.pkg"));
    }
    g_installing = "";
    {
        /* one a job here reads (an unzip, a copy) */
        int id = path_hold(MC_ROOT "/game.pkg", HOLD_USE);
        mc_item_t one;
        uint64_t freed;
        char why[200];
        memset(&one, 0, sizeof one);
        snprintf(one.path, sizeof one.path, MC_ROOT "/game.pkg");
        one.kind = MC_PACKAGE;
        CHECK(mc_delete(&one, &freed, why, sizeof why) == -1 && !strcmp(why, "busy") && exists("game.pkg"));
        path_let_go(id);
    }

    /* deletes, each checked again */
    n = mc_scan(it, 64, &st);
    old("empty1/now-full", 1, 0); /* filled since the look */
    for (i = 0; i < n; i++) {
        uint64_t freed = 0;
        char why[200];
        int r = mc_delete(&it[i], &freed, why, sizeof why);
        if (strstr(it[i].path, "/empty1")) {
            CHECK(r == -1 && !strcmp(why, "changed"));
        } else {
            CHECK(r == 0);
            CHECK(freed == it[i].size);
        }
    }
    CHECK(!exists("game.pkg") && !exists("up.ava-part") && !exists("upd.ava-part") && !exists("a/b"));
    CHECK(exists("a") && exists("empty1/now-full") && exists("pkg") && exists("ps4upload/minion/left.pkg"));
    CHECK(exists("link.pkg") && exists("new.ava-part"));
    {
        mc_item_t bad;
        uint64_t freed;
        char why[200];
        memset(&bad, 0, sizeof bad);
        snprintf(bad.path, sizeof bad.path, "/etc/hosts");
        bad.kind = MC_PACKAGE;
        CHECK(mc_delete(&bad, &freed, why, sizeof why) == -1 && !strcmp(why, "not_allowed"));
        snprintf(bad.path, sizeof bad.path, MC_ROOT "/ps4upload/minion/left.pkg");
        CHECK(mc_delete(&bad, &freed, why, sizeof why) == -1 && !strcmp(why, "not_allowed"));
        /* a kind that no longer matches what is there */
        snprintf(bad.path, sizeof bad.path, MC_ROOT "/empty1");
        bad.kind = MC_PACKAGE;
        CHECK(mc_delete(&bad, &freed, why, sizeof why) == -1 && !strcmp(why, "changed"));
        /* a recent unfinished upload is not deleted */
        snprintf(bad.path, sizeof bad.path, MC_ROOT "/new.ava-part");
        bad.kind = MC_PARTIAL;
        CHECK(mc_delete(&bad, &freed, why, sizeof why) == -1 && !strcmp(why, "busy"));
        /* already gone: fine */
        snprintf(bad.path, sizeof bad.path, MC_ROOT "/game.pkg");
        bad.kind = MC_PACKAGE;
        CHECK(mc_delete(&bad, &freed, why, sizeof why) == 0 && freed == 0);
    }
    snprintf(p, sizeof p, "rm -rf '%s'", MC_ROOT);
    if (system(p) != 0) fails++;
    if (fails) {
        fprintf(stderr, "minion_cleanup_selftest: %d failed\n", fails);
        return 1;
    }
    printf("minion_cleanup_selftest: ok\n");
    return 0;
}
