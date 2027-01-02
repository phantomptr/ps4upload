/* Path rules: see path_policy.h. */
#include "path_policy.h"

#include <limits.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>

#include "config.h"

/* The folders no path-taking method reads, lists or changes, each as written and as the kernel
 * spells it (/data is /user/data on a PS4): the trust store (identity and paired devices), the
 * PlayStation Network sign-in backup (np_signin.c: account ids and the sign-in files as they
 * were), PS4Upload Play's own folder (its room key, device id, friends and resume token), and the
 * saved network shares (minion_smb.c: their sealed passwords and the key that opens them; with
 * both in reach, fs.read would give every saved password).
 * The helper's own code opens these itself; it never asks here. */
static const char *const STORE[] = {
    PS4UPLOAD_AVA1_DIR, ("/user" PS4UPLOAD_AVA1_DIR),
    PS4UPLOAD_NP_BACKUP_DIR, ("/user" PS4UPLOAD_NP_BACKUP_DIR),
    PS4UPLOAD_PLAY_DIR, ("/user" PS4UPLOAD_PLAY_DIR),
    PS4UPLOAD_SMB_DIR, ("/user" PS4UPLOAD_SMB_DIR),
};
/* Of those, the ones a delete may take as a whole (never a name inside): "Remove PS4Upload from
 * this PS4" and PS4Upload Play's uninstall. The trust store is not one of them. */
static const char *const WHOLE[] = {
    PS4UPLOAD_NP_BACKUP_DIR, ("/user" PS4UPLOAD_NP_BACKUP_DIR),
    PS4UPLOAD_PLAY_DIR, ("/user" PS4UPLOAD_PLAY_DIR),
    PS4UPLOAD_SMB_DIR, ("/user" PS4UPLOAD_SMB_DIR),
};

static const char *const WRITE_ROOTS[] = {
    "/data", "/user/data",
    "/mnt/usb0", "/mnt/usb1", "/mnt/usb2", "/mnt/usb3",
    "/mnt/usb4", "/mnt/usb5", "/mnt/usb6", "/mnt/usb7",
    "/mnt/ext0", "/mnt/ext1",
};

/* Where the PS4 keeps screenshots and clips, and its own small pictures of them: the only folders
 * outside the writable roots a delete may name (a file in them, never a folder). */
static const char *const CAPTURE_ROOTS[] = {
    "/user/av_contents/photo",
    "/user/av_contents/video",
    "/user/av_contents/thumbnails",
};

#define COUNT(a) (sizeof(a) / sizeof((a)[0]))

#ifdef PATH_POLICY_HOST_TEST
/* One more write root for the host test: a temporary folder where it makes links. Kept as a copy:
 * the caller's string may be gone by the next check (NULL or "" clears it). */
static char g_test_root_buf[PATH_MAX];
static const char *g_test_root;
void path_policy_test_root(const char *root) {
    if (!root || !root[0] || strlen(root) >= sizeof g_test_root_buf) {
        g_test_root = NULL;
        return;
    }
    memcpy(g_test_root_buf, root, strlen(root) + 1);
    g_test_root = g_test_root_buf;
}
#endif

/* 1 when p is inside a writable root (never the root itself), on its spelling alone. */
static int in_write_root(const char *p);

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

/* Where `p` really leads, links resolved: its realpath, or for a path that does not exist yet the
 * realpath of its deepest existing ancestor joined with the rest. 0, or -1 when it cannot be
 * judged: the last name or a folder above it is a link to nothing (a write through it lands
 * wherever it points), or the result does not fit. */
static int canonical_of(const char *p, char *out, size_t cap) {
    char tmp[PATH_MAX], res[PATH_MAX];
    struct stat st;
    size_t n = strlen(p);
    int w;
    if (n >= sizeof tmp) return -1;
    if (realpath(p, res)) {
        w = snprintf(out, cap, "%s", res);
        return w < 0 || (size_t)w >= cap ? -1 : 0;
    }
    if (lstat(p, &st) == 0 && S_ISLNK(st.st_mode)) return -1;
    memcpy(tmp, p, n + 1);
    for (;;) {
        char *slash = strrchr(tmp, '/');
        if (!slash || slash == tmp) { /* nothing below "/" exists: the path is its own answer */
            w = snprintf(out, cap, "%s", p);
            return w < 0 || (size_t)w >= cap ? -1 : 0;
        }
        *slash = 0;
        if (realpath(tmp, res)) break;
        /* a folder above the name that is a link to nothing: where it leads cannot be judged */
        if (lstat(tmp, &st) == 0 && S_ISLNK(st.st_mode)) return -1;
    }
    w = strcmp(res, "/") == 0 ? snprintf(out, cap, "%s", p + strlen(tmp)) : snprintf(out, cap, "%s%s", res, p + strlen(tmp));
    return w < 0 || (size_t)w >= cap ? -1 : 0;
}

