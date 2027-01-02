/* The built-in shell: see shell.h. PS5Upload's shell_builtin.c, with three differences: the
 * working folder is never the process's own (chdir would move every thread of the helper, and of
 * every payload that shares its process on GoldHEN's loader), so every path is made absolute
 * first; a path is judged by the helper's own rules, as its file methods judge it; and the walk,
 * the patterns and the regular expressions are here, as the PS4's libraries have none. */
#include "shell.h"

#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <pthread.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/time.h>
#include <sys/types.h>
#include <time.h>
#include <unistd.h>

#include "dir_next.h"
#include "json_lite.h"
#include "mounts.h"
#include "notify.h"
#include "path_hold.h"
#include "path_policy.h"
#include "proc_list.h"
#include "room.h"
#include "settle.h"
#include "sys_log.h"

#ifndef SHELL_HOST_TEST
#include <sys/param.h>
#include <sys/mount.h>
#include <sys/sysctl.h>

#include "ava1_app_gen.h"
#define LOG_OK AVA1_STATUS_OK
#else
#define LOG_OK 0
#endif

#define SH_PATH 1024
#define SH_CMD 2048
#define SH_WORDS 32
#define SH_OUT_MAX (256u * 1024u) /* what a command may print */
#define SH_REPLY_MAX (32u * 1024u) /* what the reply may hold, as on the PS5 */
#define SH_COPY_BUF (64u * 1024u)
#define SH_COPY_MAX (256LL * 1024 * 1024)
/* Names a copy tries for its temporary file before it gives up (each one taken is someone's). */
#define SH_PART_TRIES 128
#define SH_DEPTH 64
/* A search of a big drive stops after this long and says so: every other command waits for it. */
#define SH_WALK_S 30

/* ---- output ---- */

typedef struct {
    char *p;
    size_t n, cap;
} buf_t;

static void put(buf_t *b, const char *s, size_t n) {
    if (b->n + n > SH_OUT_MAX) n = SH_OUT_MAX > b->n ? SH_OUT_MAX - b->n : 0;
    if (n == 0) return;
    if (b->n + n + 1 > b->cap) {
        size_t want = b->cap ? b->cap * 2 : 1024;
        char *np;
        while (want < b->n + n + 1) want *= 2;
        if (!(np = realloc(b->p, want))) return;
        b->p = np;
        b->cap = want;
    }
    memcpy(b->p + b->n, s, n);
    b->n += n;
    b->p[b->n] = 0;
}

static void say(buf_t *b, const char *fmt, ...) __attribute__((format(printf, 2, 3)));
static void say(buf_t *b, const char *fmt, ...) {
    char line[SH_PATH * 2 + 256];
    va_list ap;
    int n;
    va_start(ap, fmt);
    n = vsnprintf(line, sizeof line, fmt, ap);
    va_end(ap);
    if (n <= 0) return;
    put(b, line, (size_t)n < sizeof line ? (size_t)n : sizeof line - 1);
}

static long long now_s(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (long long)ts.tv_sec;
}

/* ---- words and paths ---- */

int shell_split(char *cmd, char *argv[], int max) {
    int argc = 0;
    char *p = cmd, *w = cmd;
    while (argc < max) {
        while (*p == ' ' || *p == '\t') p++;
        if (!*p) break;
        argv[argc++] = w;
        while (*p && *p != ' ' && *p != '\t') {
            if (*p == '\'') {
                for (p++; *p && *p != '\''; p++) *w++ = *p;
                if (*p) p++;
            } else if (*p == '"') {
                for (p++; *p && *p != '"'; p++) {
                    if (*p == '\\' && (p[1] == '"' || p[1] == '\\')) p++;
                    *w++ = *p;
                }
                if (*p) p++;
            } else if (*p == '\\' && p[1]) {
                *w++ = p[1];
                p += 2;
            } else {
                *w++ = *p++;
            }
        }
        if (*p) p++;
        *w++ = 0;
    }
    return argc;
}

int shell_path(const char *cwd, const char *arg, char *out, size_t cap) {
    char tmp[SH_PATH * 2 + 2];
    const char *p;
    size_t o = 0;
    int n;
    if (!arg || !arg[0] || cap < 2) return -1;
    n = arg[0] == '/' ? snprintf(tmp, sizeof tmp, "%s", arg)
                      : snprintf(tmp, sizeof tmp, "%s/%s", cwd && cwd[0] == '/' ? cwd : "/", arg);
    if (n < 0 || (size_t)n >= sizeof tmp) return -1;
    for (p = tmp; *p;) {
        const char *s;
        size_t len;
        while (*p == '/') p++;
        for (s = p; *p && *p != '/'; p++) {}
        len = (size_t)(p - s);
        if (len == 0 || (len == 1 && s[0] == '.')) continue;
        if (len == 2 && s[0] == '.' && s[1] == '.') {
            while (o > 0 && out[o - 1] != '/') o--;
            if (o > 0) o--;
            continue;
        }
        if (o + len + 2 > cap) return -1;
        out[o++] = '/';
        memcpy(out + o, s, len);
        o += len;
    }
    if (o == 0) out[o++] = '/';
    out[o] = 0;
    return 0;
}

static const char *base_of(const char *p) {
    const char *s = strrchr(p, '/');
    return s ? s + 1 : p;
}

static const char *const REFUSED = "refused (the helper's keys and saved passwords are kept there)";

/* A path to read: made absolute, and allowed. 0, or -1 with the reason printed. */
static int to_read(buf_t *b, const char *cmd, const char *cwd, const char *arg, char *out) {
    if (shell_path(cwd, arg, out, SH_PATH) != 0) {
        say(b, "%s: %s: path too long\n", cmd, arg);
        return -1;
    }
    if (!path_may_read(out, 1)) {
        say(b, "%s: %s: %s\n", cmd, arg, REFUSED);
        return -1;
    }
    return 0;
}

/* A path to change: as the helper's file methods (mgmt_fs.c's change_ok). */
static int change_ok(const char *p) { return path_may_write(p) && !path_tree_op_refused(p) && !path_in_saves(p); }

static int to_change(buf_t *b, const char *cmd, const char *cwd, const char *arg, char *out) {
    if (shell_path(cwd, arg, out, SH_PATH) != 0) {
        say(b, "%s: %s: path too long\n", cmd, arg);
        return -1;
    }
    if (!change_ok(out)) {
        say(b, "%s: %s: refused (only inside /data and the drives, and never a save or the helper's keys)\n", cmd, arg);
        return -1;
    }
    return 0;
}

/* Opens a file to read its contents: regular files only, looked at before it is opened and again
 * after (a device or a pipe has no end to read to). The descriptor, or -1 with *why. */
static int open_file(const char *path, const char **why) {
    struct stat st;
    int fd;
    *why = "not a regular file (device, pipe or socket)";
    if (stat(path, &st) != 0) {
        *why = strerror(errno);
        return -1;
    }
    if (S_ISDIR(st.st_mode)) *why = "is a directory";
    if (!S_ISREG(st.st_mode)) return -1;
    fd = open(path, O_RDONLY | O_NONBLOCK);
    if (fd < 0) {
        *why = strerror(errno);
        return -1;
    }
    if (fstat(fd, &st) != 0 || !S_ISREG(st.st_mode)) {
        close(fd);
        return -1;
    }
    return fd;
}

/* to_read and open_file together. */
static int open_arg(buf_t *b, const char *cmd, const char *cwd, const char *arg) {
    char path[SH_PATH];
    const char *why = "";
    int fd;
    if (to_read(b, cmd, cwd, arg, path) != 0) return -1;
    fd = open_file(path, &why);
    if (fd < 0) say(b, "%s: %s: %s\n", cmd, arg, why);
    return fd;
}

/* ---- patterns ---- */

int shell_glob(const char *pat, const char *name) {
    const char *star = NULL, *from = NULL;
    for (;;) {
        const char *next = pat;
        int ok = 0;
        if (*pat == '*') {
            star = ++pat;
            from = name;
            continue;
        }
        if (!*name && !*pat) return 1;
        if (*name) {
            if (*pat == '?') {
                ok = 1;
                next = pat + 1;
            } else if (*pat == '[') {
                int not_in = pat[1] == '!' || pat[1] == '^', in = 0;
                const char *q = pat + 1 + not_in, *first = q;
                while (*q && (*q != ']' || q == first)) {
                    if (q[1] == '-' && q[2] && q[2] != ']') {
                        in |= (unsigned char)*name >= (unsigned char)q[0] && (unsigned char)*name <= (unsigned char)q[2];
                        q += 3;
                    } else {
                        in |= *q++ == *name;
                    }
                }
                ok = *q == ']' && in != not_in;
                next = *q ? q + 1 : q;
            } else if (*pat) {
                if (*pat == '\\' && pat[1]) pat++;
                ok = *pat == *name;
                next = pat + 1;
            }
        }
        if (ok) {
            pat = next;
            name++;
            continue;
        }
        if (!star || !*from) return 0;
        pat = star;
        name = ++from;
    }
}

/* Regular expressions: compiled to a small program for a set-of-states machine, so a pattern
 * takes time in proportion to the line and never more (no backtracking). */
enum { R_CHAR, R_ANY, R_SET, R_BOL, R_EOL, R_SPLIT, R_JMP, R_MATCH };
#define RE_MAX 512
typedef struct {
    uint8_t op, c;
    int16_t x, y; /* SPLIT, JMP: where to; SET: which */
} re_inst_t;
typedef struct {
    re_inst_t in[RE_MAX];
    uint8_t sets[32][32];
    int n, nsets, nocase, bad;
    const char *p;
} re_t;

static int lower(int c) { return c >= 'A' && c <= 'Z' ? c + 32 : c; }

static int re_add(re_t *r, int op, int c, int x, int y) {
    if (r->n >= RE_MAX) {
        r->bad = 1;
        return 0;
    }
    r->in[r->n].op = (uint8_t)op;
    r->in[r->n].c = (uint8_t)c;
    r->in[r->n].x = (int16_t)x;
    r->in[r->n].y = (int16_t)y;
    return r->n++;
}

/* Makes room for one instruction at `at`: what follows moves on, and its jumps with it. */
static void re_insert(re_t *r, int at) {
    int i;
    if (r->n >= RE_MAX) {
        r->bad = 1;
        return;
    }
    memmove(&r->in[at + 1], &r->in[at], (size_t)(r->n - at) * sizeof r->in[0]);
    r->n++;
    for (i = at + 1; i < r->n; i++) {
        if (r->in[i].op != R_SPLIT && r->in[i].op != R_JMP) continue;
        if (r->in[i].x >= at) r->in[i].x++;
        if (r->in[i].op == R_SPLIT && r->in[i].y >= at) r->in[i].y++;
    }
}

