/* Minion's pure HTTP pieces (minion_http.h). */
#include "minion_http.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int lower(int c) { return c >= 'A' && c <= 'Z' ? c + 32 : c; }

static int eq_nocase(const char *a, size_t an, const char *b) {
    size_t i, bn = strlen(b);
    if (an != bn) return 0;
    for (i = 0; i < an; i++)
        if (lower((unsigned char)a[i]) != lower((unsigned char)b[i])) return 0;
    return 1;
}

/* A header's value into out (trimmed); a value that does not fit is refused. */
static int copy_val(const char *v, size_t n, char *out, size_t cap) {
    while (n && (*v == ' ' || *v == '\t')) v++, n--;
    while (n && (v[n - 1] == ' ' || v[n - 1] == '\t')) n--;
    if (n >= cap) return -1;
    memcpy(out, v, n);
    out[n] = 0;
    return 0;
}

int mh_parse(const char *buf, size_t len, mh_req_t *r) {
    const char *end = NULL, *p, *e, *sp1, *sp2, *q;
    size_t i, plen;
    int have_len = 0;
    for (i = 0; i + 3 < len && i + 4 <= MH_HEAD_MAX; i++) {
        if (buf[i] == '\r' && buf[i + 1] == '\n' && buf[i + 2] == '\r' && buf[i + 3] == '\n') {
            end = buf + i + 4;
            break;
        }
    }
    if (!end) return len >= MH_HEAD_MAX ? MH_TOO_BIG : MH_MORE;
    memset(r, 0, sizeof *r);
    r->header_len = (size_t)(end - buf);
    /* The request line: METHOD SP target SP HTTP/1.x */
    e = memchr(buf, '\r', (size_t)(end - buf));
    if (!e) return MH_BAD;
    sp1 = memchr(buf, ' ', (size_t)(e - buf));
    if (!sp1 || sp1 == buf || (size_t)(sp1 - buf) >= sizeof r->method) return MH_BAD;
    sp2 = memchr(sp1 + 1, ' ', (size_t)(e - sp1 - 1));
    if (!sp2 || (size_t)(e - sp2 - 1) < 8 || memcmp(sp2 + 1, "HTTP/1.", 7) != 0) return MH_BAD;
    memcpy(r->method, buf, (size_t)(sp1 - buf));
    for (p = r->method; *p; p++)
        if (*p < 'A' || *p > 'Z') return MH_BAD;
    p = sp1 + 1;
    if (p >= sp2 || *p != '/') return MH_BAD;
    q = memchr(p, '?', (size_t)(sp2 - p));
    plen = (size_t)((q ? q : sp2) - p);
    if (plen >= sizeof r->path) return MH_TOO_BIG;
    memcpy(r->path, p, plen);
    if (q) {
        size_t qn = (size_t)(sp2 - q - 1);
        if (qn >= sizeof r->query) return MH_TOO_BIG;
        memcpy(r->query, q + 1, qn);
    }
    for (i = 0; r->path[i]; i++)
        if ((unsigned char)r->path[i] <= 0x20 || r->path[i] == 0x7f) return MH_BAD;
    /* Headers. */
    p = e + 2;
    while (p < end - 2) {
        const char *colon, *le = memchr(p, '\r', (size_t)(end - p));
        size_t nlen;
        if (!le || le[1] != '\n') return MH_BAD;
        if (p[0] == ' ' || p[0] == '\t') return MH_BAD; /* folded lines are not taken */
        colon = memchr(p, ':', (size_t)(le - p));
        if (!colon || colon == p) return MH_BAD;
        nlen = (size_t)(colon - p);
        {
            const char *v = colon + 1;
            size_t vn = (size_t)(le - v);
            int bad = 0;
            if (eq_nocase(p, nlen, "host")) bad = copy_val(v, vn, r->host, sizeof r->host);
            else if (eq_nocase(p, nlen, "origin")) {
                bad = copy_val(v, vn, r->origin, sizeof r->origin);
                r->has_origin = 1;
            } else if (eq_nocase(p, nlen, "referer")) (void)copy_val(v, vn, r->referer, sizeof r->referer);
            else if (eq_nocase(p, nlen, "cookie")) {
                /* A too long cookie list is not an error: the session is simply not found. */
                if (copy_val(v, vn, r->cookie, sizeof r->cookie) != 0) r->cookie[0] = 0;
            } else if (eq_nocase(p, nlen, "accept-language")) (void)copy_val(v, vn, r->accept_lang, sizeof r->accept_lang);
            else if (eq_nocase(p, nlen, "content-type")) (void)copy_val(v, vn, r->content_type, sizeof r->content_type);
            else if (eq_nocase(p, nlen, "range")) (void)copy_val(v, vn, r->range, sizeof r->range);
            else if (eq_nocase(p, nlen, "transfer-encoding")) r->chunked = 1;
            else if (eq_nocase(p, nlen, "content-length")) {
                char num[24];
                uint64_t n = 0;
                size_t k;
                if (have_len || copy_val(v, vn, num, sizeof num) != 0 || !num[0]) return MH_BAD;
                for (k = 0; num[k]; k++) {
                    if (num[k] < '0' || num[k] > '9' || n > (UINT64_MAX - 9) / 10) return MH_BAD;
                    n = n * 10 + (uint64_t)(num[k] - '0');
                }
                r->content_length = n;
                have_len = 1;
            }
            if (bad) return MH_BAD;
        }
        p = le + 2;
    }
    if (r->chunked) return MH_BAD;
    if (r->content_length > MH_BODY_MAX) return MH_TOO_BIG;
    return MH_OK;
}

