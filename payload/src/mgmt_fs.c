/* Filesystem management methods: see mgmt_fs.h. Carried over from PS5Upload's mgmt_fs.c, without
 * the PS5's mount, lease and image-file rules. */
#include "mgmt_fs.h"

#include <dirent.h>
#include <errno.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/statvfs.h>
#include <sys/types.h>
#include <unistd.h>

#include "ava1_app_gen.h"
#include "ava1_wire.h"
#include "path_policy.h"

#define FS_PATH_MAX 1024u
#define FS_LIST_MAX 256u                   /* entries per call */
#define FS_LIST_BLOB_MAX (192u * 1024u)    /* room an entry list may take in a reply */
#define FS_DIR_MODE 0777u
#define FS_RESERVE_CAP (1024ull * 1024ull * 1024ull)

int mgmt_error(uint8_t *out, size_t cap, size_t *out_len, int status, const char *cause) {
    size_t n = cause ? strlen(cause) : 0, i;
    if (n > 200) n = 200;
    if (n > cap) n = cap;
    for (i = 0; i < n; i++) {
        unsigned char c = (unsigned char)cause[i];
        out[i] = (c < 0x20 || c >= 0x7f) ? '?' : (uint8_t)c;
    }
    *out_len = n;
    return status;
}

static int errno_error(uint8_t *out, size_t cap, size_t *out_len, const char *prefix, int err) {
    char cause[96];
    snprintf(cause, sizeof cause, "%s_errno_%d", prefix, err);
    return mgmt_error(out, cap, out_len, AVA1_ERR_IO, cause);
}

/* A wire path into a NUL-terminated buffer: 0, or -1 (too long or with a NUL inside). */
static int take_path(const uint8_t *p, uint16_t n, char *out) {
    if (n >= FS_PATH_MAX || (n && memchr(p, 0, n))) return -1;
    if (n) memcpy(out, p, n);
    out[n] = 0;
    return 0;
}

static uint8_t kind_of(mode_t m) {
    if (S_ISDIR(m)) return (uint8_t)AVA1_ENTRY_DIR;
    if (S_ISREG(m)) return (uint8_t)AVA1_ENTRY_FILE;
    if (S_ISLNK(m)) return (uint8_t)AVA1_ENTRY_LINK;
    return (uint8_t)AVA1_ENTRY_OTHER;
}

/* Listing and stat: any clean absolute path outside the trust store (metadata only, as on the
 * PS5); reading file contents goes through the data plane's may_read. */
static int meta_ok(const char *p) { return path_is_clean(p) && !path_in_protected(p) && path_may_read(p, 1); }

