/* Minion on the PS4: the pure parts of the Cheats and Payloads screens (minion_catalog.h). */
#include "minion_catalog.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "json_lite.h"

/* ---- cheats ---- */

/* The engine's PS4 cheat repositories, in the order a file found in both is credited to. Keep in
 * step with engine/crates/ps4upload-engine/src/cheat_repos.rs repos(). */
const mcheat_repo_t mcheat_repos[MCHEAT_REPOS] = {
    { "goldhen", "https://raw.githubusercontent.com/GoldHEN/GoldHEN_Cheat_Repository/main/",
      { "json.txt", "shn.txt", "mc4.txt" }, "https://raw.githubusercontent.com/GoldHEN/GoldHEN_Cheat_Repository/main/", "",
      "" },
    { "henmix", "", { NULL, NULL, NULL }, "https://raw.githubusercontent.com/TeeKay87/HEN-Cheats-Collection/master/cheats/",
      "https://api.github.com/repos/TeeKay87/HEN-Cheats-Collection/git/trees/master?recursive=1", "cheats/" },
};

const mcheat_repo_t *mcheat_repo(const char *id) {
    int i;
    if (!id) return NULL;
    for (i = 0; i < MCHEAT_REPOS; i++)
        if (!strcmp(mcheat_repos[i].id, id)) return &mcheat_repos[i];
    return NULL;
}

static int is_alpha(char c) { return (c >= 'A' && c <= 'Z') || (c >= 'a' && c <= 'z'); }
static int is_digit(char c) { return c >= '0' && c <= '9'; }
static char upper(char c) { return c >= 'a' && c <= 'z' ? (char)(c - 32) : c; }
static char lower(char c) { return c >= 'A' && c <= 'Z' ? (char)(c + 32) : c; }

static int ieq(const char *a, const char *b) {
    while (*a && *b) {
        if (lower(*a) != lower(*b)) return 0;
        a++, b++;
    }
    return *a == *b;
}

int mcheat_parse_filename(const char *fn, char tid[10], char ver[16]) {
    const char *dot, *p, *end;
    size_t stem, i;
    tid[0] = 0;
    ver[0] = 0;
    if (!fn) return 0;
    dot = strrchr(fn, '.');
    stem = dot ? (size_t)(dot - fn) : strlen(fn);
    /* the title: up to the first '_' of the stem, exactly 4 letters and 5 digits */
    for (i = 0; i < stem && fn[i] != '_'; i++) {
    }
    if (i != 9) return 0;
    for (i = 0; i < 4; i++)
        if (!is_alpha(fn[i])) return 0;
    for (i = 4; i < 9; i++)
        if (!is_digit(fn[i])) return 0;
    for (i = 0; i < 9; i++) tid[i] = upper(fn[i]);
    tid[9] = 0;
    /* the version: the next part, digits and dots with at least one dot */
    if (stem > 9 && fn[9] == '_') {
        int dots = 0, ok = 1;
        p = fn + 10;
        end = p;
        while ((size_t)(end - fn) < stem && *end != '_') end++;
        if (end == p || (size_t)(end - p) >= 16) ok = 0;
        for (const char *q = p; ok && q < end; q++) {
            if (*q == '.') dots++;
            else if (!is_digit(*q)) ok = 0;
        }
        if (ok && dots) {
            memcpy(ver, p, (size_t)(end - p));
            ver[end - p] = 0;
        }
    }
    return 1;
}

int mcheat_ps4_title(const char *tid) {
    int i;
    if (!tid) return 0;
    for (i = 0; i < 4; i++)
        if (tid[i] < 'A' || tid[i] > 'Z') return 0;
    for (i = 4; i < 9; i++)
        if (!is_digit(tid[i])) return 0;
    return tid[9] == 0 && strncmp(tid, "PPSA", 4) != 0;
}

