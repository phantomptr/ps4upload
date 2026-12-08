/* See inflate.h. Canonical Huffman decoding one bit at a time (counts and sorted symbols per
 * length), as RFC 1951 describes it: simple to check, fast enough for a payload. */
#include "inflate.h"

#include <string.h>

typedef struct {
    uint16_t count[16];  /* codes of each length */
    uint16_t symbol[320]; /* symbols in canonical order */
} huff_t;

/* The next input byte, or -1 at the end (or a failed fill). */
static int next_byte(inflate_t *s) {
    if (s->in_pos == s->in_len) {
        size_t got = 0;
        if (s->in_end) return -1;
        if (s->fill(s->ctx, s->in, sizeof s->in, &got) != 0 || got == 0) {
            s->in_end = 1;
            return -1;
        }
        s->in_pos = 0;
        s->in_len = got;
    }
    return s->in[s->in_pos++];
}

/* `n` bits (0..16), least significant first; -1 when the input ended. */
static int get_bits(inflate_t *s, int n) {
    int v;
    while (s->nbits < n) {
        int b = next_byte(s);
        if (b < 0) return -1;
        s->bits |= (uint32_t)b << s->nbits;
        s->nbits += 8;
    }
    v = (int)(s->bits & ((1u << n) - 1u));
    s->bits >>= n;
    s->nbits -= n;
    return v;
}

static int put_byte(inflate_t *s, uint8_t b) {
    s->win[s->wpos++] = b;
    s->total++;
    if (s->wpos == INFLATE_WINDOW) {
        if (s->flush(s->ctx, s->win, INFLATE_WINDOW) != 0) {
            s->stop = 1;
            return -1;
        }
        s->wpos = 0;
    }
    return 0;
}

/* Builds a table from code lengths: 0, or -1 when the lengths are over-subscribed. An incomplete
 * code is allowed (a single-code distance tree is legal). */
static int build(huff_t *h, const uint8_t *lens, int n) {
    uint16_t offs[16];
    int i, left = 1;
    memset(h->count, 0, sizeof h->count);
    for (i = 0; i < n; i++) h->count[lens[i]]++;
    h->count[0] = 0;
    for (i = 1; i < 16; i++) {
        left <<= 1;
        left -= h->count[i];
        if (left < 0) return -1;
    }
    offs[1] = 0;
    for (i = 1; i < 15; i++) offs[i + 1] = (uint16_t)(offs[i] + h->count[i]);
    for (i = 0; i < n; i++)
        if (lens[i]) h->symbol[offs[lens[i]]++] = (uint16_t)i;
    return 0;
}

/* One symbol: -1 input ended, -2 bad code. */
static int decode(inflate_t *s, const huff_t *h) {
    int code = 0, first = 0, index = 0, len;
    for (len = 1; len < 16; len++) {
        int b = get_bits(s, 1);
        if (b < 0) return -1;
        code |= b;
        if (code - h->count[len] < first) return h->symbol[index + (code - first)];
        index += h->count[len];
        first += h->count[len];
        first <<= 1;
        code <<= 1;
    }
    return -2;
}

static const uint16_t LBASE[29] = { 3,  4,  5,  6,  7,  8,  9,  10, 11,  13,  15,  17,  19,  23,  27,
                                    31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258 };
static const uint8_t LEXT[29] = { 0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0 };
static const uint16_t DBASE[30] = { 1,   2,   3,   4,   5,   7,    9,    13,   17,   25,   33,   49,   65,    97,    129,
                                    193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577 };
static const uint8_t DEXT[30] = { 0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13 };

static int codes(inflate_t *s, const huff_t *lit, const huff_t *dist) {
    for (;;) {
        int sym = decode(s, lit), e, len, d, dsym;
        if (sym == -1) return INFLATE_ERR_INPUT;
        if (sym < 0) return INFLATE_ERR_DATA;
        if (sym < 256) {
            if (put_byte(s, (uint8_t)sym) != 0) return INFLATE_ERR_STOP;
            continue;
        }
        if (sym == 256) return INFLATE_OK;
        sym -= 257;
        if (sym >= 29) return INFLATE_ERR_DATA;
        e = get_bits(s, LEXT[sym]);
        if (e < 0) return INFLATE_ERR_INPUT;
        len = LBASE[sym] + e;
        dsym = decode(s, dist);
        if (dsym == -1) return INFLATE_ERR_INPUT;
        if (dsym < 0 || dsym >= 30) return INFLATE_ERR_DATA;
        e = get_bits(s, DEXT[dsym]);
        if (e < 0) return INFLATE_ERR_INPUT;
        d = DBASE[dsym] + e;
        if ((uint64_t)d > s->total || (unsigned)d > INFLATE_WINDOW) return INFLATE_ERR_DATA;
        while (len--) {
            uint8_t b = s->win[(s->wpos + INFLATE_WINDOW - (size_t)d) % INFLATE_WINDOW];
            if (put_byte(s, b) != 0) return INFLATE_ERR_STOP;
        }
    }
}