static void re_alt(re_t *r, int depth);

static void set_add(re_t *r, int s, int c) {
    r->sets[s][(c & 255) >> 3] |= (uint8_t)(1u << (c & 7));
    if (r->nocase && c >= 'A' && c <= 'Z') set_add(r, s, c + 32);
    else if (r->nocase && c >= 'a' && c <= 'z') r->sets[s][(c - 32) >> 3] |= (uint8_t)(1u << ((c - 32) & 7));
}

static int class_has(char k, int c) {
    int d = c >= '0' && c <= '9', w = d || c == '_' || (lower(c) >= 'a' && lower(c) <= 'z');
    int s = c == ' ' || (c >= 9 && c <= 13);
    switch (k) {
    case 'd': return d;
    case 'D': return !d;
    case 'w': return w;
    case 'W': return !w;
    case 's': return s;
    default: return !s;
    }
}

static int re_new_set(re_t *r) {
    if (r->nsets >= 32) {
        r->bad = 1;
        return 0;
    }
    memset(r->sets[r->nsets], 0, sizeof r->sets[0]);
    return r->nsets++;
}

static void re_set(re_t *r) {
    int s = re_new_set(r), not_in = 0, first = 1, i;
    r->p++;
    if (*r->p == '^') {
        not_in = 1;
        r->p++;
    }
    while (*r->p && (*r->p != ']' || first)) {
        unsigned char lo = (unsigned char)*r->p;
        first = 0;
        if (lo == '[' && r->p[1] == ':') {
            const char *e = strstr(r->p, ":]");
            size_t n = e ? (size_t)(e - r->p - 2) : 0;
            char k = 0;
            if (!e) break;
            if (n == 5 && !memcmp(r->p + 2, "digit", 5)) k = 'd';
            else if (n == 5 && !memcmp(r->p + 2, "space", 5)) k = 's';
            else if (n == 5 && (!memcmp(r->p + 2, "alpha", 5) || !memcmp(r->p + 2, "alnum", 5) ||
                                !memcmp(r->p + 2, "upper", 5) || !memcmp(r->p + 2, "lower", 5)))
                k = r->p[2 + 2] == 'n' ? 'n' : r->p[2] == 'u' ? 'u' : r->p[2] == 'l' ? 'l' : 'a';
            if (!k) {
                r->bad = 1;
                return;
            }
            for (i = 1; i < 256; i++) {
                int up = i >= 'A' && i <= 'Z', low = i >= 'a' && i <= 'z';
                int in = k == 'd' || k == 's' ? class_has(k, i)
                         : k == 'u'           ? up
                         : k == 'l'           ? low
                         : k == 'n'           ? up || low || class_has('d', i)
                                              : up || low;
                if (in) set_add(r, s, i);
            }
            r->p = e + 2;
            continue;
        }
        if (r->p[1] == '-' && r->p[2] && r->p[2] != ']') {
            unsigned char hi = (unsigned char)r->p[2];
            for (i = lo; i <= hi; i++) set_add(r, s, i);
            r->p += 3;
        } else {
            set_add(r, s, lo);
            r->p++;
        }
    }
    if (*r->p != ']') {
        r->bad = 1;
        return;
    }
    r->p++;
    if (not_in)
        for (i = 0; i < 32; i++) r->sets[s][i] = (uint8_t)~r->sets[s][i];
    re_add(r, R_SET, 0, s, 0);
}

static void re_atom(re_t *r, int depth) {
    char c = *r->p;
    if (c == '(') {
        r->p++;
        re_alt(r, depth + 1);
        if (*r->p != ')') r->bad = 1;
        else r->p++;
    } else if (c == '[') {
        re_set(r);
    } else if (c == '.') {
        r->p++;
        re_add(r, R_ANY, 0, 0, 0);
    } else if (c == '^' || c == '$') {
        r->p++;
        re_add(r, c == '^' ? R_BOL : R_EOL, 0, 0, 0);
    } else if (c == '\\' && r->p[1]) {
        c = r->p[1];
        r->p += 2;
        if (strchr("dDwWsS", c)) {
            int s = re_new_set(r), i;
            for (i = 1; i < 256; i++)
                if (class_has(c, i)) set_add(r, s, i);
            re_add(r, R_SET, 0, s, 0);
        } else {
            re_add(r, R_CHAR, r->nocase ? lower((unsigned char)c) : (unsigned char)c, 0, 0);
        }
    } else if (c == '*' || c == '+' || c == '?') {
        r->bad = 1; /* nothing to repeat */
    } else {
        r->p++;
        re_add(r, R_CHAR, r->nocase ? lower((unsigned char)c) : (unsigned char)c, 0, 0);
    }
}

static void re_seq(re_t *r, int depth) {
    while (!r->bad && *r->p && *r->p != '|' && *r->p != ')') {
        int at = r->n;
        re_atom(r, depth);
        while (!r->bad && (*r->p == '*' || *r->p == '+' || *r->p == '?')) {
            char q = *r->p++;
            if (q == '+') {
                re_add(r, R_SPLIT, 0, at, r->n + 1);
            } else {
                re_insert(r, at);
                if (r->bad) return;
                if (q == '*') re_add(r, R_JMP, 0, at, 0);
                r->in[at].op = R_SPLIT;
                r->in[at].x = (int16_t)(at + 1);
                r->in[at].y = (int16_t)r->n;
            }
        }
    }
}

static void re_alt(re_t *r, int depth) {
    int at = r->n;
    if (depth > 64) {
        r->bad = 1;
        return;
    }
    re_seq(r, depth);
    while (!r->bad && *r->p == '|') {
        int jmp;
        r->p++;
        re_insert(r, at);
        if (r->bad) return;
        jmp = re_add(r, R_JMP, 0, 0, 0);
        r->in[at].op = R_SPLIT;
        r->in[at].x = (int16_t)(at + 1);
        r->in[at].y = (int16_t)r->n;
        re_alt(r, depth + 1);
        r->in[jmp].x = (int16_t)r->n;
    }
}

static int re_compile(re_t *r, const char *re, int nocase) {
    memset(r, 0, sizeof *r);
    r->p = re;
    r->nocase = nocase;
    re_alt(r, 0);
    if (*r->p) r->bad = 1; /* a ) too many */
    re_add(r, R_MATCH, 0, 0, 0);
    return r->bad ? -1 : 0;
}

typedef struct {
    int16_t pc[RE_MAX];
    uint8_t in[RE_MAX];
    int n;
} re_list_t;

/* Adds a state and every one reached from it without taking a character. 1 at a match. */
static int re_reach(const re_t *r, re_list_t *l, int pc, int bol, int eol) {
    int16_t todo[RE_MAX * 2];
    int n = 0;
    todo[n++] = (int16_t)pc;
    while (n > 0) {
        const re_inst_t *i;
        pc = todo[--n];
        if (l->in[pc]) continue;
        l->in[pc] = 1;
        i = &r->in[pc];
        switch (i->op) {
        case R_MATCH: return 1;
        case R_JMP: todo[n++] = i->x; break;
        case R_SPLIT:
            todo[n++] = i->y;
            todo[n++] = i->x;
            break;
        case R_BOL:
            if (bol) todo[n++] = (int16_t)(pc + 1);
            break;
        case R_EOL:
            if (eol) todo[n++] = (int16_t)(pc + 1);
            break;
        default: l->pc[l->n++] = (int16_t)pc;
        }
    }
    return 0;
}

static int re_find(const re_t *r, re_list_t *now, re_list_t *next, const char *s) {
    size_t at;
    memset(now, 0, sizeof *now);
    for (at = 0;; at++) {
        unsigned char c = (unsigned char)s[at];
        int i;
        re_list_t *t;
        if (re_reach(r, now, 0, at == 0, c == 0)) return 1;
        if (!c) return 0;
        memset(next, 0, sizeof *next);
        for (i = 0; i < now->n; i++) {
            const re_inst_t *in = &r->in[now->pc[i]];
            int hit = in->op == R_ANY ||
                      (in->op == R_CHAR && in->c == (r->nocase ? lower(c) : c)) ||
                      (in->op == R_SET && (r->sets[in->x][c >> 3] >> (c & 7) & 1));
            if (hit && re_reach(r, next, now->pc[i] + 1, 0, s[at + 1] == 0)) return 1;
        }
        t = now;
        now = next;
        next = t;
    }
}

typedef struct {
    re_t re;
    re_list_t a, b;
} re_work_t;

int shell_regex(const char *re, const char *line, int nocase) {
    re_work_t *w = malloc(sizeof *w);
    int rc = -1;
    if (w && re_compile(&w->re, re, nocase) == 0) rc = re_find(&w->re, &w->a, &w->b, line);
    free(w);
    return rc;
}

/* ---- walking a tree ---- */

struct walk;
/* post: 0 on the way in, 1 for a folder on the way out. 0 to go on, 1 to end the walk. */
typedef int (*visit_fn)(struct walk *w, const struct stat *st, int post);
typedef struct walk {
    char path[SH_PATH];
    visit_fn visit;
    void *ctx;
    buf_t *out;
    const char *cmd;
    dev_t dev;
    int one_device; /* never into a drive, image or save mounted below */
    int errors;
    long long until; /* monotonic seconds, 0: no end */
    int late;
} walk_t;

/* A folder's names, read whole before any of them is touched: entries may be removed on the way.
 * NULL with errno when not all of them can be: a copy by half a list would look like a whole one. */
static char *names_of(const char *path, size_t *len) {
    DIR *d = opendir(path);
    struct dirent *e;
    char *all = NULL;
    size_t n = 0, cap = 0;
    int err;
    *len = 0;
    if (!d) return NULL;
    while ((e = dir_next(d, &err)) != NULL) {
        size_t k = strlen(e->d_name) + 1;
        if (!strcmp(e->d_name, ".") || !strcmp(e->d_name, "..")) continue;
        if (n + k > cap) {
            size_t want = cap ? cap * 2 : 4096;
            char *np;
            while (want < n + k) want *= 2;
            if (!(np = realloc(all, want))) {
                err = ENOMEM;
                break;
            }
            all = np;
            cap = want;
        }
        memcpy(all + n, e->d_name, k);
        n += k;
    }
    closedir(d);
    if (err) {
        free(all);
        errno = err;
        return NULL;
    }
    *len = n;
    return all ? all : calloc(1, 1);
}