int mcheat_name_ok(const char *name, char tid[10], char ver[8], char fmt[5]) {
    const char *dot, *p;
    size_t n, i;
    tid[0] = ver[0] = fmt[0] = 0;
    if (!name) return 0;
    n = strlen(name);
    if (n < 15 || n > 100) return 0;
    dot = strrchr(name, '.');
    if (!dot) return 0;
    if (ieq(dot + 1, "json")) memcpy(fmt, "json", 5);
    else if (ieq(dot + 1, "shn")) memcpy(fmt, "shn", 4);
    else if (ieq(dot + 1, "mc4")) memcpy(fmt, "mc4", 4);
    else return 0;
    /* <TITLE>_NN.NN */
    for (i = 0; i < 4; i++)
        if (name[i] < 'A' || name[i] > 'Z') goto bad;
    for (i = 4; i < 9; i++)
        if (!is_digit(name[i])) goto bad;
    if (name[9] != '_' || !is_digit(name[10]) || !is_digit(name[11]) || name[12] != '.' || !is_digit(name[13]) ||
        !is_digit(name[14]))
        goto bad;
    /* then the dot, or "_<digits>" and the dot */
    p = name + 15;
    if (p != dot) {
        if (*p != '_' || p + 1 >= dot) goto bad;
        for (p++; p < dot; p++)
            if (!is_digit(*p)) goto bad;
    }
    memcpy(tid, name, 9);
    tid[9] = 0;
    memcpy(ver, name + 10, 5);
    ver[5] = 0;
    return 1;
bad:
    fmt[0] = 0;
    return 0;
}

int mcheat_index_line(const char *line, size_t n, char *file, size_t cap) {
    const char *s = line, *e = line + n, *eq;
    if (!cap) return 0;
    file[0] = 0;
    while (s < e && (*s == ' ' || *s == '\t' || *s == '\r' || *s == '\n')) s++;
    while (e > s && (e[-1] == ' ' || e[-1] == '\t' || e[-1] == '\r' || e[-1] == '\n')) e--;
    if (s >= e || *s == '#') return 0;
    eq = memchr(s, '=', (size_t)(e - s));
    if (!eq) return 0;
    while (eq > s && (eq[-1] == ' ' || eq[-1] == '\t')) eq--;
    if (eq == s || (size_t)(eq - s) >= cap) return 0;
    memcpy(file, s, (size_t)(eq - s));
    file[eq - s] = 0;
    return 1;
}

int mcheat_tree_entry(const char *path, const char *prefix, char *file, size_t cap) {
    size_t pl = strlen(prefix);
    const char *dir, *slash, *f, *dot;
    static const char *const FMT[3] = { "json", "shn", "mc4" };
    int i;
    if (!cap) return 0;
    file[0] = 0;
    if (strncmp(path, prefix, pl) != 0) return 0;
    dir = path + pl;
    slash = strchr(dir, '/');
    if (!slash) return 0;
    f = slash + 1;
    if (!*f || strchr(f, '/') || strlen(f) >= cap) return 0;
    dot = strrchr(f, '.');
    if (!dot) return 0;
    for (i = 0; i < 3; i++) {
        size_t fl = strlen(FMT[i]);
        if ((size_t)(slash - dir) == fl && !memcmp(dir, FMT[i], fl) && ieq(dot + 1, FMT[i])) {
            strcpy(file, f);
            return 1;
        }
    }
    return 0;
}

int mcheat_tree_each(const char *json, size_t n, const char *prefix, void (*fn)(const char *file, void *arg),
                     void *arg) {
    const char *e = json + n, *p = top_value(json, n, "tree");
    int count = 0;
    if (!p || *p != '[') return -1;
    p = ws(p + 1, e);
    if (p < e && *p == ']') return 0;
    while (p < e) {
        const char *v = p, *after = skip_val(p, e);
        char path[512], type[16], file[160];
        if (!after) return -1;
        if (*v == '{' && json_lite_str(v, (size_t)(after - v), "type", type, sizeof type) == 1 && !strcmp(type, "blob") &&
            json_lite_str(v, (size_t)(after - v), "path", path, sizeof path) == 1 &&
            mcheat_tree_entry(path, prefix, file, sizeof file)) {
            fn(file, arg);
            count++;
        }
        p = ws(after, e);
        if (p < e && *p == ',') {
            p = ws(p + 1, e);
            continue;
        }
        if (p < e && *p == ']') return count;
        return -1;
    }
    return -1;
}

int mcheat_version_matches(const char *file_ver, const char *game_ver) {
    return file_ver && game_ver && file_ver[0] && !strcmp(file_ver, game_ver);
}

/* ---- payloads ---- */

/* The known PS4 payloads: the same list, in the same order, as the engine's CATALOG in
 * engine/crates/ps4upload-engine/src/payload_catalog.rs (keep both in step). */
