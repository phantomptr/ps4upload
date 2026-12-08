/* The PS4 package header fields the installer needs (pkg_header.c, host-tested).
 *
 * Offsets checked on a real package (UP9000-FAKE99262, 2026-12-08): magic 7F 43 4E 54 at 0,
 * content id (36 chars) at 0x40, content type (big-endian u32) at 0x74, content flags at 0x78,
 * package size (big-endian u64) at 0x430. */
#ifndef PS4UPLOAD_PKG_HEADER_H
#define PS4UPLOAD_PKG_HEADER_H

#include <stddef.h>
#include <stdint.h>

#define PKG_HEADER_NEED 0x438 /* bytes to read to parse a header */

typedef struct pkg_info {
    char content_id[37];
    char title_id[10];      /* CUSA12345, from the content id */
    uint32_t content_type;  /* 0x1A game/patch, 0x1B add-on, 0x1C add-on (no data), 0x1E delta patch */
    uint32_t content_flags;
    uint64_t size;
    const char *bgft_type;  /* "PS4GD", "PS4AC", "PS4AL", "PS4DP"; NULL for a type the installer does not take */
    int is_patch;
} pkg_info_t;

/* 0, or -1 when `buf` is not a PS4 package header (or a field is malformed). */
int pkg_header_parse(const uint8_t *buf, size_t len, pkg_info_t *out);

#endif
