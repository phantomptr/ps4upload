/* Console snapshots: see backup.h. After PS5Upload's backup.c. */
#include "backup.h"

#include "dir_next.h"

#include <ctype.h>
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/types.h>
#include <time.h>
#include <unistd.h>

#include "config.h"
#include "path_hold.h"
#include "path_policy.h"
#include "room.h"

#define BK_PATH 1024
#define BK_BUF 65536u
/* A flattened name longer than this is cut to its tail (a file name is at most 255 bytes). */
#define BK_FLAT_MAX 200
#define BK_NAME_TRIES 100000
#define BK_FOLDER_TRIES 120 /* snapshots of one tag within a second take the next free one */
#define BK_LINE_CAP 4096
#define BK_MEASURE_MS 30000u /* a source that takes longer to measure is copied without */

static const char *g_root = PS4UPLOAD_ROOT "/backups";
/* In a snapshot's folder until all of it is kept: one with files that failed, or that was cut off,
 * keeps it. */
#define BK_PARTIAL ".partial"
#ifdef BACKUP_HOST_TEST
void backup_test_root(const char *root) { g_root = root; }
static int g_fail_reads;
void backup_test_fail_reads(int on) { g_fail_reads = on; }
static struct dirent *next_entry(DIR *d) {
    struct dirent *e = readdir(d);
    if (!e || !g_fail_reads || e->d_name[0] == '.') return e;
    errno = EIO;
    return NULL;
}
#else
static struct dirent *next_entry(DIR *d) { return readdir(d); }
#endif

/* One snapshot, restore, list or delete at a time. */
static pthread_mutex_t g_lock = PTHREAD_MUTEX_INITIALIZER;

static int stopped(const backup_hooks_t *h) { return h && h->cancelled && h->cancelled(h->ctx); }
static void said(const backup_hooks_t *h, uint64_t files, uint64_t bytes) {
    if (h && h->progress) h->progress(h->ctx, files, bytes);
}

int backup_validate_tag(const char *tag) {
    size_t i;
    if (!tag || !tag[0]) return -1;
    for (i = 0; tag[i]; i++) {
        unsigned char c = (unsigned char)tag[i];
        if (i >= 32 || !(c < 0x80 && (isalnum(c) || c == '-' || c == '_'))) return -1;
    }
    return 0;
}

/* What a snapshot folder is named: a Unix time. */
static int is_time_name(const char *s) {
    size_t i;
    for (i = 0; s[i]; i++)
        if (s[i] < '0' || s[i] > '9') return 0;
    return i > 0 && i <= 18;
}

/* A restore may write here: the same rule as Files' changes. */
static int may_change(const char *p) { return path_may_write(p) && !path_in_saves(p) && !path_tree_op_refused(p); }

static int under(const char *p, const char *root) {
    size_t n = strlen(root);
    return strncmp(p, root, n) == 0 && (p[n] == 0 || p[n] == '/');
}

static int make_dirs(const char *path) {
    char tmp[BK_PATH];
    char *p;
    size_t n = strlen(path);
    if (n >= sizeof tmp) return -1;
    memcpy(tmp, path, n + 1);
    for (p = tmp + 1; *p; p++) {
        if (*p != '/') continue;
        *p = 0;
        (void)mkdir(tmp, 0777);
        *p = '/';
    }
    return mkdir(tmp, 0777) == 0 || errno == EEXIST ? 0 : -1;
}

