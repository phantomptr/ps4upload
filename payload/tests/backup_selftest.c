/* Host self-test for backup.c: snapshots made, kept apart, pruned, restored and deleted, and what
 * a snapshot or a hand-edited manifest may not reach. */
#include "backup.h"
#include "path_hold.h"
#include "path_policy.h"

#include <limits.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

static int failures;
#define CHECK(c)                                                         \
    do {                                                                 \
        if (!(c)) {                                                      \
            fprintf(stderr, "FAIL %s:%d: %s\n", __FILE__, __LINE__, #c); \
            failures++;                                                  \
        }                                                                \
    } while (0)

static char root[PATH_MAX];
static char P[PATH_MAX + 64];
static char *at(const char *name) {
    snprintf(P, sizeof P, "%s/%s", root, name);
    return P;
}
static void put(const char *p, const char *s) {
    FILE *f = fopen(p, "wb");
    if (!f) {
        perror(p);
        exit(2);
    }
    fputs(s, f);
    fclose(f);
}
static int holds(const char *p, const char *s) {
    char buf[64] = {0};
    FILE *f = fopen(p, "rb");
    size_t n;
    if (!f) return 0;
    n = fread(buf, 1, sizeof buf - 1, f);
    fclose(f);
    return n == strlen(s) && memcmp(buf, s, n) == 0;
}
static int yes(void *ctx) {
    (void)ctx;
    return 1;
}

/* How many snapshots `tag` has, and how many of them are marked partial. */
static int count(const char *tag, int *partial) {
    char list[4096], mark[PATH_MAX + 128];
    const char *p = list;
    int n = 0;
    *partial = 0;
    if (backup_list(tag, list, sizeof list) <= 0) return -1;
    while ((p = strstr(p, "\"timestamp\":"))) {
        p += 12;
        n++;
        snprintf(mark, sizeof mark, "%s/backups/%s/%lld/.partial", root, tag, atoll(p));
        *partial += access(mark, F_OK) == 0;
    }
    return n;
}

/* While a snapshot or a restore copies: whether `g_ask` can be taken away. */
static const char *g_ask;
static int g_taken;
static void ask_taken(void *ctx, uint64_t files, uint64_t bytes) {
    int id = path_hold(g_ask, HOLD_TAKE);
    (void)ctx;
    (void)files;
    (void)bytes;
    CHECK(id == 0);
    path_let_go(id);
    g_taken++;
}

int main(void) {
    char tmpl[PATH_MAX], list[4096], small[64], cmd[PATH_MAX + 32], bk[PATH_MAX + 64];
    const char *tmp = getenv("TMPDIR");
    backup_result_t r, r2;
    backup_hooks_t stop = { yes, NULL, NULL };
    struct stat st;
    int i;
    snprintf(tmpl, sizeof tmpl, "%s/backup_selftest.XXXXXX", tmp && *tmp ? tmp : "/tmp");
    if (!mkdtemp(tmpl) || !realpath(tmpl, root)) return 2;
    path_policy_test_root(root);
    snprintf(bk, sizeof bk, "%s/backups", root);
    backup_test_root(bk);
    mkdir(at("src"), 0777);
    mkdir(at("src/a"), 0777);
    mkdir(at("src/a_b"), 0777);
    put(at("src/a/b_c"), "one");
    put(at("src/a_b/c"), "two");
    CHECK(symlink("/etc/passwd", at("src/link")) == 0);

    CHECK(backup_validate_tag("ok-1_x") == 0);
    CHECK(backup_validate_tag("../x") != 0);
    CHECK(backup_validate_tag("") != 0);
    CHECK(backup_validate_tag("123456789012345678901234567890123") != 0);

    /* Both files that flatten to one name are kept; the link is not followed. */
    CHECK(backup_snapshot("t", at("src"), NULL, &r) == BACKUP_OK);
    CHECK(r.files == 2 && r.bytes == 6 && r.failed == 0);
    /* A second one within the second is a folder of its own. */
    CHECK(backup_snapshot("t", at("src"), NULL, &r2) == BACKUP_OK);
    CHECK(r2.timestamp != r.timestamp);

    /* Restore puts both back at their own paths, folders made again. */
    put(at("src/a/b_c"), "changed");
    unlink(at("src/a_b/c"));
    rmdir(at("src/a_b"));
    CHECK(backup_restore("t", r.timestamp, NULL, &r2) == BACKUP_OK);
    CHECK(r2.files == 2 && r2.skipped == 0 && r2.failed == 0);
    CHECK(holds(at("src/a/b_c"), "one"));
    CHECK(holds(at("src/a_b/c"), "two"));
    CHECK(access(at("src/a/b_c.ps4upload.bak"), F_OK) != 0);

    /* A stopped restore leaves the file there as it was. */
    put(at("src/a/b_c"), "mine");
    CHECK(backup_restore("t", r.timestamp, &stop, &r2) == BACKUP_CANCELLED);
    CHECK(holds(at("src/a/b_c"), "mine"));
    /* A stopped snapshot leaves nothing, not even its tag. */
    CHECK(backup_snapshot("stopped", at("src"), &stop, &r2) == BACKUP_CANCELLED);
    CHECK(access(at("backups/stopped"), F_OK) != 0);

    /* A manifest that points out of the snapshot or the writable places is not followed. */
    {
        char mp[PATH_MAX + 128];
        FILE *f;
        snprintf(mp, sizeof mp, "%s/backups/t/%lld/.manifest", root, (long long)r.timestamp);
        f = fopen(mp, "w");
        if (!f) return 2;
        fprintf(f, "../../../src/a/b_c\t%s/out\nx\t/system/x\nno tab\nx\t%s/src/../../y\n", root, root);
        fclose(f);
        CHECK(backup_restore("t", r.timestamp, NULL, &r2) == BACKUP_OK);
        CHECK(r2.files == 0 && r2.skipped == 4);
        CHECK(access(at("out"), F_OK) != 0);
    }

    /* Never the snapshots themselves, the key folders, or outside the writable places. */
    CHECK(backup_snapshot("t", at("backups"), NULL, &r2) == BACKUP_REFUSED);
    CHECK(backup_snapshot("t", at("backups/t"), NULL, &r2) == BACKUP_REFUSED);
    CHECK(backup_snapshot("t", "/data/ps4upload/ava", NULL, &r2) == BACKUP_REFUSED);
    CHECK(backup_snapshot("t", "/data/ps4upload", NULL, &r2) == BACKUP_REFUSED);
    CHECK(backup_snapshot("t", "/etc", NULL, &r2) == BACKUP_REFUSED);
    CHECK(backup_snapshot("new", at("gone"), NULL, &r2) == BACKUP_FAILED);
    /* Of what is being deleted, and over it: neither. And nobody takes it away meanwhile. */
    {
        int id = path_hold(at("src"), HOLD_TAKE);
        CHECK(id > 0 && backup_snapshot("held", at("src"), NULL, &r2) == BACKUP_BUSY && access(at("backups/held"), F_OK) != 0);
        path_let_go(id);
        g_ask = at("src");
        g_taken = 0;
        {
            backup_hooks_t ask = { NULL, ask_taken, NULL };
            CHECK(backup_snapshot("held", at("src"), &ask, &r2) == BACKUP_OK && g_taken > 0);
            g_taken = 0;
            CHECK(backup_restore("held", r2.timestamp, &ask, &r2) == BACKUP_OK && g_taken > 0);
        }
        id = path_hold(at("src"), HOLD_TAKE);
        CHECK(id > 0 && backup_restore("held", r2.timestamp, NULL, &r2) == BACKUP_BUSY);
        path_let_go(id);
        CHECK(backup_delete("held", r2.timestamp) == 0);
    }
    /* An empty folder is no snapshot. */
    mkdir(at("empty"), 0777);
    CHECK(backup_snapshot("empty", at("empty"), NULL, &r2) == BACKUP_FAILED);
    CHECK(access(at("backups/empty"), F_OK) != 0);

    /* The newest five of a tag stay; the one just made is one of them. */
    for (i = 0; i < 6; i++) CHECK(backup_snapshot("keep", at("src"), NULL, &r2) == BACKUP_OK);
    CHECK(backup_list("keep", list, sizeof list) > 0);
    {
        int n = 0;
        char last[48];
        const char *p = list;
        while ((p = strstr(p, "\"tag\":\"keep\""))) n++, p++;
        CHECK(n == 5);
        snprintf(last, sizeof last, "\"timestamp\":%lld,", (long long)r2.timestamp);
        CHECK(strstr(list, last) != NULL);
        CHECK(strstr(list, "\"files\":2,\"bytes\":7}") != NULL);
    }
    /* A snapshot with a file that could not be kept is partial: it never pushes out a whole one,
     * and only one is kept beside the five. */
    {
        backup_result_t whole;
        int part;
        CHECK(count("keep", &part) == 5 && part == 0);
        put(at("src/bad\nname"), "x");
        CHECK(backup_snapshot("keep", at("src"), NULL, &r2) == BACKUP_OK && r2.failed == 1 && r2.files == 2);
        CHECK(count("keep", &part) == 6 && part == 1);
        CHECK(backup_snapshot("keep", at("src"), NULL, &r2) == BACKUP_OK);
        CHECK(count("keep", &part) == 6 && part == 1);
        /* what it has goes back like any other's */
        put(at("src/a/b_c"), "changed");
        CHECK(backup_restore("keep", r2.timestamp, NULL, &whole) == BACKUP_OK && whole.files == 2 && whole.skipped == 0);
        CHECK(holds(at("src/a/b_c"), "mine"));
        /* a whole one pushes the partial out first, then the oldest */
        unlink(at("src/bad\nname"));
        CHECK(backup_snapshot("keep", at("src"), NULL, &r2) == BACKUP_OK && r2.failed == 0);
        CHECK(count("keep", &part) == 5 && part == 0);
        /* a delete takes the mark with it */
        put(at("src/bad\nname"), "x");
        CHECK(backup_snapshot("part", at("src"), NULL, &whole) == BACKUP_OK && count("part", &part) == 1 && part == 1);
        /* the list says which ones are, and only of those */
        CHECK(backup_list("part", list, sizeof list) > 0 && strstr(list, ",\"partial\":true}") != NULL);
        CHECK(backup_list("keep", list, sizeof list) > 0 && strstr(list, "partial") == NULL);
        CHECK(backup_delete("part", whole.timestamp) == 0 && access(at("backups/part"), F_OK) != 0);
        unlink(at("src/bad\nname"));
        /* folders deeper than a snapshot goes are left out: it is not a complete one */
        {
            char deep[256];
            int k, n = snprintf(deep, sizeof deep, "%s", at("deep"));
            mkdir(deep, 0777);
            put(at("deep/f"), "1");
            for (k = 0; k <= BACKUP_MAX_DEPTH; k++) {
                n += snprintf(deep + n, sizeof deep - (size_t)n, "/d");
                mkdir(deep, 0777);
            }
            CHECK(backup_snapshot("deep", at("deep"), NULL, &whole) == BACKUP_OK && whole.files == 1 && whole.failed == 1);
            CHECK(count("deep", &part) == 1 && part == 1);
        }
        /* a folder whose list breaks off is a failure, not its end */
        mkdir(at("two"), 0777);
        put(at("two/f"), "1");
        backup_test_fail_reads(1);
        CHECK(backup_snapshot("cut", at("two"), NULL, &whole) == BACKUP_FAILED && whole.failed == 1);
        backup_test_fail_reads(0);
        CHECK(access(at("backups/cut"), F_OK) != 0);
    }
    /* A full list says so and stays inside the buffer. */
    i = backup_list(NULL, small, sizeof small);
    CHECK(i > 0 && i < (int)sizeof small && strstr(small, "\"truncated\":true}") != NULL);

    CHECK(backup_delete("keep", r2.timestamp) == 0);
    CHECK(backup_delete("keep", r2.timestamp) != 0);
    CHECK(backup_delete("../src", 1) != 0);
    CHECK(stat(at("src"), &st) == 0);

    snprintf(cmd, sizeof cmd, "rm -rf '%s'", root);
    if (system(cmd) != 0) failures++;
    if (failures) return 1;
    puts("backup selftest: ok");
    return 0;
}
