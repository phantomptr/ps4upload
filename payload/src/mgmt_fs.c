/* Filesystem management methods: see mgmt_fs.h. Carried over from PS5Upload's mgmt_fs.c, without
 * the PS5's mount, lease and image-file rules. */
#include "mgmt_fs.h"

#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/statvfs.h>
#include <sys/types.h>
#include <unistd.h>

#include "ava1_app_gen.h"
#include "ava1_wire.h"
#include "dir_next.h"
#include "fs_commit.h"
#include "path_hold.h"
#include "path_policy.h"
#include "room.h"
#include "settle.h"
#include "text_name.h"

#define FS_PATH_MAX 1024u
#define FS_LIST_MAX 256u                   /* entries per call */
#define FS_LIST_BLOB_MAX (192u * 1024u)    /* room an entry list may take in a reply */
#define FS_DIR_MODE 0777u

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
    struct dirent *ent = NULL;
    uint64_t idx = 0, emitted = 0, limit;
    int rc, more = 0, err = 0;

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
    while ((ent = dir_next(dir, &err)) != NULL) {
        const char *name = ent->d_name;
        struct stat st;
        ava1_fs_entry_t e;
        char clean[260];
        size_t nl, at;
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
        nl = text_shown_name(name, clean, sizeof clean); /* UTF-8 text on the wire */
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
    if (err) { /* never half a list as a whole one: a copy of the folder is made by it */
        free(buf);
        return errno_error(out, cap, out_len, "fs_list_dir_read", err);
    }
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
    if (!path_may_write(path) || path_in_saves(path)) return mgmt_error(out, cap, out_len, AVA1_ERR_PATH, "fs_mkdir_path_not_allowed");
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
    uint64_t bs;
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
    r.reserve = room_reserve(r.total);
    r.usable = r.free > r.reserve ? r.free - r.reserve : 0;
    r.dev = (uint64_t)st.st_dev;
    ava1_w_init(&w, out, cap);
    if (ava1_fs_free_space_encode(&r, &w) != 0) return mgmt_error(out, cap, out_len, AVA1_ERR_INTERNAL, "reply truncated");
    *out_len = w.len;
    return AVA1_STATUS_OK;
}

/* The folder holding `p` ("/" for a top-level name) into dir. */
static void parent_of(const char *p, char *dir, size_t cap) {
    char *slash;
    snprintf(dir, cap, "%s", p);
    slash = strrchr(dir, '/');
    if (slash == dir) dir[1] = 0;
    else if (slash) *slash = 0;
}

/* fs.rename: a move on ONE drive only. rename(2) across drives panics the PS5's kernel instead of
 * failing with EXDEV, and the PS4's kernel is untested: both ends' devices are compared first and
 * anything but a proven "same device" is refused (fail closed). A destination that is itself a
 * mount point is refused too. */