/* Copies a plain file through a temporary name beside dst: 0, or BACKUP_*. */
static int copy_file(const char *src, const char *dst, const backup_hooks_t *h, uint64_t *bytes) {
    char tmp[BK_PATH + 32];
    struct stat st;
    uint8_t *buf;
    int in, out = -1, rc = BACKUP_FAILED;
    *bytes = 0;
    if (snprintf(tmp, sizeof tmp, "%s.ps4upload.bak", dst) >= (int)sizeof tmp) return BACKUP_FAILED;
    if (!(buf = malloc(BK_BUF))) return BACKUP_FAILED;
    in = open(src, O_RDONLY | O_NOFOLLOW | O_NONBLOCK);
    if (in < 0 || fstat(in, &st) != 0 || !S_ISREG(st.st_mode)) goto out;
    (void)unlink(tmp); /* one a stop left behind */
    out = open(tmp, O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW, 0600);
    if (out < 0) {
        if (errno == ENOSPC) rc = BACKUP_NO_SPACE;
        goto out;
    }
    for (;;) {
        ssize_t n, w;
        size_t done = 0;
        if (stopped(h)) {
            rc = BACKUP_CANCELLED;
            goto out;
        }
        n = read(in, buf, BK_BUF);
        if (n < 0 && errno == EINTR) continue;
        if (n < 0) goto out;
        if (n == 0) break;
        while (done < (size_t)n) {
            w = write(out, buf + done, (size_t)n - done);
            if (w < 0 && errno == EINTR) continue;
            if (w <= 0) {
                if (w < 0 && errno == ENOSPC) rc = BACKUP_NO_SPACE;
                goto out;
            }
            done += (size_t)w;
        }
        *bytes += (uint64_t)n;
        said(h, 0, (uint64_t)n);
    }
    (void)fchmod(out, st.st_mode & 0777);
    /* On the drive before it takes the old file's place. */
    if (fsync(out) != 0) {
        if (errno == ENOSPC) rc = BACKUP_NO_SPACE;
        goto out;
    }
    close(out);
    out = -1;
    if (rename(tmp, dst) != 0) {
        (void)unlink(tmp);
        goto out;
    }
    rc = BACKUP_OK;
out:
    if (in >= 0) close(in);
    if (out >= 0) {
        close(out);
        (void)unlink(tmp);
    }
    free(buf);
    return rc;
}

/* A snapshot's folder, emptied and removed. Only plain files are in one; a folder in it stays. */
static int remove_snapshot(const char *dir) {
    char child[BK_PATH];
    struct dirent *e;
    struct stat st;
    DIR *d;
    int rc = 0;
    if (lstat(dir, &st) != 0 || !S_ISDIR(st.st_mode) || !(d = opendir(dir))) return -1;
    while ((e = readdir(d))) {
        if (!strcmp(e->d_name, ".") || !strcmp(e->d_name, "..")) continue;
        if (snprintf(child, sizeof child, "%s/%s", dir, e->d_name) >= (int)sizeof child || unlink(child) != 0) rc = -1;
    }
    closedir(d);
    return rmdir(dir) == 0 ? rc : -1;
}

/* The name `src` is kept under, and that file's path: 0, or -1 when it cannot be kept. Two paths
 * can flatten to one name ("a/b_c", "a_b/c"): "~<n>" is added until the name is free, so neither
 * file is kept over the other. A path with a line break cannot be a manifest line. */
static int kept_name(const char *snap, const char *src, char *name, size_t ncap, char *dst, size_t dcap) {
    char flat[BK_PATH];
    const char *base = flat;
    size_t i = 0, len;
    struct stat st;
    int k;
    if (strchr(src, '\n') || strchr(src, '\r')) return -1;
    while (*src == '/') src++;
    for (; src[i] && i + 1 < sizeof flat; i++) flat[i] = src[i] == '/' || src[i] == '\t' ? '_' : src[i];
    flat[i] = 0;
    len = i;
    if (len == 0) return -1;
    if (len > BK_FLAT_MAX) base = flat + (len - BK_FLAT_MAX);
    for (k = 0; k < BK_NAME_TRIES; k++) {
        int n = k == 0 ? snprintf(name, ncap, "%s", base) : snprintf(name, ncap, "%s~%d", base, k);
        if (n < 0 || (size_t)n >= ncap) return -1;
        if (strcmp(name, ".manifest") == 0 || strcmp(name, BK_PARTIAL) == 0) continue;
        n = snprintf(dst, dcap, "%s/%s", snap, name);
        if (n < 0 || (size_t)n >= dcap) return -1;
        if (lstat(dst, &st) != 0) return errno == ENOENT ? 0 : -1;
    }
    return -1;
}

