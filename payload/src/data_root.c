/* The helper's own folders on /data, and the one retry when a damaged one is in the way: data_root.h. */
#include "data_root.h"

#include <dirent.h>
#include <errno.h>
#include <stdio.h>
#include <string.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>

#include "start_trace.h"

static void pause_a_moment(void) { usleep(300 * 1000); }
void (*data_root_pause)(void) = pause_a_moment;

int data_root_damage_errno(int e) { return e == EINVAL || e == EBADF || e == EIO || e == ENOTDIR; }

/* mkdir, where a folder that is there already counts and anything else that is there does not. */
static int make_dir(const char *path, mode_t mode) {
    struct stat st;
    if (mkdir(path, mode) == 0) return 0;
    if (errno != EEXIST) return -1;
    if (stat(path, &st) != 0) return -1;
    if (S_ISDIR(st.st_mode)) return 0;
    errno = ENOTDIR;
    return -1;
}

/* The errno that stops `path` from being listed to its end, or 0. */
static int list_errno(const char *path) {
    DIR *d = opendir(path);
    int e;
    if (!d) return errno ? errno : EIO;
    do errno = 0;
    while (readdir(d) != NULL);
    e = errno;
    closedir(d);
    return e;
}

/* The first path that could not be made (errno says why), or NULL when all are folders. The last one
 * has no folder inside to show that it is damaged, so each is listed too. */
static const char *make_all(const char *root, const data_dir_t *dirs, size_t count) {
    size_t i;
    if (make_dir(root, 0777) != 0) return root;
    for (i = 0; i < count; i++) {
        int e;
        if (make_dir(dirs[i].path, dirs[i].mode) != 0) return dirs[i].path;
        e = list_errno(dirs[i].path);
        if (e != 0 && data_root_damage_errno(e)) {
            errno = e;
            return dirs[i].path;
        }
    }
    return NULL;
}

/* Whether `path` itself is broken: no folder, or one that cannot be looked at or listed. */
static int broken(const char *path) {
    struct stat st;
    int e;
    if (lstat(path, &st) != 0) e = errno;
    else if (!S_ISDIR(st.st_mode)) return 1;
    else e = list_errno(path);
    if (e == 0) return 0;
    start_tracef("DATA_ROOT cannot list %s errno=%d", path, e);
    return data_root_damage_errno(e);
}

/* The same, seen twice: one failed read must not move a healthy folder with the user's settings. */
static int stays_broken(const char *path) {
    if (!broken(path)) return 0;
    data_root_pause();
    return broken(path);
}

static int is_link(const char *path) {
    struct stat st;
    return lstat(path, &st) == 0 && S_ISLNK(st.st_mode);
}

/* What to move aside after `failed` could not be made with errno `e`: the outermost of the root, the
 * folders `failed` is in and `failed` itself that is broken, or NULL for none. */
static const char *in_the_way(const char *root, const data_dir_t *dirs, size_t count, const char *failed, int e) {
    size_t i;
    if (is_link(root)) return NULL;
    if (stays_broken(root)) return root;
    if (failed == root || !data_root_damage_errno(e)) return NULL;
    for (i = 0; i < count; i++) {
        size_t n = strlen(dirs[i].path);
        if (dirs[i].path != failed && (strncmp(failed, dirs[i].path, n) != 0 || failed[n] != '/')) continue;
        if (is_link(dirs[i].path)) return NULL;
        if (stays_broken(dirs[i].path)) return dirs[i].path;
        if (dirs[i].path == failed) break;
    }
    return NULL;
}

/* 0 when `path` is on the same drive as the folder it is in, so that a rename beside it is safe. */
static int same_drive_as_parent(const char *path) {
    char dir[512];
    struct stat a, b;
    const char *slash = strrchr(path, '/');
    size_t n = slash ? (size_t)(slash - path) : 0;
    if (!slash || n >= sizeof dir) {
        errno = ENAMETOOLONG;
        return -1;
    }
    memcpy(dir, path, n);
    dir[n] = 0;
    if (lstat(path, &a) != 0 || stat(n ? dir : "/", &b) != 0) return -1;
    if (a.st_dev == b.st_dev) return 0;
    errno = EXDEV;
    return -1;
}

/* Renames `path` to <path>.broken-<unix time> beside it. 0, or -1 with errno. */
static int set_aside(const char *path) {
    char aside[512];
    struct stat st;
    int n = snprintf(aside, sizeof aside, "%s.broken-%lld", path, (long long)time(NULL)), e;
    if (n < 0 || (size_t)n >= sizeof aside) e = ENAMETOOLONG;
    else if (same_drive_as_parent(path) != 0) e = errno;
    else if (lstat(aside, &st) == 0) e = EEXIST;
    else if (rename(path, aside) == 0) { /* same folder, and no mount point: checked above */
        start_tracef("DATA_ROOT set aside: %s -> %s", path, aside);
        return 0;
    } else e = errno;
    start_tracef("DATA_ROOT cannot set aside %s errno=%d", path, e);
    errno = e;
    return -1;
}

int data_root_ensure(const char *root, const data_dir_t *dirs, size_t count) {
    const char *failed = make_all(root, dirs, count), *victim;
    int e = errno;
    if (!failed) return 0;
    start_tracef("DATA_ROOT cannot make %s errno=%d", failed, e);

    data_root_pause(); /* an error that is gone a moment later is no damage */
    failed = make_all(root, dirs, count);
    if (!failed) return 0;
    e = errno;

    victim = in_the_way(root, dirs, count, failed, e);
    if (victim && set_aside(victim) != 0 &&
        (victim == root || !data_root_damage_errno(errno) || is_link(root) || set_aside(root) != 0)) {
        errno = e;
        return -1;
    }
    failed = make_all(root, dirs, count);
    if (!failed) return 0;
    e = errno;
    start_tracef("DATA_ROOT cannot make %s errno=%d", failed, e);
    errno = e;
    return -1;
}
