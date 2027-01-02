/* Console snapshots (PS5Upload's tag-based backup): files and folders copied into
 * /data/ps4upload/backups/<tag>/<unix time>/ on the PS4 itself, and put back from there.
 *
 * A snapshot is a flat folder: a .manifest ("<name>\t<original path>" per file) and the files, and a
 * .partial when not all of it could be kept (what is there is listed and put back like any other).
 * A partial one never pushes out a whole one, and is the first to go.
 * job.run BACKUP_SNAPSHOT {"tag","path"} and BACKUP_RESTORE {"tag","timestamp"} answer a JSON
 * result; backup.list and backup.delete are plain calls.
 *
 * Only what a restore may write back is taken: path_policy's writable roots, never the key folders
 * or anyone's saves. Files are copied through a temporary name and renamed into place, so a
 * restore that stops leaves the file that was there. */
#ifndef PS4UPLOAD_BACKUP_H
#define PS4UPLOAD_BACKUP_H

#include <stddef.h>
#include <stdint.h>

/* Files' Snapshots says both: SNAPSHOTS_KEPT_PER_NAME and SNAPSHOT_MAX_DEPTH. (One partial
 * snapshot may be kept beside five whole ones.) */
#define BACKUPS_KEEP_PER_TAG 5
#define BACKUP_MAX_DEPTH 8

enum {
    BACKUP_OK = 0,
    BACKUP_FAILED = -1, /* nothing there, or nothing could be copied */
    BACKUP_CANCELLED = -2,
    BACKUP_NO_SPACE = -3,
    BACKUP_REFUSED = -4, /* a bad tag, or a path that is not snapshotted */
    BACKUP_BUSY = -5     /* it is being deleted or moved now */
};

typedef struct {
    int (*cancelled)(void *ctx);                                 /* NULL: never */
    void (*progress)(void *ctx, uint64_t files, uint64_t bytes); /* NULL: not said */
    void *ctx;
} backup_hooks_t;

typedef struct {
    int files;   /* copied (snapshot) or put back (restore) */
    int skipped; /* a restore's lines that name a place nothing is written to */
    int failed;  /* files that could not be copied */
    uint64_t bytes;
    int64_t timestamp;
} backup_result_t;

/* 1 to 32 letters, digits, '-' or '_': 0, else -1. */
int backup_validate_tag(const char *tag);
int backup_snapshot(const char *tag, const char *src, const backup_hooks_t *h, backup_result_t *out);
int backup_restore(const char *tag, int64_t timestamp, const backup_hooks_t *h, backup_result_t *out);
int backup_delete(const char *tag, int64_t timestamp);
/* {"snapshots":[{"tag","timestamp","files","bytes"}]}: the length, or -1. What does not fit is
 * left out ("truncated":true). */
int backup_list(const char *tag_filter, char *buf, size_t cap);

#ifdef BACKUP_HOST_TEST
void backup_test_root(const char *root);
/* Reading a folder fails at its first name (a drive pulled out). */
void backup_test_fail_reads(int on);
#else
/* backup.list {"tag"?} and backup.delete {"tag","timestamp"}: 0 with the JSON in out, or -1. */
int backup_list_rpc(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len);
int backup_delete_rpc(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len);
void backup_register(void); /* the two job.run operations */
#endif

#endif
