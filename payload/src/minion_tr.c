/* Minion's words inside the helper (minion_tr.h). Pure: host-tested by tests/minion_selftest.c. */
#include "minion_tr.h"

#include <string.h>

static int lower(int c) { return c >= 'A' && c <= 'Z' ? c + 32 : c; }

static int same_nocase(const char *a, const char *b, size_t n) {
    size_t i;
    for (i = 0; i < n; i++) {
        if (lower((unsigned char)a[i]) != lower((unsigned char)b[i])) return 0;
        if (!a[i]) return 1;
    }
    return 1;
}

static const char *known_n(const char *code, size_t n) {
    unsigned i;
    for (i = 0; i < minion_lang_count; i++) {
        const char *c = minion_lang_codes[i];
        if (strlen(c) == n && same_nocase(c, code, n)) return c;
    }
    return NULL;
}

const char *minion_lang_known(const char *code) {
    size_t n;
    if (!code) return NULL;
    while (*code == ' ') code++;
    n = strlen(code);
    while (n && code[n - 1] == ' ') n--;
    return n ? known_n(code, n) : NULL;
}

static int has_nocase(const char *s, size_t n, const char *needle) {
    size_t k = strlen(needle), i;
    for (i = 0; i + k <= n; i++)
        if (same_nocase(s + i, needle, k)) return 1;
    return 0;
}

const char *minion_lang_from_accept(const char *header) {
    const char *p = header;
    if (!p) return NULL;
    while (*p) {
        const char *s, *e, *found;
        size_t n, base;
        while (*p == ' ' || *p == ',') p++;
        s = p;
        while (*p && *p != ',' && *p != ';') p++;
        e = p;
        while (*p && *p != ',') p++;
        while (e > s && e[-1] == ' ') e--;
        n = (size_t)(e - s);
        if (n == 0 || (n == 1 && *s == '*')) continue;
        found = known_n(s, n);
        if (found) return found;
        for (base = 0; base < n && s[base] != '-' && s[base] != '_'; base++) {}
        if (base == 2 && same_nocase(s, "zh", 2))
            return (has_nocase(s, n, "tw") || has_nocase(s, n, "hk") || has_nocase(s, n, "hant")) ? "zh-TW" : "zh-CN";
        if (base == 2 && same_nocase(s, "pt", 2)) return "pt-BR";
        found = known_n(s, base);
        if (found) return found;
    }
    return NULL;
}

int minion_lang_rtl(const char *lang) { return lang && (!strcmp(lang, "ar") || !strcmp(lang, "fa")); }

static int key_index(const char *key) {
    int lo = 0, hi = (int)minion_key_count - 1;
    while (lo <= hi) {
        int mid = (lo + hi) / 2, c = strcmp(minion_keys[mid], key);
        if (c == 0) return mid;
        if (c < 0) lo = mid + 1;
        else hi = mid - 1;
    }
    return -1;
}

static int lang_index(const char *lang) {
    unsigned i;
    if (!lang) return 0;
    for (i = 0; i < minion_lang_count; i++)
        if (!strcmp(minion_lang_codes[i], lang)) return (int)i;
    return 0;
}

const char *minion_tr(const char *lang, const char *key, const char *fallback) {
    int k = key ? key_index(key) : -1;
    if (k >= 0) {
        const char *t = minion_texts[lang_index(lang)][k];
        if (t) return t;
        t = minion_texts[0][k];
        if (t) return t;
    }
    return fallback ? fallback : (key ? key : "");
}
