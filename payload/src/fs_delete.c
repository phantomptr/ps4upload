/* job.run DELETE: see fs_delete.h.
 *
 * Refused: anything path_may_write refuses (outside the writable roots, a root itself, the key
 * folders), any folder holding one, and a mount point (a drive's own folder). The sign-in backup,
 * PS4Upload Play's folder and the saved shares go only as a whole (path_whole_delete_ok). The walk
 * never follows a link and never enters another device. A partial failure names its first path.
 * One more place: a screenshot or clip in the PS4's own storage (path_capture_delete_ok), and its
 * small picture there: a regular file only, on the same drive as its folder, never a folder. */
#include "fs_delete.h"

#include <dirent.h>
#include <errno.h>
#include <limits.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

#include "ava1_app_gen.h"
#include "ava1_op.h"
#include "dir_next.h"
#include "path_hold.h"
#include "path_policy.h"
#include "settle.h"
#include "text_name.h"

#define DEL_PATH_MAX 1024
#define DEL_MAX_DEPTH 96

/* The string value of "key" in a flat JSON object: 1 found, 0 absent or malformed. Escapes
 * \" \\ \/ \n \t only; a \u escape is refused (the engine sends UTF-8 as is). */
static int json_str(const char *js, size_t n, const char *key, char *out, size_t cap) {
    char needle[40];
    const char *p, *end = js + n;
    size_t o = 0, kl;
    if (snprintf(needle, sizeof needle, "\"%s\"", key) >= (int)sizeof needle) return 0;
    kl = strlen(needle);
    for (p = js; p + kl <= end; p++) {
        if (memcmp(p, needle, kl) != 0) continue;
        p += kl;
        while (p < end && (*p == ' ' || *p == '\t' || *p == '\n' || *p == '\r')) p++;
        if (p >= end || *p != ':') return 0;
        p++;
        while (p < end && (*p == ' ' || *p == '\t' || *p == '\n' || *p == '\r')) p++;
        if (p >= end || *p != '"') return 0;
        for (p++; p < end && *p != '"'; p++) {
            char c = *p;
            if (c == '\\') {
                if (++p >= end) return 0;
                switch (*p) {
                case '"': c = '"'; break;
                case '\\': c = '\\'; break;
                case '/': c = '/'; break;
                case 'n': c = '\n'; break;
                case 't': c = '\t'; break;
                default: return 0;
                }
            }
            if (c == 0 || o + 1 >= cap) return 0;
            out[o++] = c;
        }
        if (p >= end) return 0;
        out[o] = 0;
        return 1;
    }
    return 0;
}

typedef struct {
    ava1_op_ctx_t *c;
    dev_t dev;
    char path[DEL_PATH_MAX + 260];
    char first[160];
    int first_err;
    uint64_t failed;
} del_t;

static void fail(del_t *d, int err) {
    if (d->failed++ == 0) {
        snprintf(d->first, sizeof d->first, "%.159s", d->path);
        d->first_err = err;
    }
}

/* Removes d->path (lstat'd as st). The path buffer is extended and restored in place. */
static void remove_tree(del_t *d, const struct stat *st, int depth) {
    if (ava1_op_cancelled(d->c)) return;
    if (!S_ISDIR(st->st_mode)) {
        if (unlink(d->path) != 0) fail(d, errno);
        else ava1_op_add(d->c, 1, S_ISREG(st->st_mode) ? (uint64_t)st->st_size : 0);
        return;
    }
    if (st->st_dev != d->dev) { /* another drive mounted inside: never entered */
        fail(d, EXDEV);
        return;
    }
    if (depth >= DEL_MAX_DEPTH) {
        fail(d, ELOOP);
        return;
    }
    {
        size_t base = strlen(d->path);
        DIR *dir = opendir(d->path);
        struct dirent *e;
        int err;
        if (!dir) {
            fail(d, errno);
            return;
        }
        while ((e = dir_next(dir, &err)) != NULL) {
            struct stat cst;
            const char *nm = e->d_name;
            if (nm[0] == '.' && (nm[1] == 0 || (nm[1] == '.' && nm[2] == 0))) continue;
            if (ava1_op_cancelled(d->c)) break;
            if (base + 1 + strlen(nm) >= sizeof d->path) {
                fail(d, ENAMETOOLONG);
                continue;
            }
            d->path[base] = '/';
            strcpy(d->path + base + 1, nm);
            if (lstat(d->path, &cst) != 0) fail(d, errno);
            else remove_tree(d, &cst, depth + 1);
            d->path[base] = 0;
        }
        closedir(dir);
        if (ava1_op_cancelled(d->c)) return;
        if (err) { /* the folder is not empty then: say what really stopped it */
            fail(d, err);
            return;
        }
        if (rmdir(d->path) != 0) fail(d, errno);
        else ava1_op_add(d->c, 1, 0);
    }
}

