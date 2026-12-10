/* Host self-test for pkg_header.c, on a header laid out like a real package's
 * (UP9000-FAKE99262, read from the PS4 Pro on 2026-12-08). */
#include "pkg_header.h"

#include <stdio.h>
#include <string.h>

static int failures;
#define CHECK(c)                                                         \
    do {                                                                 \
        if (!(c)) {                                                      \
            fprintf(stderr, "FAIL %s:%d: %s\n", __FILE__, __LINE__, #c); \
            failures++;                                                  \
        }                                                                \
    } while (0)

static void put32(unsigned char *p, unsigned v) {
    p[0] = (unsigned char)(v >> 24); p[1] = (unsigned char)(v >> 16); p[2] = (unsigned char)(v >> 8); p[3] = (unsigned char)v;
}

static void header(unsigned char *b, unsigned type, unsigned flags, unsigned long long size) {
    memset(b, 0, PKG_HEADER_NEED);
    b[0] = 0x7F; b[1] = 'C'; b[2] = 'N'; b[3] = 'T';
    memcpy(b + 0x40, "UP9000-FAKE99262_00-PS5UPLOADPLAYPS4", 36);
    put32(b + 0x74, type);
    put32(b + 0x78, flags);
    put32(b + 0x430, (unsigned)(size >> 32));
    put32(b + 0x434, (unsigned)size);
}

int main(void) {
    unsigned char b[PKG_HEADER_NEED];
    pkg_info_t i;
    header(b, 0x1A, 0x0A000000, 36438016ULL);
    CHECK(pkg_header_parse(b, sizeof b, &i) == 0);
    CHECK(strcmp(i.content_id, "UP9000-FAKE99262_00-PS5UPLOADPLAYPS4") == 0);
    CHECK(strcmp(i.title_id, "FAKE99262") == 0);
    CHECK(i.size == 36438016ULL);
    CHECK(strcmp(i.bgft_type, "PS4GD") == 0);
    CHECK(!i.is_patch);
    header(b, 0x1A, 0x00400000, 5ULL << 32);
    CHECK(pkg_header_parse(b, sizeof b, &i) == 0 && i.is_patch && i.size == (5ULL << 32));
    header(b, 0x1B, 0, 1);
    CHECK(pkg_header_parse(b, sizeof b, &i) == 0 && strcmp(i.bgft_type, "PS4AC") == 0);
    header(b, 0x99, 0, 1);
    CHECK(pkg_header_parse(b, sizeof b, &i) == 0 && i.bgft_type == NULL);
    header(b, 0x1A, 0, 1);
    b[1] = 'X';
    CHECK(pkg_header_parse(b, sizeof b, &i) == -1);                 /* not a package */
    header(b, 0x1A, 0, 1);
    CHECK(pkg_header_parse(b, PKG_HEADER_NEED - 1, &i) == -1);     /* short */
    header(b, 0x1A, 0, 1);
    b[0x40 + 6] = 'X';
    CHECK(pkg_header_parse(b, sizeof b, &i) == -1);                 /* malformed content id */
    header(b, 0x1A, 0, 1);
    b[0x50] = 0;
    CHECK(pkg_header_parse(b, sizeof b, &i) == -1);                 /* control byte */
    header(b, 0x1A, 0, 1);
    b[0x40 + 20] = '"';
    CHECK(pkg_header_parse(b, sizeof b, &i) == -1);                 /* a quote would break the answer's JSON */
    header(b, 0x1A, 0, 1);
    b[0x40 + 20] = '\\';
    CHECK(pkg_header_parse(b, sizeof b, &i) == -1);
    if (failures) {
        fprintf(stderr, "%d failure(s)\n", failures);
        return 1;
    }
    puts("pkg_header selftest: ok");
    return 0;
}
