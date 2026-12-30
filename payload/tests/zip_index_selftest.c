/* Host self-test for zip_index.c: a zip built here (stored and deflated entries, a folder, a
 * comment, zip64 extras) is read back; unsafe names and unsupported entries are refused. */
#include "zip_index.h"

#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int failures;
#define CHECK(c)                                                         \
    do {                                                                 \
        if (!(c)) {                                                      \
            fprintf(stderr, "FAIL %s:%d: %s\n", __FILE__, __LINE__, #c); \
            failures++;                                                  \
        }                                                                \
    } while (0)

static uint8_t zbuf[1 << 16];
static size_t zlen;

static void put16(unsigned v) { zbuf[zlen++] = (uint8_t)v; zbuf[zlen++] = (uint8_t)(v >> 8); }
static void put32(uint32_t v) { put16(v & 0xffff); put16(v >> 16); }
static void put64(uint64_t v) { put32((uint32_t)v); put32((uint32_t)(v >> 32)); }
static void putb(const void *p, size_t n) { memcpy(zbuf + zlen, p, n); zlen += n; }

static int rd(void *ctx, uint64_t off, void *buf, size_t n) {
    (void)ctx;
    if (off + n > zlen) return -1;
    memcpy(buf, zbuf + off, n);
    return 0;
}

/* The list is found on a thread with little stack: a job's has all of a zip's work on it. */
static void *find_small(void *arg) {
    return zip_find_dir(rd, NULL, zlen, arg) == 0 ? arg : NULL;
}
static int found_on_small_stack(zip_dir_t *dir) {
    pthread_t t;
    pthread_attr_t a;
    void *r = NULL;
    if (pthread_attr_init(&a) != 0 || pthread_attr_setstacksize(&a, 64 * 1024) != 0) return 0;
    if (pthread_create(&t, &a, find_small, dir) != 0) return 0;
    pthread_join(t, &r);
    pthread_attr_destroy(&a);
    return r != NULL;
}

typedef struct {
    const char *name;
    uint16_t method, flags;
    const char *data;
    int zip64;
    uint32_t offset;
} ent_t;

int main(void) {
    ent_t ents[] = {
        { "dir/", 0, 0, "", 0, 0 },
        { "dir/a.txt", 0, 0, "hello", 0, 0 },
        { "b.bin", 0, 0, "zip64 sizes", 1, 0 },
        { "c.lzma", 14, 0, "x", 0, 0 },
        { "d.enc", 0, 1, "x", 0, 0 },
    };
    size_t i, n = sizeof ents / sizeof ents[0];
    uint64_t cd, cd_end, pos;
    zip_dir_t dir;
    zip_entry_t e;
    uint64_t off;

    for (i = 0; i < n; i++) { /* local headers and data */
        size_t nl = strlen(ents[i].name), dl = strlen(ents[i].data);
        ents[i].offset = (uint32_t)zlen;
        put32(0x04034b50u); put16(20); put16(ents[i].flags); put16(ents[i].method); put32(0); put32(0);
        put32((uint32_t)dl); put32((uint32_t)dl); put16((unsigned)nl); put16(0);
        putb(ents[i].name, nl);
        putb(ents[i].data, dl);
    }
    cd = zlen;
    for (i = 0; i < n; i++) {
        size_t nl = strlen(ents[i].name), dl = strlen(ents[i].data);
        int z = ents[i].zip64;
        put32(0x02014b50u); put16(0x031e); put16(20); put16(ents[i].flags); put16(ents[i].method);
        put32(0); put32(0x12345678u);
        put32(z ? 0xffffffffu : (uint32_t)dl); put32(z ? 0xffffffffu : (uint32_t)dl);
        put16((unsigned)nl); put16(z ? 20 : 0); put16(0); put16(0); put16(0);
        put32(0100644u << 16); put32(ents[i].offset);
        putb(ents[i].name, nl);
        if (z) { put16(1); put16(16); put64(dl); put64(dl); }
    }
    cd_end = zlen;
    put32(0x06054b50u); put16(0); put16(0); put16((unsigned)n); put16((unsigned)n);
    put32((uint32_t)(cd_end - cd)); put32((uint32_t)cd); put16(5); putb("hello", 5);

    CHECK(found_on_small_stack(&dir));
    CHECK(zip_find_dir(rd, NULL, zlen, &dir) == 0);
    CHECK(dir.entries == n && dir.cd_offset == cd && dir.cd_size == cd_end - cd);
    pos = dir.cd_offset;
    CHECK(zip_next_entry(rd, NULL, &pos, cd_end, &e) == 0 && strcmp(e.name, "dir/") == 0 && e.is_dir);
    CHECK(zip_entry_refusal(&e) == NULL);
    CHECK(zip_next_entry(rd, NULL, &pos, cd_end, &e) == 0 && strcmp(e.name, "dir/a.txt") == 0 && !e.is_dir);
    CHECK(e.usize == 5 && e.crc == 0x12345678u && e.mode == 0644 && zip_entry_refusal(&e) == NULL);
    CHECK(zip_data_offset(rd, NULL, &e, zlen, &off) == 0 && memcmp(zbuf + off, "hello", 5) == 0);
    CHECK(zip_next_entry(rd, NULL, &pos, cd_end, &e) == 0 && e.usize == 11 && e.csize == 11);
    CHECK(zip_data_offset(rd, NULL, &e, zlen, &off) == 0 && memcmp(zbuf + off, "zip64 sizes", 11) == 0);
    CHECK(zip_next_entry(rd, NULL, &pos, cd_end, &e) == 0 && strcmp(zip_entry_refusal(&e), "method") == 0);
    CHECK(zip_next_entry(rd, NULL, &pos, cd_end, &e) == 0 && strcmp(zip_entry_refusal(&e), "encrypted") == 0);
    CHECK(pos == cd_end);
    CHECK(zip_next_entry(rd, NULL, &pos, cd_end, &e) == -1);

    /* Not a zip; a zip cut short; a split archive. */
    CHECK(zip_find_dir(rd, NULL, 21, &dir) == -1);
    CHECK(zip_find_dir(rd, NULL, cd_end + 10, &dir) == -1);
    zbuf[cd_end + 4] = 1;
    CHECK(zip_find_dir(rd, NULL, zlen, &dir) == -2);

    CHECK(zip_name_ok("a.txt") && zip_name_ok("dir/") && zip_name_ok("a/b/c.bin") && zip_name_ok("Grüße.txt"));
    CHECK(!zip_name_ok("") && !zip_name_ok("/etc/passwd") && !zip_name_ok("../x") && !zip_name_ok("a/../../x"));
    CHECK(!zip_name_ok("a/./b") && !zip_name_ok("a//b") && !zip_name_ok("a\\b") && !zip_name_ok("C:x"));
    CHECK(!zip_name_ok("..") && !zip_name_ok("a/..") && !zip_name_ok("a\nb") && !zip_name_ok("./a"));

    {
        char out[32];
        CHECK(zip_entry_path("/data/x", "a/b.txt", out, sizeof out) == 0 && strcmp(out, "/data/x/a/b.txt") == 0);
        CHECK(zip_entry_path("/data/x", "dir/", out, sizeof out) == 0 && strcmp(out, "/data/x/dir") == 0);
        CHECK(zip_entry_path("/data/x", "../../etc/x", out, sizeof out) == -1);
        CHECK(zip_entry_path("/data/x", "a/../../b", out, sizeof out) == -1);
        CHECK(zip_entry_path("/data/x", "/abs", out, sizeof out) == -1);
        CHECK(zip_entry_path("/data/x", "a//b", out, sizeof out) == -1);
        CHECK(zip_entry_path("/data/x", "", out, sizeof out) == -1);
        CHECK(zip_entry_path("/data/x", "a-name-that-is-far-too-long.bin", out, sizeof out) == -1);
    }
    { /* the declared total cannot wrap or pass the cap; inflated output stops at the declared size */
        uint64_t t = 0;
        CHECK(zip_total_add(&t, 10) == 0 && t == 10);
        CHECK(zip_total_add(&t, UINT64_MAX) == -1 && t == 10);
        CHECK(zip_total_add(&t, UINT64_MAX - 5) == -1 && t == 10);
        CHECK(zip_total_add(&t, ZIP_MAX_TOTAL - 10) == 0 && t == ZIP_MAX_TOTAL);
        CHECK(zip_total_add(&t, 1) == -1 && t == ZIP_MAX_TOTAL);
        CHECK(zip_total_add(&t, 0) == 0);
        CHECK(zip_out_fits(0, 5, 5) && zip_out_fits(3, 2, 5) && !zip_out_fits(3, 3, 5));
        CHECK(!zip_out_fits(0, 1, 0) && zip_out_fits(0, 0, 0) && !zip_out_fits(6, 0, 5));
        CHECK(!zip_out_fits(1, UINT64_MAX, UINT64_MAX));
    }
    /* a name no app could send back */
    CHECK(zip_name_ok("caf\xc3\xa9/\xe3\x82\xb2.txt") && !zip_name_ok("caf\xe9.txt") && !zip_name_ok("\x83Q/a.txt"));
    /* the temporary name: beside the entry, short whatever the entry is called, an upload's suffix */
    {
        char part[1024], longname[1100];
        CHECK(zip_part_path("/data/x/a.bin", 0x1234, part, sizeof part) == 0 &&
              strcmp(part, "/data/x/.zip-0000000000001234.ava-part") == 0);
        /* a 255-byte name: its own name plus a suffix would not be a file name any more */
        memset(longname, 'n', sizeof longname);
        memcpy(longname, "/data/x/", 8);
        longname[8 + 255] = 0;
        CHECK(zip_part_path(longname, 1, part, sizeof part) == 0 && strlen(strrchr(part, '/') + 1) <= 255);
        CHECK(strcmp(part, "/data/x/.zip-0000000000000001.ava-part") == 0);
        /* a folder path so long that the temporary name does not fit the PS4's 1024: refused */
        memset(longname, 'd', sizeof longname);
        longname[0] = '/';
        longname[1000] = '/';
        longname[1001] = 'f';
        longname[1002] = 0;
        CHECK(zip_part_path(longname, 1, part, sizeof part) != 0);
        CHECK(zip_part_path("nofolder", 1, part, sizeof part) != 0 && zip_part_path("/data/x/", 1, part, sizeof part) != 0);
        CHECK(zip_part_path("/a", 7, part, sizeof part) == 0 && strcmp(part, "/.zip-0000000000000007.ava-part") == 0);
    }
    { /* a zip64 locator pointing near the top of the offset range is refused, not wrapped */
        uint8_t save[1 << 16];
        size_t keep = zlen;
        memcpy(save, zbuf, zlen);
        zlen = 0;
        put32(0x06064b50u); put64(44); put16(45); put16(45); put32(0); put32(0);
        put64(0); put64(0); put64(0); put64(0);
        put32(0x07064b50u); put32(0); put64(UINT64_MAX - 10); put32(1);
        put32(0x06054b50u); put16(0); put16(0); put16(0xffff); put16(0xffff);
        put32(0xffffffffu); put32(0xffffffffu); put16(0);
        CHECK(zip_find_dir(rd, NULL, zlen, &dir) == -1);
        memcpy(zbuf, save, keep);
        zlen = keep;
    }
    if (failures) {
        fprintf(stderr, "%d failure(s)\n", failures);
        return 1;
    }
    puts("zip_index selftest: ok");
    return 0;
}