static int keep_one(const char *snap, const char *src, const backup_hooks_t *h, backup_result_t *r) {
    char name[512], dst[BK_PATH], mpath[BK_PATH];
    uint64_t n;
    FILE *f = NULL;
    int rc, ok, fd;
    if (kept_name(snap, src, name, sizeof name, dst, sizeof dst) != 0) {
        r->failed++;
        return BACKUP_OK;
    }
    rc = copy_file(src, dst, h, &n);
    if (rc == BACKUP_CANCELLED || rc == BACKUP_NO_SPACE) return rc;
    if (rc != BACKUP_OK) {
        r->failed++;
        return BACKUP_OK;
    }
    snprintf(mpath, sizeof mpath, "%s/.manifest", snap);
    /* Made readable to all, writable by the helper alone (never world-writable). */
    fd = open(mpath, O_WRONLY | O_CREAT | O_APPEND, 0644);
    ok = fd >= 0 && (f = fdopen(fd, "a")) != NULL;
    if (fd >= 0 && !f) close(fd);
    if (f) {
        if (fprintf(f, "%s\t%s\n", name, src) < 0) ok = 0;
        if (fclose(f) != 0) ok = 0;
    }
    /* A file the manifest does not name can never be put back: the snapshot is no good. */
    if (!ok) return BACKUP_NO_SPACE;
    r->files++;
    r->bytes += n;
    said(h, 1, 0);
    return BACKUP_OK;
}

static int keep_tree(const char *snap, const char *dir, int depth, dev_t dev, const backup_hooks_t *h,
                     backup_result_t *r) {
    char child[BK_PATH];
    struct dirent *e;
    struct stat st;
    DIR *d;
    int rc = BACKUP_OK;
    if (depth > BACKUP_MAX_DEPTH) { /* left out, so the snapshot is not a complete one */
        r->failed++;
        return BACKUP_OK;
    }
    if (!(d = opendir(dir))) {
        r->failed++;
        return BACKUP_OK;
    }
    while (rc == BACKUP_OK) {
        errno = 0; /* a drive pulled out ends the list as its end does, but for this */
        if (!(e = next_entry(d))) {
            if (errno) r->failed++;
            break;
        }
        if (!strcmp(e->d_name, ".") || !strcmp(e->d_name, "..")) continue;
        if (stopped(h)) {
            rc = BACKUP_CANCELLED;
            break;
        }
        if (snprintf(child, sizeof child, "%s/%s", dir, e->d_name) >= (int)sizeof child || lstat(child, &st) != 0) {
            r->failed++;
            continue;
        }
        if (path_in_protected(child)) continue;
        if (S_ISDIR(st.st_mode)) {
            if (st.st_dev == dev) rc = keep_tree(snap, child, depth + 1, dev, h, r);
        } else if (S_ISREG(st.st_mode)) {
            rc = keep_one(snap, child, h, r);
        }
    }
    closedir(d);
    return rc;
}

static int is_partial(const char *snap) {
    char p[BK_PATH + 64];
    struct stat st;
    return snprintf(p, sizeof p, "%s/" BK_PARTIAL, snap) < (int)sizeof p && lstat(p, &st) == 0;
}

/* Keeps the newest BACKUPS_KEEP_PER_TAG of a tag; the one just made always stays, whatever the
 * clock says of it. Partial ones go first; one that is itself `partial` pushes out only those, so
 * at most one is kept beside the whole ones. */
static void prune(const char *tagdir, int64_t keep, int partial) {
    char path[BK_PATH];
    for (;;) {
        DIR *d = opendir(tagdir);
        struct dirent *e;
        long long oldest = 0;
        int count = 0, have = 0, have_partial = 0, err;
        if (!d) return;
        while ((e = dir_next(d, &err)) != NULL) {
            long long ts;
            int part;
            if (!is_time_name(e->d_name)) continue;
            count++;
            ts = atoll(e->d_name);
            if (ts == keep) continue;
            snprintf(path, sizeof path, "%s/%lld", tagdir, ts);
            part = is_partial(path);
            if (!have || part > have_partial || (part == have_partial && ts < oldest)) {
                oldest = ts;
                have = 1;
                have_partial = part;
            }
        }
        closedir(d);
        if (err) return; /* the oldest may be among those that were not read */
        if (count <= BACKUPS_KEEP_PER_TAG || !have || (partial && !have_partial)) return;
        snprintf(path, sizeof path, "%s/%lld", tagdir, oldest);
        if (remove_snapshot(path) != 0) return; /* it would come round for ever */
    }
}

