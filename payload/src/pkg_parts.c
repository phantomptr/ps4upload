/* See pkg_parts.h. */
#include "pkg_parts.h"

#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <strings.h>
#include <sys/stat.h>
#include <unistd.h>

#include "pkg_header.h"

/* How far past a missing number a later part is looked for. */
#define GAP_LOOK 8u

typedef enum { LAY_SUFFIX, LAY_NAMED, LAY_COUNTED } layout_t;

typedef struct {
    uint64_t size;
    int64_t mtime;
    uint8_t width; /* LAY_NAMED: how the number is spelled */
} part_t;

struct pkg_parts {
    char lead[PKG_PARTS_PATH_MAX];
    size_t base_len; /* LAY_NAMED, LAY_COUNTED: lead's length up to and with the '_' or '.' */
    uint8_t width0;  /* digits of the first part's number, 0 when it is not named so */
    uint8_t first;   /* LAY_COUNTED: the first part's number, 0 or 1 */
    layout_t layout;
    unsigned n, cap;
    part_t *part;
    uint64_t total;
    uint64_t declared; /* how long the package says it is, 0 when it does not */
    int fd;            /* the part read last, or -1 */
    unsigned fd_part;
};

static const char *base_name(const char *p) {
    const char *s = strrchr(p, '/');
    return s ? s + 1 : p;
}

/* "<base>_0.pkg": the digits of its number, else 0. */
static unsigned part_zero_digits(const char *name) {
    size_t n = strlen(name), i, d = 0;
    if (n < 6 || strcasecmp(name + n - 4, ".pkg") != 0) return 0;
    for (i = n - 4; i > 0 && name[i - 1] == '0'; i--) d++;
    return i > 0 && name[i - 1] == '_' && d < 10 ? (unsigned)d : 0;
}

/* "<base>.pkg.<digits>": how many digits, else 0. */
static unsigned dotted_digits(const char *name) {
    size_t n = strlen(name), d = 0;
    while (d < n && name[n - 1 - d] >= '0' && name[n - 1 - d] <= '9') d++;
    return d && d <= 9 && n >= d + 6 && name[n - 1 - d] == '.' && !strncasecmp(name + n - 1 - d - 4, ".pkg", 4)
               ? (unsigned)d
               : 0;
}

/* "<base>.pkg.001" or "<base>.pkg.000": the digits of its number, else 0. *first is the number. */
static unsigned counted_digits(const char *name, unsigned *first) {
    unsigned d = dotted_digits(name);
    unsigned long k = d ? strtoul(name + strlen(name) - d, NULL, 10) : 9;
    if (d < 2 || k > 1) return 0;
    *first = (unsigned)k;
    return d;
}

int pkg_parts_counted_first(const char *path) {
    unsigned first;
    return counted_digits(base_name(path), &first) != 0;
}

/* Part `i`'s number (i >= 1) in layout `lay`. */
static unsigned number_of(const pkg_parts_t *p, layout_t lay, unsigned i) {
    return lay == LAY_SUFFIX ? i - 1 : lay == LAY_NAMED ? i : i + p->first;
}

/* Number `k` in layout `lay` (LAY_NAMED, LAY_COUNTED spelled `width` wide, the ending as the first one's). */
static int name_part(const pkg_parts_t *p, layout_t lay, unsigned k, unsigned width, char *out, size_t cap) {
    int w = lay == LAY_SUFFIX ? snprintf(out, cap, "%s.%u", p->lead, k)
                              : snprintf(out, cap, "%.*s%0*u%s", (int)p->base_len, p->lead, (int)width, k,
                                         lay == LAY_NAMED ? p->lead + strlen(p->lead) - 4 : "");
    return w > 0 && (size_t)w < cap ? 0 : -1;
}

static int regular(const char *path, struct stat *st) { return lstat(path, st) == 0 && S_ISREG(st->st_mode); }