int mgmt_fs_rename(const uint8_t *req, uint32_t n, uint8_t *out, size_t cap, size_t *out_len) {
    ava1_fs_rename_t q;
    char from[FS_PATH_MAX], to[FS_PATH_MAX], to_dir[FS_PATH_MAX];
    struct stat src, dir, dst;
    size_t len;
    int held, rc, err;
    if (ava1_fs_rename_decode(req, n, &q) != 0) return mgmt_error(out, cap, out_len, AVA1_ERR_PROTOCOL, "bad FsRename request");
    if (take_path(q.from, q.from_len, from) != 0 || take_path(q.to, q.to_len, to) != 0)
        return mgmt_error(out, cap, out_len, AVA1_ERR_PATH, "fs_move_path_not_allowed");
    len = strlen(from);
    while (len > 1 && from[len - 1] == '/') from[--len] = 0;
    len = strlen(to);
    while (len > 1 && to[len - 1] == '/') to[--len] = 0;
    if (!path_may_write(from) || !path_may_write(to) || path_tree_op_refused(from) || path_tree_op_refused(to) ||
        path_in_saves(from) || path_in_saves(to))
        return mgmt_error(out, cap, out_len, AVA1_ERR_PATH, "fs_move_path_not_allowed");
    if (strcmp(from, to) == 0) return mgmt_error(out, cap, out_len, AVA1_ERR_PATH, "fs_move_same_path");
    parent_of(to, to_dir, sizeof to_dir);
    if (lstat(from, &src) != 0) return errno_error(out, cap, out_len, "fs_move_stat_failed", errno);
    if (stat(to_dir, &dir) != 0) return errno_error(out, cap, out_len, "fs_move_dest_dir", errno);
    if (!S_ISDIR(dir.st_mode)) return mgmt_error(out, cap, out_len, AVA1_ERR_PATH, "fs_move_dest_dir_not_dir");
    if (lstat(to, &dst) == 0) {
        if (dst.st_dev != dir.st_dev) return mgmt_error(out, cap, out_len, AVA1_ERR_PATH, "fs_move_dest_is_mount_point");
        if (!q.overwrite) return mgmt_error(out, cap, out_len, AVA1_ERR_EXISTS, "fs_move_exists");
    } else if (errno != ENOENT) {
        return errno_error(out, cap, out_len, "fs_move_dest_stat", errno);
    }
    /* A folder that is itself a mount point (a drive's own folder) never moves. */
    if (S_ISDIR(src.st_mode)) {
        char from_dir[FS_PATH_MAX];
        struct stat fp;
        parent_of(from, from_dir, sizeof from_dir);
        if (stat(from_dir, &fp) != 0 || fp.st_dev != src.st_dev)
            return mgmt_error(out, cap, out_len, AVA1_ERR_PATH, "fs_move_source_is_mount_point");
    }
    if (src.st_dev != dir.st_dev) return mgmt_error(out, cap, out_len, AVA1_ERR_CROSS_DEVICE, "fs_move_cross_mount");
    /* Nothing is renamed under a job that reads or writes it, nor into a folder that is being deleted. */
    if (path_hold_taken(to) || (held = path_hold(from, HOLD_TAKE)) == 0)
        return mgmt_error(out, cap, out_len, AVA1_ERR_BUSY, "fs_move_in_use");
    if (settle_uploads(from) != 0) {
        path_let_go(held);
        return mgmt_error(out, cap, out_len, AVA1_ERR_BUSY, "fs_move_upload_not_finished");
    }
    rc = rename(from, to);
    err = errno;
    path_let_go(held);
    errno = err;
    if (rc != 0) {
        if (errno == EXDEV) return mgmt_error(out, cap, out_len, AVA1_ERR_CROSS_DEVICE, "fs_move_cross_mount");
        return errno_error(out, cap, out_len, "fs_move_failed", errno);
    }
    *out_len = 0;
    return AVA1_STATUS_OK;
}

/* fs.read: at most AVA1_FS_READ_MAX bytes (and what fits the reply) of a regular file from
 * `offset`. A short reply always means the end of the file (eof = 1). The trust store is never
 * readable (path_may_read); outside the writable roots only with FSR_UNSAFE. */
int mgmt_fs_read(const uint8_t *req, uint32_t n, uint8_t *out, size_t cap, size_t *out_len) {
    ava1_fs_read_t q;
    ava1_fs_read_result_t res;
    ava1_w_t w;
    char path[FS_PATH_MAX];
    struct stat st;
    uint8_t *buf;
    uint64_t want;
    size_t got = 0;
    int fd, rc;
    if (ava1_fs_read_decode(req, n, &q) != 0) return mgmt_error(out, cap, out_len, AVA1_ERR_PROTOCOL, "bad FsRead request");
    if (take_path(q.path, q.path_len, path) != 0 || !path_may_read(path, (q.flags & AVA1_FSR_UNSAFE) != 0))
        return mgmt_error(out, cap, out_len, AVA1_ERR_PATH, "fs_read_path_not_allowed");
    want = q.len > AVA1_FS_READ_MAX ? AVA1_FS_READ_MAX : q.len;
    if (want + 16 > cap) want = cap > 16 ? cap - 16 : 0; /* room for the reply's framing */
    fd = open(path, O_RDONLY | O_NONBLOCK); /* a FIFO must not block: fstat refuses it below */
    if (fd < 0) {
        int e = errno;
        if (e == ENOENT || e == ENOTDIR) return errno_error(out, cap, out_len, "fs_read_stat_failed", e);
        return errno_error(out, cap, out_len, "fs_read_open_failed", e);
    }
    if (fstat(fd, &st) != 0) {
        int e = errno;
        close(fd);
        return errno_error(out, cap, out_len, "fs_read_stat_failed", e);
    }
    if (!S_ISREG(st.st_mode)) {
        close(fd);
        return mgmt_error(out, cap, out_len, AVA1_ERR_IO, "fs_read_not_regular_file");
    }
    if ((uint64_t)st.st_size <= q.offset) want = 0;
    else if ((uint64_t)st.st_size - q.offset < want) want = (uint64_t)st.st_size - q.offset;
    if (!(buf = malloc(want ? (size_t)want : 1))) {
        close(fd);
        return mgmt_error(out, cap, out_len, AVA1_ERR_INTERNAL, "fs_read_oom");
    }
    while (got < (size_t)want) {
        ssize_t r = pread(fd, buf + got, (size_t)want - got, (off_t)(q.offset + got));
        if (r < 0) {
            int e = errno;
            if (e == EINTR) continue;
            close(fd);
            free(buf);
            return errno_error(out, cap, out_len, "fs_read_read_failed", e);
        }
        if (r == 0) break;
        got += (size_t)r;
    }
    close(fd);
    memset(&res, 0, sizeof res);
    res.data = buf;
    res.data_len = (uint32_t)got;
    res.eof = (uint8_t)(q.offset + got >= (uint64_t)st.st_size);
    ava1_w_init(&w, out, cap);
    rc = ava1_fs_read_result_encode(&res, &w);
    free(buf);
    if (rc != 0) return mgmt_error(out, cap, out_len, AVA1_ERR_INTERNAL, "reply truncated");
    *out_len = w.len;
    return AVA1_STATUS_OK;
}

