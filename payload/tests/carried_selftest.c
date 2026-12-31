/* third_party/elfldr/carried.c: the helper out of the one-file helper (ps4upload-helper.bin), with
 * the very code that unpacks it on the PS4. The file is one that carrier.py or the engine made.
 *
 *   carried_selftest <ps4upload-helper.bin> <the helper that must be in it>
 */
#define CARRIED_HOST_TEST
#include "../../third_party/elfldr/carried.c"

#include <stdio.h>

static uint8_t *file(const char *path, size_t *n) {
    FILE *f = fopen(path, "rb");
    uint8_t *b = NULL;
    long len;
    if (!f || fseek(f, 0, SEEK_END) != 0 || (len = ftell(f)) < 0 || fseek(f, 0, SEEK_SET) != 0 || !(b = malloc((size_t)len)) ||
        fread(b, 1, (size_t)len, f) != (size_t)len) {
        fprintf(stderr, "cannot read %s\n", path);
        exit(1);
    }
    fclose(f);
    *n = (size_t)len;
    return b;
}

#define CHECK(x) \
    do { \
        if (!(x)) { \
            fprintf(stderr, "carried_selftest: line %d: %s\n", __LINE__, #x); \
            return 1; \
        } \
    } while (0)

int main(int argc, char **argv) {
    uint8_t *bin, *want, *got = NULL, *at = NULL;
    size_t n, wn, len = 0, i;
    if (argc != 3) return 2;
    CHECK(carried_program(&got, &len) != 0); /* nothing in it yet */
    bin = file(argv[1], &n);
    want = file(argv[2], &wn);
    for (i = 0; i + sizeof g_carried <= n; i++)
        if (memcmp(bin + i, (const char *)g_carried.marker, 16) == 0) {
            CHECK(!at); /* once only */
            at = bin + i;
        }
    CHECK(at);
    memcpy((void *)&g_carried, at, sizeof g_carried);
    CHECK(g_carried.cap == CARRIED_CAP);
    CHECK(carried_program(&got, &len) == 0);
    CHECK(len == wn && memcmp(got, want, wn) == 0);
    free(got);
    /* Damage anywhere is seen, and never started. */
    for (i = 0; i < 40; i++) {
        size_t k = (size_t)g_carried.packed / 40 * i;
        g_carried.data[k] ^= 0x10;
        CHECK(carried_program(&got, &len) != 0);
        g_carried.data[k] ^= 0x10;
    }
    g_carried.size--;
    CHECK(carried_program(&got, &len) != 0);
    g_carried.size += 2;
    CHECK(carried_program(&got, &len) != 0);
    g_carried.size = 0xffffffffu;
    CHECK(carried_program(&got, &len) != 0);
    g_carried.packed = CARRIED_CAP + 1;
    CHECK(carried_program(&got, &len) != 0);
    free(bin);
    free(want);
    printf("carried_selftest: ok (%zu bytes hold a helper of %zu)\n", n, wn);
    return 0;
}