int mgmt_fs_list(const uint8_t *req, uint32_t n, uint8_t *out, size_t cap, size_t *out_len) {
    ava1_fs_list_t q;
    ava1_fs_list_result_t res;
    ava1_w_t blob, w;
    char path[FS_PATH_MAX], full[FS_PATH_MAX + 260];
    uint8_t *buf;
    DIR *dir;
    struct dirent *ent;
    uint64_t idx = 0, emitted = 0, limit;
    int rc, more = 0;

    if (ava1_fs_list_decode(req, n, &q) != 0) return mgmt_error(out, cap, out_len, AVA1_ERR_PROTOCOL, "bad FsList request");
    if (take_path(q.path, q.path_len, path) != 0 || path[0] != '/')
        return mgmt_error(out, cap, out_len, AVA1_ERR_PATH, "fs_list_dir_bad_path");
    if (!meta_ok(path)) return mgmt_error(out, cap, out_len, AVA1_ERR_PATH, "fs_list_dir_path_denied");
    limit = q.limit == 0 || q.limit > FS_LIST_MAX ? FS_LIST_MAX : q.limit;
    if (!(dir = opendir(path))) return errno_error(out, cap, out_len, "fs_list_dir_opendir", errno);
    if (!(buf = malloc(FS_LIST_BLOB_MAX))) {
        closedir(dir);
        return mgmt_error(out, cap, out_len, AVA1_ERR_INTERNAL, "fs_list_dir_oom");
    }
    ava1_w_init(&blob, buf, FS_LIST_BLOB_MAX);
    while ((ent = readdir(dir)) != NULL) {
        const char *name = ent->d_name;
        struct stat st;
        ava1_fs_entry_t e;
        char clean[260];
        size_t nl = strlen(name), at, i;
        if (name[0] == '.' && (name[1] == 0 || (name[1] == '.' && name[2] == 0))) continue;
        if (idx < q.offset) {
            idx++;
            continue;
        }
        if (emitted >= limit) {
            more = 1;
            break;
        }
        if (snprintf(full, sizeof full, "%s/%s", strcmp(path, "/") == 0 ? "" : path, name) >= (int)sizeof full) continue;
        memset(&e, 0, sizeof e);
        /* UTF-8 text on the wire: invalid or control bytes show as '?'. */
        if (nl >= sizeof clean) nl = sizeof clean - 1;
        memcpy(clean, name, nl);
        clean[nl] = 0;
        if (!ava1_utf8_valid((const uint8_t *)clean, nl))
            for (i = 0; i < nl; i++)
                if ((unsigned char)clean[i] >= 0x80) clean[i] = '?';
        for (i = 0; i < nl; i++)
            if ((unsigned char)clean[i] < 0x20) clean[i] = '?';
        e.name = (const uint8_t *)clean;
        e.name_len = (uint16_t)nl;
        if (lstat(full, &st) == 0) {
            e.kind = kind_of(st.st_mode);
            e.size = S_ISREG(st.st_mode) ? (uint64_t)st.st_size : 0;
            e.has_mtime = 1;
            e.mtime = (uint64_t)(st.st_mtime > 0 ? st.st_mtime : 0);
            e.has_mode = 1;
            e.mode = (uint32_t)(st.st_mode & 07777);
        } else {
            e.kind = (uint8_t)AVA1_ENTRY_UNKNOWN;
        }
        at = blob.len;
        if (ava1_fs_entry_append(&blob, &e) != 0) {
            blob.len = at; /* full: the rest is the next call's */
            blob.err = 0;
            more = 1;
            break;
        }
        emitted++;
        idx++;
    }
    closedir(dir);
    memset(&res, 0, sizeof res);
    res.entries = buf;
    res.entries_len = (uint32_t)blob.len;
    res.total_scanned = idx > 0xffffffffu ? 0xffffffffu : (uint32_t)idx;
    res.more = (uint8_t)more;
    ava1_w_init(&w, out, cap);
    rc = ava1_fs_list_result_encode(&res, &w);
    free(buf);
    if (rc != 0) return mgmt_error(out, cap, out_len, AVA1_ERR_INTERNAL, "reply truncated");
    *out_len = w.len;
    return AVA1_STATUS_OK;
}

int mgmt_fs_stat(const uint8_t *req, uint32_t n, uint8_t *out, size_t cap, size_t *out_len) {
    ava1_fs_path_t q;
    ava1_fs_stat_t s;
    ava1_w_t w;
    struct stat st;
    char path[FS_PATH_MAX];
    if (ava1_fs_path_decode(req, n, &q) != 0) return mgmt_error(out, cap, out_len, AVA1_ERR_PROTOCOL, "bad FsPath request");
    if (take_path(q.path, q.path_len, path) != 0 || path[0] != '/')
        return mgmt_error(out, cap, out_len, AVA1_ERR_PATH, "fs_stat_bad_path");
    if (!meta_ok(path)) return mgmt_error(out, cap, out_len, AVA1_ERR_PATH, "fs_stat_path_denied");
    /* Follows a link; a dangling link is reported as a link. */
    if (stat(path, &st) != 0 && lstat(path, &st) != 0) return errno_error(out, cap, out_len, "fs_stat_failed", errno);
    memset(&s, 0, sizeof s);
    s.kind = kind_of(st.st_mode);
    s.size = S_ISREG(st.st_mode) ? (uint64_t)st.st_size : 0;
    s.mtime = (uint64_t)(st.st_mtime > 0 ? st.st_mtime : 0);
    s.mode = (uint32_t)(st.st_mode & 07777);
    s.dev = (uint64_t)st.st_dev;
    ava1_w_init(&w, out, cap);
    if (ava1_fs_stat_encode(&s, &w) != 0) return mgmt_error(out, cap, out_len, AVA1_ERR_INTERNAL, "reply truncated");
    *out_len = w.len;
    return AVA1_STATUS_OK;
}