int backup_snapshot(const char *tag, const char *src, const backup_hooks_t *h, backup_result_t *out) {
    char tagdir[BK_PATH], snap[BK_PATH + 32], mark[BK_PATH + 64], real[PATH_MAX], real_root[PATH_MAX];
    struct stat st;
    long long stamp;
    uint64_t need, total, avail;
    int i, fd, held = 0, rc = BACKUP_FAILED;
    memset(out, 0, sizeof *out);
    if (backup_validate_tag(tag) != 0 || !may_change(src)) return BACKUP_REFUSED;
    if (lstat(src, &st) != 0 || (!S_ISDIR(st.st_mode) && !S_ISREG(st.st_mode))) return BACKUP_FAILED;
    pthread_mutex_lock(&g_lock);
    snprintf(tagdir, sizeof tagdir, "%s/%s", g_root, tag);
    if (make_dirs(tagdir) != 0) {
        rc = errno == ENOSPC ? BACKUP_NO_SPACE : BACKUP_FAILED;
        goto unlock;
    }
    /* Never the snapshots themselves, nor a folder they are in. */
    if (!realpath(src, real) || !realpath(g_root, real_root) || under(real, real_root) || under(real_root, real)) {
        rmdir(tagdir);
        rc = BACKUP_REFUSED;
        goto unlock;
    }
    if ((held = path_hold(src, HOLD_USE)) == 0) {
        rmdir(tagdir);
        rc = BACKUP_BUSY;
        goto unlock;
    }
    if (room_of(src, BK_MEASURE_MS, 1, &need) == 0 && room_on(tagdir, &total, &avail) == 0 && !room_fits(need, total, avail)) {
        rmdir(tagdir);
        rc = BACKUP_NO_SPACE;
        goto unlock;
    }
    /* A folder this call made: what a stop removes below can only be this snapshot. */
    stamp = (long long)time(NULL);
    for (i = 0; i < BK_FOLDER_TRIES; i++, stamp++) {
        snprintf(snap, sizeof snap, "%s/%lld", tagdir, stamp);
        if (mkdir(snap, 0777) == 0) break;
        if (errno != EEXIST) {
            i = BK_FOLDER_TRIES;
            break;
        }
    }
    if (i == BK_FOLDER_TRIES) {
        rmdir(tagdir);
        goto unlock;
    }
    out->timestamp = stamp;
    snprintf(mark, sizeof mark, "%s/" BK_PARTIAL, snap);
    fd = open(mark, O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW, 0644);
    if (fd < 0) rc = errno == ENOSPC ? BACKUP_NO_SPACE : BACKUP_FAILED;
    else {
        close(fd);
        rc = S_ISDIR(st.st_mode) ? keep_tree(snap, src, 0, st.st_dev, h, out) : keep_one(snap, src, h, out);
    }
    if (rc == BACKUP_OK && stopped(h)) rc = BACKUP_CANCELLED;
    if (rc == BACKUP_OK && out->files == 0) rc = BACKUP_FAILED;
    if (rc == BACKUP_OK) {
        prune(tagdir, stamp, out->failed > 0 || unlink(mark) != 0);
    } else { /* half a snapshot is worse than none */
        (void)remove_snapshot(snap);
        (void)rmdir(tagdir);
    }
unlock:
    path_let_go(held);
    pthread_mutex_unlock(&g_lock);
    return rc;
}

