/* apps.h: the parts with no Sony calls (host-tested). */
#include "apps.h"

#include <stdio.h>
#include <string.h>

/* The bodies are {"key":"value"} objects our own engine writes. */
/* The string value of "key" in body (no escapes), into out. 0, or -1 when absent/bad. */
int apps_json_str(const char *body, size_t len, const char *key, char *out, size_t cap) {
    char pat[40];
    const char *p, *end = body + len, *v;
    size_t n;
    if (!body || !cap) return -1;
    n = (size_t)snprintf(pat, sizeof pat, "\"%s\"", key);
    if (n >= sizeof pat) return -1;
    for (p = body; p + n <= end; p++) {
        if (memcmp(p, pat, n) != 0) continue;
        p += n;
        while (p < end && (*p == ' ' || *p == ':' || *p == '\t')) p++;
        if (p >= end || *p != '"') return -1;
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

