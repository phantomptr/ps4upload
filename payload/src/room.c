/* See room.h. */
#include "room.h"

#include <dirent.h>
#include <limits.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/statvfs.h>
#include <time.h>

#include "dir_next.h"

#define ROOM_RESERVE_CAP (1024ull * 1024ull * 1024ull)
#define ROOM_DEPTH 96

uint64_t room_reserve(uint64_t total) { return total / 64u < ROOM_RESERVE_CAP ? total / 64u : ROOM_RESERVE_CAP; }

int room_fits(uint64_t need, uint64_t total, uint64_t avail) {
    const uint64_t reserve = room_reserve(total);
    if (need <= ROOM_SMALL) return need <= avail;
    return reserve <= avail && need <= avail - reserve;
}

int room_on(const char *path, uint64_t *total, uint64_t *avail) {
    struct statvfs v;
    uint64_t bs;
    size_t n = strlen(path);
    char *p = malloc(n + 1), *slash;
    int rc = -1;
    if (!p) return -1;
    memcpy(p, path, n + 1);
    while (p[0] == '/' && (rc = statvfs(p, &v)) != 0 && p[1]) {
        slash = strrchr(p, '/');
        slash[slash == p] = 0;
    }
    free(p);
    if (rc != 0) return -1;
    bs = (uint64_t)(v.f_frsize ? v.f_frsize : v.f_bsize);
    *total = (uint64_t)v.f_blocks * bs;
    /* (below zero on a drive filled into its reserve) */
    *avail = (int64_t)v.f_bavail > 0 ? (uint64_t)v.f_bavail * bs : 0;
    return 0;
}

typedef struct {
    char path[PATH_MAX];
    uint64_t bytes, until;
    int late, own;
    dev_t dev;
} sum_t;

static uint64_t now_ms(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (uint64_t)ts.tv_sec * 1000u + (uint64_t)ts.tv_nsec / 1000000u;
}

static void sum(sum_t *s, size_t n, int depth) {
    struct dirent *e;
    DIR *d;
    int err;
    if (depth > ROOM_DEPTH || !(d = opendir(s->path))) return;
    while (!s->late && (e = dir_next(d, &err)) != NULL) {
        struct stat st;
        int k, link;
        if (!strcmp(e->d_name, ".") || !strcmp(e->d_name, "..")) continue;
        k = snprintf(s->path + n, sizeof s->path - n, "/%s", e->d_name);
        if (k > 0 && (size_t)k < sizeof s->path - n && lstat(s->path, &st) == 0) {
            link = S_ISLNK(st.st_mode);
            if (s->own && (link || st.st_dev != s->dev)) {
                s->path[n] = 0;
                continue;
            }
            if (S_ISDIR(st.st_mode)) sum(s, n + (size_t)k, depth + 1);
            else if ((!link || stat(s->path, &st) == 0) && S_ISREG(st.st_mode)) s->bytes += (uint64_t)st.st_size;
        }
        s->path[n] = 0;
        if (now_ms() > s->until) s->late = 1;
    }
    closedir(d);
}

int room_of(const char *path, unsigned ms, int own, uint64_t *bytes) {
    struct stat st;
    sum_t *s;
    int rc;
    *bytes = 0;
    if (stat(path, &st) != 0) return 0;
    if (!S_ISDIR(st.st_mode)) {
        *bytes = S_ISREG(st.st_mode) ? (uint64_t)st.st_size : 0;
        return 0;
    }
    if (strlen(path) >= sizeof s->path || !(s = calloc(1, sizeof *s))) return -1;
    strcpy(s->path, path);
    s->until = now_ms() + ms;
    s->own = own;
    s->dev = st.st_dev;
    sum(s, strlen(path), 0);
    *bytes = s->bytes;
    rc = s->late ? -1 : 0;
    free(s);
    return rc;
}