/* The file that is number `k`; its spelling in *width. 1 when it is there. */
static int find_number(const pkg_parts_t *p, layout_t lay, unsigned k, char *path, size_t cap, struct stat *st,
                       unsigned *width) {
    unsigned widths[4] = { p->width0, 1, 2, 3 }, i;
    if (lay != LAY_NAMED) {
        *width = lay == LAY_COUNTED ? p->width0 : 0;
        return name_part(p, lay, k, *width, path, cap) == 0 && regular(path, st);
    }
    if (!p->width0) return 0;
    for (i = 0; i < 4; i++) {
        if (name_part(p, lay, k, widths[i], path, cap) != 0 || !regular(path, st)) continue;
        *width = widths[i];
        return 1;
    }
    return 0;
}

static int open_part(const char *path) {
    int fd = open(path, O_RDONLY | O_NOFOLLOW | O_NONBLOCK), fl; /* a FIFO must not hold the call */
    if (fd < 0) return -1;
    fl = fcntl(fd, F_GETFL, 0);
    if (fl >= 0) (void)fcntl(fd, F_SETFL, fl & ~O_NONBLOCK);
    return fd;
}

/* The file starts with a package header: a package of its own, not a part. */
static int has_package_head(const char *path) {
    uint8_t h[4];
    int fd = open_part(path), ok;
    if (fd < 0) return 0;
    ok = pread(fd, h, sizeof h, 0) == (ssize_t)sizeof h;
    close(fd);
    return ok && h[0] == 0x7F && (!memcmp(h + 1, "CNT", 3) || !memcmp(h + 1, "FIH", 3) || !memcmp(h + 1, "PKG", 3));
}

/* The length in the package header at `path`'s start, 0 when there is none. */
static uint64_t declared_size(const char *path) {
    uint8_t h[PKG_HEADER_NEED];
    pkg_info_t info;
    int fd = open_part(path), ok;
    if (fd < 0) return 0;
    ok = pread(fd, h, sizeof h, 0) == (ssize_t)sizeof h && pkg_header_parse(h, sizeof h, &info) == 0;
    close(fd);
    return ok ? info.size : 0;
}

static int add(pkg_parts_t *p, const struct stat *st, unsigned width) {
    if (p->n == p->cap) {
        unsigned cap = p->cap ? p->cap * 2 : 16;
        part_t *q = realloc(p->part, cap * sizeof *q);
        if (!q) return -1;
        p->part = q;
        p->cap = cap;
    }
    p->part[p->n].size = st->st_size > 0 ? (uint64_t)st->st_size : 0;
    p->part[p->n].mtime = (int64_t)st->st_mtime;
    p->part[p->n].width = (uint8_t)width;
    p->total += p->part[p->n].size;
    p->n++;
    return 0;
}

/* The parts add up to the length the package gives: what follows is not of this set. */
static int whole(const pkg_parts_t *p) { return p->declared && p->total == p->declared; }

