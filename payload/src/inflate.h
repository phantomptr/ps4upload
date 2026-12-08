/* A small streaming inflater for raw DEFLATE (RFC 1951), the method a .zip uses: stored, fixed
 * and dynamic Huffman blocks. Written for the helper's zip extraction (zip_extract.c): no zlib on
 * the PS4 Payload SDK, and a few hundred lines fit the helper's memory pool (one 32 KiB window and
 * one input buffer per job). Host-tested against zlib (tests/inflate_selftest.c).
 *
 * The caller pulls: inflate_run reads compressed bytes through `fill` and hands the output, in
 * order, to `flush` (at most 32 KiB at a time). Either callback returns nonzero to stop. */
#ifndef PS4UPLOAD_INFLATE_H
#define PS4UPLOAD_INFLATE_H

#include <stddef.h>
#include <stdint.h>

#define INFLATE_WINDOW 32768u
#define INFLATE_INBUF 65536u

enum {
    INFLATE_OK = 0,
    INFLATE_ERR_DATA = -1,  /* not valid deflate data */
    INFLATE_ERR_INPUT = -2, /* the input ended early, or `fill` failed */
    INFLATE_ERR_STOP = -3,  /* `flush` asked to stop (cancel, a write error) */
};

typedef struct inflate_s {
    /* Reads up to `cap` compressed bytes into buf; *got = 0 at the end. 0, or nonzero to stop. */
    int (*fill)(void *ctx, uint8_t *buf, size_t cap, size_t *got);
    /* Takes `n` output bytes. 0, or nonzero to stop. */
    int (*flush)(void *ctx, const uint8_t *p, size_t n);
    void *ctx;
    /* internal */
    uint8_t in[INFLATE_INBUF];
    size_t in_pos, in_len;
    int in_end;
    uint32_t bits;
    int nbits;
    uint8_t win[INFLATE_WINDOW];
    size_t wpos;
    uint64_t total;
    int stop;
} inflate_t;

/* Inflates the whole stream; INFLATE_OK at the end of its last block. */
int inflate_run(inflate_t *s);

/* CRC-32 (the zip one); start with crc = 0. */
uint32_t inflate_crc32(uint32_t crc, const uint8_t *p, size_t n);

#endif
