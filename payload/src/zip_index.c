/* See zip_index.h (APPNOTE.TXT sections 4.3.7, 4.3.12, 4.3.14-16, 4.5.3). */
#include "zip_index.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "text_name.h"

static uint16_t u16(const uint8_t *p) { return (uint16_t)(p[0] | (p[1] << 8)); }
static uint32_t u32(const uint8_t *p) { return (uint32_t)p[0] | ((uint32_t)p[1] << 8) | ((uint32_t)p[2] << 16) | ((uint32_t)p[3] << 24); }
static uint64_t u64(const uint8_t *p) { return (uint64_t)u32(p) | ((uint64_t)u32(p + 4) << 32); }

#define SIG_EOCD 0x06054b50u
#define SIG_Z64_LOC 0x07064b50u
#define SIG_Z64_EOCD 0x06064b50u
#define SIG_CENTRAL 0x02014b50u
#define SIG_LOCAL 0x04034b50u
/* The end record and the longest comment after it. */
#define ZIP_TAIL (65536u + 22u)

/* zip_find_dir with its buffer: the last `n` bytes of the file, read into buf. */
static int find_dir(zip_read_fn rd, void *ctx, uint64_t file_size, zip_dir_t *dir, uint8_t *buf, size_t n) {
    uint64_t start = file_size - n;
    size_t i;
    if (rd(ctx, start, buf, n) != 0) return -3;
    for (i = n - 22 + 1; i-- > 0;) {
        const uint8_t *p = buf + i;
        uint16_t disk, cd_disk, clen;
        if (u32(p) != SIG_EOCD) continue;
        clen = u16(p + 20);
        if (i + 22 + clen != n) continue; /* the comment must end the file */
        disk = u16(p + 4);
        cd_disk = u16(p + 6);
        dir->entries = u16(p + 10);
        dir->cd_size = u32(p + 12);
        dir->cd_offset = u32(p + 16);
        if (disk != 0 && disk != 0xffff) return -2;
        if (cd_disk != 0 && cd_disk != 0xffff) return -2;
        if (u16(p + 8) != u16(p + 10)) return -2;
        if (dir->entries == 0xffff || dir->cd_size == 0xffffffffu || dir->cd_offset == 0xffffffffu) {
            uint8_t loc[20], z[56];
            uint64_t zoff;
            if (start + i < 20) return -1;
            if (rd(ctx, start + i - 20, loc, sizeof loc) != 0) return -3;
            if (u32(loc) != SIG_Z64_LOC) return -1;
            if (u32(loc + 16) > 1) return -2;
            zoff = u64(loc + 8);
            if (zoff > file_size || sizeof z > file_size - zoff) return -1;
            if (rd(ctx, zoff, z, sizeof z) != 0) return -3;
            if (u32(z) != SIG_Z64_EOCD) return -1;
            if (u32(z + 16) != 0 || u32(z + 20) != 0) return -2;
            dir->entries = u64(z + 32);
            dir->cd_size = u64(z + 40);
            dir->cd_offset = u64(z + 48);
        }
        if (dir->cd_offset > file_size || dir->cd_size > file_size - dir->cd_offset) return -1;
        return 0;
    }
    return -1;
}

int zip_find_dir(zip_read_fn rd, void *ctx, uint64_t file_size, zip_dir_t *dir) {
    size_t n = file_size < ZIP_TAIL ? (size_t)file_size : ZIP_TAIL;
    uint8_t *buf;
    int rc;
    if (file_size < 22) return -1;
    if (!(buf = malloc(n))) return -3; /* not on the stack: a job's thread has 512 KiB of it for everything */
    rc = find_dir(rd, ctx, file_size, dir, buf, n);
    free(buf);
    return rc;
}