static int hexval(int c) {
    if (c >= '0' && c <= '9') return c - '0';
    c = lower(c);
    if (c >= 'a' && c <= 'f') return c - 'a' + 10;
    return -1;
}

/* Decodes n bytes of s into out (plus: '+' is a space). */
static int decode(const char *s, size_t n, int plus, char *out, size_t cap) {
    size_t i, o = 0;
    for (i = 0; i < n; i++) {
        int c = (unsigned char)s[i];
        if (c == '%') {
            int h, l;
            if (i + 2 >= n) return -1;
            h =hexval((unsigned char)s[i + 1]);
            l = hexval((unsigned char)s[i + 2]);
            if (h < 0 || l < 0) return -1;
            c = h * 16 + l;
            i += 2;
        } else if (plus && c == '+') {
            c = ' ';
        }
        if (c == 0 || o + 1 >= cap) return -1;
        out[o++] = (char)c;
    }
    out[o] = 0;
    return 0;
}

int mh_unescape(const char *in, char *out, size_t cap) {
    if (!cap) return -1;
    out[0] = 0;
    return decode(in, strlen(in), 0, out, cap);
}

int mh_field(const char *text, size_t n, const char *key, char *out, size_t cap) {
    return mh_field_nth(text, n, key, 0, out, cap);
}

int mh_field_nth(const char *text, size_t n, const char *key, int nth, char *out, size_t cap) {
    size_t i = 0, klen = strlen(key);
    if (!cap) return -1;
    out[0] = 0;
    while (i < n) {
        size_t s = i, eq, e;
        while (i < n && text[i] != '&') i++;
        e = i;
        i++;
        for (eq = s; eq < e && text[eq] != '='; eq++) {}
        {
            char name[64];
            if (eq - s < sizeof name && decode(text + s, eq - s, 1, name, sizeof name) == 0 && strlen(name) == klen &&
                memcmp(name, key, klen) == 0 && nth-- == 0) {
                if (eq >= e) return 1; /* "key" with no '=': an empty value */
                return decode(text + eq + 1, e - eq - 1, 1, out, cap) == 0 ? 1 : -1;
            }
        }
    }
    return 0;
}