static int walk_at(walk_t *w, size_t n, int depth) {
    struct stat st;
    char *names;
    size_t len = 0, at;
    int rc;
    if (w->until && now_s() >= w->until) {
        w->late = 1;
        return 1;
    }
    /* The helper's key folders are not there for a walk, however it came to them. */
    if (path_in_protected(w->path)) return 0;
    if (lstat(w->path, &st) != 0) {
        say(w->out, "%s: %s: %s\n", w->cmd, w->path, strerror(errno));
        w->errors++;
        return 0;
    }
    if (depth == 0) w->dev = st.st_dev;
    if ((rc = w->visit(w, &st, 0)) != 0 || !S_ISDIR(st.st_mode)) return rc;
    if (w->one_device && st.st_dev != w->dev) return 0;
    if (depth >= SH_DEPTH) {
        say(w->out, "%s: %s: too many folders inside each other\n", w->cmd, w->path);
        w->errors++;
        return 0;
    }
    if (!(names = names_of(w->path, &len))) {
        say(w->out, "%s: %s: %s\n", w->cmd, w->path, strerror(errno));
        w->errors++;
    }
    for (at = 0; names && at < len && rc == 0; at += strlen(names + at) + 1) {
        int k = snprintf(w->path + n, sizeof w->path - n, "%s%s", n == 1 ? "" : "/", names + at);
        if (k > 0 && n + (size_t)k < sizeof w->path) {
            rc = walk_at(w, n + (size_t)k, depth + 1);
            w->path[n] = 0;
            continue;
        }
        w->path[n] = 0;
        say(w->out, "%s: %s: a name in it is too long\n", w->cmd, w->path);
        w->errors++;
    }
    free(names);
    return rc ? rc : w->visit(w, &st, 1);
}

static int walk(walk_t *w, const char *path) {
    snprintf(w->path, sizeof w->path, "%s", path);
    w->errors = w->late = 0;
    return walk_at(w, strlen(w->path), 0);
}

/* ---- the commands ---- */

typedef struct {
    buf_t b;
    char *cwd;
    size_t cwd_cap;
    int argc;
    char **argv;
} sh_t;

static int need(sh_t *s, const char *what) {
    say(&s->b, "%s: missing %s\n", s->argv[0], what);
    return 1;
}

static int c_help(sh_t *s) {
    static const char text[] =
        "ps4upload built-in shell commands (a payload on the PS4 has no /bin/sh).\n"
        "Quoting: 'literal', \"weak\", \\X. Paths with spaces are fine.\n"
        "\n"
        "Inspect:\n"
        "  help                    show this list\n"
        "  ls [path]               list directory\n"
        "  cat <path>              print file contents (8 KiB cap)\n"
        "  head [-n N] <path>      first N lines (default 10)\n"
        "  tail [-n N] <path>      last N lines (default 10)\n"
        "  wc [-lwc] <path>        line / word / byte counts\n"
        "  stat <path>             show file metadata\n"
        "  file <path>...          detect file type by magic bytes\n"
        "  xxd | hexdump [-C] <p>  hex and ASCII (16 KiB cap)\n"
        "  find [path] [-name G] [-type f|d|l]   walk a folder\n"
        "  grep [-riElc] PAT path  search with a regular expression\n"
        "  du [-sh] <path>...      disk usage\n"
        "  sfoinfo <path>          show a param.sfo's values\n"
        "\n"
        "Filesystem (changes only inside /data and the drives):\n"
        "  cd [path]               change working dir (default /)\n"
        "  pwd                     print working dir\n"
        "  touch <path>...         create or bump mtime\n"
        "  mkdir [-p] <path>...    create directory\n"
        "  rmdir <path>...         remove empty directory\n"
        "  rm [-rf] <path>...      delete\n"
        "  cp [-r] SRC... DST      file or dir copy (256 MiB a file)\n"
        "  mv SRC... DST           rename; a file also to another drive (256 MiB)\n"
        "  chmod [-R] OCT <path>   change mode (octal only)\n"
        "  ln -s TARGET LINK       create symbolic link\n"
        "  which <name>            find a homebrew file by name\n"
        "  mount                   active mount table\n"
        "  df                      filesystem usage\n"
        "\n"
        "Processes:\n"
        "  ps                      running processes (pid + name)\n"
        "  pid <name>              find pid(s) by part of the name\n"
        "  kill <pid>...           stop a game, app or homebrew payload\n"
        "\n"
        "System:\n"
        "  date [+FMT]             current UTC time (strftime format)\n"
        "  uname [-a]              kernel info\n"
        "  hostname                kern.hostname\n"
        "  id                      the helper's user and process\n"
        "  sysctl <name>           read a sysctl by name\n"
        "  sleep <secs>            sleep N seconds (1-30)\n"
        "  sync                    flush dirty buffers\n"
        "  klog [-n N]             up to N bytes of the kernel log\n"
        "  notify <msg...>         a message on the PS4's screen\n"
        "\n"
        "Misc:\n"
        "  basename <path> | dirname <path>\n"
        "  true | false            exit code 0 / 1\n"
        "  echo <args...>          print args\n";
    put(&s->b, text, sizeof text - 1);
    return 0;
}

static int c_true(sh_t *s) {
    (void)s;
    return 0;
}

static int c_false(sh_t *s) {
    (void)s;
    return 1;
}

static int c_cd(sh_t *s) {
    const char *arg = s->argc >= 2 ? s->argv[1] : "/";
    char path[SH_PATH];
    struct stat st;
    if (to_read(&s->b, "cd", s->cwd, arg, path) != 0) return 1;
    if (stat(path, &st) != 0) {
        say(&s->b, "cd: %s: %s\n", arg, strerror(errno));
        return 1;
    }
    if (!S_ISDIR(st.st_mode) || strlen(path) >= s->cwd_cap) {
        say(&s->b, "cd: %s: %s\n", arg, S_ISDIR(st.st_mode) ? "path too long" : "not a directory");
        return 1;
    }
    memcpy(s->cwd, path, strlen(path) + 1);
    return 0;
}

static int c_pwd(sh_t *s) {
    say(&s->b, "%s\n", s->cwd);
    return 0;
}

static int c_echo(sh_t *s) {
    int i;
    for (i = 1; i < s->argc; i++) say(&s->b, "%s%s", i > 1 ? " " : "", s->argv[i]);
    say(&s->b, "\n");
    return 0;
}

static int sysctl_text(const char *name, char *out, size_t cap) {
    memset(out, 0, cap);
#ifdef SHELL_HOST_TEST
    snprintf(out, cap, "%s", name);
    return 0;
#else
    size_t n = cap - 1; /* a value that fills it has no NUL of its own */
    return sysctlbyname(name, out, &n, NULL, 0);
#endif
}

static int c_uname(sh_t *s) {
    static const char *const all[] = { "kern.ostype", "kern.hostname", "kern.osrelease", "kern.version", "hw.machine" };
    char v[512];
    size_t i, n = s->argc >= 2 && !strcmp(s->argv[1], "-a") ? 5 : 1, k;
    for (i = 0; i < n; i++) {
        if (sysctl_text(all[i], v, sizeof v) != 0) snprintf(v, sizeof v, "?");
        for (k = strlen(v); k > 0 && v[k - 1] == '\n'; k--) v[k - 1] = 0;
        say(&s->b, "%s%s", i ? " " : "", v);
    }
    say(&s->b, "\n");
    return 0;
}

static int c_hostname(sh_t *s) {
    char v[256];
    int rc = sysctl_text("kern.hostname", v, sizeof v);
    say(&s->b, "%s\n", rc == 0 ? v : "(unknown)");
    return rc != 0;
}

static int c_sysctl(sh_t *s) {
    char v[1024];
    if (s->argc < 2) return need(s, "name");
    if (sysctl_text(s->argv[1], v, sizeof v) != 0) {
        say(&s->b, "sysctl: %s: %s\n", s->argv[1], strerror(errno));
        return 1;
    }
    say(&s->b, "%s\n", v);
    return 0;
}

static int c_id(sh_t *s) {
    say(&s->b, "uid=%u pid=%d\n", (unsigned)getuid(), (int)getpid());
    return 0;
}

static int c_sleep(sh_t *s) {
    int n = s->argc >= 2 ? atoi(s->argv[1]) : 1;
    usleep((useconds_t)(n < 1 ? 1 : n > 30 ? 30 : n) * 1000000u);
    return 0;
}

static int c_sync(sh_t *s) {
    (void)s;
    sync();
    return 0;
}

static int c_date(sh_t *s) {
    const char *fmt = s->argc >= 2 && s->argv[1][0] == '+' ? s->argv[1] + 1 : "%Y-%m-%d %H:%M:%S UTC";
    time_t t = time(NULL);
    struct tm tm;
    char v[256];
    gmtime_r(&t, &tm);
    if (strftime(v, sizeof v, fmt, &tm) == 0) {
        say(&s->b, "date: bad format or output too long\n");
        return 1;
    }
    say(&s->b, "%s\n", v);
    return 0;
}

static int c_basename(sh_t *s) {
    const char *p;
    if (s->argc < 2) return need(s, "operand");
    p = base_of(s->argv[1]);
    say(&s->b, "%s\n", *p ? p : "/");
    return 0;
}

static int c_dirname(sh_t *s) {
    char v[SH_PATH], *p;
    size_t n;
    if (s->argc < 2) return need(s, "operand");
    snprintf(v, sizeof v, "%s", s->argv[1]);
    for (n = strlen(v); n > 1 && v[n - 1] == '/'; n--) v[n - 1] = 0;
    p = strrchr(v, '/');
    if (!p) snprintf(v, sizeof v, ".");
    else if (p == v) v[1] = 0;
    else *p = 0;
    say(&s->b, "%s\n", v);
    return 0;
}