const mpay_entry_t mpay_catalog[MPAY_CATALOG] = {
    { "nexhen", "nexHEN", "github.com", "ItsJokerZz", "nexHEN", "nexhen-ps4.elf", "https://github.com/ItsJokerZz/nexHEN" },
    { "goldhen", "GoldHEN", "github.com", "GoldHEN", "GoldHEN", "", "https://github.com/GoldHEN/GoldHEN" },
    { "elfldr", "elfldr", "github.com", "ps4-payload-dev", "elfldr", "elfldr.elf", "https://github.com/ps4-payload-dev/elfldr" },
    { "ftpsrv", "ftpsrv", "github.com", "ps5-payload-dev", "ftpsrv", "ftpsrv-ps4.elf", "https://github.com/ps5-payload-dev/ftpsrv" },
    { "klogsrv", "klogsrv", "github.com", "ps5-payload-dev", "klogsrv", "klogsrv-ps4.elf",
      "https://github.com/ps5-payload-dev/klogsrv" },
    { "nanodns", "nanoDNS", "github.com", "drakmor", "nanoDNS", "nanodns-ps4.elf", "https://github.com/drakmor/nanoDNS" },
    { "np-fake-signin", "np-fake-signin", "git.etawen.dev", "earthonion", "np-fake-signin", "np-fake-signin-ps4",
      "https://github.com/earthonion/np-fake-signin" },
};

const mpay_entry_t *mpay_find(const char *id) {
    int i;
    if (!id) return NULL;
    for (i = 0; i < MPAY_CATALOG; i++)
        if (!strcmp(mpay_catalog[i].id, id)) return &mpay_catalog[i];
    return NULL;
}

int mpay_releases_url(const mpay_entry_t *e, char *out, size_t cap) {
    int n;
    if (!e || !cap) return 0;
    if (!strcmp(e->host, "github.com"))
        n = snprintf(out, cap, "https://api.github.com/repos/%s/%s/releases?per_page=20", e->owner, e->repo);
    else
        n = snprintf(out, cap, "https://%s/api/v1/repos/%s/%s/releases?limit=20", e->host, e->owner, e->repo);
    if (n < 0 || (size_t)n >= cap) {
        out[0] = 0;
        return 0;
    }
    return 1;
}

static int contains_ci(const char *hay, const char *needle) {
    size_t hn = strlen(hay), nn = strlen(needle), i, j;
    if (!nn) return 1;
    for (i = 0; i + nn <= hn; i++) {
        for (j = 0; j < nn && lower(hay[i + j]) == lower(needle[j]); j++) {
        }
        if (j == nn) return 1;
    }
    return 0;
}

static int ends_ci(const char *s, const char *suffix) {
    size_t a = strlen(s), b = strlen(suffix);
    return a >= b && ieq(s + a - b, suffix);
}

int mpay_names_ps5(const char *name) { return contains_ci(name, "ps5") && !contains_ci(name, "ps4"); }

int mpay_is_bin(const char *name) { return name && ends_ci(name, ".bin"); }

int mpay_name_ok(const char *name) {
    size_t n, i;
    if (!name) return 0;
    n = strlen(name);
    if (n < 5 || n > 120 || name[0] == '.') return 0;
    for (i = 0; i < n; i++) {
        unsigned char c = (unsigned char)name[i];
        if (c < 0x20 || c == 0x7f || c == '/' || c == '\\') return 0;
    }
    return ends_ci(name, ".elf") || ends_ci(name, ".bin");
}

void mpay_safe_name(const char *in, char *out, size_t cap) {
    size_t o = 0;
    if (!cap) return;
    while (*in == '.') in++;
    for (; *in && o + 1 < cap; in++) {
        char c = *in;
        out[o++] = (is_alpha(c) || is_digit(c) || c == '-' || c == '_' || c == '.') ? c : '_';
        /* a multi-byte character is one '_' in Rust's chars(): skip its continuation bytes */
        if ((unsigned char)c >= 0xc0)
            while (((unsigned char)in[1] & 0xc0) == 0x80) in++;
    }
    out[o] = 0;
}

int mpay_is_elf(const uint8_t *b, size_t n) { return n >= 4 && b[0] == 0x7f && b[1] == 'E' && b[2] == 'L' && b[3] == 'F'; }

int mpay_name_is_helper(const char *name) { return name && contains_ci(name, "ps4upload"); }

