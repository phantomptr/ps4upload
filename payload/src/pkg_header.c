/* pkg_header.h */
#include "pkg_header.h"

#include <string.h>

/* Content flags that mark an update (patch) package. */
#define PKG_FLAG_FIRST_PATCH 0x00100000u
#define PKG_FLAG_SUBSEQUENT_PATCH 0x00400000u
#define PKG_FLAG_DELTA_PATCH 0x41000000u
#define PKG_FLAG_CUMULATIVE_PATCH 0x60000000u

static uint32_t be32(const uint8_t *p) {
    return ((uint32_t)p[0] << 24) | ((uint32_t)p[1] << 16) | ((uint32_t)p[2] << 8) | p[3];
}

static uint64_t be64(const uint8_t *p) { return ((uint64_t)be32(p) << 32) | be32(p + 4); }

int pkg_header_parse(const uint8_t *buf, size_t len, pkg_info_t *out) {
    size_t i;
    if (!buf || !out || len < PKG_HEADER_NEED) return -1;
    if (buf[0] != 0x7F || buf[1] != 'C' || buf[2] != 'N' || buf[3] != 'T') return -1;
    memset(out, 0, sizeof *out);
    for (i = 0; i < 36; i++) {
        uint8_t c = buf[0x40 + i];
        /* Letters, digits, '-' and '_' only: it goes into the answers and the logs as it is. */
        if (!((c >= 'A' && c <= 'Z') || (c >= 'a' && c <= 'z') || (c >= '0' && c <= '9') || c == '-' || c == '_')) return -1;
        out->content_id[i] = (char)c;
    }
    /* XXYYYY-CUSA12345_00-...: the title id is 9 characters at 7. */
    if (out->content_id[6] != '-' || out->content_id[16] != '_') return -1;
    memcpy(out->title_id, out->content_id + 7, 9);
    out->content_type = be32(buf + 0x74);
    out->content_flags = be32(buf + 0x78);
    out->size = be64(buf + 0x430);
    out->is_patch = (out->content_flags & (PKG_FLAG_FIRST_PATCH | PKG_FLAG_SUBSEQUENT_PATCH | PKG_FLAG_DELTA_PATCH |
                                           PKG_FLAG_CUMULATIVE_PATCH)) != 0;
    switch (out->content_type) {
    case 0x1A: out->bgft_type = "PS4GD"; break;
    case 0x1B: out->bgft_type = "PS4AC"; break;
    case 0x1C: out->bgft_type = "PS4AL"; break;
    case 0x1E: out->bgft_type = "PS4DP"; break;
    default: out->bgft_type = NULL; break;
    }
    return 0;
}