static int c_ls(sh_t *s) {
    char path[SH_PATH], child[SH_PATH + 260];
    char *names;
    size_t len, at;
    const char *arg = s->argc >= 2 ? s->argv[s->argc - 1] : ".";
    if (arg[0] == '-') arg = "."; /* "ls -l": it is always the long list */
    if (to_read(&s->b, "ls", s->cwd, arg, path) != 0) return 1;
    if (!(names = names_of(path, &len))) {
        say(&s->b, "ls: %s: %s\n", arg, strerror(errno));
        return 1;
    }
    for (at = 0; at < len; at += strlen(names + at) + 1) {
        struct stat st;
        char t = '?';
        long long size = 0;
        snprintf(child, sizeof child, "%s/%s", path[1] ? path : "", names + at);
        if (lstat(child, &st) == 0) {
            t = S_ISDIR(st.st_mode) ? 'd' : S_ISREG(st.st_mode) ? 'f' : S_ISLNK(st.st_mode) ? 'l' : 'o';
            size = (long long)st.st_size;
        }
        say(&s->b, "%c %12lld  %s\n", t, size, names + at);
    }
    free(names);
    return 0;
}

static int c_cat(sh_t *s) {
    char *v;
    ssize_t r;
    size_t n = 0;
    int fd;
    if (s->argc < 2) return need(s, "operand");
    if ((fd = open_arg(&s->b, "cat", s->cwd, s->argv[1])) < 0) return 1;
    if (!(v = malloc(8 * 1024 + 1))) {
        close(fd);
        return 1;
    }
    while (n < 8 * 1024 + 1 && (r = read(fd, v + n, 8 * 1024 + 1 - n)) > 0) n += (size_t)r;
    close(fd);
    put(&s->b, v, n > 8 * 1024 ? 8 * 1024 : n);
    if (n > 8 * 1024) say(&s->b, "\n(... cat output capped at 8 KiB)\n");
    free(v);
    return 0;
}

static int c_stat(sh_t *s) {
    char path[SH_PATH];
    struct stat st;
    if (s->argc < 2) return need(s, "operand");
    if (to_read(&s->b, "stat", s->cwd, s->argv[1], path) != 0) return 1;
    if (lstat(path, &st) != 0) {
        say(&s->b, "stat: %s: %s\n", s->argv[1], strerror(errno));
        return 1;
    }
    say(&s->b, "path: %s\nsize: %lld\nmode: 0%o\nuid: %u\ngid: %u\nmtime: %lld\ntype: %s\n", path, (long long)st.st_size,
        (unsigned)st.st_mode, (unsigned)st.st_uid, (unsigned)st.st_gid, (long long)st.st_mtime,
        S_ISDIR(st.st_mode)   ? "dir"
        : S_ISREG(st.st_mode) ? "file"
        : S_ISLNK(st.st_mode) ? "link"
                              : "other");
    return 0;
}

#ifdef SHELL_HOST_TEST
static int c_mount(sh_t *s) { return c_true(s); }
static int c_df(sh_t *s) { return c_true(s); }
#else
static int c_mount(sh_t *s) {
    struct statfs *m;
    int n = mounts_copy(&m), i;
    for (i = 0; i < n; i++) say(&s->b, "%-10s %-30s %s\n", m[i].f_fstypename, m[i].f_mntfromname, m[i].f_mntonname);
    free(m);
    return 0;
}

static int c_df(sh_t *s) {
    struct statfs *m;
    int n = mounts_copy(&m), i;
    say(&s->b, "%-30s %12s %12s %12s  use%%\n", "filesystem", "blocks", "used", "avail");
    for (i = 0; i < n; i++) {
        unsigned long long bs = (unsigned long long)m[i].f_bsize, all = (unsigned long long)m[i].f_blocks * bs;
        unsigned long long left = (unsigned long long)m[i].f_bfree * bs, used = all > left ? all - left : 0;
        say(&s->b, "%-30s %12llu %12llu %12llu  %3d%%\n", m[i].f_mntonname, all / 1024, used / 1024, left / 1024,
            all ? (int)(used * 100 / all) : 0);
    }
    free(m);
    return 0;
}
#endif

/* The processes whose name holds `part` (NULL: all), from proc.list's own answer, a line each.
 * How many, or -1. */
static int each_process(buf_t *b, const char *part, int wide) {
    size_t n = 0, cap = 128 * 1024;
    uint8_t *v = malloc(cap + 1);
    char *p;
    int count = 0;
    if (!v || proc_list_rpc(v, cap, &n) != 0 || n > cap) {
        free(v);
        return -1;
    }
    v[n] = 0;
    for (p = (char *)v; (p = strstr(p, "\"pid\":")) != NULL;) {
        int pid = atoi(p + 6);
        char *name = strstr(p, "\"name\":\""), *e = name ? strchr(name + 8, '"') : NULL;
        if (!e) break;
        *e = 0;
        if (!part || strstr(name + 8, part)) {
            if (wide) say(b, "%6d  %s\n", pid, name + 8);
            else say(b, "%d %s\n", pid, name + 8);
            count++;
        }
        p = e + 1;
    }
    free(v);
    return count;
}

static int c_ps(sh_t *s) {
    if (each_process(&s->b, NULL, 1) >= 0) return 0;
    say(&s->b, "ps: the PS4 did not list its processes\n");
    return 1;
}

static int c_pid(sh_t *s) {
    int n;
    if (s->argc < 2) return need(s, "NAME");
    n = each_process(&s->b, s->argv[1], 0);
    if (n < 0) say(&s->b, "pid: the PS4 did not list its processes\n");
    return n <= 0;
}

/* Through proc.kill, so the same processes are refused as on the Processes list. */
static int c_kill(sh_t *s) {
    int i, bad = 0, first = s->argc >= 3 && s->argv[1][0] == '-' ? 2 : 1;
    if (s->argc <= first) return need(s, "PID");
    for (i = first; i < s->argc; i++) {
        char body[48], why[32] = "";
        uint8_t v[512];
        size_t n = 0;
        int pid = atoi(s->argv[i]);
        if (pid <= 1) {
            say(&s->b, "kill: %s: not a pid\n", s->argv[i]);
            bad = 1;
            continue;
        }
        snprintf(body, sizeof body, "{\"pid\":%d}", pid);
        if (proc_kill_rpc(body, strlen(body), v, sizeof v, &n) == 0 && n >= 10 && !memcmp(v, "{\"ok\":true", 10)) continue;
        (void)json_lite_str((const char *)v, n, "err", why, sizeof why);
        say(&s->b, "kill: %d: %s\n", pid,
            !strcmp(why, "protected")   ? "refused (only a game, an app or a homebrew payload can be stopped)"
            : !strcmp(why, "not_found") ? "no such process"
                                        : "the PS4 refused");
        bad = 1;
    }
    return bad;
}

static int c_notify(sh_t *s) {
    char msg[241];
    size_t n = 0;
    int i;
    if (s->argc < 2) return need(s, "message");
    msg[0] = 0;
    for (i = 1; i < s->argc && n + 1 < sizeof msg; i++) {
        int k = snprintf(msg + n, sizeof msg - n, "%s%s", i > 1 ? " " : "", s->argv[i]);
        n += k > 0 ? (size_t)k : 0;
    }
    if (notify(msg) != 0) {
        say(&s->b, "notify: the PS4 refused\n");
        return 1;
    }
    say(&s->b, "notified: %s\n", msg);
    return 0;
}

static int c_klog(sh_t *s) {
    char body[48];
    size_t n = 0, cap = 64 * 1024;
    long want = s->argc >= 3 && !strcmp(s->argv[1], "-n") ? strtol(s->argv[2], NULL, 10) : 4096;
    uint8_t *v = malloc(cap);
    int rc;
    if (!v) return 1;
    if (want < 1 || want > (long)cap) want = 4096;
    snprintf(body, sizeof body, "{\"max_bytes\":%ld}", want);
    rc = sys_log_klog_rpc(body, strlen(body), v, cap, &n);
    if (n > cap) n = cap;
    if (rc != LOG_OK) say(&s->b, "klog: ");
    put(&s->b, (const char *)v, n);
    if (n > 0 && v[n - 1] != '\n') say(&s->b, "\n");
    free(v);
    return rc != LOG_OK;
}

static int c_touch(sh_t *s) {
    int i, bad = 0;
    if (s->argc < 2) return need(s, "operand");
    for (i = 1; i < s->argc; i++) {
        char path[SH_PATH];
        int fd;
        if (to_change(&s->b, "touch", s->cwd, s->argv[i], path) != 0) {
            bad = 1;
            continue;
        }
        if ((fd = open(path, O_CREAT | O_WRONLY | O_NONBLOCK, 0644)) < 0 || utimes(path, NULL) != 0) {
            say(&s->b, "touch: %s: %s\n", s->argv[i], strerror(errno));
            bad = 1;
        }
        if (fd >= 0) close(fd);
    }
    return bad;
}

static int c_mkdir(sh_t *s) {
    int i, bad = 0, parents = s->argc >= 2 && !strcmp(s->argv[1], "-p");
    if (s->argc <= 1 + parents) return need(s, "operand");
    for (i = 1 + parents; i < s->argc; i++) {
        char path[SH_PATH], *p;
        if (to_change(&s->b, "mkdir", s->cwd, s->argv[i], path) != 0) {
            bad = 1;
            continue;
        }
        /* a folder above that cannot be made fails the last one, which says why */
        for (p = path + 1; parents && *p; p++) {
            if (*p != '/') continue;
            *p = 0;
            if (change_ok(path)) (void)mkdir(path, 0777);
            *p = '/';
        }
        if (mkdir(path, 0777) != 0 && !(parents && errno == EEXIST)) {
            say(&s->b, "mkdir: %s: %s\n", s->argv[i], strerror(errno));
            bad = 1;
        }
    }
    return bad;
}

static int c_rmdir(sh_t *s) {
    int i, bad = 0;
    if (s->argc < 2) return need(s, "operand");
    for (i = 1; i < s->argc; i++) {
        char path[SH_PATH];
        if (to_change(&s->b, "rmdir", s->cwd, s->argv[i], path) != 0) {
            bad = 1;
        } else if (rmdir(path) != 0) {
            say(&s->b, "rmdir: %s: %s\n", s->argv[i], strerror(errno));
            bad = 1;
        }
    }
    return bad;
}

static int c_ln(sh_t *s) {
    char path[SH_PATH];
    if (s->argc < 4 || strcmp(s->argv[1], "-s") != 0) {
        say(&s->b, "ln: usage: ln -s TARGET LINK\n");
        return 1;
    }
    if (to_change(&s->b, "ln", s->cwd, s->argv[3], path) != 0) return 1;
    if (symlink(s->argv[2], path) != 0) {
        say(&s->b, "ln: %s -> %s: %s\n", s->argv[3], s->argv[2], strerror(errno));
        return 1;
    }
    return 0;
}

