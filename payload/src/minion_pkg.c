/* minion_pkg.h: pure, host-tested (tests/minion_pkg_selftest.c). */
#include "minion_pkg.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "json_lite.h"
#include "path_policy.h"

#define SFO_ID 0x1000u
#define ICON_ID 0x1200u
#define SFO_MAX (64u << 10)
#define ENTRY_ENCRYPTED 0x80000000u
#define MAX_ENTRIES 4096u
#define CHUNK 64u /* entries read at a time */

static uint32_t be32(const uint8_t *p) {
    return ((uint32_t)p[0] << 24) | ((uint32_t)p[1] << 16) | ((uint32_t)p[2] << 8) | p[3];
}
static uint32_t le32(const uint8_t *p) {
    return ((uint32_t)p[3] << 24) | ((uint32_t)p[2] << 16) | ((uint32_t)p[1] << 8) | p[0];
}
static uint16_t le16(const uint8_t *p) { return (uint16_t)(p[0] | (p[1] << 8)); }

int mpk_sfo_get(const uint8_t *b, size_t n, const char *key, char *out, size_t cap) {
    uint32_t kt, dt, cnt, i;
    size_t kl = strlen(key);
    if (cap) out[0] = 0;
    if (!b || n < 20 || memcmp(b, "\0PSF", 4) != 0 || !cap) return -1;
    kt = le32(b + 8);
    dt = le32(b + 12);
    cnt = le32(b + 16);
    if (cnt > 512 || 20 + (size_t)cnt * 16 > n || kt > n || dt > n) return -1;
    for (i = 0; i < cnt; i++) {
        const uint8_t *e = b + 20 + (size_t)i * 16;
        size_t ko = (size_t)kt + le16(e), len = le32(e + 4), off = (size_t)dt + le32(e + 12);
        uint16_t fmt = le16(e + 2);
        if (ko >= n || n - ko < kl + 1 || memcmp(b + ko, key, kl) != 0 || b[ko + kl] != 0) continue;
        if (off > n || len > n - off) return -1;
        if (fmt == 0x0404) {
            if (len < 4) return -1;
            snprintf(out, cap, "%u", (unsigned)le32(b + off));
            return 1;
        }
        {
            size_t k = 0;
            while (k < len && b[off + k]) k++;
            if (k >= cap) k = cap - 1;
            memcpy(out, b + off, k);
            out[k] = 0;
            /* No control bytes in what a page shows. */
            for (k = 0; out[k]; k++)
                if ((unsigned char)out[k] < 0x20) out[k] = ' ';
            return 1;
        }
    }
    return 0;
}

void mpk_firmware_text(uint32_t v, char out[8]) {
    unsigned major = (v >> 24) & 0xFF, minor = (v >> 16) & 0xFF;
    char hx[8];
    if (!v) {
        out[0] = 0;
        return;
    }
    /* 0x11 is "11": the hex digits read as decimal. */
    snprintf(hx, sizeof hx, "%x", major);
    snprintf(out, 8, "%u.%02x", (unsigned)strtoul(hx, NULL, 10) % 100u, minor);
}

const char *mpk_kind_word(int kind) {
    switch (kind) {
    case MPK_GAME: return "Game";
    case MPK_UPDATE: return "Update";
    case MPK_ADDON: return "Add-on";
    default: return "Other";
    }
}

