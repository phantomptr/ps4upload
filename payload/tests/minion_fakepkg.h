/* A small PS4 package laid out as a real one for the host tests (minion_pkg_selftest.c,
 * minion_queue_selftest.c): the header (pkg_header.h's offsets), an entry table at 0x2000 with
 * param.sfo (id 0x1000) at 0x3000 and icon0.png (id 0x1200) at 0x14000, past the first 64 KiB. */
#ifndef MINION_FAKEPKG_H
#define MINION_FAKEPKG_H

#include <stdint.h>
#include <string.h>

#define FAKE_SIZE 0x18000u
#define FAKE_ICON_AT 0x14000u
#define FAKE_ICON_LEN 64u

static void fp_be32(uint8_t *p, uint32_t v) {
    p[0] = (uint8_t)(v >> 24);
    p[1] = (uint8_t)(v >> 16);
    p[2] = (uint8_t)(v >> 8);
    p[3] = (uint8_t)v;
}
static void fp_le32(uint8_t *p, uint32_t v) {
    p[0] = (uint8_t)v;
    p[1] = (uint8_t)(v >> 8);
    p[2] = (uint8_t)(v >> 16);
    p[3] = (uint8_t)(v >> 24);
}
static void fp_le16(uint8_t *p, uint16_t v) {
    p[0] = (uint8_t)v;
    p[1] = (uint8_t)(v >> 8);
}

/* A param.sfo with TITLE, APP_VER, CATEGORY (strings) and SYSTEM_VER (a number): its length. */
static size_t fp_sfo(uint8_t *b, const char *title, const char *ver, const char *cat, uint32_t sys) {
    const char *keys[4] = { "APP_VER", "CATEGORY", "SYSTEM_VER", "TITLE" };
    const char *vals[4];
    uint32_t ko = 0, dof = 0, kt = 20 + 4 * 16, dt;
    int i;
    vals[0] = ver;
    vals[1] = cat;
    vals[2] = NULL;
    vals[3] = title;
    memset(b, 0, 1024);
    memcpy(b, "\0PSF", 4);
    fp_le32(b + 4, 0x101);
    dt = kt + 64;
    fp_le32(b + 8, kt);
    fp_le32(b + 12, dt);
    fp_le32(b + 16, 4);
    for (i = 0; i < 4; i++) {
        uint8_t *e = b + 20 + i * 16;
        uint32_t len = vals[i] ? (uint32_t)strlen(vals[i]) + 1 : 4;
        fp_le16(e, (uint16_t)ko);
        fp_le16(e + 2, vals[i] ? 0x0204 : 0x0404);
        fp_le32(e + 4, len);
        fp_le32(e + 8, 128);
        fp_le32(e + 12, dof);
        memcpy(b + kt + ko, keys[i], strlen(keys[i]) + 1);
        ko += (uint32_t)strlen(keys[i]) + 1;
        if (vals[i]) memcpy(b + dt + dof, vals[i], len);
        else fp_le32(b + dt + dof, sys);
        dof += 128;
    }
    return dt + dof;
}

/* The whole file into b (FAKE_SIZE bytes). */
static void fp_make(uint8_t *b, const char *cid, uint32_t type, uint32_t flags, const char *title, const char *ver,
                    const char *cat, int icon_encrypted) {
    size_t sl;
    memset(b, 0, FAKE_SIZE);
    b[0] = 0x7F;
    b[1] = 'C';
    b[2] = 'N';
    b[3] = 'T';
    fp_be32(b + 0x10, 3);      /* entries */
    fp_be32(b + 0x18, 0x2000); /* the table */
    memcpy(b + 0x40, cid, 36);
    fp_be32(b + 0x74, type);
    fp_be32(b + 0x78, flags);
    fp_be32(b + 0x430, 0);
    fp_be32(b + 0x434, FAKE_SIZE);
    sl = fp_sfo(b + 0x3000, title, ver, cat, 0x05050000);
    /* entry 0: something else; 1: param.sfo; 2: icon0.png */
    fp_be32(b + 0x2000, 0x0001);
    fp_be32(b + 0x2020, 0x1000);
    fp_be32(b + 0x2020 + 16, 0x3000);
    fp_be32(b + 0x2020 + 20, (uint32_t)sl);
    fp_be32(b + 0x2040, 0x1200);
    fp_be32(b + 0x2040 + 8, icon_encrypted ? 0x80000000u : 0);
    fp_be32(b + 0x2040 + 16, FAKE_ICON_AT);
    fp_be32(b + 0x2040 + 20, FAKE_ICON_LEN);
    memcpy(b + FAKE_ICON_AT, "\x89PNG\r\n\x1a\n", 8);
}

#endif