/* mkdir -p of every ancestor of `path` (not `path`). */
static int make_parents(const char *path) {
    char tmp[FS_PATH_MAX];
    size_t len = strlen(path), i;
    if (len >= sizeof tmp) return -1;
    memcpy(tmp, path, len + 1);
    for (i = 1; i < len; i++) {
        if (tmp[i] != '/') continue;
        tmp[i] = 0;
        if (mkdir(tmp, FS_DIR_MODE) != 0 && errno != EEXIST) return -1;
        tmp[i] = '/';
    }
    return 0;
}

int mgmt_fs_mkdir(const uint8_t *req, uint32_t n, uint8_t *out, size_t cap, size_t *out_len) {
    ava1_fs_mkdir_t q;
    struct stat st;
    char path[FS_PATH_MAX];
    size_t len;
    if (ava1_fs_mkdir_decode(req, n, &q) != 0) return mgmt_error(out, cap, out_len, AVA1_ERR_PROTOCOL, "bad FsMkdir request");
    if (take_path(q.path, q.path_len, path) != 0) return mgmt_error(out, cap, out_len, AVA1_ERR_PATH, "fs_mkdir_path_not_allowed");
    len = strlen(path);
    while (len > 1 && path[len - 1] == '/') path[--len] = 0; /* a trailing slash names the same folder */
    if (!path_may_write(path)) return mgmt_error(out, cap, out_len, AVA1_ERR_PATH, "fs_mkdir_path_not_allowed");
    if (q.parents && make_parents(path) != 0) return mgmt_error(out, cap, out_len, AVA1_ERR_IO, "fs_mkdir_parents_failed");
    if (mkdir(path, FS_DIR_MODE) != 0) {
        if (errno != EEXIST) return errno_error(out, cap, out_len, "fs_mkdir_failed", errno);
        if (stat(path, &st) != 0 || !S_ISDIR(st.st_mode))
            return mgmt_error(out, cap, out_len, AVA1_ERR_EXISTS, "fs_mkdir_exists_not_dir");
    } else {
        (void)chmod(path, FS_DIR_MODE); /* mkdir(2) applies the umask */
    }
    *out_len = 0;
    return AVA1_STATUS_OK;
}

/* fs.freespace: the drive holding `path` (or its nearest existing ancestor). The reserve is the
 * PS5 helper's rule: 1/64th of the drive, at most 1 GiB. */
int mgmt_fs_freespace(const uint8_t *req, uint32_t n, uint8_t *out, size_t cap, size_t *out_len) {
    ava1_fs_path_t q;
    ava1_fs_free_space_t r;
    ava1_w_t w;
    struct statvfs vfs;
    struct stat st;
    char path[FS_PATH_MAX];
    uint64_t bs, scaled;
    if (ava1_fs_path_decode(req, n, &q) != 0) return mgmt_error(out, cap, out_len, AVA1_ERR_PROTOCOL, "bad FsPath request");
    if (take_path(q.path, q.path_len, path) != 0 || !path_is_clean(path))
        return mgmt_error(out, cap, out_len, AVA1_ERR_PATH, "fs_freespace_bad_path");
    for (;;) {
        char *slash;
        if (statvfs(path, &vfs) == 0 && stat(path, &st) == 0) break;
        slash = strrchr(path, '/');
        if (!slash || slash == path) {
            if (path[1] == 0) return errno_error(out, cap, out_len, "fs_freespace_failed", errno);
            path[1] = 0;
            continue;
        }
        *slash = 0;
    }
    bs = (uint64_t)(vfs.f_frsize ? vfs.f_frsize : vfs.f_bsize);
    memset(&r, 0, sizeof r);
    r.total = (uint64_t)vfs.f_blocks * bs;
    /* f_bavail goes below zero once a drive eats into its root reserve */
    r.free = (int64_t)vfs.f_bavail > 0 ? (uint64_t)vfs.f_bavail * bs : 0;
    scaled = r.total / 64u;
    r.reserve = scaled < FS_RESERVE_CAP ? scaled : FS_RESERVE_CAP;
    r.usable = r.free > r.reserve ? r.free - r.reserve : 0;
    r.dev = (uint64_t)st.st_dev;
    ava1_w_init(&w, out, cap);
    if (ava1_fs_free_space_encode(&r, &w) != 0) return mgmt_error(out, cap, out_len, AVA1_ERR_INTERNAL, "reply truncated");
    *out_len = w.len;
    return AVA1_STATUS_OK;
}