static int v_chmod(walk_t *w, const struct stat *st, int post) {
    if (post || S_ISLNK(st->st_mode)) return 0; /* a link's target is outside the tree */
    if (chmod(w->path, *(mode_t *)w->ctx) != 0) {
        say(w->out, "chmod: %s: %s\n", w->path, strerror(errno));
        w->errors++;
    }
    return 0;
}

static int c_chmod(sh_t *s) {
    int rec = s->argc >= 4 && !strcmp(s->argv[1], "-R"), i, bad = 0;
    char *end;
    long m;
    mode_t mode;
    if (s->argc <= rec + 2) {
        say(&s->b, "chmod: usage: chmod [-R] MODE PATH...\n");
        return 1;
    }
    m = strtol(s->argv[1 + rec], &end, 8);
    if (*end || end == s->argv[1 + rec] || m < 0 || m > 07777) {
        say(&s->b, "chmod: invalid octal mode\n");
        return 1;
    }
    mode = (mode_t)m;
    for (i = rec + 2; i < s->argc; i++) {
        walk_t *w;
        char path[SH_PATH];
        if (to_change(&s->b, "chmod", s->cwd, s->argv[i], path) != 0) {
            bad = 1;
            continue;
        }
        if (!rec) {
            if (chmod(path, mode) == 0) continue;
            say(&s->b, "chmod: %s: %s\n", s->argv[i], strerror(errno));
            bad = 1;
            continue;
        }
        if (!(w = calloc(1, sizeof *w))) return 1;
        w->visit = v_chmod;
        w->ctx = &mode;
        w->out = &s->b;
        w->cmd = "chmod";
        w->one_device = 1;
        walk(w, path);
        bad |= w->errors != 0;
        free(w);
    }
    return bad;
}

static int v_rm(walk_t *w, const struct stat *st, int post) {
    if (S_ISDIR(st->st_mode)) {
        if (!post || rmdir(w->path) == 0) return 0;
    } else if (unlink(w->path) == 0) {
        return 0;
    }
    say(w->out, "rm: %s: %s\n", w->path, strerror(errno));
    w->errors++;
    return 0;
}

static int c_rm(sh_t *s) {
    int rec = 0, force = 0, i = 1, bad = 0, held;
    for (; i < s->argc && s->argv[i][0] == '-' && s->argv[i][1]; i++) {
        rec |= strchr(s->argv[i], 'r') || strchr(s->argv[i], 'R');
        force |= strchr(s->argv[i], 'f') != NULL;
    }
    if (i >= s->argc) return force ? 0 : need(s, "operand");
    for (; i < s->argc; i++) {
        char path[SH_PATH], up[SH_PATH];
        struct stat st, ust;
        walk_t *w;
        if (to_change(&s->b, "rm", s->cwd, s->argv[i], path) != 0) {
            bad = 1;
            continue;
        }
        if (lstat(path, &st) != 0) {
            if (force && errno == ENOENT) continue;
            say(&s->b, "rm: %s: %s\n", s->argv[i], strerror(errno));
            bad = 1;
            continue;
        }
        if (S_ISDIR(st.st_mode) && !rec) {
            say(&s->b, "rm: %s: is a directory (use -r)\n", s->argv[i]);
            bad = 1;
            continue;
        }
        /* A drive's own folder, or anything else mounted here, is not this folder's to empty. */
        if (shell_path(path, "..", up, sizeof up) != 0 || stat(up, &ust) != 0 || ust.st_dev != st.st_dev) {
            say(&s->b, "rm: %s: a drive or image is mounted there\n", s->argv[i]);
            bad = 1;
            continue;
        }
        if (!(w = calloc(1, sizeof *w))) return 1;
        if ((held = path_hold(path, HOLD_TAKE)) == 0) {
            say(&s->b, "rm: %s: %s\n", s->argv[i], strerror(EBUSY));
            bad = 1;
            free(w);
            continue;
        }
        (void)settle_uploads(path);
        w->visit = v_rm;
        w->out = &s->b;
        w->cmd = "rm";
        w->one_device = 1;
        walk(w, path);
        path_let_go(held);
        bad |= w->errors != 0;
        free(w);
    }
    return bad;
}

/* One file's bytes: 0, or -1 with a line printed and nothing half-written left. They go into a
 * file beside the target first, which takes its name once they are on the drive: a copy that fails
 * leaves the file that was there as it was. */
static int copy_file(buf_t *b, const char *cmd, const char *from, const char *to) {
    struct stat a, t;
    static unsigned seq; /* __atomic: two shells may copy into one folder */
    char part[SH_PATH + 32];
    const char *why = "";
    char *v;
    ssize_t r = -1;
    long long copied = 0;
    uint64_t total, avail;
    int in = open_file(from, &why), out = -1, ok = 0, tries;
    if (in < 0) {
        say(b, "%s: %s: %s\n", cmd, from, why);
        return -1;
    }
    if (fstat(in, &a) != 0) {
        say(b, "%s: %s: %s\n", cmd, from, strerror(errno));
        close(in);
        return -1;
    }
    /* Every other command waits while this one copies: a big file is for Files, which copies it as
     * a job. Here, so that `cp -r` and a `mv` to another drive keep to it too. */
    if ((long long)a.st_size > SH_COPY_MAX) {
        close(in);
        say(b, "%s: %s: %lld bytes is more than 256 MiB; %s it in Files\n", cmd, from, (long long)a.st_size,
            !strcmp(cmd, "mv") ? "move" : "copy");
        return -1;
    }
    /* Opening the target empties it: never the file being copied, under another name. */
    if (stat(to, &t) == 0 && a.st_dev == t.st_dev && a.st_ino == t.st_ino) {
        close(in);
        say(b, "%s: %s and %s are the same file\n", cmd, from, to);
        return -1;
    }
    /* The drive keeps its reserve (room.h). */
    if (room_on(to, &total, &avail) == 0 && !room_fits((uint64_t)a.st_size, total, avail)) {
        close(in);
        say(b, "%s: %s: %s\n", cmd, to, strerror(ENOSPC));
        return -1;
    }
    /* (A link is written through, as ever: only its own file is replaced.) */
    if (lstat(to, &t) == 0 && !S_ISREG(t.st_mode)) {
        part[0] = 0;
        out = open(to, O_WRONLY | O_CREAT | O_TRUNC, a.st_mode & 0777);
    } else {
        /* A new file of this copy's own (O_EXCL, never through a link): a name that is already
         * there is someone's. A link put at it would be written through, over whatever file it
         * names: the helper's keys too. The next number is taken instead, and nothing there is
         * removed. */
        for (tries = 0; tries < SH_PART_TRIES; tries++) {
            snprintf(part, sizeof part, "%.*s/.ps4u-part-%u", (int)(strrchr(to, '/') - to), to,
                     __atomic_add_fetch(&seq, 1, __ATOMIC_RELAXED));
            out = open(part, O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW, a.st_mode & 0777);
            if (out >= 0 || errno != EEXIST) break;
        }
    }
    if (out < 0) {
        if (part[0] && errno == EEXIST) say(b, "%s: %s: .ps4u-part-* files in that folder are in the way: remove them\n", cmd, to);
        else say(b, "%s: %s: %s\n", cmd, to, strerror(errno));
        close(in);
        return -1;
    }
    if ((v = malloc(SH_COPY_BUF)) != NULL) {
        ok = 1;
        while (ok && (r = read(in, v, SH_COPY_BUF)) > 0) {
            ssize_t at = 0, k;
            while (at < r) {
                if ((k = write(out, v + at, (size_t)(r - at))) <= 0) {
                    ok = 0;
                    break;
                }
                at += k;
            }
            copied += at;
        }
        /* an end before the file's size is no end: `mv` would remove the only whole copy */
        ok = ok && r == 0 && copied >= (long long)a.st_size;
        free(v);
    }
    close(in);
    /* on the drive before `mv` removes the only other copy */
    if (ok && fsync(out) != 0) ok = 0;
    if (close(out) != 0) ok = 0;
    if (ok && part[0] && rename(part, to) != 0) ok = 0;
    if (ok) return 0;
    say(b, "%s: %s -> %s: copy failed\n", cmd, from, to);
    if (part[0]) unlink(part);
    return -1;
}

/* Where `src` lands: inside `dst` when that is a folder. */
static int target_of(sh_t *s, const char *cmd, const char *dst_arg, int into, const char *src, char *out) {
    char name[SH_PATH];
    const char *arg = dst_arg;
    if (into) {
        int n = snprintf(name, sizeof name, "%s/%s", dst_arg, base_of(src));
        if (n < 0 || (size_t)n >= sizeof name) {
            say(&s->b, "%s: %s: destination path too long\n", cmd, src);
            return -1;
        }
        arg = name;
    }
    return to_change(&s->b, cmd, s->cwd, arg, out);
}

static int is_dir(const char *cwd, const char *arg) {
    char path[SH_PATH];
    struct stat st;
    return shell_path(cwd, arg, path, sizeof path) == 0 && stat(path, &st) == 0 && S_ISDIR(st.st_mode);
}

/* One file or folder of `mv`: 0, or 1 with a line printed. Nothing here uses it meanwhile. */
static int move_one(sh_t *s, const char *arg, const char *from, const char *to) {
    char from_up[SH_PATH], to_up[SH_PATH];
    struct stat a, au, tu, t;
    if (lstat(from, &a) != 0) {
        say(&s->b, "mv: %s: %s\n", arg, strerror(errno));
        return 1;
    }
    /* A rename only inside one drive, as fs.rename: never over or of a mount point. */
    if (shell_path(from, "..", from_up, sizeof from_up) == 0 && shell_path(to, "..", to_up, sizeof to_up) == 0 &&
        stat(from_up, &au) == 0 && stat(to_up, &tu) == 0 && au.st_dev == a.st_dev && tu.st_dev == a.st_dev &&
        (lstat(to, &t) != 0 || t.st_dev == a.st_dev)) {
        if (settle_uploads(from) != 0) {
            say(&s->b, "mv: %s: files of an upload there are not finished yet, try again\n", arg);
            return 1;
        }
        if (rename(from, to) == 0) return 0;
        if (errno != EXDEV) {
            say(&s->b, "mv: %s -> %s: %s\n", arg, to, strerror(errno));
            return 1;
        }
    }
    if (!S_ISREG(a.st_mode)) {
        say(&s->b, "mv: %s -> %s: to another drive, only files\n", arg, to);
        return 1;
    }
    if (copy_file(&s->b, "mv", from, to) != 0) return 1;
    if (unlink(from) != 0) {
        say(&s->b, "mv: %s: copied but not removed: %s\n", arg, strerror(errno));
        return 1;
    }
    return 0;
}

