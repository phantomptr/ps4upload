/* Reading a .zip's central directory (zip_extract.c), as pure functions over a read-at callback:
 * host-tested (tests/zip_index_selftest.c). Zip64 sizes and offsets are understood; split
 * archives, encryption and methods other than stored (0) and deflate (8) are refused. */
#ifndef PS4UPLOAD_ZIP_INDEX_H
#define PS4UPLOAD_ZIP_INDEX_H

#include <stddef.h>
#include <stdint.h>

#define ZIP_NAME_MAX 512
/* Caps on what one extract takes on: more entries, or more bytes in all, is refused before
 * anything is written. */
#define ZIP_MAX_ENTRIES (1ull << 20)
#define ZIP_MAX_TOTAL (1ull << 44) /* 16 TiB */

/* Reads exactly n bytes at `off`: 0, or -1. */
typedef int (*zip_read_fn)(void *ctx, uint64_t off, void *buf, size_t n);

typedef struct {
    uint64_t entries;
    uint64_t cd_offset;
    uint64_t cd_size;
} zip_dir_t;

typedef struct {
    char name[ZIP_NAME_MAX];
    int is_dir;
    uint16_t method;
    uint16_t flags;
    uint32_t crc;
    uint64_t csize, usize;
    uint64_t local_offset;
    uint32_t mode; /* unix permission bits when the zip carries them, else 0 */
} zip_entry_t;

/* The end of central directory record (and the zip64 one when present). 0, or a negative cause:
 * -1 not a zip, -2 a split archive, -3 a read failed. */
int zip_find_dir(zip_read_fn rd, void *ctx, uint64_t file_size, zip_dir_t *dir);

/* The central entry at *pos (moved past it). 0, or -1 malformed, -3 a read failed. The name is
 * raw: check it with zip_name_ok. */
int zip_next_entry(zip_read_fn rd, void *ctx, uint64_t *pos, uint64_t end, zip_entry_t *e);

/* Where the entry's data starts (after its local header). 0, or -1. */
int zip_data_offset(zip_read_fn rd, void *ctx, const zip_entry_t *e, uint64_t file_size, uint64_t *off);

/* 1 when the name is a safe relative path: not empty, no leading '/', no '\', no ':', no NUL or
 * control character, no "." or ".." component, no empty component (but a trailing '/' for a
 * folder). */
int zip_name_ok(const char *name);

/* Why an entry cannot be extracted (NULL when it can): "encrypted", "method", "name". */
const char *zip_entry_refusal(const zip_entry_t *e);

/* "<dest>/<name>" into out, a folder's trailing '/' dropped: 0, or -1 when the name fails
 * zip_name_ok or the result does not fit. Every path the extract writes is made here, in both
 * passes, so a zip that changes between the check and the write is checked again. */
int zip_entry_path(const char *dest, const char *name, char *out, size_t cap);

/* Adds an entry's size to *total: 0, or -1 (total left as it was) when the sum would wrap or pass
 * ZIP_MAX_TOTAL. */
int zip_total_add(uint64_t *total, uint64_t add);

/* 1 when n more bytes fit an entry that declared `limit` bytes and already has `written`. The
 * extract stops an entry whose data inflates past what it declared. */
int zip_out_fits(uint64_t written, uint64_t n, uint64_t limit);

/* An entry is written under a temporary name and renamed into place. The suffix is the one an
 * unfinished upload has, so the app's clean-up finds one that a stopped helper left behind. */
#define ZIP_PART_SUFFIX ".ava-part"

/* The temporary name for the entry at `path`, in the same folder: "<folder>/.zip-<tag in 16 hex
 * digits>.ava-part". It does not depend on the entry's own name, so a name of up to 255 bytes
 * (the longest a folder holds) still has one, and it is never the name of another entry's file.
 * 0, or -1 when `path` has no folder or the result does not fit. */
int zip_part_path(const char *path, uint64_t tag, char *out, size_t cap);

#endif