static int stored(inflate_t *s) {
    int lo, hi, nlo, nhi;
    unsigned len;
    s->bits = 0; /* to a byte boundary */
    s->nbits = 0;
    if ((lo = next_byte(s)) < 0 || (hi = next_byte(s)) < 0 || (nlo = next_byte(s)) < 0 || (nhi = next_byte(s)) < 0)
        return INFLATE_ERR_INPUT;
    len = (unsigned)lo | ((unsigned)hi << 8);
    if ((len ^ 0xffffu) != ((unsigned)nlo | ((unsigned)nhi << 8))) return INFLATE_ERR_DATA;
    while (len--) {
        int b = next_byte(s);
        if (b < 0) return INFLATE_ERR_INPUT;
        if (put_byte(s, (uint8_t)b) != 0) return INFLATE_ERR_STOP;
    }
    return INFLATE_OK;
}

static int fixed(inflate_t *s) {
    huff_t lit, dist; /* built per block: cheap, and nothing shared between jobs */
    uint8_t l[288];
    int i;
    for (i = 0; i < 144; i++) l[i] = 8;
    for (; i < 256; i++) l[i] = 9;
    for (; i < 280; i++) l[i] = 7;
    for (; i < 288; i++) l[i] = 8;
    build(&lit, l, 288);
    for (i = 0; i < 30; i++) l[i] = 5;
    build(&dist, l, 30);
    return codes(s, &lit, &dist);
}

static int dynamic(inflate_t *s) {
    static const uint8_t ORDER[19] = { 16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15 };
    uint8_t lens[320];
    huff_t lencode, lit, dist;
    int nlen, ndist, ncode, i, idx;
    if ((nlen = get_bits(s, 5)) < 0 || (ndist = get_bits(s, 5)) < 0 || (ncode = get_bits(s, 4)) < 0)
        return INFLATE_ERR_INPUT;
    nlen += 257;
    ndist += 1;
    ncode += 4;
    if (nlen > 286 || ndist > 30) return INFLATE_ERR_DATA;
    memset(lens, 0, sizeof lens);
    for (i = 0; i < ncode; i++) {
        int v = get_bits(s, 3);
        if (v < 0) return INFLATE_ERR_INPUT;
        lens[ORDER[i]] = (uint8_t)v;
    }
    if (build(&lencode, lens, 19) != 0) return INFLATE_ERR_DATA;
    idx = 0;
    while (idx < nlen + ndist) {
        int sym = decode(s, &lencode), rep, val = 0;
        if (sym == -1) return INFLATE_ERR_INPUT;
        if (sym < 0) return INFLATE_ERR_DATA;
        if (sym < 16) {
            lens[idx++] = (uint8_t)sym;
            continue;
        }
        if (sym == 16) {
            if (idx == 0) return INFLATE_ERR_DATA;
            val = lens[idx - 1];
            rep = get_bits(s, 2);
            if (rep < 0) return INFLATE_ERR_INPUT;
            rep += 3;
        } else if (sym == 17) {
            rep = get_bits(s, 3);
            if (rep < 0) return INFLATE_ERR_INPUT;
            rep += 3;
        } else {
            rep = get_bits(s, 7);
            if (rep < 0) return INFLATE_ERR_INPUT;
            rep += 11;
        }
        if (idx + rep > nlen + ndist) return INFLATE_ERR_DATA;
        while (rep--) lens[idx++] = (uint8_t)val;
    }
    if (lens[256] == 0) return INFLATE_ERR_DATA; /* no end-of-block code */
    if (build(&lit, lens, nlen) != 0 || build(&dist, lens + nlen, ndist) != 0) return INFLATE_ERR_DATA;
    return codes(s, &lit, &dist);
}

int inflate_run(inflate_t *s) {
    int last, type, rc;
    s->in_pos = s->in_len = 0;
    s->in_end = 0;
    s->bits = 0;
    s->nbits = 0;
    s->wpos = 0;
    s->total = 0;
    s->stop = 0;
    do {
        if ((last = get_bits(s, 1)) < 0 || (type = get_bits(s, 2)) < 0) return INFLATE_ERR_INPUT;
        if (type == 0) rc = stored(s);
        else if (type == 1) rc = fixed(s);
        else if (type == 2) rc = dynamic(s);
        else rc = INFLATE_ERR_DATA;
        if (rc != INFLATE_OK) return rc;
    } while (!last);
    if (s->wpos && s->flush(s->ctx, s->win, s->wpos) != 0) return INFLATE_ERR_STOP;
    s->wpos = 0;
    return INFLATE_OK;
}

uint32_t inflate_crc32(uint32_t crc, const uint8_t *p, size_t n) {
    static uint32_t table[256];
    static int ready;
    size_t i;
    if (!__atomic_load_n(&ready, __ATOMIC_ACQUIRE)) { /* two first calls build the same table */
        uint32_t k, c;
        for (k = 0; k < 256; k++) {
            c = k;
            for (i = 0; i < 8; i++) c = (c & 1) ? 0xEDB88320u ^ (c >> 1) : c >> 1;
            table[k] = c;
        }
        __atomic_store_n(&ready, 1, __ATOMIC_RELEASE);
    }
    crc = ~crc;
    for (i = 0; i < n; i++) crc = table[(crc ^ p[i]) & 0xff] ^ (crc >> 8);
    return ~crc;
}