static int c_mv(sh_t *s) {
    const char *dst;
    int into, i, bad = 0;
    if (s->argc < 3) {
        say(&s->b, "mv: usage: mv SRC... DST\n");
        return 1;
    }
    dst = s->argv[s->argc - 1];
    into = is_dir(s->cwd, dst);
    if (s->argc > 3 && !into) {
        say(&s->b, "mv: multi-src requires DST to be a directory\n");
        return 1;
    }
    for (i = 1; i < s->argc - 1; i++) {
        char from[SH_PATH], to[SH_PATH];
        int held;
        if (to_change(&s->b, "mv", s->cwd, s->argv[i], from) != 0 || target_of(s, "mv", dst, into, from, to) != 0) {
            bad = 1;
            continue;
        }
        if (path_hold_taken(to) || (held = path_hold(from, HOLD_TAKE)) == 0) {
            say(&s->b, "mv: %s: %s\n", s->argv[i], strerror(EBUSY));
            bad = 1;
            continue;
        }
        bad |= move_one(s, s->argv[i], from, to);
        path_let_go(held);
    }
    return bad;
}

typedef struct {
    size_t skip; /* the source's length: the rest of a path is below it */
    const char *to;
} cp_t;

static int v_cp(walk_t *w, const struct stat *st, int post) {
    const cp_t *c = w->ctx;
    char to[SH_PATH];
    int n;
    if (post) return 0;
    if (!S_ISDIR(st->st_mode) && !S_ISREG(st->st_mode)) {
        say(w->out, "cp: %s: not a file or folder, left out\n", w->path);
        w->errors++;
        return 0;
    }
    n = snprintf(to, sizeof to, "%s%s", c->to, w->path + c->skip);
    if (n < 0 || (size_t)n >= sizeof to || !change_ok(to)) {
        say(w->out, "cp: %s: refused or too long\n", w->path);
        w->errors++;
    } else if (S_ISDIR(st->st_mode)) {
        if (mkdir(to, st->st_mode & 0777) != 0 && errno != EEXIST) {
            say(w->out, "cp: %s: mkdir: %s\n", to, strerror(errno));
            w->errors++;
            return 1;
        }
    } else if (copy_file(w->out, "cp", w->path, to) != 0) {
        w->errors++;
    }
    return 0;
}

static int c_cp(sh_t *s) {
    int rec = s->argc >= 2 && !strcmp(s->argv[1], "-r"), first = 1 + rec, into, i, bad = 0;
    const char *dst;
    if (s->argc <= first + 1) {
        say(&s->b, "cp: usage: cp [-r] SRC... DST\n");
        return 1;
    }
    dst = s->argv[s->argc - 1];
    into = is_dir(s->cwd, dst);
    if (s->argc - first > 2 && !into) {
        say(&s->b, "cp: multi-src requires DST to be a directory\n");
        return 1;
    }
    for (i = first; i < s->argc - 1; i++) {
        char from[SH_PATH], to[SH_PATH], real_from[PATH_MAX], real_to[PATH_MAX], up[SH_PATH];
        struct stat st;
        cp_t c;
        walk_t *w;
        int held, held_to;
        if (to_read(&s->b, "cp", s->cwd, s->argv[i], from) != 0 || target_of(s, "cp", dst, into, from, to) != 0) {
            bad = 1;
            continue;
        }
        if (stat(from, &st) != 0) {
            say(&s->b, "cp: %s: %s\n", s->argv[i], strerror(errno));
            bad = 1;
            continue;
        }
        if (!S_ISDIR(st.st_mode)) {
            if (path_hold_taken(from) || path_hold_taken(to)) {
                say(&s->b, "cp: %s: %s\n", s->argv[i], strerror(EBUSY));
                bad = 1;
            } else if (copy_file(&s->b, "cp", from, to) != 0) {
                bad = 1;
            }
            continue;
        }
        if (!rec) {
            say(&s->b, "cp: %s: is a directory (use -r)\n", s->argv[i]);
            bad = 1;
            continue;
        }
        /* Into itself it would copy what it just copied, until the drive is full. */
        if (shell_path(to, "..", up, sizeof up) != 0 || !realpath(from, real_from) || !realpath(up, real_to)) {
            say(&s->b, "cp: %s: %s\n", to, strerror(errno));
            bad = 1;
            continue;
        }
        {
            size_t n = strlen(real_from);
            if (n == 1 || (!strncmp(real_to, real_from, n) && (real_to[n] == '/' || real_to[n] == 0))) {
                say(&s->b, "cp: %s -> %s: destination is inside source\n", s->argv[i], to);
                bad = 1;
                continue;
            }
        }
        /* `from` as named: a link to a folder is walked as that folder */
        if (strlen(real_from) >= sizeof from || !(w = calloc(1, sizeof *w))) return 1;
        c.skip = strlen(real_from);
        c.to = to;
        w->visit = v_cp;
        w->ctx = &c;
        w->out = &s->b;
        w->cmd = "cp";
        held = path_hold(real_from, HOLD_USE);
        held_to = held ? path_hold(to, HOLD_USE) : 0;
        if (held_to) {
            walk(w, real_from);
        } else {
            say(&s->b, "cp: %s: %s\n", s->argv[i], strerror(EBUSY));
            bad = 1;
        }
        path_let_go(held);
        path_let_go(held_to);
        bad |= w->errors != 0;
        free(w);
    }
    return bad;
}

static int c_which(sh_t *s) {
    static const char *const dirs[] = { "/data", "/data/payloads", "/mnt/usb0", "/mnt/usb0/payloads", "/system/vsh/app" };
    size_t i;
    int found = 0;
    if (s->argc < 2) return need(s, "NAME");
    for (i = 0; i < sizeof dirs / sizeof dirs[0]; i++) {
        char path[SH_PATH];
        if (shell_path(dirs[i], s->argv[1], path, sizeof path) != 0 || !path_may_read(path, 1) || access(path, F_OK) != 0) continue;
        say(&s->b, "%s\n", path);
        found = 1;
    }
    if (!found) say(&s->b, "which: %s: not found\n", s->argv[1]);
    return !found;
}

/* head and tail: "-n N" and the path's place. */
static int lines_of(sh_t *s, int *n) {
    *n = 10;
    if (s->argc >= 4 && !strcmp(s->argv[1], "-n")) {
        int v = atoi(s->argv[2]);
        if (v >= 1 && v <= 1000) *n = v;
        return 3;
    }
    return 1;
}

static int c_head(sh_t *s) {
    int n, at = lines_of(s, &n), fd, done = 0;
    char v[4096];
    ssize_t r;
    if (s->argc <= at) return need(s, "PATH");
    if ((fd = open_arg(&s->b, "head", s->cwd, s->argv[at])) < 0) return 1;
    while (!done && s->b.n < SH_OUT_MAX && (r = read(fd, v, sizeof v)) > 0) {
        ssize_t k;
        for (k = 0; k < r && !done; k++) done = v[k] == '\n' && --n == 0;
        put(&s->b, v, (size_t)k);
    }
    close(fd);
    return 0;
}

static int c_tail(sh_t *s) {
    int n, at = lines_of(s, &n), fd;
    off_t size, want;
    char *v;
    ssize_t r = -1, i;
    if (s->argc <= at) return need(s, "PATH");
    if ((fd = open_arg(&s->b, "tail", s->cwd, s->argv[at])) < 0) return 1;
    size = lseek(fd, 0, SEEK_END);
    want = size > (off_t)SH_OUT_MAX ? (off_t)SH_OUT_MAX : size;
    v = want > 0 ? malloc((size_t)want) : NULL;
    if (v && lseek(fd, size - want, SEEK_SET) >= 0) r = read(fd, v, (size_t)want);
    close(fd);
    if (r > 0) {
        for (i = r - (v[r - 1] == '\n' ? 2 : 1); i >= 0; i--)
            if (v[i] == '\n' && --n == 0) break;
        i++;
        put(&s->b, v + i, (size_t)(r - i));
        if (v[r - 1] != '\n') say(&s->b, "\n");
    }
    free(v);
    return 0;
}

static int c_wc(sh_t *s) {
    int at = s->argc >= 3 && s->argv[1][0] == '-' ? 2 : 1, fd, in = 0;
    const char *f = at == 2 ? s->argv[1] : "lwc";
    unsigned long long l = 0, w = 0, c = 0;
    char v[8192];
    ssize_t r, k;
    if (s->argc <= at) return need(s, "PATH");
    if ((fd = open_arg(&s->b, "wc", s->cwd, s->argv[at])) < 0) return 1;
    while ((r = read(fd, v, sizeof v)) > 0) {
        c += (unsigned long long)r;
        for (k = 0; k < r; k++) {
            int sp = v[k] == ' ' || v[k] == '\t' || v[k] == '\n' || v[k] == '\r';
            l += v[k] == '\n';
            w += !sp && !in;
            in = !sp;
        }
    }
    close(fd);
    if (strchr(f, 'l')) say(&s->b, "%8llu", l);
    if (strchr(f, 'w')) say(&s->b, "%8llu", w);
    if (strchr(f, 'c')) say(&s->b, "%8llu", c);
    say(&s->b, " %s\n", s->argv[at]);
    return 0;
}

static int c_xxd(sh_t *s) {
    int at = s->argc >= 3 && !strcmp(s->argv[1], "-C") ? 2 : 1, fd;
    unsigned char v[16];
    long off = 0;
    ssize_t r, k;
    if (s->argc <= at) return need(s, "PATH");
    if ((fd = open_arg(&s->b, s->argv[0], s->cwd, s->argv[at])) < 0) return 1;
    while (off < 16 * 1024 && (r = read(fd, v, sizeof v)) > 0) {
        char line[96];
        int n = snprintf(line, sizeof line, "%08lx  ", off);
        for (k = 0; k < 16; k++)
            n += k < r ? snprintf(line + n, sizeof line - (size_t)n, "%02x %s", v[k], k == 7 ? " " : "")
                       : snprintf(line + n, sizeof line - (size_t)n, "   %s", k == 7 ? " " : "");
        line[n++] = ' ';
        line[n++] = '|';
        for (k = 0; k < r; k++) line[n++] = v[k] >= 0x20 && v[k] < 0x7f ? (char)v[k] : '.';
        line[n++] = '|';
        line[n++] = '\n';
        put(&s->b, line, (size_t)n);
        off += r;
    }
    close(fd);
    if (off >= 16 * 1024) say(&s->b, "(... output capped at 16 KiB)\n");
    return 0;
}

