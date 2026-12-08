/* Host self-test for inflate.c against this computer's zlib: random, repetitive and text data of
 * many sizes at every level (stored, fixed and dynamic blocks), CRC-32, and broken input. */
#include "inflate.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <zlib.h>

static int failures;
#define CHECK(c)                                                         \
    do {                                                                 \
        if (!(c)) {                                                      \
            fprintf(stderr, "FAIL %s:%d: %s\n", __FILE__, __LINE__, #c); \
            failures++;                                                  \
        }                                                                \
    } while (0)

typedef struct {
    const uint8_t *in;
    size_t in_len, in_at, chunk;
    uint8_t *out;
    size_t out_len, out_cap;
} io_t;

static int fill(void *ctx, uint8_t *buf, size_t cap, size_t *got) {
    io_t *io = ctx;
    size_t n = io->in_len - io->in_at;
    if (n > cap) n = cap;
    if (n > io->chunk) n = io->chunk; /* small reads cross every boundary */
    memcpy(buf, io->in + io->in_at, n);
    io->in_at += n;
    *got = n;
    return 0;
}

static int flush(void *ctx, const uint8_t *p, size_t n) {
    io_t *io = ctx;
    if (io->out_len + n > io->out_cap) return 1;
    memcpy(io->out + io->out_len, p, n);
    io->out_len += n;
    return 0;
}

/* Raw deflate of src with zlib at `level`; the compressed length. */
static size_t deflate_raw(const uint8_t *src, size_t n, uint8_t *dst, size_t cap, int level, int strategy) {
    z_stream z;
    memset(&z, 0, sizeof z);
    if (deflateInit2(&z, level, Z_DEFLATED, -15, 8, strategy) != Z_OK) return 0;
    z.next_in = (uint8_t *)src;
    z.avail_in = (uInt)n;
    z.next_out = dst;
    z.avail_out = (uInt)cap;
    if (deflate(&z, Z_FINISH) != Z_STREAM_END) {
        deflateEnd(&z);
        return 0;
    }
    n = z.total_out;
    deflateEnd(&z);
    return n;
}

static int round_trip(const uint8_t *src, size_t n, int level, int strategy, size_t chunk) {
    static inflate_t s;
    size_t cap = n + n / 8 + 1024, clen;
    uint8_t *c = malloc(cap), *out = malloc(n + 1);
    io_t io;
    int rc, ok;
    clen = deflate_raw(src, n, c, cap, level, strategy);
    if (!clen) {
        free(c);
        free(out);
        return 0;
    }
    memset(&io, 0, sizeof io);
    io.in = c;
    io.in_len = clen;
    io.chunk = chunk;
    io.out = out;
    io.out_cap = n + 1;
    memset(&s, 0, sizeof s);
    s.fill = fill;
    s.flush = flush;
    s.ctx = &io;
    rc = inflate_run(&s);
    ok = rc == INFLATE_OK && io.out_len == n && memcmp(out, src, n) == 0;
    if (!ok) fprintf(stderr, "  size %zu level %d strategy %d chunk %zu: rc %d out %zu\n", n, level, strategy, chunk, rc, io.out_len);
    free(c);
    free(out);
    return ok;
}

int main(void) {
    static const size_t sizes[] = { 0, 1, 2, 100, 32767, 32768, 32769, 65536, 100000, 1 << 20 };
    static const int levels[] = { 0, 1, 6, 9 };
    size_t i, j, k;
    uint8_t *data = malloc(1 << 20);
    uint32_t x = 12345;
    for (k = 0; k < 3; k++) {
        for (i = 0; i < (1u << 20); i++) {
            x = x * 1103515245u + 12345u;
            if (k == 0) data[i] = (uint8_t)(x >> 16);                        /* random */
            else if (k == 1) data[i] = (uint8_t)("abcabcabd"[i % 9]);        /* repetitive */
            else data[i] = (uint8_t)("the PS4 helper unpacks zip files\n"[(x >> 20) % 33]); /* text-like */
        }
        for (i = 0; i < sizeof sizes / sizeof sizes[0]; i++)
            for (j = 0; j < sizeof levels / sizeof levels[0]; j++) {
                CHECK(round_trip(data, sizes[i], levels[j], Z_DEFAULT_STRATEGY, 65536));
                CHECK(round_trip(data, sizes[i], levels[j], Z_FIXED, 7));
                CHECK(round_trip(data, sizes[i], levels[j], Z_HUFFMAN_ONLY, 4096));
                CHECK(round_trip(data, sizes[i], levels[j], Z_RLE, 1));
            }
    }
    CHECK(inflate_crc32(0, (const uint8_t *)"123456789", 9) == 0xCBF43926u);
    CHECK(inflate_crc32(0, data, 100000) == (uint32_t)crc32(0, data, 100000));
    {
        /* Broken: a reserved block type, and a stream cut short. */
        static inflate_t s;
        static const uint8_t bad[] = { 0x07 };
        uint8_t c[8192], out[4096];
        io_t io;
        size_t clen = deflate_raw(data, 4000, c, sizeof c, 6, Z_DEFAULT_STRATEGY);
        memset(&io, 0, sizeof io);
        io.in = bad;
        io.in_len = 1;
        io.chunk = 1;
        io.out = out;
        io.out_cap = sizeof out;
        memset(&s, 0, sizeof s);
        s.fill = fill;
        s.flush = flush;
        s.ctx = &io;
        CHECK(inflate_run(&s) == INFLATE_ERR_DATA);
        memset(&io, 0, sizeof io);
        io.in = c;
        io.in_len = clen / 2;
        io.chunk = 100;
        io.out = out;
        io.out_cap = sizeof out;
        CHECK(inflate_run(&s) == INFLATE_ERR_INPUT);
        /* The output side says stop. */
        memset(&io, 0, sizeof io);
        io.in = c;
        io.in_len = clen;
        io.chunk = 100;
        io.out = out;
        io.out_cap = 10;
        CHECK(clen > 0 && inflate_run(&s) == INFLATE_ERR_STOP);
    }
    free(data);
    if (failures) {
        fprintf(stderr, "%d failure(s)\n", failures);
        return 1;
    }
    puts("inflate selftest: ok");
    return 0;
}