/* One release's file (the first .elf/.bin taken by the hint) into out: 1, else 0. */
static int release_file(const char *rel, size_t rn, const char *hint, mpay_asset_t *out) {
    const char *e = rel + rn, *p = top_value(rel, rn, "assets");
    if (!p || *p != '[') return 0;
    p = ws(p + 1, e);
    while (p < e && *p != ']') {
        const char *v = p, *after = skip_val(p, e);
        if (!after) return 0;
        if (*v == '{') {
            size_t an = (size_t)(after - v);
            char name[128], url[1024], digest[96];
            if (json_lite_str(v, an, "name", name, sizeof name) == 1 &&
                json_lite_str(v, an, "browser_download_url", url, sizeof url) == 1 && url[0] &&
                (ends_ci(name, ".elf") || ends_ci(name, ".bin")) && !mpay_names_ps5(name) && contains_ci(name, hint)) {
                const char *sz = top_value(v, an, "size");
                memset(out->name, 0, sizeof out->name);
                snprintf(out->name, sizeof out->name, "%s", name);
                snprintf(out->url, sizeof out->url, "%s", url);
                out->size = 0;
                if (sz && is_digit(*sz)) out->size = strtoull(sz, NULL, 10);
                out->sha256[0] = 0;
                if (json_lite_str(v, an, "digest", digest, sizeof digest) == 1 && !strncmp(digest, "sha256:", 7) &&
                    strlen(digest + 7) == 64) {
                    int i;
                    for (i = 0; i < 64; i++) out->sha256[i] = lower(digest[7 + i]);
                    out->sha256[64] = 0;
                }
                return 1;
            }
        }
        p = ws(after, e);
        if (p < e && *p == ',') p = ws(p + 1, e);
        else break;
    }
    return 0;
}

int mpay_pick_release(const char *json, size_t n, const char *hint, mpay_asset_t *out) {
    const char *e = json + n, *p = ws(json, e);
    int have_pre = 0;
    mpay_asset_t pre;
    if (p >= e || *p != '[') return -1;
    memset(out, 0, sizeof *out);
    memset(&pre, 0, sizeof pre);
    p = ws(p + 1, e);
    while (p < e && *p != ']') {
        const char *v = p, *after = skip_val(p, e);
        if (!after) return -1;
        if (*v == '{') {
            size_t rn = (size_t)(after - v);
            int draft = 0, prerelease = 0;
            char tag[96];
            mpay_asset_t a;
            memset(&a, 0, sizeof a);
            if (json_lite_bool(v, rn, "draft", &draft) != 1) draft = 0;
            if (json_lite_bool(v, rn, "prerelease", &prerelease) != 1) prerelease = 0;
            if (!draft && json_lite_str(v, rn, "tag_name", tag, sizeof tag) == 1 && tag[0] &&
                release_file(v, rn, hint ? hint : "", &a)) {
                snprintf(a.tag, sizeof a.tag, "%s", tag);
                if (!prerelease) {
                    *out = a;
                    return 1;
                }
                if (!have_pre) {
                    pre = a;
                    have_pre = 1;
                }
            }
        }
        p = ws(after, e);
        if (p < e && *p == ',') p = ws(p + 1, e);
        else if (p < e && *p == ']') break;
        else return -1;
    }
    if (have_pre) {
        *out = pre;
        return 1;
    }
    return 0;
}

/* ---- is it the helper ---- */

static const char *const MARKERS[] = { "PS4UPLOAD_HELPER_VERSION=", "AVA1TRUST" };
#define BANNER "PS4Upload helper "

static int found_in(const uint8_t *b, size_t n) {
    size_t i, k, bl = sizeof BANNER - 1;
    for (k = 0; k < sizeof MARKERS / sizeof MARKERS[0]; k++) {
        size_t ml = strlen(MARKERS[k]);
        for (i = 0; i + ml <= n; i++)
            if (b[i] == (uint8_t)MARKERS[k][0] && !memcmp(b + i, MARKERS[k], ml)) return 1;
    }
    for (i = 0; i + bl < n; i++)
        if (b[i] == 'P' && !memcmp(b + i, BANNER, bl) && is_digit((char)b[i + bl])) return 1;
    return 0;
}

void mpay_scan_init(mpay_scan_t *s) { memset(s, 0, sizeof *s); }