static int op_delete(void *arg, ava1_op_ctx_t *c, const uint8_t *args, size_t n) {
    del_t *d;
    struct stat st, pst;
    char parent[DEL_PATH_MAX];
    size_t len;
    char *slash;
    int rc = AVA1_STATUS_OK, capture = 0, held = 0;
    (void)arg;
    if (!(d = calloc(1, sizeof *d))) {
        ava1_op_message(c, "fs_delete_oom");
        return AVA1_ERR_INTERNAL;
    }
    d->c = c;
    if (!json_str((const char *)args, n, "path", d->path, DEL_PATH_MAX) || !d->path[0]) {
        ava1_op_message(c, "fs_delete_missing_path");
        rc = AVA1_ERR_PROTOCOL;
        goto out;
    }
    len = strlen(d->path);
    while (len > 1 && d->path[len - 1] == '/') d->path[--len] = 0;
    if (!path_may_write(d->path) && path_capture_delete_ok(d->path)) capture = 1;
    else if (!path_whole_delete_ok(d->path) &&
             (!path_may_write(d->path) || path_tree_op_refused(d->path) || path_in_saves(d->path))) {
        ava1_op_message(c, "fs_delete_path_not_allowed");
        rc = AVA1_ERR_PATH;
        goto out;
    }
    if (lstat(d->path, &st) != 0) {
        if (errno != ENOENT) {
            ava1_op_message(c, "fs_delete_stat_errno_%d", errno);
            rc = AVA1_ERR_IO;
        } else if (text_name_only_shown(d->path)) {
            /* fs.list shows such a file with '?' in its name: it is there, under a name no app can
             * send. Its folder can be deleted, and it goes with that. */
            ava1_op_message(c, "fs_delete_name_not_text: %s: delete the folder it is in", d->path);
            rc = AVA1_ERR_PATH;
        }
        goto out; /* already gone: done */
    }
    if (capture && !S_ISREG(st.st_mode)) {
        ava1_op_message(c, "fs_delete_capture_not_a_file");
        rc = AVA1_ERR_PATH;
        goto out;
    }
    snprintf(parent, sizeof parent, "%.1023s", d->path);
    slash = strrchr(parent, '/');
    if (slash == parent) parent[1] = 0;
    else if (slash) *slash = 0;
    if (stat(parent, &pst) != 0 || ((S_ISDIR(st.st_mode) || capture) && pst.st_dev != st.st_dev)) {
        ava1_op_message(c, "fs_delete_path_is_mount_point");
        rc = AVA1_ERR_PATH;
        goto out;
    }
    d->dev = st.st_dev;
    if ((held = path_hold(d->path, HOLD_TAKE)) == 0) {
        ava1_op_message(c, "fs_delete_in_use_errno_%d", EBUSY);
        rc = AVA1_ERR_BUSY;
        goto out;
    }
    ava1_op_message(c, "deleting");
    (void)settle_uploads(d->path);
    remove_tree(d, &st, 0);
    if (ava1_op_cancelled(c)) {
        ava1_op_message(c, "cancelled");
        rc = AVA1_ERR_CANCELLED;
    } else if (d->failed) {
        ava1_op_message(c, "fs_delete_partial: %s: %s (%llu left)", d->first, strerror(d->first_err),
                        (unsigned long long)d->failed);
        rc = AVA1_ERR_IO;
    }
out:
    path_let_go(held);
    if (rc != AVA1_STATUS_OK && rc != AVA1_ERR_CANCELLED)
        fprintf(stderr, "[files] delete %.300s: status %d, %llu left%s%s%s%s\n", d->path, rc, (unsigned long long)d->failed,
                d->failed ? ", first " : "", d->failed ? d->first : "", d->failed ? ": " : "",
                d->failed ? strerror(d->first_err) : "");
    free(d);
    return rc;
}

void fs_delete_register(void) { (void)ava1_op_register(AVA1_JOB_OP_DELETE, op_delete, NULL); }