int mh_cookie(const char *cookies, const char *name, char *out, size_t cap) {
    const char *p = cookies;
    size_t nl = strlen(name);
    if (!cap) return 0;
    out[0] = 0;
    while (p && *p) {
        const char *s, *e, *eq;
        while (*p == ' ' || *p == ';') p++;
        s = p;
        while (*p && *p != ';') p++;
        e = p;
        eq = memchr(s, '=', (size_t)(e - s));
        if (eq && (size_t)(eq - s) == nl && memcmp(s, name, nl) == 0) {
            size_t vn = (size_t)(e - eq - 1);
            while (vn && eq[vn] == ' ') vn--;
            if (vn >= cap) return 0;
            memcpy(out, eq + 1, vn);
            out[vn] = 0;
            return 1;
        }
    }
    return 0;
}

int mh_host_ok(const char *host, uint16_t port, const char *const *own, size_t n_own) {
    char want[96];
    size_t i, hn = strlen(host);
    snprintf(want, sizeof want, "127.0.0.1:%u", (unsigned)port);
    if (eq_nocase(host, hn, want)) return 1;
    snprintf(want, sizeof want, "localhost:%u", (unsigned)port);
    if (eq_nocase(host, hn, want)) return 1;
    for (i = 0; i < n_own; i++) {
        if (!own[i] || !own[i][0]) continue;
        snprintf(want, sizeof want, "%s:%u", own[i], (unsigned)port);
        if (eq_nocase(host, hn, want)) return 1;
    }
    return 0;
}

int mh_origin_ok(int has_origin, const char *origin, const char *host) {
    char want[160];
    if (!has_origin) return 1;
    if (!origin[0] || !host[0]) return 0;
    snprintf(want, sizeof want, "http://%s", host);
    return eq_nocase(origin, strlen(origin), want);
}

/* ---- the buffer ---- */

void mb_init(mb_t *b) { memset(b, 0, sizeof *b); }

void mb_free(mb_t *b) {
    free(b->p);
    memset(b, 0, sizeof *b);
}

static int grow(mb_t *b, size_t more) {
    size_t want, cap;
    char *np;
    if (b->bad) return -1;
    if (b->len + more + 1 <= b->cap) return 0;
    want = b->len + more + 1;
    if (want > MH_OUT_MAX) {
        b->bad = 1;
        return -1;
    }
    cap = b->cap ? b->cap : 4096;
    while (cap < want) cap *= 2;
    if (cap > MH_OUT_MAX) cap = MH_OUT_MAX;
    np = realloc(b->p, cap);
    if (!np) {
        b->bad = 1;
        return -1;
    }
    b->p = np;
    b->cap = cap;
    return 0;
}

void mb_putn(mb_t *b, const char *s, size_t n) {
    if (!n || grow(b, n) != 0) return;
    memcpy(b->p + b->len, s, n);
    b->len += n;
    b->p[b->len] = 0;
}

void mb_put(mb_t *b, const char *s) {
    if (s) mb_putn(b, s, strlen(s));
}

void mb_vprintf(mb_t *b, const char *fmt, va_list ap) {
    va_list ap2;
    int n;
    char small[256];
    va_copy(ap2, ap);
    n = vsnprintf(small, sizeof small, fmt, ap2);
    va_end(ap2);
    if (n < 0) {
        b->bad = 1;
        return;
    }
    if ((size_t)n < sizeof small) {
        mb_putn(b, small, (size_t)n);
        return;
    }
    if (grow(b, (size_t)n) != 0) return;
    vsnprintf(b->p + b->len, (size_t)n + 1, fmt, ap);
    b->len += (size_t)n;
}

void mb_printf(mb_t *b, const char *fmt, ...) {
    va_list ap;
    va_start(ap, fmt);
    mb_vprintf(b, fmt, ap);
    va_end(ap);
}