int mpk_read_info(mpk_read_fn rd, void *arg, uint64_t file_size, mpk_info_t *out, const char **why) {
    uint8_t h[PKG_HEADER_NEED], t[CHUNK * 32];
    uint32_t count, table, i;
    uint64_t sfo_off = 0, limit;
    uint32_t sfo_len = 0;
    int have_sfo = 0;
    static const char *dummy;
    if (!why) why = &dummy;
    *why = "";
    memset(out, 0, sizeof *out);
    if (file_size && file_size < PKG_HEADER_NEED) {
        *why = "too short";
        return -1;
    }
    if (rd(arg, 0, h, sizeof h) != 0) {
        *why = "too short";
        return -1;
    }
    if (pkg_header_parse(h, sizeof h, &out->h) != 0) {
        *why = "not a PS4 package";
        return -1;
    }
    limit = file_size ? file_size : out->h.size;
    count = be32(h + 0x10);
    table = be32(h + 0x18);
    if (count > MAX_ENTRIES) count = MAX_ENTRIES;
    for (i = 0; i < count; i += CHUNK) {
        uint32_t k, m = count - i < CHUNK ? count - i : CHUNK;
        uint64_t at = (uint64_t)table + (uint64_t)i * 32;
        if (limit && at + (uint64_t)m * 32 > limit) break;
        if (rd(arg, at, t, (size_t)m * 32) != 0) break;
        for (k = 0; k < m; k++) {
            const uint8_t *e = t + k * 32;
            uint32_t id = be32(e), flags1 = be32(e + 8), off = be32(e + 16), len = be32(e + 20);
            if (id == SFO_ID && !have_sfo && len > 0 && len <= SFO_MAX && (!limit || (uint64_t)off + len <= limit)) {
                sfo_off = off;
                sfo_len = len;
                have_sfo = 1;
            } else if (id == ICON_ID && !out->icon_len && !(flags1 & ENTRY_ENCRYPTED) && len > 8 && len <= MPK_ICON_MAX &&
                       (!limit || (uint64_t)off + len <= limit)) {
                out->icon_off = off;
                out->icon_len = len;
            }
        }
        if (have_sfo && out->icon_len) break;
    }
    if (have_sfo) {
        uint8_t *s = malloc(sfo_len);
        if (s && rd(arg, sfo_off, s, sfo_len) == 0) {
            char app_ver[12], ver[12], sys[16];
            (void)mpk_sfo_get(s, sfo_len, "TITLE", out->title, sizeof out->title);
            (void)mpk_sfo_get(s, sfo_len, "CATEGORY", out->category, sizeof out->category);
            if (mpk_sfo_get(s, sfo_len, "APP_VER", app_ver, sizeof app_ver) != 1) app_ver[0] = 0;
            if (mpk_sfo_get(s, sfo_len, "VERSION", ver, sizeof ver) != 1) ver[0] = 0;
            snprintf(out->version, sizeof out->version, "%s", app_ver[0] ? app_ver : ver);
            if (mpk_sfo_get(s, sfo_len, "SYSTEM_VER", sys, sizeof sys) == 1)
                mpk_firmware_text((uint32_t)strtoul(sys, NULL, 10), out->system_ver);
        }
        free(s);
    }
    if (out->h.is_patch || !strcmp(out->category, "gp")) out->kind = MPK_UPDATE;
    else if (!strncmp(out->category, "gd", 2)) out->kind = MPK_GAME;
    else if (!strcmp(out->category, "ac") || out->h.content_type == 0x1B || out->h.content_type == 0x1C) out->kind = MPK_ADDON;
    else if (!out->category[0] && out->h.content_type == 0x1A) out->kind = MPK_GAME;
    else out->kind = MPK_OTHER;
    return 0;
}

/* ---- sources ---- */

const char *const mpk_roots[] = { "/data",     "/mnt/usb0", "/mnt/usb1", "/mnt/usb2", "/mnt/usb3",
                                  "/mnt/usb4", "/mnt/usb5", "/mnt/usb6", "/mnt/usb7", "/mnt/ext0"
#ifdef MPK_TEST_ROOT
                                  , MPK_TEST_ROOT
#endif
};
const int mpk_n_roots = (int)(sizeof mpk_roots / sizeof mpk_roots[0]);

/* A '/'-separated relative path: names that are not "", "." or ".."; printable (UTF-8 allowed), no
 * backslash or double quote (the installer's request carries the path as it is). */
static int rel_ok(const char *r, int allow_empty) {
    const char *s = r;
    if (!*r) return allow_empty;
    for (;;) {
        const char *e = strchr(s, '/');
        size_t l = e ? (size_t)(e - s) : strlen(s);
        size_t k;
        if (l == 0 || (l == 1 && s[0] == '.') || (l == 2 && s[0] == '.' && s[1] == '.')) return 0;
        for (k = 0; k < l; k++) {
            unsigned char c = (unsigned char)s[k];
            if (c < 0x20 || c == 0x7f || c == '\\' || c == '"') return 0;
        }
        if (!e) return 1;
        s = e + 1;
    }
}

int mpk_local_ok(const char *p, int allow_root) {
    int i;
    if (!p || p[0] != '/' || strlen(p) >= MPK_SRC_CAP) return 0;
    for (i = 0; i < mpk_n_roots; i++) {
        size_t l = strlen(mpk_roots[i]);
        if (strncmp(p, mpk_roots[i], l) != 0) continue;
        if (p[l] == 0) return allow_root;
        if (p[l] != '/') continue;
        if (!rel_ok(p + l + 1, 0)) return 0;
        return !path_in_protected(p);
    }
    return 0;
}

int mpk_smb_ok(const char *src, int allow_top, char id[9], char *rel, size_t rcap) {
    int i;
    const char *r;
    if (!src || strncmp(src, "smb://", 6) != 0 || strlen(src) >= MPK_SRC_CAP) return 0;
    for (i = 0; i < 8; i++) {
        char c = src[6 + i];
        if (!((c >= '0' && c <= '9') || (c >= 'a' && c <= 'f'))) return 0;
    }
    if (src[14] != '/' && !(src[14] == 0 && allow_top)) return 0;
    r = src[14] ? src + 15 : "";
    if (!rel_ok(r, allow_top) || strlen(r) >= rcap) return 0;
    memcpy(id, src + 6, 8);
    id[8] = 0;
    snprintf(rel, rcap, "%s", r);
    return 1;
}