int zip_next_entry(zip_read_fn rd, void *ctx, uint64_t *pos, uint64_t end, zip_entry_t *e) {
    uint8_t h[46], extra[1024];
    uint16_t nlen, xlen, clen, made_by;
    uint32_t csize, usize, loff;
    size_t i;
    if (*pos + sizeof h > end) return -1;
    if (rd(ctx, *pos, h, sizeof h) != 0) return -3;
    if (u32(h) != SIG_CENTRAL) return -1;
    made_by = u16(h + 4);
    e->flags = u16(h + 8);
    e->method = u16(h + 10);
    e->crc = u32(h + 16);
    csize = u32(h + 20);
    usize = u32(h + 24);
    nlen = u16(h + 28);
    xlen = u16(h + 30);
    clen = u16(h + 32);
    loff = u32(h + 42);
    e->mode = (made_by >> 8) == 3 ? (u32(h + 38) >> 16) & 07777 : 0; /* made on unix */
    if (nlen == 0 || nlen >= ZIP_NAME_MAX || xlen > sizeof extra) return -1;
    if (*pos + sizeof h + nlen + xlen + clen > end) return -1;
    if (rd(ctx, *pos + sizeof h, e->name, nlen) != 0) return -3;
    e->name[nlen] = 0;
    if (memchr(e->name, 0, nlen)) e->name[0] = 0; /* a NUL inside: refused by zip_name_ok */
    if (xlen && rd(ctx, *pos + sizeof h + nlen, extra, xlen) != 0) return -3;
    e->csize = csize;
    e->usize = usize;
    e->local_offset = loff;
    /* zip64 extra: only the fields whose 32-bit value is all ones, in this order. */
    for (i = 0; i + 4 <= xlen;) {
        uint16_t id = u16(extra + i), sz = u16(extra + i + 2);
        if (i + 4 + sz > xlen) return -1;
        if (id == 0x0001) {
            size_t at = i + 4, lim = i + 4 + sz;
            if (usize == 0xffffffffu) {
                if (at + 8 > lim) return -1;
                e->usize = u64(extra + at);
                at += 8;
            }
            if (csize == 0xffffffffu) {
                if (at + 8 > lim) return -1;
                e->csize = u64(extra + at);
                at += 8;
            }
            if (loff == 0xffffffffu) {
                if (at + 8 > lim) return -1;
                e->local_offset = u64(extra + at);
            }
        }
        i += 4 + sz;
    }
    {
        size_t len = strlen(e->name);
        e->is_dir = len > 0 && e->name[len - 1] == '/';
    }
    *pos += sizeof h + nlen + xlen + clen;
    return 0;
}

int zip_data_offset(zip_read_fn rd, void *ctx, const zip_entry_t *e, uint64_t file_size, uint64_t *off) {
    uint8_t h[30];
    if (e->local_offset + sizeof h > file_size) return -1;
    if (rd(ctx, e->local_offset, h, sizeof h) != 0) return -1;
    if (u32(h) != SIG_LOCAL) return -1;
    *off = e->local_offset + sizeof h + u16(h + 26) + u16(h + 28);
    if (*off > file_size || e->csize > file_size - *off) return -1;
    return 0;
}

int zip_name_ok(const char *name) {
    const char *p = name, *seg;
    size_t len = strlen(name);
    if (len == 0 || name[0] == '/') return 0;
    for (; *p; p++) {
        unsigned char c = (unsigned char)*p;
        if (c < 0x20 || c == 0x7f || c == '\\' || c == ':') return 0;
    }
    /* A name that is no UTF-8 would be listed with '?' and could not be named again: not opened, not
     * renamed, not deleted. */
    if (!text_utf8_ok(name, len)) return 0;
    seg = name;
    for (;;) {
        const char *slash = strchr(seg, '/');
        size_t n = slash ? (size_t)(slash - seg) : strlen(seg);
        if (n == 0) return slash == NULL && seg != name ? 1 : 0; /* only a trailing '/' may be empty */
        if ((n == 1 && seg[0] == '.') || (n == 2 && seg[0] == '.' && seg[1] == '.')) return 0;
        if (n > 255) return 0;
        if (!slash) return 1;
        seg = slash + 1;
        if (!*seg) return 1; /* "folder/" */
    }
}

const char *zip_entry_refusal(const zip_entry_t *e) {
    if (!zip_name_ok(e->name)) return "name";
    if (e->flags & 0x0001) return "encrypted";
    if (e->is_dir) return NULL;
    if (e->method != 0 && e->method != 8) return "method";
    if (e->method == 0 && e->csize != e->usize) return "method";
    return NULL;
}

int zip_entry_path(const char *dest, const char *name, char *out, size_t cap) {
    int w;
    size_t n;
    if (!zip_name_ok(name)) return -1;
    w = snprintf(out, cap, "%s/%s", dest, name);
    if (w < 0 || (size_t)w >= cap) return -1;
    n = (size_t)w;
    while (n > 1 && out[n - 1] == '/') out[--n] = 0;
    return 0;
}

int zip_total_add(uint64_t *total, uint64_t add) {
    if (add > ZIP_MAX_TOTAL || *total > ZIP_MAX_TOTAL - add) return -1;
    *total += add;
    return 0;
}

int zip_out_fits(uint64_t written, uint64_t n, uint64_t limit) { return written <= limit && n <= limit - written; }

int zip_part_path(const char *path, uint64_t tag, char *out, size_t cap) {
    const char *slash = path ? strrchr(path, '/') : NULL;
    int w;
    if (!slash || slash[1] == 0) return -1;
    w = snprintf(out, cap, "%.*s/.zip-%016llx" ZIP_PART_SUFFIX, (int)(slash - path), path, (unsigned long long)tag);
    return w < 0 || (size_t)w >= cap ? -1 : 0;
}