/* Where chmod and write may go: inside a writable root, never the trust store or a folder above
 * it, never a user's saves (the same rule as delete and rename). */
static int change_ok(const char *p) { return path_may_write(p) && !path_tree_op_refused(p) && !path_in_saves(p); }

/* fs.chmod: one path, not recursive; bits above 07777 are not permissions and are dropped. */
int mgmt_fs_chmod(const uint8_t *req, uint32_t n, uint8_t *out, size_t cap, size_t *out_len) {
    ava1_fs_chmod_t q;
    char path[FS_PATH_MAX];
    size_t len;
    if (ava1_fs_chmod_decode(req, n, &q) != 0) return mgmt_error(out, cap, out_len, AVA1_ERR_PROTOCOL, "bad FsChmod request");
    if (take_path(q.path, q.path_len, path) != 0) return mgmt_error(out, cap, out_len, AVA1_ERR_PATH, "fs_chmod_path_not_allowed");
    len = strlen(path);
    while (len > 1 && path[len - 1] == '/') path[--len] = 0;
    if (!change_ok(path)) return mgmt_error(out, cap, out_len, AVA1_ERR_PATH, "fs_chmod_path_not_allowed");
    if (chmod(path, (mode_t)(q.mode & 07777)) != 0) return errno_error(out, cap, out_len, "fs_chmod_failed", errno);
    *out_len = 0;
    return AVA1_STATUS_OK;
}

#define FS_TMP_SUFFIX ".ps4upload.tmp"
#define FS_FILE_MODE 0644u

static int no_space(int e) { return e == ENOSPC || e == EDQUOT; }

static int write_all(int fd, const uint8_t *p, size_t n, uint64_t at, int use_offset) {
    size_t done = 0;
    while (done < n) {
        ssize_t w = use_offset ? pwrite(fd, p + done, n - done, (off_t)(at + done)) : write(fd, p + done, n - done);
        if (w < 0 && errno == EINTR) continue;
        if (w <= 0) return -1;
        done += (size_t)w;
    }
    return 0;
}

/* fs.write (PS5Upload's mgmt_run_fs_write in small): FSW_APPEND or FSW_AT_OFFSET write one chunk
 * of <path>.ps4upload.tmp, FSW_COMMIT (or a write with neither: the whole file in one call)
 * fsyncs it and renames it over <path>. FSW_CREATE refuses an existing <path>. The tmp file is
 * opened O_NOFOLLOW|O_NONBLOCK and must be a regular file; the first chunk makes it fresh
 * (O_EXCL), so nothing planted at its name is written through. A folder at <path> is never
 * replaced. */