int mpk_link_ok(const char *u, int *https) {
    const char *h, *p;
    size_t n;
    if (!u) return 0;
    n = strlen(u);
    if (n >= 500) return 0;
    if (!strncmp(u, "http://", 7)) h = u + 7, *https = 0;
    else if (!strncmp(u, "https://", 8)) h = u + 8, *https = 1;
    else return 0;
    for (p = u; *p; p++) {
        unsigned char c = (unsigned char)*p;
        if (c <= 0x20 || c == 0x7f || c == '"' || c == '\\' || c == '<' || c == '>' || c == '\'' || c == '`') return 0;
    }
    /* A host, no user name in it. */
    if (!*h || *h == '/' || *h == ':' || *h == '?' || *h == '#') return 0;
    for (p = h; *p && *p != '/' && *p != '?' && *p != '#'; p++)
        if (*p == '@') return 0;
    return 1;
}

int mpk_src_kind(const char *src) {
    char id[9], rel[MPK_SRC_CAP];
    int https;
    if (!src || !*src) return MPK_SRC_BAD;
    if (src[0] == '/') return mpk_local_ok(src, 0) ? MPK_SRC_LOCAL : MPK_SRC_BAD;
    if (!strncmp(src, "smb://", 6)) return mpk_smb_ok(src, 0, id, rel, sizeof rel) ? MPK_SRC_SMB : MPK_SRC_BAD;
    if (mpk_link_ok(src, &https)) return MPK_SRC_LINK;
    return MPK_SRC_BAD;
}

void mpk_file_name(const char *src, char *out, size_t cap) {
    const char *end = src + strlen(src), *s;
    /* A link: up to its query. */
    if (!strncmp(src, "http", 4)) {
        const char *q = strpbrk(src, "?#");
        if (q) end = q;
    }
    while (end > src && end[-1] == '/') end--;
    s = end;
    while (s > src && s[-1] != '/') s--;
    if ((size_t)(end - s) >= cap) end = s + cap - 1;
    memcpy(out, s, (size_t)(end - s));
    out[end - s] = 0;
}

int mpk_is_pkg_name(const char *name) {
    size_t n = strlen(name);
    return n > 4 && name[n - 4] == '.' && (name[n - 3] | 0x20) == 'p' && (name[n - 2] | 0x20) == 'k' &&
           (name[n - 1] | 0x20) == 'g';
}

int mpk_name_ok(const char *name) {
    const char *p;
    if (!name[0] || !strcmp(name, ".") || !strcmp(name, "..")) return 0;
    for (p = name; *p; p++) {
        unsigned char c = (unsigned char)*p;
        if (c < 0x20 || c == 0x7f || c == '/' || c == '\\' || c == '"') return 0;
    }
    return 1;
}

/* ---- JSON ---- */

int mpk_json_array(const char *json, size_t n, const char *key, const char **items, size_t *lens, int max) {
    const char *e = json + n, *p = top_value(json, n, key);
    int k = 0;
    if (!p || *p != '[') return -1;
    p = ws(p + 1, e);
    if (p < e && *p == ']') return 0;
    while (p < e) {
        const char *s = p, *a = skip_val(p, e);
        if (!a) return -1;
        if (k < max) {
            items[k] = s;
            lens[k] = (size_t)(a - s);
            k++;
        }
        p = ws(a, e);
        if (p < e && *p == ',') {
            p = ws(p + 1, e);
            continue;
        }
        if (p < e && *p == ']') return k;
        return -1;
    }
    return -1;
}

int mpk_json_str(const char *obj, size_t n, const char *key, char *out, size_t cap) {
    return json_lite_str(obj, n, key, out, cap);
}

int mpk_json_bool(const char *obj, size_t n, const char *key, int *out) { return json_lite_bool(obj, n, key, out); }

int mpk_json_u64(const char *obj, size_t n, const char *key, uint64_t *out) {
    const char *e = obj + n, *p = top_value(obj, n, key);
    uint64_t v = 0;
    int d = 0;
    if (!p) return 0;
    while (p < e && *p >= '0' && *p <= '9') {
        if (++d > 19) return -1;
        v = v * 10 + (uint64_t)(*p - '0');
        p++;
    }
    if (!d || (p < e && !is_delim(*p))) return -1;
    *out = v;
    return 1;
}

int mpk_json_strval(const char *p, size_t n, char *out, size_t cap) {
    const char *after;
    if (decode_str(p, p + n, out, cap, &after) != 1 || after != p + n) {
        if (cap) out[0] = 0;
        return -1;
    }
    return 1;
}