void mb_esc(mb_t *b, const char *s) {
    const char *run = s;
    if (!s) return;
    for (; *s; s++) {
        const char *rep = NULL;
        switch (*s) {
        case '&': rep = "&amp;"; break;
        case '<': rep = "&lt;"; break;
        case '>': rep = "&gt;"; break;
        case '"': rep = "&quot;"; break;
        case '\'': rep = "&#39;"; break;
        default: break;
        }
        if (rep) {
            mb_putn(b, run, (size_t)(s - run));
            mb_put(b, rep);
            run = s + 1;
        }
    }
    mb_putn(b, run, (size_t)(s - run));
}

void mb_enc(mb_t *b, const char *s) {
    static const char hex[] = "0123456789ABCDEF";
    if (!s) return;
    for (; *s; s++) {
        unsigned char c = (unsigned char)*s;
        if ((c >= 'A' && c <= 'Z') || (c >= 'a' && c <= 'z') || (c >= '0' && c <= '9') || c == '-' || c == '_' || c == '.' ||
            c == '~') {
            mb_putn(b, (const char *)&c, 1);
        } else {
            char t[3] = { '%', hex[c >> 4], hex[c & 15] };
            mb_putn(b, t, 3);
        }
    }
}

void mb_json(mb_t *b, const char *s) {
    mb_put(b, "\"");
    for (; s && *s; s++) {
        unsigned char c = (unsigned char)*s;
        if (c == '"' || c == '\\') {
            char t[2] = { '\\', (char)c };
            mb_putn(b, t, 2);
        } else if (c < 0x20) {
            mb_printf(b, "\\u%04x", c);
        } else {
            mb_putn(b, (const char *)&c, 1);
        }
    }
    mb_put(b, "\"");
}

const char *mb_str(const mb_t *b) { return b->p && !b->bad ? b->p : ""; }

void mb_fill_esc(mb_t *b, const char *tmpl, const char *const *vars) {
    const char *p = tmpl;
    if (!tmpl) return;
    while (*p) {
        const char *open = strchr(p, '{'), *close;
        int done = 0;
        if (!open) break;
        close = strchr(open + 1, '}');
        if (!close) break;
        {
            char tmp[2048];
            size_t ln = (size_t)(open - p);
            while (ln) {
                size_t k = ln < sizeof tmp - 1 ? ln : sizeof tmp - 1;
                memcpy(tmp, p, k);
                tmp[k] = 0;
                mb_esc(b, tmp);
                p += k;
                ln -= k;
            }
        }
        if (vars) {
            size_t i, nl = (size_t)(close - open - 1);
            for (i = 0; vars[i] && vars[i + 1]; i += 2) {
                if (strlen(vars[i]) == nl && memcmp(vars[i], open + 1, nl) == 0) {
                    mb_esc(b, vars[i + 1]);
                    done = 1;
                    break;
                }
            }
        }
        if (!done) {
            char tmp[256];
            size_t k = (size_t)(close - open + 1);
            if (k >= sizeof tmp) k = sizeof tmp - 1;
            memcpy(tmp, open, k);
            tmp[k] = 0;
            mb_esc(b, tmp);
        }
        p = close + 1;
    }
    mb_esc(b, p);
}

void mh_size_text(uint64_t n, char out[32]) {
    static const char *const units[] = { "KiB", "MiB", "GiB", "TiB" };
    double v;
    int i = 0;
    if (n < 1024) {
        snprintf(out, 32, "%llu B", (unsigned long long)n);
        return;
    }
    v = (double)n / 1024.0;
    while (v >= 1024.0 && i < 3) {
        v /= 1024.0;
        i++;
    }
    snprintf(out, 32, "%.*f %s", v >= 100.0 ? 0 : v >= 10.0 ? 1 : 2, v, units[i]);
}

unsigned mh_percent(uint64_t done, uint64_t total) {
    if (!total) return 0;
    if (done > total) done = total;
    return (unsigned)((done * 100u) / total);
}