pkg_parts_t *pkg_parts_find(const char *first, const char **cause) {
    pkg_parts_t *p = calloc(1, sizeof *p);
    char *path = malloc(PKG_PARTS_PATH_MAX);
    struct stat st;
    unsigned k, width = 0, num = 0;
    const char *why = "no_memory";
    if (!p || !path) goto fail;
    p->fd = -1;
    if (snprintf(p->lead, sizeof p->lead, "%s", first) >= (int)sizeof p->lead) {
        why = "not_found";
        goto fail;
    }
    if (lstat(first, &st) != 0) {
        why = errno == ENOENT ? "not_found" : "read_failed";
        goto fail;
    }
    if (!S_ISREG(st.st_mode)) {
        why = "not_a_file";
        goto fail;
    }
    if (add(p, &st, 0) != 0) goto fail;
    p->declared = declared_size(first);
    p->width0 = (uint8_t)counted_digits(base_name(first), &num);
    if (p->width0) {
        p->layout = LAY_COUNTED;
        p->first = (uint8_t)num;
        p->base_len = strlen(first) - p->width0;
        for (k = 1; k <= PKG_PARTS_MAX && !whole(p) &&
                    find_number(p, LAY_COUNTED, number_of(p, LAY_COUNTED, k), path, PKG_PARTS_PATH_MAX, &st, &width);
             k++)
            if (add(p, &st, width) != 0) goto fail;
        free(path);
        return p;
    }
    p->width0 = (uint8_t)part_zero_digits(base_name(first));
    p->layout = LAY_SUFFIX;
    if (p->width0) {
        p->base_len = strlen(first) - 4 - p->width0;
        for (k = 1; k <= PKG_PARTS_MAX && !whole(p) &&
                    find_number(p, LAY_NAMED, k, path, PKG_PARTS_PATH_MAX, &st, &width);
             k++) {
            if (has_package_head(path)) break;
            if (add(p, &st, width) != 0) goto fail;
        }
        if (p->n > 1) p->layout = LAY_NAMED;
    }
    if (p->n == 1) {
        for (k = 0; k <= PKG_PARTS_MAX && !whole(p) &&
                    find_number(p, LAY_SUFFIX, k, path, PKG_PARTS_PATH_MAX, &st, &width);
             k++)
            if (add(p, &st, 0) != 0) goto fail;
        /* a first part by name with nothing after it: what is missing is a _1.pkg */
        if (p->n == 1 && p->width0) p->layout = LAY_NAMED;
    }
    free(path);
    return p;
fail:
    free(path);
    pkg_parts_free(p);
    if (cause) *cause = why;
    return NULL;
}

pkg_parts_t *pkg_parts_dup(const pkg_parts_t *p) {
    pkg_parts_t *q = malloc(sizeof *q);
    part_t *part = malloc((p->n ? p->n : 1) * sizeof *part);
    if (!q || !part) {
        free(q);
        free(part);
        return NULL;
    }
    *q = *p;
    memcpy(part, p->part, p->n * sizeof *part);
    q->part = part;
    q->cap = p->n;
    q->fd = -1;
    return q;
}

void pkg_parts_free(pkg_parts_t *p) {
    if (!p) return;
    if (p->n && p->fd >= 0) close(p->fd);
    free(p->part);
    free(p);
}

unsigned pkg_parts_count(const pkg_parts_t *p) { return p->n; }
uint64_t pkg_parts_total(const pkg_parts_t *p) { return p->total; }

int pkg_parts_path(const pkg_parts_t *p, unsigned i, char *out, size_t cap) {
    if (i >= p->n) return -1;
    if (i == 0) return snprintf(out, cap, "%s", p->lead) < (int)cap ? 0 : -1;
    return name_part(p, p->layout, number_of(p, p->layout, i), p->part[i].width, out, cap);
}

long long pkg_parts_pread(pkg_parts_t *p, void *buf, size_t n, uint64_t off) {
    unsigned i = 0;
    ssize_t r;
    if (off >= p->total || !n) return 0;
    while (off >= p->part[i].size) off -= p->part[i++].size;
    if (n > p->part[i].size - off) n = (size_t)(p->part[i].size - off);
    if (p->fd < 0 || p->fd_part != i) {
        char *path = malloc(PKG_PARTS_PATH_MAX);
        struct stat st;
        int fd, e;
        if (!path) return PKG_PARTS_IO;
        errno = ENOENT;
        fd = pkg_parts_path(p, i, path, PKG_PARTS_PATH_MAX) == 0 ? open_part(path) : -1;
        e = errno;
        free(path);
        /* (FreeBSD says EMLINK for a link that is not followed.) */
        if (fd < 0) return e == ENOENT || e == ELOOP || e == EMLINK ? PKG_PARTS_CHANGED : PKG_PARTS_IO;
        if (fstat(fd, &st) != 0 || !S_ISREG(st.st_mode) || (uint64_t)st.st_size != p->part[i].size ||
            (int64_t)st.st_mtime != p->part[i].mtime) {
            close(fd);
            return PKG_PARTS_CHANGED;
        }
        if (p->fd >= 0) close(p->fd);
        p->fd = fd;
        p->fd_part = i;
    }
    do r = pread(p->fd, buf, n, (off_t)off);
    while (r < 0 && errno == EINTR);
    if (r > 0) return r;
    /* An open file that ends before its size was cut; an error may pass (the next read opens again). */
    close(p->fd);
    p->fd = -1;
    return r == 0 ? PKG_PARTS_CHANGED : PKG_PARTS_IO;
}