/* ---- the Collection ---- */

int mpk_ver_cmp(const char *a, const char *b) {
    int da = 0, db = 0;
    const char *p;
    for (p = a; *p; p++) da |= (*p >= '0' && *p <= '9');
    for (p = b; *p; p++) db |= (*p >= '0' && *p <= '9');
    if (!da || !db) return MPK_VER_UNKNOWN;
    while (*a || *b) {
        unsigned long x = 0, y = 0;
        while (*a && (*a < '0' || *a > '9')) a++;
        while (*b && (*b < '0' || *b > '9')) b++;
        while (*a >= '0' && *a <= '9') x = x * 10 + (unsigned long)(*a++ - '0');
        while (*b >= '0' && *b <= '9') y = y * 10 + (unsigned long)(*b++ - '0');
        if (x != y) return x < y ? -1 : 1;
    }
    return 0;
}

static int newer(mpk_cmp_fn cmp, const char *a, const char *b) {
    int r = cmp(a, b);
    return r != MPK_VER_UNKNOWN && r > 0;
}

static int by_name(const void *x, const void *y) {
    const mpk_title_t *a = x, *b = y;
    int c = strcmp(a->name, b->name);
    return c ? c : strcmp(a->title_id, b->title_id);
}

int mpk_group(const mpk_copy_t *c, int n, mpk_title_t *out, int max) {
    int k = 0, i, j;
    for (i = 0; i < n; i++) {
        mpk_title_t *t = NULL;
        for (j = 0; j < k; j++)
            if (!strcmp(out[j].title_id, c[i].title_id)) t = &out[j];
        if (!t) {
            if (k >= max) continue;
            t = &out[k++];
            memset(t, 0, sizeof *t);
            memcpy(t->title_id, c[i].title_id, sizeof t->title_id);
            t->game = t->update = -1;
        }
        t->n_copies++;
        /* The game's own title names it best; else any copy's. */
        if (c[i].title[0] && (!t->name[0] || c[i].kind == MPK_GAME)) snprintf(t->name, sizeof t->name, "%s", c[i].title);
        if (c[i].kind == MPK_GAME && (t->game < 0 || newer(mpk_ver_cmp, c[i].version, c[t->game].version))) t->game = i;
        if (c[i].kind == MPK_UPDATE && (t->update < 0 || newer(mpk_ver_cmp, c[i].version, c[t->update].version)))
            t->update = i;
    }
    for (j = 0; j < k; j++) {
        mpk_title_t *t = &out[j];
        const char *g = t->game >= 0 ? c[t->game].version : "", *u = t->update >= 0 ? c[t->update].version : "";
        snprintf(t->newest, sizeof t->newest, "%s", newer(mpk_ver_cmp, u, g) || !g[0] ? u : g);
        if (!t->name[0]) snprintf(t->name, sizeof t->name, "%s", t->title_id);
    }
    qsort(out, (size_t)k, sizeof *out, by_name);
    return k;
}

int mpk_next(const mpk_copy_t *c, int n, const mpk_title_t *t, int installed, const char *inst_ver, mpk_cmp_fn cmp,
             mpk_have_fn have, int *next, int max_next, int *n_next) {
    int k = 0, i, j, state;
    *n_next = 0;
    if (installed) {
        int upd = t->update >= 0 && newer(cmp, c[t->update].version, inst_ver ? inst_ver : "");
        if (upd && k < max_next) next[k++] = t->update;
        state = upd ? MPK_ST_UPDATE : MPK_ST_UP_TO_DATE;
    } else if (t->game < 0) {
        state = MPK_ST_NEEDS_GAME;
    } else {
        state = MPK_ST_NOT_INSTALLED;
        if (k < max_next) next[k++] = t->game;
        if (t->update >= 0 && newer(cmp, c[t->update].version, c[t->game].version) && k < max_next) next[k++] = t->update;
    }
    if (installed ? have != NULL : t->game >= 0) {
        /* Each add-on once (its newest copy), after the game. */
        for (i = 0; i < n && k < max_next; i++) {
            int best = i, seen = 0;
            if (c[i].kind != MPK_ADDON || strcmp(c[i].title_id, t->title_id)) continue;
            for (j = 0; j < n; j++) {
                if (j == i || c[j].kind != MPK_ADDON || strcmp(c[j].content_id, c[i].content_id)) continue;
                if (j < i) seen = 1;
                if (newer(mpk_ver_cmp, c[j].version, c[best].version)) best = j;
            }
            if (!seen && !(installed && have(c[i].title_id, c[i].content_id))) next[k++] = best;
        }
    }
    *n_next = k;
    return state;
}
