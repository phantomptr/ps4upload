/* The filesystem management methods (MGMT_METHODS.md): fs.list, fs.stat, fs.mkdir,
 * fs.rename (one drive only), fs.read (bounded), fs.freespace, fs.chmod, fs.write. Typed bodies from
 * protocol/ps4upload-ava1/app.toml; same shapes as PS5Upload's helper so the
 * engines share code. Each returns an AVA1 status; on an error the cause text is the body. */
#ifndef PS4UPLOAD_MGMT_FS_H
#define PS4UPLOAD_MGMT_FS_H

#include <stddef.h>
#include <stdint.h>

typedef int (*mgmt_fn)(const uint8_t *req, uint32_t n, uint8_t *out, size_t cap, size_t *out_len);

int mgmt_fs_list(const uint8_t *req, uint32_t n, uint8_t *out, size_t cap, size_t *out_len);
int mgmt_fs_stat(const uint8_t *req, uint32_t n, uint8_t *out, size_t cap, size_t *out_len);
int mgmt_fs_mkdir(const uint8_t *req, uint32_t n, uint8_t *out, size_t cap, size_t *out_len);
int mgmt_fs_rename(const uint8_t *req, uint32_t n, uint8_t *out, size_t cap, size_t *out_len);
int mgmt_fs_read(const uint8_t *req, uint32_t n, uint8_t *out, size_t cap, size_t *out_len);
int mgmt_fs_freespace(const uint8_t *req, uint32_t n, uint8_t *out, size_t cap, size_t *out_len);
/* fs.chmod: one file or folder's permission bits (not recursive). */
int mgmt_fs_chmod(const uint8_t *req, uint32_t n, uint8_t *out, size_t cap, size_t *out_len);
/* fs.write: a small file, whole or in chunks (FSW_* flags), written to <path>.ps4upload.tmp and
 * renamed over <path> at commit. */
int mgmt_fs_write(const uint8_t *req, uint32_t n, uint8_t *out, size_t cap, size_t *out_len);

/* An error reply: the cause (printable ASCII) as the body, the status returned. */
int mgmt_error(uint8_t *out, size_t cap, size_t *out_len, int status, const char *cause);

#endif
