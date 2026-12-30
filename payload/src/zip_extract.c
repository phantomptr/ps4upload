/* job.run ARCHIVE_EXTRACT (12): see zip_extract.h. */
#include "zip_extract.h"

#include <errno.h>
#include <stddef.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/statvfs.h>
#include <time.h>
#include <unistd.h>

#include "apps.h"
#include "ava1_app_gen.h"
#include "ava1_op.h"
#include "inflate.h"
#include "json_lite.h"
#include "path_policy.h"
#include "zip_index.h"

#define X_PATH_MAX 1024
#define COPY_BUF 65536u
/* The longest path the PS4 takes (its PATH_MAX, NUL included): an entry's path and its temporary
 * name are checked against it before anything is written. */
#define X_SYS_PATH_MAX 1024
#define PART_TRIES 8
#define RESERVE_CAP (1024ull * 1024ull * 1024ull)

typedef struct {
    ava1_op_ctx_t *c;
    int zfd;     /* the zip */
    uint64_t zsize;
    char dest[X_PATH_MAX];
    int overwrite;
    uint64_t part_tag; /* the next temporary name (zip_part_path) */
    /* the entry being written */
    int out_fd;
    uint64_t in_left; /* compressed bytes of this entry still to read */
    uint64_t in_off;
    uint32_t crc;
    uint64_t written;
    uint64_t limit; /* the entry's declared size: inflating past it stops the entry (EFBIG) */
    int write_errno;
    inflate_t inf; /* 97 KiB: the job's, from the pool */
    uint8_t buf[COPY_BUF];
} x_t;

static int g_live; /* __atomic: extracts running */

int zip_extract_busy(void) { return __atomic_load_n(&g_live, __ATOMIC_ACQUIRE) > 0; }

static int rd_at(void *ctx, uint64_t off, void *buf, size_t n) {
    x_t *x = ctx;
    size_t got = 0;
    while (got < n) {
        ssize_t r = pread(x->zfd, (uint8_t *)buf + got, n - got, (off_t)(off + got));
        if (r < 0 && errno == EINTR) continue;
        if (r <= 0) return -1;
        got += (size_t)r;
    }
    return 0;
}

/* Where an entry lands may be written: the same rule as delete and rename (writable roots, never
 * the trust store, a folder above it, or a user's saves). */
static int change_ok(const char *p) { return path_may_write(p) && !path_tree_op_refused(p) && !path_in_saves(p); }

/* dest/name into out (trailing '/' dropped): 0, or -1 when the name is unsafe (zip_name_ok:
 * no absolute path, no "." or ".." part), too long, or not allowed. Called again in the write
 * pass, so a zip changed after the check pass is checked again. */
static int target(const x_t *x, const char *name, char *out, size_t cap) {
    if (zip_entry_path(x->dest, name, out, cap) != 0) return -1;
    return change_ok(out) ? 0 : -1;
}

/* Makes the folders of `path` below dest (and `path` itself when `self`): never through a link
 * (an existing one anywhere below dest is refused), never outside dest. 0, or an errno. */
static int make_dirs(const x_t *x, const char *path, int self) {
    char tmp[X_PATH_MAX + 260];
    size_t base = strlen(x->dest), len = strlen(path), i;
    struct stat st;
    if (len >= sizeof tmp) return ENAMETOOLONG;
    memcpy(tmp, path, len + 1);
    for (i = base + 1; i <= len; i++) {
        if (tmp[i] != '/' && tmp[i] != 0) continue;
        if (tmp[i] == 0 && !self) break;
        tmp[i] = 0;
        if (lstat(tmp, &st) == 0) {
            if (S_ISLNK(st.st_mode) || !S_ISDIR(st.st_mode)) return ENOTDIR;
        } else if (errno != ENOENT || mkdir(tmp, 0777) != 0) {
            return errno ? errno : EIO;
        }
        if (i < len) tmp[i] = '/';
    }
    return 0;
}

static int fill(void *ctx, uint8_t *buf, size_t cap, size_t *got) {
    x_t *x = ctx;
    size_t n = x->in_left < cap ? (size_t)x->in_left : cap;
    *got = 0;
    if (n == 0) return 0;
    if (rd_at(x, x->in_off, buf, n) != 0) return -1;
    x->in_off += n;
    x->in_left -= n;
    *got = n;
    return 0;
}