int mgmt_fs_write(const uint8_t *req, uint32_t n, uint8_t *out, size_t cap, size_t *out_len) {
    ava1_fs_write_t q;
    char path[FS_PATH_MAX], tmp[FS_PATH_MAX + sizeof FS_TMP_SUFFIX];
    struct stat st;
    uint32_t f;
    int fd, whole, at_off, append, commit, oflags;
    mode_t mode;
    if (ava1_fs_write_decode(req, n, &q) != 0) return mgmt_error(out, cap, out_len, AVA1_ERR_PROTOCOL, "bad FsWrite request");
    if (q.path_len == 0) return mgmt_error(out, cap, out_len, AVA1_ERR_PROTOCOL, "path_required");
    if (take_path(q.path, q.path_len, path) != 0) return mgmt_error(out, cap, out_len, AVA1_ERR_PATH, "path_unsafe");
    f = q.flags;
    append = (f & AVA1_FSW_APPEND) != 0;
    at_off = (f & AVA1_FSW_AT_OFFSET) != 0;
    if ((f & AVA1_FSW_CREATE) && (f & AVA1_FSW_OVERWRITE)) return mgmt_error(out, cap, out_len, AVA1_ERR_PROTOCOL, "fs_write_flags_conflict");
    if (append && at_off) return mgmt_error(out, cap, out_len, AVA1_ERR_PROTOCOL, "fs_write_flags_conflict");
    whole = !append && !at_off;
    if (whole && q.offset != 0) return mgmt_error(out, cap, out_len, AVA1_ERR_PROTOCOL, "fs_write_offset_without_chunk");
    if (q.data_len > AVA1_FSW_CHUNK_MAX) return mgmt_error(out, cap, out_len, AVA1_ERR_PROTOCOL, "too_large");
    commit = whole || (f & AVA1_FSW_COMMIT) != 0;
    if (!path[0] || path[strlen(path) - 1] == '/' || !change_ok(path)) return mgmt_error(out, cap, out_len, AVA1_ERR_PATH, "path_unsafe");
    if (snprintf(tmp, sizeof tmp, "%s%s", path, FS_TMP_SUFFIX) >= (int)sizeof tmp) return mgmt_error(out, cap, out_len, AVA1_ERR_PATH, "path_unsafe");
    if (whole && (f & AVA1_FSW_CREATE) && lstat(path, &st) == 0) return mgmt_error(out, cap, out_len, AVA1_ERR_EXISTS, "exists");
    mode = (mode_t)(q.has_mode ? (q.mode & 0777) : FS_FILE_MODE);
    oflags = O_WRONLY | O_NOFOLLOW | O_NONBLOCK;
    if (whole || (at_off && q.offset == 0)) {
        if (unlink(tmp) != 0 && errno != ENOENT) return mgmt_error(out, cap, out_len, AVA1_ERR_IO, "open_failed");
        oflags |= O_CREAT | O_EXCL;
    } else if (append) {
        oflags |= O_CREAT;
    }
    fd = open(tmp, oflags, FS_FILE_MODE);
    if (fd < 0) {
        if (errno == ENOENT) return mgmt_error(out, cap, out_len, AVA1_ERR_PROTOCOL, "fs_write_no_tmp_file");
        return errno_error(out, cap, out_len, "open_failed", errno);
    }
    if (fstat(fd, &st) != 0 || !S_ISREG(st.st_mode)) {
        close(fd);
        return mgmt_error(out, cap, out_len, AVA1_ERR_IO, "open_failed");
    }
    if (append) {
        if (lseek(fd, 0, SEEK_END) < 0 || write_all(fd, q.data, q.data_len, 0, 0) != 0) {
            int e = errno;
            close(fd);
            return mgmt_error(out, cap, out_len, no_space(e) ? AVA1_ERR_NO_SPACE : AVA1_ERR_IO, "write_failed");
        }
    } else if (write_all(fd, q.data, q.data_len, q.offset, 1) != 0) {
        int e = errno;
        close(fd);
        if (whole) unlink(tmp);
        return mgmt_error(out, cap, out_len, no_space(e) ? AVA1_ERR_NO_SPACE : AVA1_ERR_IO, "write_failed");
    }
    if (!commit) {
        close(fd);
        *out_len = 0;
        return AVA1_STATUS_OK;
    }
    if (fsync(fd) != 0 && errno != EINVAL && errno != EOPNOTSUPP) {
        int e = errno;
        close(fd);
        unlink(tmp);
        return mgmt_error(out, cap, out_len, no_space(e) ? AVA1_ERR_NO_SPACE : AVA1_ERR_IO, "write_failed");
    }
    (void)fchmod(fd, mode);
    close(fd);
    /* No check of <path> by name before the rename: FSW_CREATE reserves it with O_EXCL, and a
     * folder there makes the rename itself fail (fs_commit.c). */
    if (fs_commit_tmp(tmp, path, (f & AVA1_FSW_CREATE) != 0) != 0) {
        int e = errno;
        if (e == EEXIST && (f & AVA1_FSW_CREATE)) return mgmt_error(out, cap, out_len, AVA1_ERR_EXISTS, "exists");
        if (e == EISDIR) return mgmt_error(out, cap, out_len, AVA1_ERR_PATH, "is_dir");
        return errno_error(out, cap, out_len, "rename_failed", e);
    }
    *out_len = 0;
    return AVA1_STATUS_OK;
}