/* The folder all of a manifest's files go into, for the time of a restore: 0, or -1 when it names none. */
static int all_into(FILE *f, char *line, char *dir, size_t cap) {
    size_t n = 0;
    int first = 1;
    while (fgets(line, BK_LINE_CAP, f)) {
        char *p = strchr(line, '\t'), *slash;
        size_t i = 0;
        if (!p || *++p != '/' || !(slash = strrchr(p, '/')) || (size_t)(slash - p) >= cap) continue;
        *slash = 0;
        if (first) {
            n = strlen(p);
            memcpy(dir, p, n + 1);
            first = 0;
            continue;
        }
        while (i < n && p[i] == dir[i]) i++;
        if (i == n && (p[i] == 0 || p[i] == '/')) continue;
        if (!(p[i] == 0 && dir[i] == '/'))
            while (i > 0 && dir[i] != '/') i--; /* back to a whole name */
        n = i;
        dir[n] = 0;
    }
    rewind(f);
    return n > 0 ? 0 : -1;
}

int backup_restore(const char *tag, int64_t timestamp, const backup_hooks_t *h, backup_result_t *out) {
    char snap[BK_PATH], path[BK_PATH + 512], parent[BK_PATH], *line;
    FILE *f;
    int rc = BACKUP_OK, held = 0;
    memset(out, 0, sizeof *out);
    if (backup_validate_tag(tag) != 0 || timestamp <= 0) return BACKUP_REFUSED;
    if (!(line = malloc(BK_LINE_CAP))) return BACKUP_FAILED;
    pthread_mutex_lock(&g_lock);
    out->timestamp = timestamp;
    snprintf(snap, sizeof snap, "%s/%s/%lld", g_root, tag, (long long)timestamp);
    snprintf(path, sizeof path, "%s/.manifest", snap);
    if (!(f = fopen(path, "r"))) {
        rc = BACKUP_FAILED;
        goto unlock;
    }
    /* Not moved, deleted or ejected meanwhile: files put back on a drive that has just gone would land in
     * the empty folder it leaves. */
    if (all_into(f, line, parent, sizeof parent) == 0 && (held = path_hold(parent, HOLD_INTO)) == 0) rc = BACKUP_BUSY;
    while (rc == BACKUP_OK && fgets(line, BK_LINE_CAP, f)) {
        size_t len = strlen(line);
        char *orig, *slash;
        uint64_t n;
        if (len == BK_LINE_CAP - 1 && line[len - 1] != '\n') { /* never used in part */
            int ch;
            while ((ch = fgetc(f)) != EOF && ch != '\n') {}
            out->skipped++;
            continue;
        }
        while (len > 0 && (line[len - 1] == '\n' || line[len - 1] == '\r')) line[--len] = 0;
        if (len == 0) continue;
        if (!(orig = strchr(line, '\t'))) {
            out->skipped++;
            continue;
        }
        *orig++ = 0;
        /* The manifest is a file anyone can edit: the name must be one inside this snapshot, the
         * path one a restore may write. */
        if (!line[0] || strchr(line, '/') || !strcmp(line, ".") || !strcmp(line, "..") ||
            strlen(orig) >= sizeof parent || !may_change(orig) ||
            snprintf(path, sizeof path, "%s/%s", snap, line) >= (int)sizeof path) {
            out->skipped++;
            continue;
        }
        snprintf(parent, sizeof parent, "%s", orig); /* fits: measured above */
        if ((slash = strrchr(parent, '/')) && slash != parent) {
            *slash = 0;
            (void)make_dirs(parent);
        }
        switch (copy_file(path, orig, h, &n)) {
        case BACKUP_OK:
            out->files++;
            out->bytes += n;
            said(h, 1, 0);
            break;
        case BACKUP_CANCELLED: rc = BACKUP_CANCELLED; break; /* what was put back stays */
        case BACKUP_NO_SPACE: rc = BACKUP_NO_SPACE; break;
        default: out->failed++;
        }
    }
    path_let_go(held);
    fclose(f);
unlock:
    pthread_mutex_unlock(&g_lock);
    free(line);
    return rc;
}

int backup_delete(const char *tag, int64_t timestamp) {
    char dir[BK_PATH];
    int rc;
    if (backup_validate_tag(tag) != 0 || timestamp <= 0) return BACKUP_REFUSED;
    pthread_mutex_lock(&g_lock);
    snprintf(dir, sizeof dir, "%s/%s/%lld", g_root, tag, (long long)timestamp);
    rc = remove_snapshot(dir);
    snprintf(dir, sizeof dir, "%s/%s", g_root, tag);
    (void)rmdir(dir); /* only when it is empty now */
    pthread_mutex_unlock(&g_lock);
    return rc;
}