int pkg_parts_read(void *ctx, uint64_t off, void *buf, size_t len) {
    size_t got = 0;
    while (got < len) {
        long long r = pkg_parts_pread(ctx, (char *)buf + got, len - got, off + got);
        if (r <= 0) return -1;
        got += (size_t)r;
    }
    return 0;
}

int pkg_parts_is_later(const char *path) {
    char first[PKG_PARTS_PATH_MAX];
    size_t n = strlen(path), i, d = 0;
    unsigned w, num = 0;
    int zeros = 1;
    struct stat st;
    if (counted_digits(base_name(path), &num) && num == 1 && n < sizeof first) {
        memcpy(first, path, n + 1);
        first[n - 1] = '0';
        return regular(first, &st) && !has_package_head(path);
    }
    if (n < 6 || n >= sizeof first || strcasecmp(path + n - 4, ".pkg") != 0) return 0;
    for (i = n - 4; i > 0 && path[i - 1] >= '0' && path[i - 1] <= '9'; i--, d++)
        if (path[i - 1] != '0') zeros = 0;
    if (!d || d > 9 || zeros || i == 0 || path[i - 1] != '_') return 0;
    for (w = 1; w <= 3; w++)
        if (snprintf(first, sizeof first, "%.*s%0*u%s", (int)i, path, (int)w, 0u, path + n - 4) < (int)sizeof first &&
            regular(first, &st))
            return !has_package_head(path);
    return 0;
}

int pkg_parts_bare_later(const char *path) {
    const char *name = base_name(path);
    size_t n = strlen(name), i;
    unsigned d = dotted_digits(name), num;
    struct stat st;
    if (d) {
        if (d > 1 && counted_digits(name, &num)) return 0; /* .001, .000: a first part */
    } else {
        int zeros = 1;
        if (n < 6 || strcasecmp(name + n - 4, ".pkg") != 0) return 0;
        for (i = n - 4; i > 0 && name[i - 1] >= '0' && name[i - 1] <= '9'; i--, d++)
            if (name[i - 1] != '0') zeros = 0;
        if (!d || d > 9 || zeros || i == 0 || name[i - 1] != '_') return 0;
    }
    /* One too short for a header is still being copied, or something else. */
    return regular(path, &st) && st.st_size >= 4 && access(path, R_OK) == 0 && !has_package_head(path);
}

/* The length of the UTF-8 character at `s`, 0 when it is not one. */
static size_t utf8_len(const unsigned char *s) {
    size_t n = s[0] < 0x80 ? 1 : (s[0] & 0xE0) == 0xC0 && s[0] >= 0xC2 ? 2 : (s[0] & 0xF0) == 0xE0 ? 3
               : (s[0] & 0xF8) == 0xF0 && s[0] <= 0xF4 ? 4 : 0, i;
    for (i = 1; i < n; i++)
        if ((s[i] & 0xC0) != 0x80) return 0;
    if (n == 3 && ((s[0] == 0xE0 && s[1] < 0xA0) || (s[0] == 0xED && s[1] > 0x9F))) return 0;
    if (n == 4 && ((s[0] == 0xF0 && s[1] < 0x90) || (s[0] == 0xF4 && s[1] > 0x8F))) return 0;
    return n;
}

