/* Host self-test for backup.c: snapshots made, kept apart, pruned, restored and deleted, and what
 * a snapshot or a hand-edited manifest may not reach. */
#include "backup.h"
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