/* One snapshot's manifest lines and the size of its files. */
static void measure(const char *snap, int *files, uint64_t *bytes) {
    char path[BK_PATH + 64], ln[512];
    struct dirent *e;
    struct stat st;
    FILE *f;
    DIR *d;
    *files = 0;
    *bytes = 0;
    snprintf(path, sizeof path, "%s/.manifest", snap);
    if ((f = fopen(path, "r"))) {
        while (fgets(ln, sizeof ln, f)) { /* a longer line still counts once */
            size_t n = strlen(ln);
            if (n && ln[n - 1] == '\n') (*files)++;
        }
        fclose(f);
    }
    if (!(d = opendir(snap))) return;
    while ((e = readdir(d))) {
        if (!strcmp(e->d_name, ".") || !strcmp(e->d_name, "..") || !strcmp(e->d_name, ".manifest")) continue;
        if (snprintf(path, sizeof path, "%s/%s", snap, e->d_name) < (int)sizeof path && lstat(path, &st) == 0 &&
            S_ISREG(st.st_mode))
            *bytes += (uint64_t)st.st_size;
    }
    closedir(d);
}

int backup_list(const char *tag_filter, char *buf, size_t cap) {
    static const char head[] = "{\"snapshots\":[", tail[] = "]}", cut[] = "],\"truncated\":true}";
    size_t n = sizeof head - 1;
    int first = 1, full = 0;
    struct dirent *te;
    DIR *root;
    if (cap < sizeof head + sizeof cut) return -1;
    memcpy(buf, head, sizeof head);
    pthread_mutex_lock(&g_lock);
    root = opendir(g_root);
    while (root && !full && (te = readdir(root))) {
        char tagdir[BK_PATH - 64];
        struct dirent *se;
        DIR *td;
        if (backup_validate_tag(te->d_name) != 0) continue;
        if (tag_filter && tag_filter[0] && strcmp(te->d_name, tag_filter) != 0) continue;
        snprintf(tagdir, sizeof tagdir, "%s/%.32s", g_root, te->d_name);
        if (!(td = opendir(tagdir))) continue;
        while (!full && (se = readdir(td))) {
            char snap[BK_PATH], ent[192];
            uint64_t bytes;
            int files, len;
            if (!is_time_name(se->d_name)) continue;
            snprintf(snap, sizeof snap, "%s/%.18s", tagdir, se->d_name);
            measure(snap, &files, &bytes);
            len = snprintf(ent, sizeof ent, "%s{\"tag\":\"%.32s\",\"timestamp\":%lld,\"files\":%d,\"bytes\":%llu%s}",
                           first ? "" : ",", te->d_name, atoll(se->d_name), files, (unsigned long long)bytes,
                           is_partial(snap) ? ",\"partial\":true" : "");
            if (len < 0 || (size_t)len >= sizeof ent || n + (size_t)len + sizeof cut > cap) {
                full = 1;
                break;
            }
            memcpy(buf + n, ent, (size_t)len);
            n += (size_t)len;
            first = 0;
        }
        closedir(td);
    }
    if (root) closedir(root);
    pthread_mutex_unlock(&g_lock);
    strcpy(buf + n, full ? cut : tail);
    return (int)(n + (full ? sizeof cut : sizeof tail) - 1);
}

#ifndef BACKUP_HOST_TEST
#include "apps.h"
#include "ava1_app_gen.h"
#include "ava1_op.h"
#include "json_lite.h"

static int op_stopped(void *ctx) { return ava1_op_cancelled(ctx); }
static void op_said(void *ctx, uint64_t files, uint64_t bytes) { ava1_op_add(ctx, files, bytes); }