static int flush(void *ctx, const uint8_t *p, size_t n) {
    x_t *x = ctx;
    size_t done = 0;
    if (ava1_op_cancelled(x->c)) return 1;
    if (!zip_out_fits(x->written, n, x->limit)) { /* more data than the entry declared: a zip bomb */
        x->write_errno = EFBIG;
        return 1;
    }
    while (done < n) {
        ssize_t w = write(x->out_fd, p + done, n - done);
        if (w < 0 && errno == EINTR) continue;
        if (w <= 0) {
            x->write_errno = w < 0 ? errno : EIO;
            return 1;
        }
        done += (size_t)w;
    }
    x->crc = inflate_crc32(x->crc, p, n);
    x->written += n;
    ava1_op_add(x->c, 0, n);
    return 0;
}

/* Writes one file entry to `path`: 0, or an AVA1 status with the message set. */
static int write_entry(x_t *x, const zip_entry_t *e, const char *path) {
    char part[X_SYS_PATH_MAX];
    uint64_t off;
    int rc = AVA1_STATUS_OK, e2, tries;
    if (zip_data_offset(rd_at, x, e, x->zsize, &off) != 0) {
        ava1_op_message(x->c, "zip_damaged: %s", e->name);
        return AVA1_ERR_IO;
    }
    if ((e2 = make_dirs(x, path, 0)) != 0) {
        ava1_op_message(x->c, "zip_mkdir_failed: %s: %s", e->name, strerror(e2));
        return AVA1_ERR_IO;
    }
    /* A fresh temporary name (O_EXCL): a file already there is someone's, never removed here. */
    for (tries = 0; tries < PART_TRIES; tries++) {
        if (zip_part_path(path, x->part_tag++, part, sizeof part) != 0) {
            errno = ENAMETOOLONG;
            break;
        }
        x->out_fd = open(part, O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW, 0644);
        if (x->out_fd >= 0 || errno != EEXIST) break;
    }
    if (x->out_fd < 0) {
        ava1_op_message(x->c, "zip_open_failed: %s: %s", e->name, strerror(errno));
        return AVA1_ERR_IO;
    }
    x->in_off = off;
    x->in_left = e->csize;
    x->crc = 0;
    x->written = 0;
    x->limit = e->usize;
    x->write_errno = 0;
    if (e->method == 0) {
        while (x->in_left > 0 && rc == AVA1_STATUS_OK) {
            size_t got = 0;
            if (fill(x, x->buf, sizeof x->buf, &got) != 0 || got == 0) rc = AVA1_ERR_IO;
            else if (flush(x, x->buf, got) != 0) rc = ava1_op_cancelled(x->c) ? AVA1_ERR_CANCELLED : AVA1_ERR_IO;
        }
        if (rc == AVA1_ERR_IO && !x->write_errno) ava1_op_message(x->c, "zip_damaged: %s", e->name);
    } else {
        int r;
        memset(&x->inf, 0, offsetof(inflate_t, in));
        x->inf.fill = fill;
        x->inf.flush = flush;
        x->inf.ctx = x;
        r = inflate_run(&x->inf);
        if (r == INFLATE_ERR_STOP) rc = ava1_op_cancelled(x->c) ? AVA1_ERR_CANCELLED : AVA1_ERR_IO;
        else if (r != INFLATE_OK) {
            ava1_op_message(x->c, "zip_damaged: %s", e->name);
            rc = AVA1_ERR_IO;
        }
    }
    if (rc == AVA1_STATUS_OK && (x->written != e->usize || x->crc != e->crc)) {
        ava1_op_message(x->c, "zip_crc_mismatch: %s", e->name);
        rc = AVA1_ERR_IO;
    }
    if (rc == AVA1_STATUS_OK && fsync(x->out_fd) != 0 && errno != EINVAL && errno != EOPNOTSUPP) x->write_errno = errno;
    if (x->write_errno == EFBIG) {
        ava1_op_message(x->c, "zip_damaged: %s", e->name);
        rc = AVA1_ERR_IO;
    } else if (x->write_errno) {
        ava1_op_message(x->c, "zip_write_failed: %s: %s", e->name, strerror(x->write_errno));
        rc = (x->write_errno == ENOSPC || x->write_errno == EDQUOT) ? AVA1_ERR_NO_SPACE : AVA1_ERR_IO;
    }
    if (e->mode & 0777) (void)fchmod(x->out_fd, (mode_t)(e->mode & 0777));
    close(x->out_fd);
    x->out_fd = -1;
    if (rc == AVA1_STATUS_OK) {
        struct stat st;
        if (lstat(path, &st) == 0 && S_ISDIR(st.st_mode)) {
            ava1_op_message(x->c, "zip_is_dir: %s", e->name);
            rc = AVA1_ERR_IO;
        } else if (rename(part, path) != 0) {
            ava1_op_message(x->c, "zip_rename_failed: %s: %s", e->name, strerror(errno));
            rc = AVA1_ERR_IO;
        }
    }
    if (rc != AVA1_STATUS_OK) unlink(part);
    return rc;
}