static const char *kind_of_bytes(const unsigned char *m, ssize_t r) {
    ssize_t i;
    if (r == 0) return "empty";
    if (r >= 4) {
        if (!memcmp(m, "\x4f\x15\x3d\x1d", 4)) return "PS4 SELF (signed program)";
        if (!memcmp(m, "\x7f" "ELF", 4)) return "ELF executable";
        if (!memcmp(m, "\x7f" "CNT", 4)) return "PS4 package (.pkg)";
        if (!memcmp(m, "\x89PNG", 4)) return "PNG image";
        if (!memcmp(m, "\xff\xd8\xff", 3)) return "JPEG image";
        if (!memcmp(m, "PK\x03\x04", 4)) return "ZIP archive";
        if (!memcmp(m, "\0PSF", 4)) return "param.sfo metadata";
        if (!memcmp(m, "SLB2", 4)) return "PS4 update container (.PUP)";
        if (r >= 8 && !memcmp(m + 4, "ftyp", 4)) return "MOV/MP4 video";
    }
    for (i = 0; i < r; i++)
        if (m[i] < 0x09 || (m[i] > 0x0d && m[i] < 0x20) || m[i] >= 0x7f) return "data";
    return "ASCII text";
}

static int c_file(sh_t *s) {
    int i, bad = 0;
    if (s->argc < 2) return need(s, "PATH");
    for (i = 1; i < s->argc; i++) {
        char path[SH_PATH];
        struct stat st;
        unsigned char m[32];
        const char *why = "";
        ssize_t r;
        int fd;
        if (to_read(&s->b, "file", s->cwd, s->argv[i], path) != 0) {
            bad = 1;
            continue;
        }
        if (stat(path, &st) == 0 && !S_ISREG(st.st_mode)) {
            say(&s->b, "%s: %s\n", s->argv[i],
                S_ISDIR(st.st_mode)    ? "directory"
                : S_ISCHR(st.st_mode)  ? "character device"
                : S_ISBLK(st.st_mode)  ? "block device"
                : S_ISFIFO(st.st_mode) ? "fifo (named pipe)"
                                       : "special file");
            continue;
        }
        if ((fd = open_file(path, &why)) < 0) {
            say(&s->b, "%s: %s\n", s->argv[i], why);
            bad = 1;
            continue;
        }
        r = read(fd, m, sizeof m);
        close(fd);
        say(&s->b, "%s: %s\n", s->argv[i], kind_of_bytes(m, r < 0 ? 0 : r));
    }
    return bad;
}

typedef struct {
    const char *name;
    char type;
    int count;
} find_t;

static int v_find(walk_t *w, const struct stat *st, int post) {
    find_t *f = w->ctx;
    char t = S_ISDIR(st->st_mode) ? 'd' : S_ISREG(st->st_mode) ? 'f' : S_ISLNK(st->st_mode) ? 'l' : 0;
    if (post || (f->type && t != f->type) || (f->name && !shell_glob(f->name, base_of(w->path)))) return 0;
    say(w->out, "%s\n", w->path);
    return ++f->count >= 10000;
}

static int c_find(sh_t *s) {
    int i = 1, bad;
    const char *arg = ".";
    char path[SH_PATH];
    find_t f = { NULL, 0, 0 };
    walk_t *w;
    if (i < s->argc && s->argv[i][0] != '-') arg = s->argv[i++];
    for (; i < s->argc; i += 2) {
        if (i + 1 < s->argc && !strcmp(s->argv[i], "-name")) f.name = s->argv[i + 1];
        else if (i + 1 < s->argc && !strcmp(s->argv[i], "-type")) f.type = s->argv[i + 1][0];
        else {
            say(&s->b, "find: unknown arg %s\n", s->argv[i]);
            return 1;
        }
    }
    if (to_read(&s->b, "find", s->cwd, arg, path) != 0 || !(w = calloc(1, sizeof *w))) return 1;
    w->visit = v_find;
    w->ctx = &f;
    w->out = &s->b;
    w->cmd = "find";
    w->until = now_s() + SH_WALK_S;
    walk(w, path);
    if (w->late) say(&s->b, "(... find stopped after %d s; search a smaller folder)\n", SH_WALK_S);
    else if (f.count >= 10000) say(&s->b, "(... find result capped at 10000 entries; narrow with -name or -type)\n");
    bad = w->errors != 0;
    free(w);
    return bad;
}

typedef struct {
    re_work_t *re;
    int names, list, count, total, capped;
    long long until;
    int late;
} grep_t;

static void grep_file(buf_t *b, grep_t *g, const char *path) {
    char line[4096];
    size_t n = 0;
    const char *why = "";
    int hits = 0, end = 0, fd = open_file(path, &why);
    char *v;
    ssize_t r = 0, at = 0;
    if (fd < 0) {
        say(b, "grep: %s: %s\n", path, why);
        return;
    }
    if (!(v = malloc(SH_COPY_BUF))) {
        close(fd);
        return;
    }
    while (!end) {
        char c = '\n';
        if (at >= r) {
            at = 0;
            r = read(fd, v, SH_COPY_BUF);
            if (g->until && now_s() >= g->until) g->late = 1;
            if (r <= 0 || g->late) end = 1;
        }
        if (!end) c = v[at++];
        if (c != '\n' && n + 1 < sizeof line) {
            line[n++] = c ? c : ' ';
            continue;
        }
        if (end && n == 0) break;
        line[n] = 0;
        n = 0; /* (a very long line is judged in pieces) */
        if (!re_find(&g->re->re, &g->re->a, &g->re->b, line)) continue;
        hits++;
        g->total++;
        if (g->list) break;
        if (!g->count) say(b, "%s%s%s\n", g->names ? path : "", g->names ? ":" : "", line);
        if (g->total >= 5000) {
            g->capped = 1;
            break;
        }
    }
    free(v);
    close(fd);
    if (g->list && hits) say(b, "%s\n", path);
    if (g->count) say(b, "%s%s%d\n", g->names ? path : "", g->names ? ":" : "", hits);
}

static int v_grep(walk_t *w, const struct stat *st, int post) {
    grep_t *g = w->ctx;
    if (!post && S_ISREG(st->st_mode)) grep_file(w->out, g, w->path);
    return g->capped || g->late;
}

static int c_grep(sh_t *s) {
    int rec = 0, nocase = 0, i = 1;
    grep_t g;
    memset(&g, 0, sizeof g);
    for (; i < s->argc && s->argv[i][0] == '-' && s->argv[i][1]; i++) {
        const char *f;
        for (f = s->argv[i] + 1; *f; f++) {
            if (*f == 'r' || *f == 'R') rec = 1;
            else if (*f == 'i') nocase = 1;
            else if (*f == 'l') g.list = 1;
            else if (*f == 'c') g.count = 1;
            else if (*f != 'E') {
                say(&s->b, "grep: bad flag -%c\n", *f);
                return 1;
            }
        }
    }
    if (i + 1 >= s->argc) {
        say(&s->b, "grep: usage: grep [-riElc] PATTERN PATH...\n");
        return 1;
    }
    if (!(g.re = malloc(sizeof *g.re))) return 1;
    if (re_compile(&g.re->re, s->argv[i++], nocase) != 0) {
        say(&s->b, "grep: bad pattern\n");
        free(g.re);
        return 1;
    }
    g.until = now_s() + SH_WALK_S;
    for (; i < s->argc && !g.capped && !g.late; i++) {
        char path[SH_PATH];
        struct stat st;
        walk_t *w;
        if (to_read(&s->b, "grep", s->cwd, s->argv[i], path) != 0) continue;
        if (stat(path, &st) != 0 || !S_ISDIR(st.st_mode)) {
            grep_file(&s->b, &g, path);
            continue;
        }
        if (!rec) {
            say(&s->b, "grep: %s: is a directory (use -r)\n", s->argv[i]);
            continue;
        }
        if (!(w = calloc(1, sizeof *w))) break;
        g.names = 1;
        w->visit = v_grep;
        w->ctx = &g;
        w->out = &s->b;
        w->cmd = "grep";
        w->until = g.until;
        walk(w, path);
        g.late |= w->late;
        free(w);
    }
    if (g.late) say(&s->b, "(... grep stopped after %d s; search a smaller folder)\n", SH_WALK_S);
    if (g.capped) say(&s->b, "(... grep result capped at 5000 matches)\n");
    free(g.re);
    return g.total == 0 && !g.count;
}

static int v_du(walk_t *w, const struct stat *st, int post) {
    if (!post && S_ISREG(st->st_mode)) *(unsigned long long *)w->ctx += (unsigned long long)st->st_size;
    return 0;
}

static int c_du(sh_t *s) {
    int i = s->argc >= 2 && s->argv[1][0] == '-' ? 2 : 1, bad = 0;
    int human = i == 2 && strchr(s->argv[1], 'h') != NULL;
    if (i >= s->argc) {
        say(&s->b, "du: usage: du [-sh] PATH...\n");
        return 1;
    }
    for (; i < s->argc; i++) {
        static const char unit[] = "BKMGT";
        char path[SH_PATH];
        unsigned long long n = 0;
        double v;
        int u = 0;
        walk_t *w;
        if (to_read(&s->b, "du", s->cwd, s->argv[i], path) != 0) {
            bad = 1;
            continue;
        }
        if (!(w = calloc(1, sizeof *w))) return 1;
        w->visit = v_du;
        w->ctx = &n;
        w->out = &s->b;
        w->cmd = "du";
        w->until = now_s() + SH_WALK_S;
        walk(w, path);
        if (w->late) say(&s->b, "du: %s: stopped after %d s; the size below is only what was counted\n", s->argv[i], SH_WALK_S);
        bad |= w->errors != 0;
        free(w);
        for (v = (double)n; human && v >= 1024 && u < 4; u++) v /= 1024;
        if (human) say(&s->b, "%.1f%c\t%s\n", v, unit[u], s->argv[i]);
        else say(&s->b, "%llu\t%s\n", n / 1024, s->argv[i]);
    }
    return bad;
}

static uint32_t le32(const unsigned char *p) {
    return (uint32_t)p[0] | (uint32_t)p[1] << 8 | (uint32_t)p[2] << 16 | (uint32_t)p[3] << 24;
}