/* `arg` is NULL for a snapshot, anything else for a restore. */
static int op_backup(void *arg, ava1_op_ctx_t *c, const uint8_t *args, size_t n) {
    backup_hooks_t h = { op_stopped, op_said, c };
    backup_result_t r;
    char tag[40], path[BK_PATH], out[256];
    long long ts = 0;
    const char *js = (const char *)args;
    int rc, len;
    if (apps_json_str(js, n, "tag", tag, sizeof tag) != 0 ||
        (arg ? apps_json_int(js, n, "timestamp", &ts) != 0 : json_lite_str(js, n, "path", path, sizeof path) != 1)) {
        ava1_op_message(c, "backup_bad_request");
        return AVA1_ERR_PROTOCOL;
    }
    (void)json_lite_bool;
    if (!arg) {
        len = (int)strlen(path);
        while (len > 1 && path[len - 1] == '/') path[--len] = 0;
    }
    rc = arg ? backup_restore(tag, ts, &h, &r) : backup_snapshot(tag, path, &h, &r);
    if ((rc != BACKUP_OK && rc != BACKUP_CANCELLED) || r.failed || (rc == BACKUP_OK && arg && r.files == 0))
        fprintf(stderr, "[backup] %s %s: result %d, %d files, %d failed, %d skipped\n", arg ? "put back" : "copy", tag, rc,
                r.files, r.failed, r.skipped);
    switch (rc) {
    case BACKUP_OK: break;
    case BACKUP_CANCELLED: ava1_op_message(c, "cancelled"); return AVA1_ERR_CANCELLED;
    case BACKUP_NO_SPACE: ava1_op_message(c, "backup_no_space"); return AVA1_ERR_NO_SPACE;
    case BACKUP_BUSY: ava1_op_message(c, "backup_in_use_errno_%d", EBUSY); return AVA1_ERR_BUSY;
    case BACKUP_REFUSED: ava1_op_message(c, "backup_path_not_allowed"); return AVA1_ERR_PATH;
    default: ava1_op_message(c, "%s", arg ? "backup_not_found" : "backup_nothing_copied"); return AVA1_ERR_IO;
    }
    if (arg && r.files == 0) {
        ava1_op_message(c, "backup_nothing_restored");
        return AVA1_ERR_IO;
    }
    len = snprintf(out, sizeof out,
                   "{\"ok\":true,\"tag\":\"%s\",\"timestamp\":%lld,\"files\":%d,\"bytes\":%llu,\"skipped\":%d,"
                   "\"failed\":%d}",
                   tag, (long long)r.timestamp, r.files, (unsigned long long)r.bytes, r.skipped, r.failed);
    return ava1_op_set_result(c, out, (size_t)len) == 0 ? AVA1_STATUS_OK : AVA1_ERR_INTERNAL;
}

int backup_list_rpc(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len) {
    char tag[40];
    int n;
    if (apps_json_str(body, len, "tag", tag, sizeof tag) != 0) tag[0] = 0;
    n = backup_list(tag, (char *)out, cap);
    if (n < 0) return -1;
    *out_len = (size_t)n;
    return 0;
}

int backup_delete_rpc(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len) {
    char tag[40];
    long long ts;
    int n, rc = BACKUP_REFUSED;
    if (apps_json_str(body, len, "tag", tag, sizeof tag) == 0 && apps_json_int(body, len, "timestamp", &ts) == 0)
        rc = backup_delete(tag, ts);
    n = snprintf((char *)out, cap, "%s",
                 rc == 0                  ? "{\"ok\":true}"
                 : rc == BACKUP_REFUSED ? "{\"ok\":false,\"err\":\"bad_request\"}"
                                        : "{\"ok\":false,\"err\":\"not_found\"}");
    if (n < 0 || (size_t)n >= cap) return -1;
    *out_len = (size_t)n;
    return 0;
}

void backup_register(void) {
    static int restore;
    (void)ava1_op_register_ex(AVA1_JOB_OP_BACKUP_SNAPSHOT, op_backup, NULL, AVA1_OP_ONCE);
    (void)ava1_op_register_ex(AVA1_JOB_OP_BACKUP_RESTORE, op_backup, &restore, AVA1_OP_ONCE);
}
#endif
