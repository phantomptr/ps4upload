/* Host self-test for fs_commit.c: fs.write's final rename never replaces a folder, and with
 * create_only never replaces anything that exists, links included. */
#include "fs_commit.h"

#include <errno.h>
#include <fcntl.h>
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

static char dir[128];

static void at(char *buf, size_t cap, const char *name) { snprintf(buf, cap, "%s/%s", dir, name); }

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

static int gone(const char *p) {
    struct stat st;
    return lstat(p, &st) != 0 && errno == ENOENT;
}

int main(void) {
    char tmp[256], path[256], other[256], sub[256], lnk[256];
    struct stat st;
    const char *base = getenv("TMPDIR"); /* /tmp can be a small RAM disk */
    snprintf(dir, sizeof dir, "%s/fs_commit_selftest.XXXXXX", base && *base && strlen(base) < 90 ? base : "/tmp");
    if (!mkdtemp(dir)) {
        perror("mkdtemp");
        return 2;
    }
    at(tmp, sizeof tmp, "f.tmp");
    at(path, sizeof path, "f");
    at(other, sizeof other, "other");
    at(sub, sizeof sub, "sub");
    at(lnk, sizeof lnk, "lnk");

    /* Fresh name, create_only: the temp becomes the file. */
    put(tmp, "new");
    CHECK(fs_commit_tmp(tmp, path, 1) == 0);
    CHECK(holds(path, "new"));
    CHECK(gone(tmp));

    /* Existing file, create_only: refused, the file kept, the temp removed. */
    put(tmp, "second");
    errno = 0;
    CHECK(fs_commit_tmp(tmp, path, 1) == -1 && errno == EEXIST);
    CHECK(holds(path, "new"));
    CHECK(gone(tmp));

    /* Existing file, overwrite: replaced. */
    put(tmp, "third");
    CHECK(fs_commit_tmp(tmp, path, 0) == 0);
    CHECK(holds(path, "third"));
    CHECK(gone(tmp));

    /* A link at path, create_only: refused; the link and what it points at are kept. */
    put(other, "target");
    CHECK(symlink(other, lnk) == 0);
    put(tmp, "evil");
    errno = 0;
    CHECK(fs_commit_tmp(tmp, lnk, 1) == -1 && errno == EEXIST);
    CHECK(lstat(lnk, &st) == 0 && S_ISLNK(st.st_mode));
    CHECK(holds(other, "target"));
    CHECK(gone(tmp));

    /* A folder at path: never replaced, with or without create_only. */
    CHECK(mkdir(sub, 0755) == 0);
    put(tmp, "x");
    errno = 0;
    CHECK(fs_commit_tmp(tmp, sub, 0) == -1 && errno == EISDIR);
    CHECK(lstat(sub, &st) == 0 && S_ISDIR(st.st_mode));
    CHECK(gone(tmp));
    put(tmp, "x");
    errno = 0;
    CHECK(fs_commit_tmp(tmp, sub, 1) == -1 && errno == EEXIST);
    CHECK(lstat(sub, &st) == 0 && S_ISDIR(st.st_mode));
    CHECK(gone(tmp));

    unlink(path);
    unlink(other);
    unlink(lnk);
    rmdir(sub);
    rmdir(dir);
    if (failures) {
        fprintf(stderr, "%d failure(s)\n", failures);
        return 1;
    }
    puts("fs_commit selftest: ok");
    return 0;
}