static int c_sfoinfo(sh_t *s) {
    unsigned char *v;
    size_t n = 0;
    uint32_t keys, data, count, i;
    ssize_t r;
    int fd;
    if (s->argc < 2) return need(s, "PATH");
    if ((fd = open_arg(&s->b, "sfoinfo", s->cwd, s->argv[1])) < 0) return 1;
    if (!(v = malloc(64 * 1024))) {
        close(fd);
        return 1;
    }
    while (n < 64 * 1024 && (r = read(fd, v + n, 64 * 1024 - n)) > 0) n += (size_t)r;
    close(fd);
    if (n < 20 || memcmp(v, "\0PSF", 4) != 0) {
        free(v);
        say(&s->b, "sfoinfo: %s: not a SFO file\n", s->argv[1]);
        return 1;
    }
    keys = le32(v + 8);
    data = le32(v + 12);
    count = le32(v + 16);
    if (count > 256 || keys >= n || data >= n) {
        free(v);
        say(&s->b, "sfoinfo: %s: corrupt SFO header\n", s->argv[1]);
        return 1;
    }
    /* Every offset is the file's own word: each is checked against what is left. */
    for (i = 0; i < count && 20 + (size_t)i * 16 + 16 <= n; i++) {
        const unsigned char *e = v + 20 + i * 16;
        uint32_t ko = (uint32_t)e[0] | (uint32_t)e[1] << 8, used = le32(e + 4), off = le32(e + 12), k;
        const unsigned char *d;
        int text = 1;
        if (ko >= n - keys || off > n - data || used > n - data - off) break;
        if (!memchr(v + keys + ko, 0, n - keys - ko)) break;
        d = v + data + off;
        say(&s->b, "%-24s = ", (const char *)(v + keys + ko));
        if (e[3] == 0x04 && used == 4) { /* a number */
            say(&s->b, "%u (0x%08x)\n", le32(d), le32(d));
            continue;
        }
        if (used > 0 && d[used - 1] == 0) used--;
        for (k = 0; k < used; k++) text &= d[k] >= 0x20 || (d[k] >= 0x09 && d[k] <= 0x0d);
        if (text) say(&s->b, "\"%.*s\"\n", (int)used, (const char *)d);
        else say(&s->b, "(binary, %u bytes)\n", used);
    }
    free(v);
    return 0;
}

static const struct {
    const char *name;
    int (*run)(sh_t *);
} COMMANDS[] = {
    { "help", c_help }, { "ls", c_ls }, { "cat", c_cat }, { "head", c_head }, { "tail", c_tail }, { "wc", c_wc },
    { "stat", c_stat }, { "file", c_file }, { "xxd", c_xxd }, { "hexdump", c_xxd }, { "find", c_find },
    { "grep", c_grep }, { "du", c_du }, { "sfoinfo", c_sfoinfo }, { "cd", c_cd }, { "pwd", c_pwd },
    { "touch", c_touch }, { "mkdir", c_mkdir }, { "rmdir", c_rmdir }, { "rm", c_rm }, { "cp", c_cp }, { "mv", c_mv },
    { "chmod", c_chmod }, { "ln", c_ln }, { "which", c_which }, { "mount", c_mount }, { "df", c_df }, { "ps", c_ps },
    { "pid", c_pid }, { "kill", c_kill }, { "date", c_date }, { "uname", c_uname }, { "hostname", c_hostname },
    { "id", c_id }, { "sysctl", c_sysctl }, { "sleep", c_sleep }, { "sync", c_sync },
    { "klog", c_klog }, { "notify", c_notify }, { "basename", c_basename }, { "dirname", c_dirname },
    { "true", c_true }, { "false", c_false }, { "echo", c_echo },
};

int shell_run(char *cwd, size_t cwd_cap, const char *cmd, char **text) {
    char line[SH_CMD];
    char *argv[SH_WORDS + 1];
    sh_t s;
    size_t i;
    int rc = 127;
    *text = NULL;
    memset(&s, 0, sizeof s);
    s.cwd = cwd;
    s.cwd_cap = cwd_cap;
    s.argv = argv;
    /* A command cut short could still run, on whatever its first bytes name. */
    if (strlen(cmd) >= sizeof line) {
        say(&s.b, "shell: command too long\n");
        rc = 1;
    } else {
        memcpy(line, cmd, strlen(cmd) + 1);
        s.argc = shell_split(line, argv, SH_WORDS + 1);
        if (s.argc == 0) {
            rc = 0;
        } else if (s.argc > SH_WORDS) {
            say(&s.b, "%s: too many arguments (%d at most)\n", argv[0], SH_WORDS - 1);
            rc = 1;
        } else {
            for (i = 0; i < sizeof COMMANDS / sizeof COMMANDS[0]; i++)
                if (!strcmp(argv[0], COMMANDS[i].name)) break;
            if (i < sizeof COMMANDS / sizeof COMMANDS[0]) rc = COMMANDS[i].run(&s);
            else say(&s.b, "%s: command not found. Only the built-in commands work here; type 'help'.\n", argv[0]);
        }
    }
    if (!s.b.p) s.b.p = calloc(1, 1);
    *text = s.b.p;
    return rc;
}

/* ---- shell.exec ---- */

/* One command at a time: a long one holds the others up, and no two change the same files. */
static pthread_mutex_t g_lock = PTHREAD_MUTEX_INITIALIZER;

#define SESSIONS 16
static struct {
    char id[96], cwd[SH_PATH];
    unsigned long used;
} g_session[SESSIONS];
static unsigned long g_used;

/* The session's place (the least used one's, for a new id, which starts at `cwd`). Under g_lock. */
static int session_of(const char *id, const char *cwd) {
    int i, old = 0;
    for (i = 0; i < SESSIONS; i++) {
        if (!strcmp(g_session[i].id, id)) {
            g_session[i].used = ++g_used;
            return i;
        }
        if (g_session[i].used < g_session[old].used) old = i;
    }
    snprintf(g_session[old].id, sizeof g_session[old].id, "%s", id);
    snprintf(g_session[old].cwd, sizeof g_session[old].cwd, "%s", cwd);
    g_session[old].used = ++g_used;
    return old;
}

/* `in` escaped for JSON at out+at: the new end, which leaves `keep` bytes free; *cut when not all
 * of it fitted. Bytes that are not UTF-8 become '?', so any file's contents make a reply. */
static size_t put_json(uint8_t *out, size_t at, size_t cap, size_t keep, const char *in, int *cut) {
    const unsigned char *p = (const unsigned char *)in;
    *cut = 0;
    while (*p) {
        char esc[8];
        size_t n = 1, k, used = 1;
        esc[0] = (char)*p;
        if (*p == '"' || *p == '\\') n = (size_t)snprintf(esc, sizeof esc, "\\%c", *p);
        else if (*p == '\n') n = (size_t)snprintf(esc, sizeof esc, "\\n");
        else if (*p == '\t') n = (size_t)snprintf(esc, sizeof esc, "\\t");
        else if (*p < 0x20) n = (size_t)snprintf(esc, sizeof esc, "\\u%04x", *p);
        else if (*p >= 0x80) {
            size_t want = *p >= 0xf0 && *p <= 0xf4 ? 4 : *p >= 0xe0 && *p < 0xf0 ? 3 : *p >= 0xc2 && *p < 0xe0 ? 2 : 0;
            for (k = 1; k < want && (p[k] & 0xc0) == 0x80; k++) {}
            /* overlong forms, surrogates and past U+10FFFF are not UTF-8 either */
            if (want == 0 || k < want || (*p == 0xe0 && p[1] < 0xa0) || (*p == 0xed && p[1] > 0x9f) ||
                (*p == 0xf0 && p[1] < 0x90) || (*p == 0xf4 && p[1] > 0x8f)) {
                esc[0] = '?';
            } else {
                memcpy(esc, p, want);
                n = used = want;
            }
        }
        if (at + n + keep > cap) {
            *cut = 1;
            break;
        }
        memcpy(out + at, esc, n);
        at += n;
        p += used;
    }
    return at;
}

int shell_rpc(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len) {
    char cmd[SH_CMD + 8], cwd[SH_PATH], id[96], *text = NULL;
    int rc, cut, n, s = -1;
    size_t at;
    (void)json_lite_bool;
    if (!body || json_lite_str(body, len, "cmd", cmd, sizeof cmd) != 1 || !cmd[0]) {
        n = snprintf((char *)out, cap, "{\"ok\":false,\"err\":\"bad_request\"}");
        if (n < 0 || (size_t)n >= cap) return -1;
        *out_len = (size_t)n;
        return 0;
    }
    if (json_lite_str(body, len, "cwd", cwd, sizeof cwd) != 1 || !path_is_clean(cwd)) snprintf(cwd, sizeof cwd, "/");
    if (json_lite_str(body, len, "session_id", id, sizeof id) != 1) id[0] = 0;
    pthread_mutex_lock(&g_lock);
    if (id[0]) {
        s = session_of(id, cwd);
        memcpy(cwd, g_session[s].cwd, sizeof cwd);
    }
    rc = shell_run(cwd, sizeof cwd, cmd, &text);
    if (s >= 0) memcpy(g_session[s].cwd, cwd, sizeof cwd);
    pthread_mutex_unlock(&g_lock);

    if (cap > SH_REPLY_MAX) cap = SH_REPLY_MAX;
    n = snprintf((char *)out, cap, "{\"ok\":true,\"exit_code\":%d,\"timed_out\":false,\"cwd\":\"", rc);
    if (n < 0 || (size_t)n >= cap) goto small;
    at = put_json(out, (size_t)n, cap, 256, cwd, &cut);
    n = snprintf((char *)out + at, cap - at, "\",\"session_id\":\"");
    if (cut || n < 0 || (size_t)n >= cap - at) goto small;
    at = put_json(out, at + (size_t)n, cap, 128, id, &cut);
    n = snprintf((char *)out + at, cap - at, "\",\"stdout\":\"");
    if (cut || n < 0 || (size_t)n >= cap - at) goto small;
    at = put_json(out, at + (size_t)n, cap, 32, text ? text : "", &cut);
    n = snprintf((char *)out + at, cap - at, "\",\"truncated\":%s}", cut ? "true" : "false");
    free(text);
    if (n < 0 || (size_t)n >= cap - at) return -1;
    *out_len = at + (size_t)n;
    return 0;
small:
    free(text);
    return -1;
}
