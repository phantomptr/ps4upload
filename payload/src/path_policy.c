/* Path rules: see path_policy.h. */
#include "path_policy.h"

#include <limits.h>
#include <stdlib.h>
#include <string.h>

#include "config.h"

/* The store as written and as the kernel spells it (/data is /user/data on a PS4). */
static const char *const STORE[] = { PS4UPLOAD_AVA1_DIR, "/user" PS4UPLOAD_AVA1_DIR };

static const char *const WRITE_ROOTS[] = {
    "/data", "/user/data",
    "/mnt/usb0", "/mnt/usb1", "/mnt/usb2", "/mnt/usb3",
    "/mnt/usb4", "/mnt/usb5", "/mnt/usb6", "/mnt/usb7",
    "/mnt/ext0", "/mnt/ext1",
};

#define COUNT(a) (sizeof(a) / sizeof((a)[0]))

/* 1 when p is `root` or below it, compared on whole components (trailing slashes of p ignored). */
static int under(const char *p, const char *root, int strictly) {
    size_t n = strlen(root);
    if (strncmp(p, root, n) != 0) return 0;
    if (p[n] == 0) return !strictly;
    if (p[n] != '/') return 0;
    while (p[n] == '/') n++;
    return p[n] != 0 || !strictly;
}

int path_is_clean(const char *p) {
    const char *seg;
    if (!p || p[0] != '/') return 0;
    seg = p;
    while (*seg) {
        const char *end;
        size_t len;
        if (*seg == '/') {
            seg++;
            continue;
        }
        end = seg;
        while (*end && *end != '/') end++;
        len = (size_t)(end - seg);
        if ((len == 1 && seg[0] == '.') || (len == 2 && seg[0] == '.' && seg[1] == '.')) return 0;
        seg = end;
    }
    /* "//" would spell a protected folder past the prefix checks below */
    return strstr(p, "//") == NULL;
}

int path_in_protected(const char *p) {
    size_t i;
    if (!p) return 1;
    for (i = 0; i < COUNT(STORE); i++)
        if (under(p, STORE[i], 0)) return 1;
    return 0;
}

/* The real path of `p`, or of its nearest existing ancestor (a write target usually does not exist
 * yet), into real. 0, or -1 when nothing resolves. */
static int real_of(const char *p, char *real) {
    char tmp[PATH_MAX];
    size_t n = strlen(p);
    if (n >= sizeof tmp) return -1;
    memcpy(tmp, p, n + 1);
    for (;;) {
        char *slash;
        if (realpath(tmp, real)) return 0;
        slash = strrchr(tmp, '/');
        if (!slash) return -1;
        if (slash == tmp) {
            if (tmp[1] == 0) return -1;
            tmp[1] = 0;
        } else {
            *slash = 0;
        }
    }
}

/* The trust store reached through a link: the real path lies inside it. */
static int real_inside_store(const char *p) {
    char real[PATH_MAX];
    return real_of(p, real) == 0 && path_in_protected(real);
}

static int tree_refused_raw(const char *p) {
    size_t i, n;
    if (!p || p[0] != '/') return 1;
    if (path_in_protected(p)) return 1;
    /* an ancestor of the store: "/", "/data", "/data/ps4upload", "/user", ... */
    n = strlen(p);
    while (n > 1 && p[n - 1] == '/') n--;
    if (n == 1) return 1;
    for (i = 0; i < COUNT(STORE); i++)
        if (strncmp(STORE[i], p, n) == 0 && STORE[i][n] == '/') return 1;
    return 0;
}

int path_tree_op_refused(const char *p) {
    char real[PATH_MAX];
    if (tree_refused_raw(p)) return 1;
    /* the same question about where `p` really leads, when it exists */
    return realpath(p, real) != NULL && tree_refused_raw(real);
}

int path_may_write(const char *p) {
    size_t i;
    if (!path_is_clean(p) || path_in_protected(p)) return 0;
    for (i = 0; i < COUNT(WRITE_ROOTS); i++)
        if (under(p, WRITE_ROOTS[i], 1)) return !real_inside_store(p);
    return 0;
}

int path_may_read(const char *p, int unsafe_read) {
    size_t i;
    if (!path_is_clean(p) || path_in_protected(p) || real_inside_store(p)) return 0;
    if (unsafe_read) return 1;
    for (i = 0; i < COUNT(WRITE_ROOTS); i++)
        if (under(p, WRITE_ROOTS[i], 0)) return 1;
    return 0;
}