void pkg_parts_safe_name(const char *path, char *out, size_t cap) {
    const char *name = base_name(path);
    size_t n = strlen(name), at = 0;
    if (!cap) return;
    out[0] = '\0';
    if (n >= cap && cap > 8) {
        name += n - (cap - 1 - 3);
        while (((unsigned char)*name & 0xC0) == 0x80) name++; /* a whole character first */
        memcpy(out, "...", 4);
        at = 3;
    }
    while (*name && at + 1 < cap) {
        const unsigned char *s = (const unsigned char *)name;
        size_t k = utf8_len(s);
        if (!k || *s < 0x20 || *s == 0x7F || *s == '"' || *s == '\\') {
            out[at++] = '?';
            name++;
            continue;
        }
        if (at + k >= cap) break;
        memcpy(out + at, name, k);
        at += k;
        name += k;
    }
    out[at] = '\0';
}

/* `token` about part number `i` of the set, or about the file `path` when that is given. */
static const char *say(const pkg_parts_t *p, const char *token, int i, const char *path, char *name, size_t cap) {
    char *own = path ? NULL : malloc(PKG_PARTS_PATH_MAX);
    if (own && pkg_parts_path(p, (unsigned)i, own, PKG_PARTS_PATH_MAX) == 0) path = own;
    if (path) pkg_parts_safe_name(path, name, cap);
    free(own);
    return token;
}

const char *pkg_parts_check(pkg_parts_t *p, char *name, size_t cap) {
    unsigned next = number_of(p, p->layout, p->n), width = 0, i;
    uint64_t ref = 0;
    struct stat st;
    const char *why = NULL;
    char *path;
    uint8_t b;
    int gap = 0;
    if (cap) name[0] = '\0';
    if (whole(p)) return p->n == 1 || pkg_parts_read(p, 0, &b, 1) == 0 ? NULL : "read_failed";
    path = malloc(PKG_PARTS_PATH_MAX);
    if (!path) return "read_failed";
    /* a later part beyond the number that is not there */
    for (i = 1; i <= GAP_LOOK && !gap; i++)
        gap = find_number(p, p->layout, next + i, path, PKG_PARTS_PATH_MAX, &st, &width) &&
              (p->layout != LAY_NAMED || !has_package_head(path));
    if (p->n == 1 && !gap && p->layout == LAY_SUFFIX) goto out; /* a lone package, whatever its length */
    if (!p->total || pkg_parts_read(p, 0, &b, 1) != 0) {
        why = "read_failed";
        goto out;
    }
    /* A splitter cuts every part but the last to one size. Parts that together are exactly the length
     * the package gives are whole however they were cut (above); in any other set an uneven part was
     * cut off. */
    for (i = 0; i < p->n; i++)
        if (p->part[i].size > ref) ref = p->part[i].size;
    for (i = 0; i + 1 < p->n; i++) {
        if (p->part[i].size == ref) continue;
        why = say(p, "part_size", (int)i, NULL, name, cap);
        goto out;
    }
    if (p->declared && p->total > p->declared) { /* the last one goes on past the package's end */
        why = say(p, "part_size", (int)p->n - 1, NULL, name, cap);
    } else if (gap || p->declared) {
        if (p->layout == LAY_NAMED && find_number(p, LAY_NAMED, next, path, PKG_PARTS_PATH_MAX, &st, &width)) {
            why = say(p, "part_foreign", 0, path, name, cap);
        } else if (!gap && p->n > 1 && p->part[p->n - 1].size < ref) {
            /* nothing after it, and shorter than the others: the last part is the one cut off */
            why = say(p, "part_size", (int)p->n - 1, NULL, name, cap);
        } else {
            why = name_part(p, p->layout, next, p->width0, path, PKG_PARTS_PATH_MAX) == 0
                      ? say(p, "part_missing", 0, path, name, cap)
                      : "read_failed";
        }
    }
out:
    free(path);
    return why;
}