void mpay_scan_feed(mpay_scan_t *s, const uint8_t *b, size_t n) {
    /* a marker across two pieces: the last bytes of the one before, with the start of this one */
    uint8_t joint[2 * sizeof s->tail];
    size_t keep = sizeof s->tail, head;
    if (s->found || !n) return;
    head = n < keep ? n : keep;
    memcpy(joint, s->tail, s->tail_len);
    memcpy(joint + s->tail_len, b, head);
    if (found_in(joint, s->tail_len + head) || found_in(b, n)) {
        s->found = 1;
        return;
    }
    if (n >= keep) {
        memcpy(s->tail, b + n - keep, keep);
        s->tail_len = keep;
    } else {
        size_t total = s->tail_len + n, drop = total > keep ? total - keep : 0;
        memmove(s->tail, s->tail + drop, s->tail_len - drop);
        memcpy(s->tail + s->tail_len - drop, b, n);
        s->tail_len = total - drop;
    }
}

/* ---- SHA-256 (FIPS 180-4) ---- */

static const uint32_t K256[64] = {
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98, 0x12835b01,
    0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc,
    0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147,
    0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116, 0x1e376c08,
    0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208,
    0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
};

#define ROR(x, n) (((x) >> (n)) | ((x) << (32 - (n))))

static void sha_block(uint32_t h[8], const uint8_t *p) {
    uint32_t w[64], a, b, c, d, e, f, g, k, t1, t2;
    int i;
    for (i = 0; i < 16; i++)
        w[i] = (uint32_t)p[4 * i] << 24 | (uint32_t)p[4 * i + 1] << 16 | (uint32_t)p[4 * i + 2] << 8 | p[4 * i + 3];
    for (i = 16; i < 64; i++) {
        uint32_t s0 = ROR(w[i - 15], 7) ^ ROR(w[i - 15], 18) ^ (w[i - 15] >> 3);
        uint32_t s1 = ROR(w[i - 2], 17) ^ ROR(w[i - 2], 19) ^ (w[i - 2] >> 10);
        w[i] = w[i - 16] + s0 + w[i - 7] + s1;
    }
    a = h[0], b = h[1], c = h[2], d = h[3], e = h[4], f = h[5], g = h[6], k = h[7];
    for (i = 0; i < 64; i++) {
        t1 = k + (ROR(e, 6) ^ ROR(e, 11) ^ ROR(e, 25)) + ((e & f) ^ (~e & g)) + K256[i] + w[i];
        t2 = (ROR(a, 2) ^ ROR(a, 13) ^ ROR(a, 22)) + ((a & b) ^ (a & c) ^ (b & c));
        k = g, g = f, f = e, e = d + t1, d = c, c = b, b = a, a = t1 + t2;
    }
    h[0] += a, h[1] += b, h[2] += c, h[3] += d, h[4] += e, h[5] += f, h[6] += g, h[7] += k;
}

void mpay_sha256_init(mpay_sha256_t *c) {
    static const uint32_t H0[8] = { 0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
                                    0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19 };
    memcpy(c->h, H0, sizeof H0);
    c->len = 0;
    c->used = 0;
}

void mpay_sha256_feed(mpay_sha256_t *c, const uint8_t *b, size_t n) {
    c->len += n;
    while (n > 0) {
        size_t take = 64 - c->used;
        if (take > n) take = n;
        memcpy(c->buf + c->used, b, take);
        c->used += take;
        b += take;
        n -= take;
        if (c->used == 64) {
            sha_block(c->h, c->buf);
            c->used = 0;
        }
    }
}

void mpay_sha256_hex(mpay_sha256_t *c, char out[65]) {
    static const char HEX[] = "0123456789abcdef";
    uint64_t bits = c->len * 8;
    uint8_t pad = 0x80, zero = 0, lenb[8];
    int i;
    mpay_sha256_feed(c, &pad, 1);
    while (c->used != 56) mpay_sha256_feed(c, &zero, 1);
    for (i = 0; i < 8; i++) lenb[i] = (uint8_t)(bits >> (56 - 8 * i));
    mpay_sha256_feed(c, lenb, 8);
    for (i = 0; i < 32; i++) {
        uint8_t v = (uint8_t)(c->h[i / 4] >> (24 - 8 * (i % 4)));
        out[2 * i] = HEX[v >> 4];
        out[2 * i + 1] = HEX[v & 15];
    }
    out[64] = 0;
}

int mcheat_listing_plan(int have, uint64_t at, int reading, int failed, uint64_t failed_at, uint64_t now) {
    if (have && now - at <= MCHEAT_KEEP_MS) return MCHEAT_USE;
    if (reading) return have ? MCHEAT_USE : MCHEAT_BEING_READ;
    if (failed && now - failed_at < MCHEAT_RETRY_MS) return have ? MCHEAT_USE : MCHEAT_FAILED;
    return MCHEAT_READ;
}
