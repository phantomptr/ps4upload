/* apps.h: the parts with no Sony calls (host-tested). */
#include "apps.h"

#include <stdio.h>
#include <string.h>

/* The bodies are {"key":"value"} objects our own engine writes. */
/* Where the value of "key" starts: past the first "key" a colon follows (the same word as another
 * key's value is not it). NULL when there is none. */
static const char *value_of(const char *body, const char *end, const char *pat, size_t n) {
    const char *p, *v;
    for (p = body; (size_t)(end - p) >= n; p++) {
        if (memcmp(p, pat, n) != 0) continue;
        for (v = p + n; v < end && (*v == ' ' || *v == '\t'); v++) {}
        if (v >= end || *v != ':') continue;
        for (v++; v < end && (*v == ' ' || *v == '\t'); v++) {}
        return v;
    }
    return NULL;
}

/* The string value of "key" in body (no escapes), into out. 0, or -1 when absent/bad. */
int apps_json_str(const char *body, size_t len, const char *key, char *out, size_t cap) {
    char pat[40];
    const char *p, *end = body ? body + len : NULL, *v;
    size_t n;
    if (!body || !cap) return -1;
    n = (size_t)snprintf(pat, sizeof pat, "\"%s\"", key);
    if (n >= sizeof pat) return -1;
    p = value_of(body, end, pat, n);
    if (!p || p >= end || *p != '"') return -1;
    v = ++p;
    while (p < end && *p != '"') {
        if (*p == '\\' || (unsigned char)*p < 0x20) return -1;
        p++;
    }
    if (p >= end || (size_t)(p - v) >= cap) return -1;
    memcpy(out, v, (size_t)(p - v));
    out[p - v] = 0;
    return 0;
}

/* The whole-number value of "key" in body: a JSON number or a quoted one ("12"), optionally
 * negative. 0, or -1 when absent, not a whole number, or past +-2^53. */
int apps_json_int(const char *body, size_t len, const char *key, long long *out) {
    char pat[40];
    const char *p, *end = body ? body + len : NULL;
    size_t n;
    int quoted = 0, neg = 0, digits = 0;
    long long v = 0;
    if (!body || !out) return -1;
    n = (size_t)snprintf(pat, sizeof pat, "\"%s\"", key);
    if (n >= sizeof pat) return -1;
    for (p = body; p + n <= end; p++) {
        if (memcmp(p, pat, n) != 0) continue;
        p += n;
        while (p < end && (*p == ' ' || *p == '\t')) p++;
        if (p >= end) return -1;
        if (*p != ':') continue; /* another key's value */
        p++;
        while (p < end && (*p == ' ' || *p == '\t')) p++;
        if (p < end && *p == '"') {
            quoted = 1;
            p++;
        }
        if (p < end && *p == '-') {
            neg = 1;
            p++;
        }
        while (p < end && *p >= '0' && *p <= '9') {
            if (++digits > 16) return -1;
            v = v * 10 + (*p - '0');
            p++;
        }
        if (!digits || v > (1LL << 53)) return -1;
        if (quoted && (p >= end || *p != '"')) return -1;
        if (!quoted && p < end && *p != ',' && *p != '}' && *p != ' ' && *p != '\n' && *p != '\r' && *p != '\t')
            return -1;
        *out = neg ? -v : v;
        return 0;
    }
    return -1;
}

/* A title id: four capital letters and five digits. */
int apps_title_id_ok(const char *t) {
    int i;
    if (!t || strlen(t) != 9) return 0;
    for (i = 0; i < 4; i++)
        if (t[i] < 'A' || t[i] > 'Z') return 0;
    for (i = 4; i < 9; i++)
        if (t[i] < '0' || t[i] > '9') return 0;
    return 1;
}

int apps_addon_label_ok(const char *l) {
    int i;
    if (!l || strlen(l) != 16) return 0;
    for (i = 0; i < 16; i++)
        if (!((l[i] >= 'A' && l[i] <= 'Z') || (l[i] >= 'a' && l[i] <= 'z') || (l[i] >= '0' && l[i] <= '9'))) return 0;
    return 1;
}

int apps_is_app_id(int id) { return id > 0 && ((uint32_t)id & ~0xFFFFFFu) == 0x60000000u; }

int apps_front_state(int code, int (*game_runs)(void)) {
    if (apps_is_app_id(code)) return 1;
    if (code == 0 || code == -1) return 0;
    return game_runs() == 0 ? 0 : -1;
}