/* Pass one: every entry checked before anything is written. 0 with the totals, or a status. */
static int check_all(x_t *x, const zip_dir_t *dir, uint64_t *files, uint64_t *bytes) {
    uint64_t pos = dir->cd_offset, end = dir->cd_offset + dir->cd_size, i;
    zip_entry_t e;
    char path[X_PATH_MAX + 260], part[X_SYS_PATH_MAX];
    *files = *bytes = 0;
    if (dir->entries > ZIP_MAX_ENTRIES) {
        ava1_op_message(x->c, "zip_too_many_files: %llu", (unsigned long long)dir->entries);
        return AVA1_ERR_PROTOCOL;
    }
    for (i = 0; i < dir->entries; i++) {
        const char *why;
        struct stat st;
        if (zip_next_entry(rd_at, x, &pos, end, &e) != 0) {
            ava1_op_message(x->c, "zip_damaged: the list of files");
            return AVA1_ERR_IO;
        }
        if ((why = zip_entry_refusal(&e)) != NULL) {
            ava1_op_message(x->c, "zip_unsupported_%s: %s", why, e.name);
            return why[0] == 'n' ? AVA1_ERR_PATH : AVA1_ERR_PROTOCOL;
        }
        if (target(x, e.name, path, sizeof path) != 0) {
            ava1_op_message(x->c, "zip_path_not_allowed: %s", e.name);
            return AVA1_ERR_PATH;
        }
        if (e.is_dir) continue;
        /* Its temporary name must fit too: found here, not after earlier files were written. */
        if (zip_part_path(path, 0, part, sizeof part) != 0) {
            ava1_op_message(x->c, "zip_path_too_long: %s", e.name);
            return AVA1_ERR_PATH;
        }
        if (!x->overwrite && lstat(path, &st) == 0) {
            ava1_op_message(x->c, "zip_exists: %s", e.name);
            return AVA1_ERR_EXISTS;
        }
        if (zip_total_add(bytes, e.usize) != 0) {
            ava1_op_message(x->c, "zip_too_big: %s", e.name);
            return AVA1_ERR_PROTOCOL;
        }
        (*files)++;
    }
    return AVA1_STATUS_OK;
}

