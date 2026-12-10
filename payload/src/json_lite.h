/* Reading a small JSON request: strings and booleans of the top object. Included where it is used
 * (one copy each); bounded, never recurses. */
#ifndef PS4UPLOAD_JSON_LITE_H
#define PS4UPLOAD_JSON_LITE_H

#include <stddef.h>
#include <stdint.h>
#include <string.h>

/* ---- a bounded JSON scanner (never reads past `e`, never recurses) ---- */

static const char *ws(const char *p, const char *e) {
    while (p < e && (*p == ' ' || *p == '\t' || *p == '\n' || *p == '\r')) p++;
    return p;
}

/* p at '"': the byte after the closing quote, or NULL when the text ends first. */
static const char *skip_str(const char *p, const char *e) {
    for (p++; p < e; p++) {
        if (*p == '\\') {
            if (++p >= e) return NULL;
        } else if (*p == '"') {
            return p + 1;
        }
    }
    return NULL;
}

static int is_delim(char c) { return c == ',' || c == '}' || c == ']' || c == ' ' || c == '\t' || c == '\n' || c == '\r'; }

/* One value starting at p: the byte after it, or NULL. Containers are skipped by counting
 * brackets outside strings (iterative: a 64 KiB body of '[' cannot exhaust the stack). */
static const char *skip_val(const char *p, const char *e) {
    int depth = 0;
    if (p >= e) return NULL;
    if (*p == '"') return skip_str(p, e);
    if (*p != '{' && *p != '[') {
        const char *s = p;
        while (p < e && !is_delim(*p)) p++;
        return p > s ? p : NULL;
    }
    while (p < e) {
        if (*p == '"') {
            p = skip_str(p, e);
            if (!p) return NULL;
            continue;
        }
        if (*p == '{' || *p == '[') depth++;
        else if (*p == '}' || *p == ']') {
            if (--depth == 0) return p + 1;
        }
        p++;
    }
    return NULL;
}

/* The first byte of top-level `key`'s value in the object `json`, or NULL (absent, or not an
 * object). Keys are compared as they are written: a key spelled with escapes does not match. */
static const char *top_value(const char *json, size_t n, const char *key) {
    const char *e = json + n, *p = ws(json, e);
    size_t kl = strlen(key);
    if (!json || p >= e || *p != '{') return NULL;
    p++;
    for (;;) {
        const char *ks, *ke;
        p = ws(p, e);
        if (p >= e || *p != '"') return NULL;
        ks = p + 1;
        ke = skip_str(p, e);
        if (!ke) return NULL;
        p = ws(ke, e);
        if (p >= e || *p != ':') return NULL;
        p = ws(p + 1, e);
        if (p >= e) return NULL;
        if ((size_t)(ke - 1 - ks) == kl && memcmp(ks, key, kl) == 0) return p;
        p = skip_val(p, e);
        if (!p) return NULL;
        p = ws(p, e);
        if (p < e && *p == ',') {
            p++;
            continue;
        }
        return NULL;
    }
}

static int hexval(char c) {
    if (c >= '0' && c <= '9') return c - '0';
    if (c >= 'a' && c <= 'f') return c - 'a' + 10;
    if (c >= 'A' && c <= 'F') return c - 'A' + 10;
    return -1;
}

/* Four hex digits at p (bounded by e): the value, or -1. */
static long hex4(const char *p, const char *e) {
    long v = 0;
    int i;
    if (e - p < 4) return -1;
    for (i = 0; i < 4; i++) {
        int h = hexval(p[i]);
        if (h < 0) return -1;
        v = v * 16 + h;
    }
    return v;
}

/* The JSON string at p ('"') unescaped into out (see json_lite_str): 1 with *after past its closing
 * quote, or -1. */
static int decode_str(const char *p, const char *e, char *out, size_t cap, const char **after) {
    size_t o = 0;
    if (cap) out[0] = '\0';
    if (p >= e || *p != '"' || cap == 0) return -1;
    for (p++; p < e; p++) {
        unsigned char c = (unsigned char)*p;
        unsigned long cp;
        uint8_t u[4];
        size_t k, ul;
        if (c == '"') {
            out[o] = '\0';
            *after = p + 1;
            return 1;
        }
        if (c < 0x20) return -1; /* a raw control character is not JSON */
        if (c != '\\') {
            if (o + 1 >= cap) return -1;
            out[o++] = (char)c;
            continue;
        }
        if (++p >= e) return -1;
        switch (*p) {
        case '"': cp = '"'; break;
        case '\\': cp = '\\'; break;
        case '/': cp = '/'; break;
        case 'b': cp = '\b'; break;
        case 'f': cp = '\f'; break;
        case 'n': cp = '\n'; break;
        case 'r': cp = '\r'; break;
        case 't': cp = '\t'; break;
        case 'u': {
            long v = hex4(p + 1, e);
            if (v < 0) return -1;
            p += 4;
            if (v >= 0xdc00 && v <= 0xdfff) return -1; /* a low surrogate first */
            if (v >= 0xd800 && v <= 0xdbff) {
                long lo;
                if (e - p < 7 || p[1] != '\\' || p[2] != 'u') return -1;
                lo = hex4(p + 3, e);
                if (lo < 0xdc00 || lo > 0xdfff) return -1;
                p += 6;
                v = 0x10000 + ((v - 0xd800) << 10) + (lo - 0xdc00);
            }
            if (v == 0) return -1; /* would cut a path short */
            cp = (unsigned long)v;
            break;
        }
        default:
            return -1;
        }
        if (cp < 0x80) {
            u[0] = (uint8_t)cp;
            ul = 1;
        } else if (cp < 0x800) {
            u[0] = (uint8_t)(0xc0 | (cp >> 6));
            u[1] = (uint8_t)(0x80 | (cp & 0x3f));
            ul = 2;
        } else if (cp < 0x10000) {
            u[0] = (uint8_t)(0xe0 | (cp >> 12));
            u[1] = (uint8_t)(0x80 | ((cp >> 6) & 0x3f));
            u[2] = (uint8_t)(0x80 | (cp & 0x3f));
            ul = 3;
        } else {
            u[0] = (uint8_t)(0xf0 | (cp >> 18));
            u[1] = (uint8_t)(0x80 | ((cp >> 12) & 0x3f));
            u[2] = (uint8_t)(0x80 | ((cp >> 6) & 0x3f));
            u[3] = (uint8_t)(0x80 | (cp & 0x3f));
            ul = 4;
        }
        if (o + ul >= cap) return -1;
        for (k = 0; k < ul; k++) out[o++] = (char)u[k];
    }
    out[0] = '\0';
    return -1; /* no closing quote */
}

static int json_lite_str(const char *json, size_t n, const char *key, char *out, size_t cap) {
    const char *p = top_value(json, n, key), *after;
    if (cap) out[0] = '\0';
    if (!p) return 0;
    if (decode_str(p, json + n, out, cap, &after) != 1) {
        if (cap) out[0] = '\0';
        return -1;
    }
    return 1;
}

static int json_lite_bool(const char *json, size_t n, const char *key, int *out) {
    const char *e = json + n, *p = top_value(json, n, key);
    if (!p) return 0;
    if (e - p >= 4 && memcmp(p, "true", 4) == 0 && (e - p == 4 || is_delim(p[4]))) {
        *out = 1;
        return 1;
    }
    if (e - p >= 5 && memcmp(p, "false", 5) == 0 && (e - p == 5 || is_delim(p[5]))) {
        *out = 0;
        return 1;
    }
    return -1;
}

#endif