int path_really(const char *p, char *out, size_t cap) { return canonical_of(p, out, cap); }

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

static int is_whole(const char *p) {
    size_t i;
    for (i = 0; i < COUNT(WHOLE); i++)
        if (strcmp(p, WHOLE[i]) == 0) return 1;
    return 0;
}

int path_whole_delete_ok(const char *p) {
    char real[PATH_MAX];
    /* by its own name, and really that folder (not a link put in its place) */
    return p && is_whole(p) && canonical_of(p, real, sizeof real) == 0 && is_whole(real);
}

int path_tree_op_refused(const char *p) {
    char real[PATH_MAX];
    if (tree_refused_raw(p)) return 1;
    /* the same question about where `p` really leads (through its parent's links for a new name);
     * a link to nothing cannot be judged: refused */
    return canonical_of(p, real, sizeof real) != 0 || tree_refused_raw(real);
}

/* /user/home/<8 hex>/savedata/<4 capitals><5 digits>: 1 for that folder, 2 for a name directly
 * inside it, 0 otherwise. Only an existing folder that is really that path (no link) counts: a
 * save is restored over the game's own saves, never into a folder made up here. */
int path_save_target(const char *p) {
    static const char home[] = "/user/home/";
    char dir[64], real[PATH_MAX];
    const char *q, *rest;
    size_t i;
    if (!p || strncmp(p, home, sizeof home - 1) != 0) return 0;
    q = p + sizeof home - 1;
    for (i = 0; i < 8; i++)
        if (!((q[i] >= '0' && q[i] <= '9') || (q[i] >= 'a' && q[i] <= 'f'))) return 0;
    if (strncmp(q + 8, "/savedata/", 10) != 0) return 0;
    q += 18;
    for (i = 0; i < 4; i++)
        if (q[i] < 'A' || q[i] > 'Z') return 0;
    for (i = 4; i < 9; i++)
        if (q[i] < '0' || q[i] > '9') return 0;
    rest = q + 9;
    if (*rest != 0 && (*rest != '/' || rest[1] == 0 || strchr(rest + 1, '/'))) return 0;
    if ((size_t)(rest - p) >= sizeof dir) return 0;
    memcpy(dir, p, (size_t)(rest - p));
    dir[rest - p] = 0;
    if (!realpath(dir, real) || strcmp(real, dir) != 0) return 0;
    return *rest ? 2 : 1;
}

int path_in_saves(const char *p) {
    return p && strncmp(p, "/user/home/", 11) == 0 && strstr(p, "/savedata") != NULL;
}

static int in_write_root(const char *p) {
    size_t i;
#ifdef PATH_POLICY_HOST_TEST
    if (g_test_root && under(p, g_test_root, 1)) return 1;
#endif
    for (i = 0; i < COUNT(WRITE_ROOTS); i++)
        if (under(p, WRITE_ROOTS[i], 1)) return 1;
    return 0;
}

int path_may_write(const char *p) {
    char real[PATH_MAX];
    if (!path_is_clean(p) || path_in_protected(p)) return 0;
    if (path_save_target(p)) return 1;
    if (!in_write_root(p)) return 0;
    /* Where it really leads must be inside a writable root too: an existing link (the name itself
     * or a folder above it) cannot take a write out of them, or into the trust store. */
    return canonical_of(p, real, sizeof real) == 0 && in_write_root(real) && !path_in_protected(real);
}

int path_may_read(const char *p, int unsafe_read) {
    size_t i;
    if (!path_is_clean(p) || path_in_protected(p) || real_inside_store(p)) return 0;
    if (unsafe_read) return 1;
#ifdef PATH_POLICY_HOST_TEST
    /* The host test's root stands for a writable root: readable like one. */
    if (g_test_root && under(p, g_test_root, 0)) return 1;
#endif
    for (i = 0; i < COUNT(WRITE_ROOTS); i++)
        if (under(p, WRITE_ROOTS[i], 0)) return 1;
    return 0;
}

static int in_capture_root(const char *p) {
    size_t i;
#ifdef PATH_POLICY_HOST_TEST
    if (g_test_root) {
        char cap[PATH_MAX + 8];
        snprintf(cap, sizeof cap, "%s/cap", g_test_root);
        if (under(p, cap, 1)) return 1;
    }
#endif
    for (i = 0; i < COUNT(CAPTURE_ROOTS); i++)
        if (under(p, CAPTURE_ROOTS[i], 1)) return 1;
    return 0;
}

int path_capture_delete_ok(const char *p) {
    char real[PATH_MAX];
    if (!path_is_clean(p) || path_in_protected(p) || !in_capture_root(p)) return 0;
    /* where it really leads must be a capture folder too: a link cannot take the delete out */
    return canonical_of(p, real, sizeof real) == 0 && in_capture_root(real) && !path_in_protected(real);
}