static int op_extract(void *arg, ava1_op_ctx_t *c, const uint8_t *args, size_t n) {
    x_t *x;
    char zpath[X_PATH_MAX], ow[8];
    zip_dir_t dir;
    struct stat st;
    struct statvfs vfs;
    uint64_t files, bytes, pos, end, i, room, reserve, left, done = 0;
    zip_entry_t e;
    int rc = AVA1_STATUS_OK, r;
    size_t len;
    (void)arg;
    if (!(x = calloc(1, sizeof *x))) {
        ava1_op_message(c, "zip_oom");
        return AVA1_ERR_INTERNAL;
    }
    (void)__atomic_add_fetch(&g_live, 1, __ATOMIC_ACQ_REL);
    x->c = c;
    x->zfd = -1;
    x->out_fd = -1;
    {
        struct timespec ts;
        clock_gettime(CLOCK_REALTIME, &ts);
        x->part_tag = ((uint64_t)ts.tv_sec << 30) ^ (uint64_t)ts.tv_nsec ^ ((uint64_t)getpid() << 48) ^ (uint64_t)(uintptr_t)x;
    }
    (void)json_lite_bool;
    /* (a name may have a quote or a backslash in it) */
    if (json_lite_str((const char *)args, n, "path", zpath, sizeof zpath) != 1 ||
        json_lite_str((const char *)args, n, "dest", x->dest, sizeof x->dest) != 1) {
        ava1_op_message(c, "zip_bad_request");
        rc = AVA1_ERR_PROTOCOL;
        goto out;
    }
    x->overwrite = apps_json_str((const char *)args, n, "overwrite", ow, sizeof ow) == 0 && ow[0] == '1';
    len = strlen(x->dest);
    while (len > 1 && x->dest[len - 1] == '/') x->dest[--len] = 0;
    if (!path_may_read(zpath, 0) || !change_ok(x->dest)) {
        ava1_op_message(c, "zip_path_not_allowed");
        rc = AVA1_ERR_PATH;
        goto out;
    }
    x->zfd = open(zpath, O_RDONLY | O_NONBLOCK);
    if (x->zfd < 0 || fstat(x->zfd, &st) != 0 || !S_ISREG(st.st_mode)) {
        ava1_op_message(c, "zip_open_failed: %s", strerror(errno ? errno : EINVAL));
        rc = AVA1_ERR_IO;
        goto out;
    }
    x->zsize = (uint64_t)st.st_size;
    if ((r = zip_find_dir(rd_at, x, x->zsize, &dir)) != 0) {
        ava1_op_message(c, r == -2 ? "zip_split_archive" : "zip_not_a_zip");
        rc = r == -3 ? AVA1_ERR_IO : AVA1_ERR_PROTOCOL;
        goto out;
    }
    ava1_op_message(c, "checking");
    if ((rc = check_all(x, &dir, &files, &bytes)) != AVA1_STATUS_OK) goto out;
    /* The folder (made if missing), then room for everything plus the drive's small margin. */
    if ((r = mkdir(x->dest, 0777)) != 0 && errno != EEXIST) {
        ava1_op_message(c, "zip_mkdir_failed: %s", strerror(errno));
        rc = AVA1_ERR_IO;
        goto out;
    }
    if (lstat(x->dest, &st) != 0 || !S_ISDIR(st.st_mode)) {
        ava1_op_message(c, "zip_dest_not_a_folder");
        rc = AVA1_ERR_PATH;
        goto out;
    }
    if (statvfs(x->dest, &vfs) == 0) {
        uint64_t bs = (uint64_t)(vfs.f_frsize ? vfs.f_frsize : vfs.f_bsize);
        uint64_t total = (uint64_t)vfs.f_blocks * bs;
        room = (int64_t)vfs.f_bavail > 0 ? (uint64_t)vfs.f_bavail * bs : 0;
        reserve = total / 64 < RESERVE_CAP ? total / 64 : RESERVE_CAP;
        if (reserve > room || bytes > room - reserve) {
            ava1_op_message(c, "zip_no_space: needs %llu bytes, %llu free", (unsigned long long)bytes,
                            (unsigned long long)room);
            rc = AVA1_ERR_NO_SPACE;
            goto out;
        }
    }
    ava1_op_set_total(c, files, bytes);
    ava1_op_message(c, "extracting");
    pos = dir.cd_offset;
    end = dir.cd_offset + dir.cd_size;
    left = bytes; /* a zip changed after the check pass cannot write more than was checked */
    for (i = 0; i < dir.entries && rc == AVA1_STATUS_OK; i++) {
        char path[X_PATH_MAX + 260];
        if (ava1_op_cancelled(c)) {
            rc = AVA1_ERR_CANCELLED;
            break;
        }
        /* Checked again as in pass one: the zip may have changed since. */
        if (zip_next_entry(rd_at, x, &pos, end, &e) != 0 || zip_entry_refusal(&e) != NULL ||
            target(x, e.name, path, sizeof path) != 0) {
            ava1_op_message(c, "zip_damaged: the list of files");
            rc = AVA1_ERR_IO;
            break;
        }
        if (e.is_dir) {
            int er = make_dirs(x, path, 1);
            if (er) {
                ava1_op_message(c, "zip_mkdir_failed: %s: %s", e.name, strerror(er));
                rc = AVA1_ERR_IO;
            }
            continue;
        }
        if (e.usize > left) {
            ava1_op_message(c, "zip_damaged: %s", e.name);
            rc = AVA1_ERR_IO;
            break;
        }
        left -= e.usize;
        rc = write_entry(x, &e, path);
        if (rc == AVA1_STATUS_OK) {
            ava1_op_add(c, 1, 0);
            done++;
        }
    }
    if (rc == AVA1_ERR_CANCELLED) ava1_op_message(c, "cancelled");
out:
    if (rc != AVA1_STATUS_OK && rc != AVA1_ERR_CANCELLED)
        fprintf(stderr, "[files] unzip into %.300s: status %d, %llu files done\n", x->dest, rc, (unsigned long long)done);
    if (x->zfd >= 0) close(x->zfd);
    if (x->out_fd >= 0) close(x->out_fd);
    free(x);
    (void)__atomic_sub_fetch(&g_live, 1, __ATOMIC_ACQ_REL);
    return rc;
}

void zip_extract_register(void) { (void)ava1_op_register(AVA1_JOB_OP_ARCHIVE_EXTRACT, op_extract, NULL); }
