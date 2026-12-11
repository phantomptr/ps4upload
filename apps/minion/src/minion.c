/* PS4Upload Minion - which address to open, the address file and the messages (minion.h).
 * SPDX-License-Identifier: GPL-3.0-or-later */
#include "minion.h"

#include <string.h>

static int space(char c) {
    return c == ' ' || c == '\t' || c == '\r' || c == '\n';
}

int minion_read_url(const char *raw, long n, char *out, size_t cap) {
    size_t a = 0, b, len, i;
    if (cap) out[0] = 0;
    if (!raw || n <= 0) return MINION_URL_NONE;
    b = (size_t)n;
    while (a < b && space(raw[a])) a++;
    while (b > a && space(raw[b - 1])) b--;
    if (a == b) return MINION_URL_NONE;
    len = b - a;
    if (len > MINION_URL_MAX || len + 1 > cap) return MINION_URL_BAD;
    if (!(len > 7 && strncmp(raw + a, "http://", 7) == 0) && !(len > 8 && strncmp(raw + a, "https://", 8) == 0))
        return MINION_URL_BAD;
    /* One line of plain address characters: no spaces, quotes, controls or other lines. */
    for (i = a; i < b; i++) {
        unsigned char c = (unsigned char)raw[i];
        if (c <= ' ' || c >= 0x7f || c == '"' || c == '<' || c == '>' || c == '\\' || c == '`') return MINION_URL_BAD;
    }
    memcpy(out, raw + a, len);
    out[len] = 0;
    return MINION_URL_OK;
}

int minion_pick(int helper_answered, const char *raw, long n, char *out, size_t cap) {
    if (cap) out[0] = 0;
    if (helper_answered) {
        if (sizeof MINION_HELPER_URL > cap) return MINION_OPEN_NONE;
        memcpy(out, MINION_HELPER_URL, sizeof MINION_HELPER_URL);
        return MINION_OPEN_HELPER;
    }
    if (minion_read_url(raw, n, out, cap) == MINION_URL_OK) return MINION_OPEN_COMPUTER;
    if (cap) out[0] = 0;
    return MINION_OPEN_NONE;
}

void minion_fill(char *out, size_t cap, const char *text, const char *url) {
    size_t o = 0;
    const char *p = text;
    if (!cap) return;
    while (*p && o + 1 < cap) {
        if (strncmp(p, "{url}", 5) == 0) {
            const char *u = url ? url : "";
            while (*u && o + 1 < cap) out[o++] = *u++;
            p += 5;
        } else {
            out[o++] = *p++;
        }
    }
    out[o] = 0;
}
