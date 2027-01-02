/* Minion on the PS4: Saves (minion_saves.h), after the engine's Minion saves, saves_backup,
 * restore_ask and restore (engine/crates/ps4upload-engine/src/minion/pages.rs) and the engine's
 * saves.rs (the save pairs, the layout of a backup, a put-back only into a save folder the PS4
 * already has, a copy of what is there first, refused while a game runs).
 *
 * The helper's path rules keep its file methods out of saves; this screen does not widen them.
 * It writes only to two places, each checked here: MS_HOME/<8 hex>/savedata/<title id>/ (an
 * existing folder that really is there, no link; only save file names inside it) and its own
 * <root>/<title id>/<stamp>/<user>/ (minion_saves.h: on the PS4 or a USB drive). It reads only
 * from those.
 *
 * The copies run within the page's request (saves are small; the request's deadline is pushed
 * back as each piece is copied). One backup or put-back at a time. */
#include "minion_saves.h"

#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <pthread.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <strings.h>
#ifdef __linux__
#include <sys/vfs.h> /* statfs on a Linux host (the host test) */
#else
#include <sys/mount.h>
#include <sys/param.h>
#endif
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>

#include "dir_next.h"
#include "minion_games.h"
#include "path_hold.h"

#ifndef MS_HOST_TEST
#include "accounts.h"
#include "apps.h"
#include "minion_page.h"
#include "minion_pkg.h"
#include "minion_server.h"
#include "proc_list.h"
#endif

#define MS_FILES_MAX 1024     /* save files in one title folder */
#define MS_USERS_MAX 16
#define MS_MARGIN (16ull << 20) /* kept free on a drive beyond what a copy needs */
#define MS_CHUNK (256u * 1024u)
#define MS_TMP_IMAGE ".minion-put-image"
#define MS_TMP_KEY ".minion-put-key"
#define MS_TMP_OLD ".minion-put-old"
/* In a backup's folder while it is being made or removed: with it and no whole backup.json, the
 * folder is what a power cut, a pulled drive or a stop left behind. */
#define MS_PARTIAL "partial.tmp"

static pthread_mutex_t g_lock = PTHREAD_MUTEX_INITIALIZER;
static int g_busy; /* __atomic: g_lock is held */

static int take(void) {
    if (pthread_mutex_trylock(&g_lock) != 0) return 0;
    __atomic_store_n(&g_busy, 1, __ATOMIC_RELEASE);
    return 1;
}

static void let_go(void) {
    __atomic_store_n(&g_busy, 0, __ATOMIC_RELEASE);
    pthread_mutex_unlock(&g_lock);
}

int ms_busy(void) { return __atomic_load_n(&g_busy, __ATOMIC_ACQUIRE); }

#ifdef MS_HOST_TEST
int ms_test_running; /* 1: a game runs; 2: one is opened after the first time it is asked */
int ms_test_stop_after = -1;
static void keep_alive(void) {}
static int stop_now(void) {
    if (ms_test_stop_after > 0) ms_test_stop_after--;
    else return ms_test_stop_after == 0;
    return 0;
}
#else
static void keep_alive(void) { minion_extend_deadline(30000); }
static int stop_now(void) { return minion_server_stopping(); }
#endif

/* ---- pure parts ---- */

int ms_user_ok(const char *u) {
    int i;
    if (!u) return 0;
    for (i = 0; i < 8; i++)
        if (!((u[i] >= '0' && u[i] <= '9') || (u[i] >= 'a' && u[i] <= 'f'))) return 0;
    return u[8] == 0;
}

static int stamp15(const char *s) {
    int i;
    for (i = 0; i < 15; i++) {
        if (i == 8) {
            if (s[i] != '-') return 0;
        } else if (s[i] < '0' || s[i] > '9') {
            return 0;
        }
    }
    return 1;
}

int ms_stamp_ok(const char *s) {
    if (!s || strlen(s) < 15 || !stamp15(s)) return 0;
    return s[15] == 0 || strcmp(s + 15, MS_BEFORE) == 0;
}

void ms_stamp_words(const char *s, char *out, size_t cap) {
    if (!cap) return;
    if (!ms_stamp_ok(s)) {
        snprintf(out, cap, "%s", s ? s : "");
        return;
    }
    snprintf(out, cap, "%.4s-%.2s-%.2s %.2s:%.2s:%.2s", s, s + 4, s + 6, s + 9, s + 11, s + 13);
}

/* A save's own name (what follows sdimg_ or comes before .bin). */
static int save_name_ok(const char *n, size_t len) {
    size_t i;
    if (len == 0 || len > 200) return 0;
    if (n[len - 1] == '.' || n[len - 1] == ' ') return 0;
    /* what an upload that was cut off left: part of an image, no save */
    if (len >= 9 && memcmp(n + len - 9, ".ava-part", 9) == 0) return 0;
    for (i = 0; i < len; i++) {
        unsigned char c = (unsigned char)n[i];
        if (c < 0x20 || c == 0x7f || c == '/' || c == '\\') return 0;
    }
    return !(len == 1 && n[0] == '.') && !(len == 2 && n[0] == '.' && n[1] == '.');
}

int ms_save_file_ok(const char *f) {
    size_t n;
    if (!f || strncmp(f, ".minion-", 8) == 0) return 0;
    n = strlen(f);
    if (strncmp(f, "sdimg_", 6) == 0) return save_name_ok(f + 6, n - 6);
    if (n > 4 && strcmp(f + n - 4, ".bin") == 0) return save_name_ok(f, n - 4);
    return 0;
}

int ms_save_dir(const char *user, const char *tid, char *out, size_t cap) {
    char home[PATH_MAX], real[PATH_MAX], want[PATH_MAX];
    struct stat st;
    if (!out || !cap) return 0;
    out[0] = 0;
    if (!ms_user_ok(user) || !mg_title_id_ok(tid)) return 0;
    if ((size_t)snprintf(out, cap, MS_HOME "/%s/savedata/%s", user, tid) >= cap) {
        out[0] = 0;
        return 0;
    }
    /* really that folder: no link on the way (the home folder itself may be spelled otherwise) */
    if (lstat(out, &st) != 0 || !S_ISDIR(st.st_mode) || !realpath(MS_HOME, home) || !realpath(out, real) ||
        (size_t)snprintf(want, sizeof want, "%s/%s/savedata/%s", home, user, tid) >= sizeof want ||
        strcmp(real, want) != 0) {
        out[0] = 0;
        return 0;
    }
    return 1;
}

/* ---- what the PS4 keeps about a save (MS_HOME/<user>/savedata_meta/user/<tid>/) ---- */

#define META_SFO_MAX 65536

/* Each file named <...>`end` in each user's savedata_meta folder of `tid`, until `use` says 1. */
static int each_meta(const char *tid, const char *end, int (*use)(const char *path, void *arg), void *arg) {
    DIR *home;
    struct dirent *u;
    size_t el = strlen(end);
    int done = 0;
    if (!mg_title_id_ok(tid) || !(home = opendir(MS_HOME))) return 0;
    while (!done && (u = readdir(home)) != NULL) {
        char dir[PATH_MAX];
        DIR *d;
        struct dirent *e;
        if (!ms_user_ok(u->d_name)) continue;
        if ((size_t)snprintf(dir, sizeof dir, MS_HOME "/%s/savedata_meta/user/%s", u->d_name, tid) >= sizeof dir ||
            !(d = opendir(dir)))
            continue;
        while (!done && (e = readdir(d)) != NULL) {
            char p[PATH_MAX];
            size_t n = strlen(e->d_name);
            struct stat st;
            if (n <= el || strcmp(e->d_name + n - el, end) != 0) continue;
            if ((size_t)snprintf(p, sizeof p, "%s/%s", dir, e->d_name) >= sizeof p) continue;
            if (lstat(p, &st) != 0 || !S_ISREG(st.st_mode)) continue;
            done = use(p, arg);
        }
        closedir(d);
    }
    closedir(home);
    return done;
}

typedef struct {
    char *out;
    size_t cap;
} meta_out_t;

static int title_from(const char *path, void *arg) {
    meta_out_t *o = arg;
    uint8_t *buf;
    size_t got = 0;
    ssize_t r;
    int fd = open(path, O_RDONLY), ok = 0;
    if (fd < 0) return 0;
    if ((buf = malloc(META_SFO_MAX)) != NULL) {
        while (got < META_SFO_MAX && (r = read(fd, buf + got, META_SFO_MAX - got)) > 0) got += (size_t)r;
        ok = mg_sfo_field(buf, got, "MAINTITLE", o->out, o->cap) == 1 && o->out[0];
        free(buf);
    }
    close(fd);
    if (!ok) o->out[0] = 0;
    return ok;
}

int ms_save_title(const char *tid, char *out, size_t cap) {
    meta_out_t o = { out, cap };
    if (!out || !cap) return 0;
    out[0] = 0;
    return each_meta(tid, ".sfo", title_from, &o);
}

static int icon_at(const char *path, void *arg) {
    meta_out_t *o = arg;
    return (size_t)snprintf(o->out, o->cap, "%s", path) < o->cap;
}

int ms_save_icon(const char *tid, char *out, size_t cap) {
    meta_out_t o = { out, cap };
    int ok;
    if (!out || !cap) return 0;
    out[0] = 0;
    ok = each_meta(tid, "_icon0.png", icon_at, &o);
    if (!ok) out[0] = 0;
    return ok;
}

/* ---- files ---- */

typedef struct {
    char name[MS_FILES_MAX][208];
    uint64_t size[MS_FILES_MAX];
    int n;
    int more; /* not all of them: too many, or the folder can't be read */
    uint64_t total;
} files_t;

/* r->why, cut to fit when it is long (a message, never a path that is used). */
static void set_why(ms_result_t *r, const char *fmt, ...) {
    va_list ap;
    va_start(ap, fmt);
    (void)vsnprintf(r->why, sizeof r->why, fmt, ap);
    va_end(ap);
}

/* The save files (regular, valid names) directly in dir. f->more: some are missing from the list,
 * so a copy made by it would not be whole. */
static void list_files(const char *dir, files_t *f) {
    DIR *d = opendir(dir);
    struct dirent *e;
    int err;
    f->n = 0;
    f->more = 0;
    f->total = 0;
    if (!d) {
        f->more = errno != ENOENT;
        return;
    }
    while ((e = dir_next(d, &err)) != NULL) {
        char p[PATH_MAX];
        struct stat st;
        if (!ms_save_file_ok(e->d_name)) continue;
        if (strlen(e->d_name) >= sizeof f->name[0] || (size_t)snprintf(p, sizeof p, "%s/%s", dir, e->d_name) >= sizeof p) {
            f->more = 1;
            continue;
        }
        if (lstat(p, &st) != 0) {
            if (errno != ENOENT) f->more = 1; /* there, but it can't be read (else: gone meanwhile) */
            continue;
        }
        if (!S_ISREG(st.st_mode)) continue;
        if (f->n == MS_FILES_MAX) {
            f->more = 1;
            break;
        }
        memcpy(f->name[f->n], e->d_name, strlen(e->d_name) + 1); /* fits: checked above */
        f->size[f->n] = (uint64_t)st.st_size;
        f->total += (uint64_t)st.st_size;
        f->n++;
    }
    closedir(d);
    if (err) f->more = 1;
}

/* 0, or -1 with r->why: a list with some of dir's files missing is never copied by. */
static int list_all_files(const char *dir, files_t *f, ms_result_t *r) {
    list_files(dir, f);
    if (!f->more) return 0;
    if (f->n == MS_FILES_MAX) set_why(r, "%s holds more than %d save files", dir, MS_FILES_MAX);
    else set_why(r, "%s can't be read", dir);
    return -1;
}

static int find_file(const files_t *f, const char *name) {
    int i;
    for (i = 0; i < f->n; i++)
        if (!strcmp(f->name[i], name)) return i;
    return -1;
}

/* Copies the regular file src (never through a link) to a new file dst (one left there is
 * replaced), synced; `whole`: to its end even while the helper stops. 0, or -1 with r->why. */
static int copy_file(const char *src, const char *dst, uint8_t *buf, int whole, ms_result_t *r) {
    int in, out, rc = 0;
    struct stat st;
    in = open(src, O_RDONLY | O_NOFOLLOW);
    if (in < 0 || fstat(in, &st) != 0 || !S_ISREG(st.st_mode)) {
        snprintf(r->why, sizeof r->why, "%s can't be read (%s)", src, strerror(in < 0 ? errno : EINVAL));
        if (in >= 0) close(in);
        return -1;
    }
    (void)unlink(dst);
    out = open(dst, O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW, 0644);
    if (out < 0) {
        snprintf(r->why, sizeof r->why, "%s can't be written (%s)", dst, strerror(errno));
        close(in);
        return -1;
    }
    for (;;) {
        ssize_t got, at = 0;
        if (!whole && stop_now()) {
            set_why(r, "the helper is stopping");
            rc = -1;
            break;
        }
        got = read(in, buf, MS_CHUNK);
        if (got == 0) break;
        if (got < 0) {
            if (errno == EINTR) continue;
            snprintf(r->why, sizeof r->why, "%s: %s", src, strerror(errno));
            rc = -1;
            break;
        }
        while (at < got) {
            ssize_t w = write(out, buf + at, (size_t)(got - at));
            if (w < 0 && errno == EINTR) continue;
            if (w <= 0) {
                snprintf(r->why, sizeof r->why, "%s: %s", dst, w < 0 ? strerror(errno) : "nothing written");
                rc = -1;
                break;
            }
            at += w;
        }
        if (rc) break;
        r->bytes += (uint64_t)got;
        keep_alive();
    }
    if (rc == 0 && fsync(out) != 0) {
        snprintf(r->why, sizeof r->why, "%s: %s", dst, strerror(errno));
        rc = -1;
    }
    close(in);
    if (close(out) != 0 && rc == 0) {
        snprintf(r->why, sizeof r->why, "%s: %s", dst, strerror(errno));
        rc = -1;
    }
    if (rc) (void)unlink(dst);
    return rc;
}

/* The mark of a backup that is not whole, on the drive: 0, or -1 with errno. */
static int put_mark(const char *dir) {
    char p[PATH_MAX];
    int fd, ok, e;
    if ((size_t)snprintf(p, sizeof p, "%s/" MS_PARTIAL, dir) >= sizeof p) {
        errno = ENAMETOOLONG;
        return -1;
    }
    if ((fd = open(p, O_WRONLY | O_CREAT | O_TRUNC | O_NOFOLLOW, 0644)) < 0) return -1;
    ok = fsync(fd) == 0;
    e = errno;
    close(fd);
    errno = e;
    return ok ? 0 : -1;
}

/* A name in the backup folder dir, removed. */
static void drop_name(const char *dir, const char *name) {
    char p[PATH_MAX];
    if ((size_t)snprintf(p, sizeof p, "%s/%s", dir, name) < sizeof p) (void)unlink(p);
}

/* Removes one of our own backup folders (files and user folders, two levels, no links). Marked
 * first, backup.json next and the mark last: what a cut leaves is never taken for a whole one, and
 * the next backup sweeps it. */
static void remove_backup(const char *dir) {
    DIR *d;
    struct dirent *e;
    (void)put_mark(dir);
    drop_name(dir, "backup.json");
    d = opendir(dir);
    if (d) {
        while ((e = readdir(d)) != NULL) {
            char p[PATH_MAX];
            struct stat st;
            if (e->d_name[0] == '.' && (e->d_name[1] == 0 || (e->d_name[1] == '.' && e->d_name[2] == 0))) continue;
            if ((size_t)snprintf(p, sizeof p, "%s/%s", dir, e->d_name) >= sizeof p || lstat(p, &st) != 0) continue;
            if (S_ISDIR(st.st_mode) && ms_user_ok(e->d_name)) {
                DIR *u = opendir(p);
                struct dirent *f;
                if (u) {
                    while ((f = readdir(u)) != NULL) {
                        char q[PATH_MAX];
                        if (f->d_name[0] == '.' && (f->d_name[1] == 0 || (f->d_name[1] == '.' && f->d_name[2] == 0)))
                            continue;
                        if ((size_t)snprintf(q, sizeof q, "%s/%s", p, f->d_name) < sizeof q) (void)unlink(q);
                    }
                    closedir(u);
                }
                (void)rmdir(p);
            } else if (!S_ISDIR(st.st_mode) && strcmp(e->d_name, MS_PARTIAL) != 0) {
                (void)unlink(p);
            }
        }
        closedir(d);
    }
    drop_name(dir, MS_PARTIAL);
    (void)rmdir(dir);
}

static int mkdir_one(const char *p) { return mkdir(p, 0777) == 0 || errno == EEXIST ? 0 : -1; }

/* A USB drive is there when its folder is a mount of its own (the host test: when it exists). */
static int usb_present(int n) {
    char p[PATH_MAX];
    struct stat st;
    snprintf(p, sizeof p, MS_USB_FMT, n);
    if (stat(p, &st) != 0 || !S_ISDIR(st.st_mode)) return 0;
#ifndef MS_HOST_TEST
    return mi_mounted(p);
#else
    return 1;
#endif
}

int ms_root(int at, char *out, size_t cap) {
    if (cap) out[0] = 0;
    if (at == 0) return (size_t)snprintf(out, cap, "%s", MS_BACKUPS) < cap;
    if (at < 1 || at >= MS_AT_MAX || !usb_present(at - 1)) return 0;
    {
        char usb[PATH_MAX];
        snprintf(usb, sizeof usb, MS_USB_FMT, at - 1);
        if ((size_t)snprintf(out, cap, "%s" MS_USB_DIR, usb) >= cap) {
            out[0] = 0;
            return 0;
        }
    }
    return 1;
}

int ms_where(void) {
    char t[8] = "", root[PATH_MAX];
    int fd = open(MS_WHERE_FILE, O_RDONLY), at;
    if (fd >= 0) {
        ssize_t n = read(fd, t, sizeof t - 1);
        close(fd);
        t[n > 0 ? n : 0] = 0;
    }
    at = atoi(t);
    return at > 0 && at < MS_AT_MAX && ms_root(at, root, sizeof root) ? at : 0;
}

int ms_set_where(int at) {
    char root[PATH_MAX], tmp[PATH_MAX], t[8];
    int fd, ok;
    if (!ms_root(at, root, sizeof root)) return -1;
    snprintf(tmp, sizeof tmp, "%s.tmp", MS_WHERE_FILE);
    snprintf(t, sizeof t, "%d\n", at);
    if ((fd = open(tmp, O_WRONLY | O_CREAT | O_TRUNC | O_NOFOLLOW, 0644)) < 0) return -1;
    ok = write(fd, t, strlen(t)) == (ssize_t)strlen(t);
    close(fd);
    if (!ok || rename(tmp, MS_WHERE_FILE) != 0) {
        (void)unlink(tmp);
        return -1;
    }
    return 0;
}

int ms_label_ok(const char *s) {
    size_t n = 0;
    for (; *s; s++, n++) {
        unsigned char c = (unsigned char)*s;
        if (c < 0x20 || c == 0x7f || c == '"' || c == '\\' || n >= MS_LABEL_MAX) return 0;
    }
    return 1;
}

/* A root and the folders above it. */
static int make_root(const char *root) {
    char p[PATH_MAX];
    size_t i, n = strlen(root);
    if (n >= sizeof p) return -1;
    memcpy(p, root, n + 1);
    for (i = 1; i < n; i++) {
        if (p[i] != '/') continue;
        p[i] = 0;
        (void)mkdir_one(p);
        p[i] = '/';
    }
    return mkdir_one(p);
}

static uint64_t free_on(const char *path) {
    struct statfs st;
    if (statfs(path, &st) != 0) return 0;
    /* (below zero on a drive filled into its reserve) */
    return (int64_t)st.f_bavail > 0 ? (uint64_t)st.f_bavail * (uint64_t)st.f_bsize : 0;
}

static void make_stamp(char *out, size_t cap, const char *suffix) {
    time_t now = time(NULL);
    struct tm tm;
    char t[20];
    if (!localtime_r(&now, &tm) || strftime(t, sizeof t, "%Y%m%d-%H%M%S", &tm) != 15) snprintf(t, sizeof t, "19700101-000000");
    snprintf(out, cap, "%s%s", t, suffix);
}

/* The users that have a save folder for tid on the PS4 (only those in `only` when n_only > 0), or -1
 * when that can't be read: a backup without one of them would not be whole. */
static int users_with(const char *tid, char users[][9], int max, char (*only)[9], int n_only) {
    DIR *d = opendir(MS_HOME);
    struct dirent *e;
    int n = 0, err = 0;
    if (!d) return errno == ENOENT ? 0 : -1;
    while (n < max && (e = dir_next(d, &err)) != NULL) {
        char dir[PATH_MAX];
        int k, in = n_only <= 0;
        if (!ms_user_ok(e->d_name)) continue;
        for (k = 0; k < n_only; k++)
            if (!strcmp(only[k], e->d_name)) in = 1;
        if (!in) continue;
        if (!ms_save_dir(e->d_name, tid, dir, sizeof dir)) {
            struct stat st;
            snprintf(dir, sizeof dir, MS_HOME "/%s/savedata/%s", e->d_name, tid);
            if (lstat(dir, &st) != 0 && errno != ENOENT && errno != ENOTDIR) err = errno;
            if (err) break;
            continue;
        }
        if ((size_t)snprintf(users[n], 9, "%s", e->d_name) >= 9) continue;
        n++;
    }
    closedir(d);
    return err ? -1 : n;
}

/* What backup.json says: its name and number (none: "" and 0). 1 when the backup is whole: the
 * file is written last and says how many files there are. */
static int read_meta(const char *bdir, char *label, size_t cap, long *seq) {
    char p[PATH_MAX], t[2048], *a;
    int fd;
    ssize_t n = 0;
    if (cap) label[0] = 0;
    *seq = 0;
    if ((size_t)snprintf(p, sizeof p, "%s/backup.json", bdir) >= sizeof p || (fd = open(p, O_RDONLY | O_NOFOLLOW)) < 0)
        return 0;
    n = read(fd, t, sizeof t - 1);
    close(fd);
    t[n > 0 ? n : 0] = 0;
    if ((a = strstr(t, "\"seq\":")) != NULL) *seq = strtol(a + 6, NULL, 10);
    if (*seq < 0) *seq = 0;
    if ((a = strstr(t, "\"label\":\"")) != NULL) {
        char *e = strchr(a + 9, '"');
        if (e && (size_t)(e - (a + 9)) < cap) {
            memcpy(label, a + 9, (size_t)(e - (a + 9)));
            label[e - (a + 9)] = 0;
            if (!ms_label_ok(label)) label[0] = 0;
        }
    }
    return strstr(t, "\"files\":") != NULL;
}

/* Removes what backups of tid that were cut off left behind, wherever they are: only a folder with
 * the mark and no whole backup.json (g_lock held: none is being made). */
static void sweep_partial(const char *tid) {
    int at;
    for (at = 0; at < MS_AT_MAX; at++) {
        char root[PATH_MAX], tdir[PATH_MAX];
        DIR *d;
        struct dirent *e;
        if (!ms_root(at, root, sizeof root)) continue;
        if ((size_t)snprintf(tdir, sizeof tdir, "%s/%s", root, tid) >= sizeof tdir || !(d = opendir(tdir))) continue;
        while ((e = readdir(d)) != NULL) {
            char b[PATH_MAX], m[PATH_MAX], label[MS_LABEL_MAX + 1];
            struct stat st;
            long s;
            if (!ms_stamp_ok(e->d_name) || (size_t)snprintf(b, sizeof b, "%s/%s", tdir, e->d_name) >= sizeof b ||
                (size_t)snprintf(m, sizeof m, "%s/" MS_PARTIAL, b) >= sizeof m || lstat(b, &st) != 0 ||
                !S_ISDIR(st.st_mode) || lstat(m, &st) != 0 || read_meta(b, label, sizeof label, &s))
                continue;
            remove_backup(b);
        }
        closedir(d);
    }
}

/* One more than the highest number of tid's backups, wherever they are. */
static long next_seq(const char *tid) {
    long top = 0;
    int at;
    for (at = 0; at < MS_AT_MAX; at++) {
        char root[PATH_MAX], tdir[PATH_MAX];
        DIR *d;
        struct dirent *e;
        if (!ms_root(at, root, sizeof root)) continue;
        if ((size_t)snprintf(tdir, sizeof tdir, "%s/%s", root, tid) >= sizeof tdir || !(d = opendir(tdir))) continue;
        while ((e = readdir(d)) != NULL) {
            char b[PATH_MAX], label[MS_LABEL_MAX + 1];
            long s;
            if (!ms_stamp_ok(e->d_name) || (size_t)snprintf(b, sizeof b, "%s/%s", tdir, e->d_name) >= sizeof b) continue;
            (void)read_meta(b, label, sizeof label, &s);
            if (s > top) top = s;
        }
        closedir(d);
    }
    return top + 1;
}

/* The backup itself (g_lock held). */
static int backup_locked(const char *tid, int at, const char *label, const char *suffix, char (*only)[9], int n_only,
                         ms_result_t *r) {
    char users[MS_USERS_MAX][9], tdir[PATH_MAX], sdir[PATH_MAX], root[PATH_MAX];
    int nu, i, j, k, tries;
    files_t *f = NULL;
    uint8_t *buf = NULL;
    FILE *js;
    int rc = MS_ERR;
    sweep_partial(tid);
    nu = users_with(tid, users, MS_USERS_MAX, only, n_only);
    if (!(f = malloc(sizeof *f)) || !(buf = malloc(MS_CHUNK))) {
        snprintf(r->why, sizeof r->why, "out of memory");
        goto out;
    }
    if (nu < 0) {
        set_why(r, "%s can't be read", MS_HOME);
        goto out;
    }
    /* what there is, and the room for it */
    r->need = 0;
    for (i = 0; i < nu; i++) {
        char dir[PATH_MAX];
        if (!ms_save_dir(users[i], tid, dir, sizeof dir)) {
            set_why(r, "the saves of user %s can't be read", users[i]);
            goto out;
        }
        if (list_all_files(dir, f, r) != 0) goto out;
        r->need += f->total;
        if (f->n == 0) users[i][0] = 0;
    }
    for (i = j = 0; i < nu; i++)
        if (users[i][0]) memmove(users[j++], users[i], 9);
    nu = j;
    if (nu == 0) {
        rc = MS_NOTHING;
        goto out;
    }
    r->at = at;
    if (!ms_root(at, root, sizeof root)) {
        snprintf(r->why, sizeof r->why, "the USB drive is not connected");
        goto out;
    }
    if (make_root(root) != 0 || (size_t)snprintf(tdir, sizeof tdir, "%s/%s", root, tid) >= sizeof tdir ||
        mkdir_one(tdir) != 0) {
        snprintf(r->why, sizeof r->why, "the backup folder can't be made (%s)", strerror(errno));
        goto out;
    }
    r->free_bytes = free_on(root);
    if (r->free_bytes < r->need + MS_MARGIN) {
        rc = MS_NO_SPACE;
        goto out;
    }
    /* a folder of its own: never one made the same second */
    for (tries = 0;; tries++) {
        make_stamp(r->stamp, sizeof r->stamp, suffix);
        if ((size_t)snprintf(sdir, sizeof sdir, "%s/%s", tdir, r->stamp) >= sizeof sdir) goto out;
        if (mkdir(sdir, 0777) == 0) break;
        if (errno != EEXIST || tries >= 2) {
            snprintf(r->why, sizeof r->why, "the backup folder can't be made (%s)", strerror(errno));
            goto out;
        }
        sleep(1);
    }
    if (put_mark(sdir) != 0) {
        set_why(r, "the backup folder can't be written (%s)", strerror(errno));
        remove_backup(sdir);
        goto out;
    }
    for (i = 0; i < nu; i++) {
        char from[PATH_MAX], to[PATH_MAX];
        if (!ms_save_dir(users[i], tid, from, sizeof from)) {
            set_why(r, "the saves of user %s can't be read", users[i]);
            remove_backup(sdir);
            r->files = 0;
            goto out;
        }
        if (list_all_files(from, f, r) != 0) {
            remove_backup(sdir);
            r->files = 0;
            goto out;
        }
        if ((size_t)snprintf(to, sizeof to, "%s/%s", sdir, users[i]) >= sizeof to || mkdir(to, 0777) != 0) {
            snprintf(r->why, sizeof r->why, "the backup folder can't be made (%s)", strerror(errno));
            remove_backup(sdir);
            goto out;
        }
        for (k = 0; k < f->n; k++) {
            char a[PATH_MAX], b[PATH_MAX];
            if ((size_t)snprintf(a, sizeof a, "%s/%s", from, f->name[k]) >= sizeof a ||
                (size_t)snprintf(b, sizeof b, "%s/%s", to, f->name[k]) >= sizeof b || copy_file(a, b, buf, 0, r) != 0) {
                /* a backup that is not whole is not kept */
                remove_backup(sdir);
                r->files = 0;
                goto out;
            }
            r->files++;
        }
        r->users++;
    }
    {
        char jp[PATH_MAX];
        int jfd = -1, jrc;
        js = NULL;
        if ((size_t)snprintf(jp, sizeof jp, "%s/backup.json", sdir) < sizeof jp &&
            (jfd = open(jp, O_WRONLY | O_CREAT | O_TRUNC | O_NOFOLLOW, 0644)) >= 0 && (js = fdopen(jfd, "w")) == NULL)
            close(jfd);
        jrc = -1;
        if (js != NULL) {
            fprintf(js, "{\"title_id\":\"%s\",\"users\":[", tid);
            for (i = 0; i < nu; i++) fprintf(js, "%s\"%s\"", i ? "," : "", users[i]);
            fprintf(js, "],\"files\":%d,\"bytes\":%llu,\"seq\":%ld", r->files, (unsigned long long)r->bytes,
                    next_seq(tid));
            if (label && label[0] && ms_label_ok(label)) fprintf(js, ",\"label\":\"%s\"", label);
            fprintf(js, "}\n");
            /* on the drive before the mark goes */
            jrc = fflush(js) != 0 || ferror(js) || fsync(fileno(js)) != 0 ? -1 : 0;
            if (fclose(js) != 0) jrc = -1;
        }
        /* Its name, number and users are in it: a backup without it is not whole either. */
        if (jrc != 0) {
            set_why(r, "backup.json can't be written (%s)", strerror(errno));
            remove_backup(sdir);
            r->files = 0;
            goto out;
        }
        drop_name(sdir, MS_PARTIAL);
    }
    rc = MS_OK;
out:
    free(f);
    free(buf);
    return rc;
}

int ms_backup(const char *tid, const char *label, ms_result_t *r) {
    char root[PATH_MAX];
    int rc, at, held;
    memset(r, 0, sizeof *r);
    if (!mg_title_id_ok(tid)) {
        snprintf(r->why, sizeof r->why, "not a title ID");
        return MS_ERR;
    }
    if (!take()) return MS_BUSY;
    if (label && !ms_label_ok(label)) {
        let_go();
        snprintf(r->why, sizeof r->why, "the name can't be used");
        return MS_ERR;
    }
    at = ms_where();
    /* (a USB drive is not ejected between two files) */
    held = ms_root(at, root, sizeof root) ? path_hold(root, HOLD_INTO) : HOLD_NONE;
    if (held == 0) set_why(r, "%s is being ejected, moved or deleted", root), rc = MS_ERR;
    else rc = backup_locked(tid, at, label, "", NULL, 0, r);
    path_let_go(held);
    let_go();
    return rc;
}

/* Whether a game runs (the engine's rule: anything but a clear "no" from the PS4 is a yes), or
 * this title's process. */
static int game_running(const char *tid) {
#ifdef MS_HOST_TEST
    (void)tid;
    if (ms_test_running == 2) {
        ms_test_running = 1;
        return 0;
    }
    return ms_test_running;
#else
    uint8_t out[256];
    size_t n = 0;
    static const char body[] = "{\"op\":\"running\"}";
    if (apps_lifecycle(body, sizeof body - 1, out, sizeof out - 1, &n) != 0 || n >= sizeof out) return 1;
    out[n] = 0;
    if (!strstr((const char *)out, "\"running\":false")) return 1;
    return proc_title_running(tid) == 1;
#endif
}

/* Puts one save back in dir: image then key, each through a temporary name; a key that can't be
 * put in place after its image was brings the image the PS4 had back (from `old`, the copy made
 * first). A stop of the helper is seen before the first rename or not at all: never an image
 * without its key. 0, or -1 with r->why. */
static int put_pair(const char *dir, const char *bdir, const char *image, const char *key, const char *old,
                    uint8_t *buf, ms_result_t *r) {
    char ti[PATH_MAX], tk[PATH_MAX], di[PATH_MAX], dk[PATH_MAX], s[PATH_MAX];
    snprintf(ti, sizeof ti, "%s/" MS_TMP_IMAGE, dir);
    snprintf(tk, sizeof tk, "%s/" MS_TMP_KEY, dir);
    if (image) {
        if ((size_t)snprintf(s, sizeof s, "%s/%s", bdir, image) >= sizeof s || copy_file(s, ti, buf, 0, r) != 0) return -1;
    }
    if (key) {
        if ((size_t)snprintf(s, sizeof s, "%s/%s", bdir, key) >= sizeof s || copy_file(s, tk, buf, 0, r) != 0) {
            (void)unlink(ti);
            return -1;
        }
    }
    if (stop_now()) {
        set_why(r, "the helper is stopping");
        (void)unlink(ti);
        (void)unlink(tk);
        return -1;
    }
    if (image) {
        snprintf(di, sizeof di, "%s/%s", dir, image);
        if (rename(ti, di) != 0) {
            set_why(r, "%s: %s", di, strerror(errno));
            (void)unlink(ti);
            (void)unlink(tk);
            return -1;
        }
        r->files++;
    }
    if (key) {
        snprintf(dk, sizeof dk, "%s/%s", dir, key);
        if (rename(tk, dk) != 0) {
            set_why(r, "%s: %s", dk, strerror(errno));
            (void)unlink(tk);
            /* never a new image with the old key: the image the PS4 had goes back */
            if (image && old) {
                char to[PATH_MAX];
                ms_result_t scratch;
                memset(&scratch, 0, sizeof scratch);
                snprintf(to, sizeof to, "%s/" MS_TMP_OLD, dir);
                if (copy_file(old, to, buf, 1, &scratch) == 0 && rename(to, di) != 0) (void)unlink(to);
            }
            return -1;
        }
        r->files++;
    }
    return 0;
}

int ms_restore(const char *tid, int at, const char *stamp, ms_result_t *r) {
    char bdir[PATH_MAX], users[MS_USERS_MAX][9], safety[PATH_MAX], root[PATH_MAX], label[MS_LABEL_MAX + 1];
    struct stat st;
    DIR *d;
    struct dirent *e;
    int nu = 0, i, k, stopped = 0, err = 0, held, rc = MS_ERR;
    long seq;
    uint64_t need = 0;
    files_t *f = NULL;
    uint8_t *buf = NULL;
    memset(r, 0, sizeof *r);
    safety[0] = 0;
    if (!mg_title_id_ok(tid) || !ms_stamp_ok(stamp) || !ms_root(at, root, sizeof root) ||
        (size_t)snprintf(bdir, sizeof bdir, "%s/%s/%s", root, tid, stamp) >= sizeof bdir || lstat(bdir, &st) != 0 ||
        !S_ISDIR(st.st_mode)) {
        snprintf(r->why, sizeof r->why, "no such backup");
        return MS_ERR;
    }
    if (!take()) return MS_BUSY;
    r->at = at;
    if ((held = path_hold(bdir, HOLD_USE)) == 0) {
        set_why(r, "%s is being ejected, moved or deleted", bdir);
        goto out;
    }
    if (!read_meta(bdir, label, sizeof label, &seq)) {
        set_why(r, "this backup was cut off before it was finished, so it can't be put back");
        goto out;
    }
    if (game_running(tid)) {
        rc = MS_RUNNING;
        goto out;
    }
    if (!(f = malloc(sizeof *f)) || !(buf = malloc(MS_CHUNK))) {
        snprintf(r->why, sizeof r->why, "out of memory");
        goto out;
    }
    /* the users of the backup that have this game's save folder on the PS4 */
    if ((d = opendir(bdir)) == NULL) {
        set_why(r, "%s can't be read", bdir);
        goto out;
    } else {
        while (nu < MS_USERS_MAX && (e = dir_next(d, &err)) != NULL) {
            char p[PATH_MAX], dir[PATH_MAX];
            if (!ms_user_ok(e->d_name)) continue;
            if ((size_t)snprintf(p, sizeof p, "%s/%s", bdir, e->d_name) >= sizeof p) continue;
            if (lstat(p, &st) != 0) {
                err = errno;
                break;
            }
            if (!S_ISDIR(st.st_mode)) continue;
            if (list_all_files(p, f, r) != 0) {
                closedir(d);
                goto out;
            }
            if (f->n == 0) continue;
            if (!ms_save_dir(e->d_name, tid, dir, sizeof dir)) {
                r->skipped++;
                continue;
            }
            if ((size_t)snprintf(users[nu], 9, "%s", e->d_name) >= 9) continue;
            need += f->total;
            nu++;
        }
        closedir(d);
        if (err) { /* a user's saves would be left out without a word */
            set_why(r, "%s can't be read", bdir);
            goto out;
        }
    }
    if (nu == 0) {
        rc = MS_NOTHING;
        goto out;
    }
    r->need = need;
    r->free_bytes = free_on(MS_HOME);
    if (r->free_bytes < need + MS_MARGIN) {
        rc = MS_NO_SPACE;
        goto out;
    }
    /* What the PS4 has now, first: a put-back can be undone. */
    {
        ms_result_t s;
        int b;
        memset(&s, 0, sizeof s);
        /* (on the PS4 itself, as the question before it says: a USB drive can be pulled out) */
        b = backup_locked(tid, 0, NULL, MS_BEFORE, users, nu, &s);
        if (b == MS_NO_SPACE) {
            r->need = s.need;
            r->free_bytes = s.free_bytes;
            rc = MS_NO_SPACE;
            goto out;
        }
        if (b != MS_OK && b != MS_NOTHING) {
            set_why(r, "the copy of the saves on the PS4 now failed, nothing was put back: %s", s.why);
            goto out;
        }
        if (b == MS_OK) snprintf(safety, sizeof safety, MS_BACKUPS "/%s/%s", tid, s.stamp);
        else safety[0] = 0;
    }
    /* Asked again: the copy above can take minutes, and a game may have been opened meanwhile. */
    if (game_running(tid)) {
        rc = MS_RUNNING;
        goto out;
    }
    for (i = 0; i < nu && !stopped; i++) {
        char from[PATH_MAX], dir[PATH_MAX];
        int wrote = 0;
        if (!ms_save_dir(users[i], tid, dir, sizeof dir)) continue;
        if ((size_t)snprintf(from, sizeof from, "%s/%s", bdir, users[i]) >= sizeof from) continue;
        if (list_all_files(from, f, r) != 0) {
            r->failed++;
            continue;
        }
        for (k = 0; k < f->n; k++) {
            const char *nm = f->name[k], *image = NULL, *key = NULL;
            char other[220], old[PATH_MAX];
            int has_old = 0;
            if ((stopped = stop_now())) break;
            if (strncmp(nm, "sdimg_", 6) == 0) {
                image = nm;
                snprintf(other, sizeof other, "%s.bin", nm + 6);
                if (find_file(f, other) >= 0) key = other;
            } else {
                /* a key: on its own only when its image is not in the backup */
                snprintf(other, sizeof other, "sdimg_%.*s", (int)(strlen(nm) - 4), nm);
                if (find_file(f, other) >= 0) continue;
                key = nm;
            }
            if (image && safety[0]) {
                struct stat os;
                has_old = (size_t)snprintf(old, sizeof old, "%s/%s/%s", safety, users[i], image) < sizeof old &&
                          lstat(old, &os) == 0 && S_ISREG(os.st_mode);
            }
            if (put_pair(dir, from, image, key, has_old ? old : NULL, buf, r) != 0) r->failed += key && image ? 2 : 1;
            else wrote = 1;
        }
        if (wrote) r->users++;
    }
    if (safety[0]) {
        const char *sl = strrchr(safety, '/');
        snprintf(r->stamp, sizeof r->stamp, "%s", sl ? sl + 1 : "");
    }
    rc = r->files > 0 || r->failed == 0 ? MS_OK : MS_ERR;
    if (stopped || (r->failed && stop_now())) { /* (a stop within the last save) */
        set_why(r, "the helper is stopping: not every save was put back");
        rc = MS_ERR;
    }
out:
    path_let_go(held);
    let_go();
    free(f);
    free(buf);
    return rc;
}

int ms_delete(const char *tid, int at, const char *stamp, ms_result_t *r) {
    char root[PATH_MAX], bdir[PATH_MAX];
    struct stat st;
    memset(r, 0, sizeof *r);
    if (!mg_title_id_ok(tid) || !ms_stamp_ok(stamp) || !ms_root(at, root, sizeof root) ||
        (size_t)snprintf(bdir, sizeof bdir, "%s/%s/%s", root, tid, stamp) >= sizeof bdir || lstat(bdir, &st) != 0 ||
        !S_ISDIR(st.st_mode)) {
        snprintf(r->why, sizeof r->why, "no such backup");
        return MS_ERR;
    }
    if (!take()) return MS_BUSY;
    remove_backup(bdir);
    let_go();
    if (lstat(bdir, &st) == 0) {
        snprintf(r->why, sizeof r->why, "the backup could not be deleted (%s)", strerror(errno));
        return MS_ERR;
    }
    return MS_OK;
}

static int entry_newer(const ms_entry_t *a, const ms_entry_t *b) {
    if (a->seq != b->seq) return a->seq > b->seq;
    return strcmp(a->stamp, b->stamp) > 0;
}

int ms_list(const char *tid, ms_entry_t *out, int max, int *total) {
    int n = 0, at, i, j;
    if (total) *total = 0;
    if (!mg_title_id_ok(tid) || max <= 0) return 0;
    for (at = 0; at < MS_AT_MAX; at++) {
        char root[PATH_MAX], tdir[PATH_MAX];
        DIR *d;
        struct dirent *e;
        if (!ms_root(at, root, sizeof root)) continue;
        if ((size_t)snprintf(tdir, sizeof tdir, "%s/%s", root, tid) >= sizeof tdir || !(d = opendir(tdir))) continue;
        while ((e = readdir(d)) != NULL) {
            ms_entry_t it;
            char b[PATH_MAX];
            struct stat st;
            if (!ms_stamp_ok(e->d_name) || (size_t)snprintf(b, sizeof b, "%s/%s", tdir, e->d_name) >= sizeof b ||
                lstat(b, &st) != 0 || !S_ISDIR(st.st_mode))
                continue;
            memset(&it, 0, sizeof it);
            it.at = at;
            if (strlen(e->d_name) >= sizeof it.stamp) continue; /* (ms_stamp_ok: never) */
            memcpy(it.stamp, e->d_name, strlen(e->d_name) + 1);
            if (!read_meta(b, it.label, sizeof it.label, &it.seq)) continue; /* cut off: not a backup */
            if (total) ++*total;
            /* keep the newest `max`, newest first */
            for (i = 0; i < n && entry_newer(&out[i], &it); i++) {}
            if (i >= max) continue;
            if (n < max) n++;
            for (j = n - 1; j > i; j--) out[j] = out[j - 1];
            out[i] = it;
        }
        closedir(d);
    }
    return n;
}

/* ---- the games' order, and the pinned ones ---- */

static int by_name(const void *a, const void *b) {
    const ms_title_t *x = a, *y = b;
    int c = y->pinned - x->pinned;
    if (!c) c = strcasecmp(x->name, y->name);
    return c ? c : strcmp(x->tid, y->tid);
}

static int by_tid(const void *a, const void *b) {
    const ms_title_t *x = a, *y = b;
    return x->pinned != y->pinned ? y->pinned - x->pinned : strcmp(x->tid, y->tid);
}

static int by_size(const void *a, const void *b) {
    const ms_title_t *x = a, *y = b;
    if (x->pinned == y->pinned && x->size != y->size) return x->size < y->size ? 1 : -1;
    return by_name(a, b);
}

/* (a backup's name is its time; a game without one has "" there) */
static int by_last(const void *a, const void *b) {
    const ms_title_t *x = a, *y = b;
    int c = x->pinned == y->pinned ? strncmp(y->last.stamp, x->last.stamp, 15) : 0;
    return c ? c : by_name(a, b);
}

void ms_sort(ms_title_t *t, int n, int sort) {
    if (n > 1)
        qsort(t, (size_t)n, sizeof *t,
              sort == MS_SORT_ID ? by_tid : sort == MS_SORT_SIZE ? by_size : sort == MS_SORT_LAST ? by_last : by_name);
}

int ms_pinned(const ms_pins_t *p, const char *tid) {
    int i;
    for (i = 0; i < p->n; i++)
        if (!strcmp(p->tid[i], tid)) return 1;
    return 0;
}

int ms_pin(ms_pins_t *p, const char *tid, int on) {
    int i, n = 0;
    if (!mg_title_id_ok(tid)) return -1;
    if (on) {
        if (ms_pinned(p, tid)) return 0;
        if (p->n >= MS_PINS_MAX) return -1;
        memcpy(p->tid[p->n++], tid, 10); /* nine letters and digits, and the end: checked above */
        return 0;
    }
    for (i = 0; i < p->n; i++) {
        if (!strcmp(p->tid[i], tid)) continue;
        if (n != i) memcpy(p->tid[n], p->tid[i], 10);
        n++;
    }
    p->n = n;
    return 0;
}

void ms_pins_read(const char *text, ms_pins_t *p) {
    p->n = 0;
    while (*text) {
        size_t n = strcspn(text, ".");
        char tid[10];
        if (n == 9) {
            memcpy(tid, text, 9);
            tid[9] = 0;
            (void)ms_pin(p, tid, 1);
        }
        text += n;
        if (*text) text++;
    }
}

void ms_pins_text(const ms_pins_t *p, char out[MS_PINS_TEXT]) {
    int i;
    out[0] = 0;
    for (i = 0; i < p->n; i++) {
        if (i) out[i * 10 - 1] = '.';
        memcpy(out + i * 10, p->tid[i], 10);
    }
}

/* ---- pages ---- */
#ifndef MS_HOST_TEST

#define TITLES_MAX 300
#define SHOWN_MAX 500 /* backups on one game's page (about 0.4 KB each there) */
#define Q_MAX 64
/* What the browser keeps, not the PS4: the order last chosen, and the pinned games. */
#define SORT_COOKIE "minionsort"
#define PINS_COOKIE "minionpins"
#define KEEP_ATTRS "; Path=/; Max-Age=31536000; HttpOnly; SameSite=Strict\r\n"

typedef struct {
    char id[9];
    char name[24];
} user_t;

/* The users with a home folder, named from the PS4's accounts when it says. */
static int read_users(user_t *u, int max) {
    DIR *d = opendir(MS_HOME);
    struct dirent *e;
    char *js = malloc(8192);
    size_t jn = 0;
    int n = 0;
    if (js && acc_users_rpc((uint8_t *)js, 8191, &jn) == 0 && jn < 8192) js[jn] = 0;
    else if (js) js[0] = 0;
    if (d) {
        while ((e = readdir(d)) != NULL && n < max) {
            const char *p;
            if (!ms_user_ok(e->d_name)) continue;
            snprintf(u[n].id, sizeof u[n].id, "%s", e->d_name);
            u[n].name[0] = 0;
            /* ..."user_id":<n>,"name":"<name>"... */
            for (p = js ? js : ""; (p = strstr(p, "\"user_id\":")) != NULL;) {
                long long id = strtoll(p + 10, NULL, 10);
                char hex[12];
                p += 10;
                snprintf(hex, sizeof hex, "%08x", (unsigned)(uint32_t)id);
                if (strcmp(hex, u[n].id) != 0) continue;
                if ((p = strstr(p, "\"name\":\"")) != NULL) {
                    const char *q = p + 8;
                    size_t l = 0;
                    while (q[l] && q[l] != '"' && l + 1 < sizeof u[n].name) l++;
                    memcpy(u[n].name, q, l);
                    u[n].name[l] = 0;
                }
                break;
            }
            n++;
        }
        closedir(d);
    }
    free(js);
    return n;
}

/* Every title with a save folder that holds saves, and its size, over all users. */
static int read_titles(ms_title_t *t, int max, const user_t *u, int nu, files_t *f) {
    int n = 0, i;
    for (i = 0; i < nu; i++) {
        char sd[PATH_MAX];
        DIR *d;
        struct dirent *e;
        snprintf(sd, sizeof sd, MS_HOME "/%s/savedata", u[i].id);
        if (!(d = opendir(sd))) continue;
        while ((e = readdir(d)) != NULL) {
            char dir[PATH_MAX];
            int k;
            if (!mg_title_id_ok(e->d_name) || !ms_save_dir(u[i].id, e->d_name, dir, sizeof dir)) continue;
            list_files(dir, f);
            if (f->n == 0) continue;
            for (k = 0; k < n && strcmp(t[k].tid, e->d_name); k++) {}
            if (k == n) {
                if (n >= max) continue;
                memset(&t[n], 0, sizeof t[n]);
                memcpy(t[n].tid, e->d_name, 10);
                n++;
            }
            t[k].size += f->total;
            t[k].users |= 1u << i;
        }
        closedir(d);
    }
    return n;
}

static const char *name_in(const mg_game_t *g, int ng, const char *tid) {
    int i;
    for (i = 0; i < ng; i++)
        if (!strcmp(g[i].title_id, tid)) return g[i].name;
    return NULL;
}

/* The game's title; for a game that is not installed, its saves' title (as the PS4's Saved Data
 * screen shows it, #164); else the title id. */
static void game_name(const char *tid, char *out, size_t cap) {
    mg_game_t g;
    if (mg_find(tid, &g)) snprintf(out, cap, "%s", g.name);
    else if (!ms_save_title(tid, out, cap)) snprintf(out, cap, "%s", tid);
}

/* `q` (letters compared without case) within `s`; "" is in everything. */
static int has_text(const char *s, const char *q) {
    size_t n = strlen(q);
    if (!n) return 1;
    for (; *s; s++)
        if (!strncasecmp(s, q, n)) return 1;
    return 0;
}

static const char *const SORTS[4] = { "last", "name", "id", "size" }; /* MS_SORT_LAST and on */

static int sort_of(const char *s) {
    int i;
    for (i = 0; i < 4; i++)
        if (!strcmp(s, SORTS[i])) return i;
    return -1;
}

/* The search words from the query (spaces at either end dropped), and the order: the one asked for,
 * else the one this browser had last, else the last backup first. */
static void view_fields(mpg_t *pg, char *q, size_t cap, int *sort) {
    char so[8];
    size_t n, k = 0;
    if (mp_query(pg, "q", q, cap) != 1) q[0] = 0;
    n = strlen(q);
    while (n && q[n - 1] == ' ') q[--n] = 0;
    while (q[k] == ' ') k++;
    memmove(q, q + k, strlen(q + k) + 1);
    *sort = mp_query(pg, "sort", so, sizeof so) == 1 ? sort_of(so) : -1;
    if (*sort >= 0) snprintf(pg->keep, sizeof pg->keep, "Set-Cookie: " SORT_COOKIE "=%s" KEEP_ATTRS, SORTS[*sort]);
    else if (mh_cookie(pg->req->cookie, SORT_COOKIE, so, sizeof so)) *sort = sort_of(so);
    if (*sort < 0) *sort = MS_SORT_LAST;
}

static void read_pins(const mpg_t *pg, ms_pins_t *pins) {
    char t[MS_PINS_TEXT];
    if (!mh_cookie(pg->req->cookie, PINS_COOKIE, t, sizeof t)) t[0] = 0;
    ms_pins_read(t, pins);
}

/* The titles with saves, named, those that match `q`, sorted: how many (into t); *total: before
 * the search. `backups`: their backups are looked at too (the order by last backup needs it). */
static int titles_view(mpg_t *pg, ms_title_t *t, int max, user_t *users, int *nu, files_t *f, mg_game_t *games,
                       const char *q, int sort, int backups, int *total) {
    ms_pins_t pins;
    int nt, ng, i, n = 0;
    read_pins(pg, &pins);
    *nu = read_users(users, MS_USERS_MAX);
    nt = read_titles(t, max, users, *nu, f);
    ng = mg_list(games, max);
    if (ng < 0) ng = 0;
    *total = nt;
    for (i = 0; i < nt; i++) {
        const char *g = name_in(games, ng, t[i].tid);
        t[i].installed = g != NULL;
        if (g) snprintf(t[i].name, sizeof t[i].name, "%s", g);
        else if (!ms_save_title(t[i].tid, t[i].name, sizeof t[i].name)) snprintf(t[i].name, sizeof t[i].name, "%s", t[i].tid);
        if (has_text(t[i].name, q) || has_text(t[i].tid, q)) {
            t[i].pinned = ms_pinned(&pins, t[i].tid);
            if (backups || sort == MS_SORT_LAST) {
                keep_alive(); /* every backup's own file is read, on a USB drive too */
                (void)ms_list(t[i].tid, &t[i].last, 1, &t[i].backups);
            }
            if (n != i) t[n] = t[i];
            n++;
        }
    }
    ms_sort(t, n, sort);
    return n;
}

/* "?q=..&sort=.." after `path`, into b. */
static void view_href(mb_t *b, const char *path, const char *q, int sort) {
    mb_put(b, path);
    mb_put(b, "?q=");
    mb_enc(b, q);
    mb_put(b, "&sort=");
    mb_put(b, SORTS[sort]);
}

/* The search box and the sort, sent to the PS4 (no script needed). */
static void search_card(mb_t *b, mpg_t *pg, const char *q, int sort) {
    const char *words[4];
    int i;
    words[MS_SORT_LAST] = mp_tr(pg, "minion_saves_sort_last", "Last backup first");
    words[MS_SORT_NAME] = mp_tr(pg, "minion_saves_sort_name", "Sort by name");
    words[MS_SORT_ID] = mp_tr(pg, "minion_saves_sort_id", "Sort by title ID");
    words[MS_SORT_SIZE] = mp_tr(pg, "minion_saves_sort_size", "Sort by size");
    mb_printf(b, "<form class=\"card block\" method=\"get\" action=\"/saves\"><input type=\"text\" name=\"q\" maxlength=\"%d\" value=\"", Q_MAX);
    mb_esc(b, q);
    mb_put(b, "\" placeholder=\"");
    mp_t(b, pg, "minion_saves_search_hint", "Name or title ID");
    mb_put(b, "\"><select name=\"sort\">");
    for (i = 0; i < 4; i++) {
        mb_printf(b, "<option value=\"%s\"%s>", SORTS[i], i == sort ? " selected" : "");
        mb_esc(b, words[i]);
        mb_put(b, "</option>");
    }
    mb_put(b, "</select><button type=\"submit\">");
    mp_t(b, pg, "minion_saves_search", "Search");
    mb_put(b, "</button></form>");
}

/* A title's line: title id, size, not installed, pinned, users. */
static void title_line(mb_t *b, mpg_t *pg, const ms_title_t *t, const user_t *users, int nu) {
    char size[32];
    int j, shown = 0;
    mb_put(b, "<div class=\"muted\">");
    mb_esc(b, t->tid);
    if (t->users) {
        mh_size_text(t->size, size);
        mb_put(b, " \xc2\xb7 ");
        mb_esc(b, size);
    }
    if (!t->installed) {
        mb_put(b, " \xc2\xb7 ");
        mp_t(b, pg, "minion_saves_not_installed", "not installed");
    }
    for (j = 0; j < nu; j++) {
        if (!(t->users & (1u << j))) continue;
        mb_put(b, shown++ ? ", " : " \xc2\xb7 ");
        mb_esc(b, users[j].name[0] ? users[j].name : users[j].id);
    }
    mb_put(b, "</div>");
}

/* One title's picture, name and line, as a row's inside; the block of text stays open. */
static void title_head(mb_t *b, mpg_t *pg, const ms_title_t *t, const user_t *users, int nu) {
    mb_put(b, "<img class=\"icon\" alt=\"\" src=\"/icon/game?title_id=");
    mb_enc(b, t->tid);
    mb_put(b, "\"><div class=\"grow\"><div class=\"name\">");
    mb_esc(b, t->name);
    if (t->pinned) {
        mb_put(b, " <span class=\"sv-tag\">");
        mp_t(b, pg, "minion_saves_pinned", "Pinned");
        mb_put(b, "</span>");
    }
    mb_put(b, "</div>");
    title_line(b, pg, t, users, nu);
}

/* `key`'s text with its {n} filled, not escaped (a button's words). */
static void count_words(mpg_t *pg, const char *key, const char *fallback, int n, char *out, size_t cap) {
    const char *tmpl = mp_tr(pg, key, fallback), *at = strstr(tmpl, "{n}");
    if (at) snprintf(out, cap, "%.*s%d%s", (int)(at - tmpl), tmpl, n, at + 3);
    else snprintf(out, cap, "%s", tmpl);
}

#define GAME_PATH "/saves/game?title_id="
#define GAME_PATH_CAP (sizeof GAME_PATH + 9)
/* The page of one game's backups (tid is a title id: nothing to escape). */
static const char *game_path(const char *tid, char out[GAME_PATH_CAP]) {
    snprintf(out, GAME_PATH_CAP, GAME_PATH "%.9s", tid);
    return out;
}

/* What these pages add to the style every page has (minion.css): low rows. Plain rules, for the PS4's
 * old browser. */
static const char SAVES_STYLE[] =
    "<style>"
    "span.btn{-webkit-box-sizing:border-box;box-sizing:border-box;line-height:30px;vertical-align:middle}"
    ".sv-tag{display:inline-block;padding:0 10px;border-radius:8px;background:#24324d;color:#ffd24d;font-size:18px}"
    ".sv-top{position:-webkit-sticky;position:sticky;top:0;z-index:2;display:-webkit-flex;display:flex;"
    "-webkit-align-items:center;align-items:center;background:#0e1420;margin:0 0 6px 0;padding:3px 0}"
    ".sv-top .icon{width:56px;height:56px;margin:0 6px}"
    ".sv-top .name{-webkit-flex:1 1 0;flex:1 1 0;min-width:0;padding:0 6px;overflow:hidden;white-space:nowrap;"
    "text-overflow:ellipsis}"
    ".sv-list .row{background:none;border-width:0 0 2px 0;border-radius:0;margin:0;padding:2px 0}"
    ".sv-do{white-space:nowrap}"
    "@media (max-width:640px){"
    ".sv-list .row{font-size:17px}"
    ".sv-list .grow{padding:0;-webkit-flex:1 1 120px;flex:1 1 120px}"
    ".sv-list .btn{margin-top:2px;margin-bottom:2px;padding:5px 10px;font-size:17px}"
    "}</style>";

static void say_error(mpg_t *pg, const char *why, const char *back) { mp_fail(pg, NAV_SAVES, why, back); }

static void say_space(mpg_t *pg, const ms_result_t *r, const char *back) {
    char need[32], fr[32];
    mb_t t;
    const char *vars[] = { "need", need, "free", fr, NULL };
    mh_size_text(r->need + MS_MARGIN, need);
    mh_size_text(r->free_bytes, fr);
    mb_init(&t);
    mp_tf(&t, pg, "minion_saves_no_space", "Not enough free space on the PS4: this needs {need}, {free} is free.", vars);
    mp_result(pg, NAV_SAVES, "bad", mb_str(&t), back);
    mb_free(&t);
}

static void say_busy(mpg_t *pg, const char *back) {
    mb_t t;
    mb_init(&t);
    mp_t(&t, pg, "minion_saves_busy", "Another backup or put-back is running. Try again when it is done.");
    mp_result(pg, NAV_SAVES, "warn", mb_str(&t), back);
    mb_free(&t);
}

/* "This PS4" or "USB drive {n}", as text (not escaped). */
static void place_words(mpg_t *pg, int at, char *out, size_t cap) {
    const char *tmpl = at == 0 ? mp_tr(pg, "minion_saves_where_ps4", "This PS4")
                               : mp_tr(pg, "minion_saves_where_usb", "USB drive {n}");
    const char *n = strstr(tmpl, "{n}");
    if (at == 0 || !n) snprintf(out, cap, "%s", tmpl);
    else snprintf(out, cap, "%.*s%d%s", (int)(n - tmpl), tmpl, at - 1, n + 3);
}

/* Where new backups go, the places to choose from, and the folder they are kept in. */
static void where_card(mb_t *b, mpg_t *pg) {
    int where = ms_where(), at;
    char root[PATH_MAX];
    mb_put(b, "<div class=\"card\"><p><b>");
    mp_t(b, pg, "minion_saves_where", "New backups go to");
    mb_put(b, "</b></p>");
    for (at = 0; at < MS_AT_MAX; at++) {
        char words[64], n[8];
        if (!ms_root(at, root, sizeof root)) continue;
        place_words(pg, at, words, sizeof words);
        snprintf(n, sizeof n, "%d", at);
        if (at == where) {
            mb_put(b, "<span class=\"btn\">");
            mb_esc(b, words);
            mb_put(b, "</span>");
        } else {
            const char *f[] = { "at", n, NULL };
            mp_post_button(b, pg, "/saves/where", f, words, "alt");
        }
    }
    ms_root(where, root, sizeof root);
    {
        const char *vars[] = { "path", root, NULL };
        mb_put(b, "<p class=\"muted\">");
        mp_tf(b, pg, "minion_saves_kept_in", "Kept in {path}", vars);
        mb_put(b, "</p></div>");
    }
}

/* "Last backup: {when}" and the drive it is on. */
static void last_line(mb_t *b, mpg_t *pg, const ms_entry_t *e) {
    char when[40], words[64];
    const char *vars[] = { "when", when, NULL };
    ms_stamp_words(e->stamp, when, sizeof when);
    place_words(pg, e->at, words, sizeof words);
    mp_tf(b, pg, "minion_saves_last", "Last backup: {when}", vars);
    mb_put(b, " \xc2\xb7 ");
    mb_esc(b, words);
}

static void saves(mpg_t *pg) {
    user_t users[MS_USERS_MAX];
    ms_title_t *t = calloc(TITLES_MAX, sizeof *t);
    mg_game_t *games = calloc(TITLES_MAX, sizeof *games);
    files_t *f = malloc(sizeof *f);
    char q[Q_MAX * 4 + 1];
    int nu, nt, total, sort, i;
    mb_t b;
    if (!t || !games || !f) {
        free(t);
        free(games);
        free(f);
        mp_fail(pg, NAV_SAVES, "out of memory", "/");
        return;
    }
    minion_extend_deadline(30000);
    view_fields(pg, q, sizeof q, &sort);
    nt = titles_view(pg, t, TITLES_MAX, users, &nu, f, games, q, sort, 1, &total);
    mb_init(&b);
    mb_put(&b, SAVES_STYLE);
    mb_put(&b, "<p class=\"muted\">");
    mp_t(&b, pg, "minion_saves_intro_ps4",
         "Back up a game's saves to this PS4's own storage, and put a backup back. A backup goes back to the same PS4 "
         "and user.");
    mb_put(&b, "</p>");
    where_card(&b, pg);
    if (total == 0) {
        mb_put(&b, "<p class=\"muted\">");
        mp_t(&b, pg, "minion_saves_none", "No saves found on the PS4.");
        mb_put(&b, "</p>");
    } else {
        search_card(&b, pg, q, sort);
        if (nt == 0) {
            const char *vars[] = { "q", q, NULL };
            mb_put(&b, "<p class=\"muted\">");
            mp_tf(&b, pg, "minion_saves_no_match", "No saves match \xe2\x80\x9c{q}\xe2\x80\x9d.", vars);
            mb_put(&b, "</p>");
        }
        if (nt > 1) {
            /* Several at once (#164): everything shown, or the ones ticked on the next page. */
            char label[128];
            const char *fields[] = { "all", "1", "q", q, NULL };
            mb_t href;
            count_words(pg, "minion_saves_backup_all", "Back up all shown ({n})", nt, label, sizeof label);
            mb_put(&b, "<div class=\"card\">");
            mp_post_button(&b, pg, "/saves/backup-many", fields, label, "");
            mb_init(&href);
            view_href(&href, "/saves/pick", q, sort);
            mp_link_button(&b, mb_str(&href), mp_tr(pg, "minion_saves_pick", "Choose saves to back up"), "alt");
            mb_free(&href);
            mb_put(&b, "</div>");
        }
    }
    for (i = 0; i < nt; i++) {
        /* A low card: the backups themselves, and one with a name, are on the game's own page. */
        const char *fields[] = { "title_id", t[i].tid, NULL };
        char label[128], path[GAME_PATH_CAP];
        mb_put(&b, "<div class=\"row\">");
        title_head(&b, pg, &t[i], users, nu);
        mb_put(&b, "<div class=\"muted\">");
        if (t[i].backups) last_line(&b, pg, &t[i].last);
        else mp_t(&b, pg, "minion_saves_no_backups", "No backup yet.");
        mb_put(&b, "</div></div>");
        mp_post_button(&b, pg, "/saves/backup", fields, mp_tr(pg, "minion_saves_backup", "Back up now"), "");
        count_words(pg, "minion_saves_open", "Backups ({n})", t[i].backups, label, sizeof label);
        mp_link_button(&b, game_path(t[i].tid, path), label, "alt");
        mb_put(&b, "</div>");
    }
    free(t);
    free(games);
    free(f);
    mp_page(pg, NAV_SAVES, mp_tr(pg, "minion_nav_saves", "Saves"), &b, NULL);
    mb_free(&b);
}

/* One backup on its game's page: when, its name, the drive it is on, put back and delete. */
static void backup_row(mb_t *b, mpg_t *pg, const char *tid, const ms_entry_t *e) {
    char when[40], words[64];
    mb_t href;
    int i;
    ms_stamp_words(e->stamp, when, sizeof when);
    place_words(pg, e->at, words, sizeof words);
    mb_put(b, "<div class=\"row\"><div class=\"grow\">");
    if (e->label[0]) {
        mb_put(b, "<b>");
        mb_esc(b, e->label);
        mb_put(b, "</b> \xc2\xb7 ");
    }
    mb_put(b, "<span dir=\"ltr\">"); /* the date before the time in a right-to-left page too */
    mb_esc(b, when);
    mb_put(b, "</span> <span class=\"muted\">\xc2\xb7 ");
    mb_esc(b, words);
    if (strlen(e->stamp) > 15) {
        mb_put(b, " ");
        mp_t(b, pg, "minion_saves_before_restore", "(kept before a backup was put back)");
    }
    mb_put(b, "</span></div><div class=\"sv-do\">");
    for (i = 0; i < 2; i++) {
        mb_init(&href);
        mb_printf(&href, "/saves/%s?title_id=", i ? "delete" : "restore");
        mb_enc(&href, tid);
        mb_printf(&href, "&at=%d&backup=", e->at);
        mb_enc(&href, e->stamp);
        if (i) mp_link_button(b, mb_str(&href), mp_tr(pg, "minion_saves_delete", "Delete"), "bad");
        else mp_link_button(b, mb_str(&href), mp_tr(pg, "minion_saves_restore", "Put back"), "alt");
        mb_free(&href);
    }
    mb_put(b, "</div></div>");
}

/* One game: every backup it has. The way back and the game's name stay at the top. */
static void saves_game(mpg_t *pg) {
    user_t users[MS_USERS_MAX];
    ms_title_t t;
    ms_pins_t pins;
    ms_entry_t *list = calloc(SHOWN_MAX, sizeof *list);
    files_t *f = malloc(sizeof *f);
    mg_game_t g;
    int nu, n, i, on_place[MS_AT_MAX] = { 0 };
    mb_t b;
    memset(&t, 0, sizeof t);
    if (!list || !f) {
        free(list);
        free(f);
        say_error(pg, "out of memory", "/saves");
        return;
    }
    if (mp_query(pg, "title_id", t.tid, sizeof t.tid) != 1 || !mg_title_id_ok(t.tid)) {
        free(list);
        free(f);
        say_error(pg, "not a title ID", "/saves");
        return;
    }
    minion_extend_deadline(30000);
    nu = read_users(users, MS_USERS_MAX);
    for (i = 0; i < nu; i++) {
        char dir[PATH_MAX];
        if (!ms_save_dir(users[i].id, t.tid, dir, sizeof dir)) continue;
        list_files(dir, f);
        if (f->n == 0) continue;
        t.size += f->total;
        t.users |= 1u << i;
    }
    free(f);
    t.installed = mg_find(t.tid, &g);
    if (t.installed) snprintf(t.name, sizeof t.name, "%s", g.name);
    else if (!ms_save_title(t.tid, t.name, sizeof t.name)) snprintf(t.name, sizeof t.name, "%s", t.tid);
    read_pins(pg, &pins);
    t.pinned = ms_pinned(&pins, t.tid);
    n = ms_list(t.tid, list, SHOWN_MAX, &t.backups);
    mb_init(&b);
    mb_put(&b, SAVES_STYLE);
    mb_put(&b, "<div class=\"sv-top\">");
    mp_link_button(&b, "/saves", mp_tr(pg, "minion_back", "Back"), "alt");
    mb_put(&b, "<img class=\"icon\" alt=\"\" src=\"/icon/game?title_id=");
    mb_enc(&b, t.tid);
    mb_put(&b, "\"><div class=\"name\" dir=\"auto\">");
    mb_esc(&b, t.name);
    mb_put(&b, "</div></div>");
    title_line(&b, pg, &t, users, nu);
    if (t.users) {
        /* Back up, with a name if wanted */
        mb_put(&b, "<form method=\"post\" action=\"/saves/backup\">");
        mp_token_field(&b, pg);
        mb_put(&b, "<input type=\"hidden\" name=\"from\" value=\"game\"><input type=\"hidden\" name=\"title_id\" value=\"");
        mb_esc(&b, t.tid);
        mb_printf(&b, "\"><input type=\"text\" name=\"label\" maxlength=\"%d\" placeholder=\"", MS_LABEL_MAX);
        mp_t(&b, pg, "minion_saves_label", "Name (optional)");
        mb_put(&b, "\"> <button type=\"submit\">");
        mp_t(&b, pg, "minion_saves_backup", "Back up now");
        mb_put(&b, "</button></form>");
    }
    {
        const char *fields[] = { "title_id", t.tid, "on", t.pinned ? "0" : "1", NULL };
        mp_post_button(&b, pg, "/saves/pin", fields,
                       t.pinned ? mp_tr(pg, "minion_saves_unpin", "Unpin") : mp_tr(pg, "minion_saves_pin", "Pin to the top"),
                       "alt");
    }
    mb_put(&b, "<h2>");
    {
        char words[128];
        count_words(pg, "minion_saves_open", "Backups ({n})", t.backups, words, sizeof words);
        mb_esc(&b, words);
    }
    mb_put(&b, "</h2><p class=\"muted\">");
    if (t.backups == 0) {
        mp_t(&b, pg, "minion_saves_no_backups", "No backup yet.");
    } else if (n < t.backups) {
        char count[16];
        const char *vars[] = { "count", count, NULL };
        snprintf(count, sizeof count, "%d", n);
        mp_tf(&b, pg, "minion_install_truncated", "Only the first {count} are shown.", vars);
    } else {
        /* which drives they are on, and how many on each */
        int k = 0;
        for (i = 0; i < n; i++)
            if (list[i].at >= 0 && list[i].at < MS_AT_MAX) on_place[list[i].at]++;
        for (i = 0; i < MS_AT_MAX; i++) {
            char words[64];
            if (!on_place[i]) continue;
            place_words(pg, i, words, sizeof words);
            if (k++) mb_put(&b, " \xc2\xb7 ");
            mb_esc(&b, words);
            mb_printf(&b, ": %d", on_place[i]);
        }
    }
    mb_put(&b, "</p><div class=\"sv-list\">");
    for (i = 0; i < n; i++) backup_row(&b, pg, t.tid, &list[i]);
    mb_put(&b, "</div>");
    free(list);
    mp_page(pg, NAV_SAVES, mp_tr(pg, "minion_nav_saves", "Saves"), &b, NULL);
    mb_free(&b);
}

/* Pins a game on top of the list, or takes it off again; the browser keeps it. */
static void saves_pin(mpg_t *pg) {
    char tid[16], on[4], text[MS_PINS_TEXT], path[GAME_PATH_CAP], users[1][9];
    ms_pins_t pins, had;
    int i;
    if (!mp_check(pg)) return;
    if (mp_form(pg, "title_id", tid, sizeof tid) != 1 || !mg_title_id_ok(tid)) {
        say_error(pg, "not a title ID", "/saves");
        return;
    }
    i = mp_form(pg, "on", on, sizeof on) == 1 && !strcmp(on, "1");
    read_pins(pg, &pins);
    if (i && pins.n == MS_PINS_MAX) {
        /* one whose saves are gone from the PS4 is not in the list any more: no place taken by it */
        int k;
        had = pins;
        for (k = 0; k < had.n; k++)
            if (!users_with(had.tid[k], users, 1, NULL, 0)) (void)ms_pin(&pins, had.tid[k], 0);
    }
    if (ms_pin(&pins, tid, i) != 0) {
        char n[8];
        const char *vars[] = { "n", n, NULL };
        mb_t t;
        snprintf(n, sizeof n, "%d", MS_PINS_MAX);
        mb_init(&t);
        mp_tf(&t, pg, "minion_saves_pin_full", "{n} games are pinned already. Unpin one first.", vars);
        mp_result(pg, NAV_SAVES, "warn", mb_str(&t), game_path(tid, path));
        mb_free(&t);
        return;
    }
    ms_pins_text(&pins, text);
    snprintf(pg->keep, sizeof pg->keep, "Set-Cookie: " PINS_COOKIE "=%s" KEEP_ATTRS, text);
    mp_redirect(pg, game_path(tid, path));
}

/* Tick the saves to back up (#164), from the same search and sort as the Saves page. */
static void saves_pick(mpg_t *pg) {
    user_t users[MS_USERS_MAX];
    ms_title_t *t = calloc(TITLES_MAX, sizeof *t);
    mg_game_t *games = calloc(TITLES_MAX, sizeof *games);
    files_t *f = malloc(sizeof *f);
    char q[Q_MAX * 4 + 1];
    int nu, nt, total, sort, i;
    mb_t b, href;
    if (!t || !games || !f) {
        free(t);
        free(games);
        free(f);
        mp_fail(pg, NAV_SAVES, "out of memory", "/saves");
        return;
    }
    minion_extend_deadline(30000);
    view_fields(pg, q, sizeof q, &sort);
    nt = titles_view(pg, t, TITLES_MAX, users, &nu, f, games, q, sort, 0, &total);
    mb_init(&b);
    mb_put(&b, SAVES_STYLE);
    mb_put(&b, "<form method=\"post\" action=\"/saves/backup-many\">");
    mp_token_field(&b, pg);
    for (i = 0; i < nt; i++) {
        mb_put(&b, "<label class=\"card row pick\"><input type=\"checkbox\" name=\"title_id\" value=\"");
        mb_esc(&b, t[i].tid);
        mb_put(&b, "\">");
        title_head(&b, pg, &t[i], users, nu);
        mb_put(&b, "</div></label>");
    }
    if (nt == 0) {
        mb_put(&b, "<p class=\"muted\">");
        mp_t(&b, pg, "minion_saves_none", "No saves found on the PS4.");
        mb_put(&b, "</p>");
    } else {
        mb_put(&b, "<button type=\"submit\">");
        mp_t(&b, pg, "minion_saves_backup_picked", "Back up the chosen saves");
        mb_put(&b, "</button>");
    }
    mb_put(&b, "</form>");
    mb_init(&href);
    view_href(&href, "/saves", q, sort);
    mp_link_button(&b, mb_str(&href), mp_tr(pg, "minion_back", "Back"), "alt");
    mb_free(&href);
    free(t);
    free(games);
    free(f);
    mp_page(pg, NAV_SAVES, mp_tr(pg, "minion_saves_pick", "Choose saves to back up"), &b, NULL);
    mb_free(&b);
}

/* Backs up several titles one after another: those ticked (title_id, once per box), or with
 * all=1 every one the search q shows. Each is a backup of its own, as "Back up now" makes; a full
 * drive or another backup running stops the rest. */
static void saves_backup_many(mpg_t *pg) {
    ms_title_t *t = calloc(TITLES_MAX, sizeof *t);
    char (*ids)[10] = calloc(TITLES_MAX, sizeof *ids);
    char all[4], tid[16], q[Q_MAX * 4 + 1], n[16], size[32], name[128];
    int nids = 0, k, done = 0, stop = 0;
    uint64_t bytes = 0;
    ms_result_t r;
    mb_t b, t2;
    if (!t || !ids) {
        free(t);
        free(ids);
        mp_fail(pg, NAV_SAVES, "out of memory", "/saves");
        return;
    }
    if (!mp_check(pg)) {
        free(t);
        free(ids);
        return;
    }
    minion_extend_deadline(30000);
    if (mp_form(pg, "all", all, sizeof all) == 1 && !strcmp(all, "1")) {
        user_t users[MS_USERS_MAX];
        mg_game_t *games = calloc(TITLES_MAX, sizeof *games);
        files_t *f = malloc(sizeof *f);
        int nu, total;
        if (mp_form(pg, "q", q, sizeof q) != 1) q[0] = 0;
        if (games && f) {
            nids = titles_view(pg, t, TITLES_MAX, users, &nu, f, games, q, MS_SORT_NAME, 0, &total);
            for (k = 0; k < nids; k++) memcpy(ids[k], t[k].tid, 10);
        }
        free(games);
        free(f);
    } else {
        for (k = 0; nids < TITLES_MAX && k < TITLES_MAX * 2; k++) {
            int rc = mp_form_nth(pg, "title_id", k, tid, sizeof tid), j;
            if (rc == 0) break;
            if (rc < 0 || !mg_title_id_ok(tid)) continue;
            for (j = 0; j < nids && strcmp(ids[j], tid); j++) {}
            if (j == nids) memcpy(ids[nids++], tid, 10);
        }
    }
    free(t);
    if (nids == 0) {
        free(ids);
        mb_init(&t2);
        mp_t(&t2, pg, "minion_saves_pick_none", "Choose at least one save.");
        mp_result(pg, NAV_SAVES, "warn", mb_str(&t2), "/saves/pick");
        mb_free(&t2);
        return;
    }
    mb_init(&b);
    mb_init(&t2);
    for (k = 0; k < nids && !stop; k++) {
        int rc;
        minion_extend_deadline(30000);
        rc = ms_backup(ids[k], "", &r);
        if (rc == MS_OK) {
            done++;
            bytes += r.bytes;
            continue;
        }
        game_name(ids[k], name, sizeof name);
        t2.len = 0;
        if (t2.p) t2.p[0] = 0;
        mb_esc(&t2, name);
        mb_put(&t2, ": ");
        if (rc == MS_NO_SPACE) {
            char need[32], fr[32];
            const char *vars[] = { "need", need, "free", fr, NULL };
            mh_size_text(r.need + MS_MARGIN, need);
            mh_size_text(r.free_bytes, fr);
            mp_tf(&t2, pg, "minion_saves_no_space", "Not enough free space on the PS4: this needs {need}, {free} is free.", vars);
            stop = 1;
        } else if (rc == MS_BUSY) {
            mp_t(&t2, pg, "minion_saves_busy", "Another backup or put-back is running. Try again when it is done.");
            stop = 1;
        } else if (rc == MS_NOTHING) {
            mp_t(&t2, pg, "minion_saves_none", "No saves found on the PS4.");
        } else {
            mb_esc(&t2, r.why[0] ? r.why : "the backup failed");
        }
        mp_note(&b, stop ? "bad" : "warn", mb_str(&t2));
    }
    if (stop && k < nids) {
        const char *vars[] = { "n", n, NULL };
        snprintf(n, sizeof n, "%d", nids - k);
        t2.len = 0;
        if (t2.p) t2.p[0] = 0;
        mp_tf(&t2, pg, "minion_saves_many_left", "Not backed up after that: {n}.", vars);
        mp_note(&b, "warn", mb_str(&t2));
    }
    {
        /* the count first */
        mb_t top;
        const char *vars[] = { "n", n, "size", size, NULL };
        snprintf(n, sizeof n, "%d", done);
        mh_size_text(bytes, size);
        mb_init(&top);
        t2.len = 0;
        if (t2.p) t2.p[0] = 0;
        if (done == 1) mp_tf(&t2, pg, "minion_saves_many_done_one", "Backed up 1 game ({size}).", vars);
        else mp_tf(&t2, pg, "minion_saves_many_done", "Backed up {n} games ({size}).", vars);
        mp_note(&top, done ? "ok" : "bad", mb_str(&t2));
        mb_put(&top, mb_str(&b));
        mp_link_button(&top, "/saves", mp_tr(pg, "minion_back", "Back"), "");
        mp_page(pg, NAV_SAVES, mp_tr(pg, "minion_nav_saves", "Saves"), &top, NULL);
        mb_free(&top);
    }
    mb_free(&t2);
    mb_free(&b);
    free(ids);
}

static void saves_where(mpg_t *pg) {
    char at[8];
    if (!mp_check(pg)) return;
    if (mp_form(pg, "at", at, sizeof at) != 1 || ms_set_where(atoi(at)) != 0) {
        mb_t t;
        mb_init(&t);
        mp_t(&t, pg, "minion_saves_usb_gone", "That USB drive isn't connected any more.");
        mp_result(pg, NAV_SAVES, "warn", mb_str(&t), "/saves");
        mb_free(&t);
        return;
    }
    mp_redirect(pg, "/saves");
}

static void saves_backup(mpg_t *pg) {
    char tid[16], label[MS_LABEL_MAX * 2 + 8], path[GAME_PATH_CAP], from[8];
    const char *back = "/saves";
    ms_result_t r;
    int rc;
    if (!mp_check(pg)) return;
    if (mp_form(pg, "title_id", tid, sizeof tid) != 1 || !mg_title_id_ok(tid)) {
        say_error(pg, "not a title ID", "/saves");
        return;
    }
    if (mp_form(pg, "from", from, sizeof from) == 1 && !strcmp(from, "game")) back = game_path(tid, path);
    if (mp_form(pg, "label", label, sizeof label) != 1) label[0] = 0;
    /* spaces at either end are no part of a name */
    {
        size_t n = strlen(label), k = 0;
        while (n && label[n - 1] == ' ') label[--n] = 0;
        while (label[k] == ' ') k++;
        memmove(label, label + k, strlen(label + k) + 1);
    }
    if (!ms_label_ok(label)) {
        mb_t t;
        mb_init(&t);
        mp_t(&t, pg, "minion_saves_label_bad", "That name can't be used: use at most 60 letters, without \" or \\.");
        mp_result(pg, NAV_SAVES, "warn", mb_str(&t), back);
        mb_free(&t);
        return;
    }
    minion_extend_deadline(30000);
    rc = ms_backup(tid, label, &r);
    if (rc == MS_OK) {
        char files[16], size[32];
        mb_t t;
        const char *vars[] = { "files", files, "size", size, NULL };
        snprintf(files, sizeof files, "%d", r.files);
        mh_size_text(r.bytes, size);
        mb_init(&t);
        mp_tf(&t, pg, "minion_saves_backed_up", "Backed up {files} files ({size}).", vars);
        mp_result(pg, NAV_SAVES, "ok", mb_str(&t), back);
        mb_free(&t);
    } else if (rc == MS_NOTHING) {
        mb_t t;
        mb_init(&t);
        mp_t(&t, pg, "minion_saves_none", "No saves found on the PS4.");
        mp_result(pg, NAV_SAVES, "warn", mb_str(&t), back);
        mb_free(&t);
    } else if (rc == MS_NO_SPACE) {
        say_space(pg, &r, back);
    } else if (rc == MS_BUSY) {
        say_busy(pg, back);
    } else {
        say_error(pg, r.why[0] ? r.why : "the backup failed", back);
    }
}

static int restore_fields(mpg_t *pg, int form, char *tid, char *st, int *at) {
    char p[PATH_MAX], root[PATH_MAX], a[8];
    struct stat s;
    int (*get)(const mpg_t *, const char *, char *, size_t) = form ? mp_form : mp_query;
    if (get(pg, "title_id", tid, 16) != 1 || get(pg, "backup", st, 32) != 1 || !mg_title_id_ok(tid) || !ms_stamp_ok(st))
        return 0;
    /* (a link from before places: on the PS4) */
    *at = get(pg, "at", a, sizeof a) == 1 ? atoi(a) : 0;
    if (!ms_root(*at, root, sizeof root)) return 0;
    snprintf(p, sizeof p, "%s/%s/%s", root, tid, st);
    return lstat(p, &s) == 0 && S_ISDIR(s.st_mode);
}

static void restore_ask(mpg_t *pg) {
    char tid[16], st[32], name[128], when[40], at[8], path[GAME_PATH_CAP];
    const char *back;
    int where;
    mb_t b, t;
    if (!restore_fields(pg, 0, tid, st, &where)) {
        say_error(pg, "no such backup", "/saves");
        return;
    }
    back = game_path(tid, path);
    game_name(tid, name, sizeof name);
    ms_stamp_words(st, when, sizeof when);
    mb_init(&b);
    mb_init(&t);
    {
        const char *vars[] = { "name", name, "when", when, NULL };
        mp_tf(&t, pg, "minion_restore_confirm_ps4",
              "Put the saves of {name} from the backup of {when} back? The game's saves on the PS4 now are replaced. A "
              "copy of them is kept on the PS4 first, with the backups.",
              vars);
    }
    mp_note(&b, "warn", mb_str(&t));
    {
        const char *f[] = { "title_id", tid, "at", at, "backup", st, NULL };
        snprintf(at, sizeof at, "%d", where);
        mp_post_button(&b, pg, "/saves/restore", f, mp_tr(pg, "minion_yes", "Yes, do it"), "bad");
    }
    mp_link_button(&b, back, mp_tr(pg, "minion_no", "No, go back"), "alt");
    mp_page(pg, NAV_SAVES, name, &b, NULL);
    mb_free(&t);
    mb_free(&b);
}

static void restore(mpg_t *pg) {
    char tid[16], st[32], path[GAME_PATH_CAP];
    const char *back;
    ms_result_t r;
    int rc, at;
    mb_t t;
    if (!mp_check(pg)) return;
    if (!restore_fields(pg, 1, tid, st, &at)) {
        say_error(pg, "no such backup", "/saves");
        return;
    }
    back = game_path(tid, path);
    minion_extend_deadline(30000);
    rc = ms_restore(tid, at, st, &r);
    mb_init(&t);
    if (rc == MS_RUNNING) {
        mp_t(&t, pg, "minion_restore_close_game", "Close the game first: saves can't be put back while it runs.");
        mp_result(pg, NAV_SAVES, "warn", mb_str(&t), back);
    } else if (rc == MS_NOTHING) {
        mp_t(&t, pg, "minion_restore_nothing",
             "This backup has no saves for a user who has this game's saves on the PS4. Play the game and save once "
             "first.");
        mp_result(pg, NAV_SAVES, "warn", mb_str(&t), back);
    } else if (rc == MS_NO_SPACE) {
        say_space(pg, &r, back);
    } else if (rc == MS_BUSY) {
        say_busy(pg, back);
    } else if (rc == MS_OK) {
        mb_t b;
        char files[16], n[16];
        mb_init(&b);
        snprintf(files, sizeof files, "%d", r.files);
        {
            const char *vars[] = { "files", files, NULL };
            mp_tf(&t, pg, "minion_restore_done", "The saves are back: {files} files put back.", vars);
            mp_note(&b, "ok", mb_str(&t));
        }
        if (r.failed) {
            const char *vars[] = { "n", n, "error", r.why, NULL };
            snprintf(n, sizeof n, "%d", r.failed);
            t.len = 0;
            if (t.p) t.p[0] = 0;
            mp_tf(&t, pg, "minion_restore_some_failed", "{n} files couldn't be put back: {error}", vars);
            mp_note(&b, "bad", mb_str(&t));
        }
        if (r.skipped) {
            const char *vars[] = { "n", n, NULL };
            snprintf(n, sizeof n, "%d", r.skipped);
            t.len = 0;
            if (t.p) t.p[0] = 0;
            mp_tf(&t, pg, "minion_restore_skipped",
                  "{n} users in this backup were left out: they have no saves for this game on this PS4.", vars);
            mp_note(&b, "warn", mb_str(&t));
        }
        mp_link_button(&b, back, mp_tr(pg, "minion_back", "Back"), "");
        mp_page(pg, NAV_SAVES, mp_tr(pg, "minion_nav_saves", "Saves"), &b, NULL);
        mb_free(&b);
    } else {
        say_error(pg, r.why[0] ? r.why : "the saves could not be put back", back);
    }
    mb_free(&t);
}

static void delete_ask(mpg_t *pg) {
    char tid[16], st[32], name[128], when[40], at[8], path[GAME_PATH_CAP];
    const char *back;
    int where;
    mb_t b, t;
    if (!restore_fields(pg, 0, tid, st, &where)) {
        say_error(pg, "no such backup", "/saves");
        return;
    }
    back = game_path(tid, path);
    game_name(tid, name, sizeof name);
    ms_stamp_words(st, when, sizeof when);
    mb_init(&b);
    mb_init(&t);
    {
        const char *vars[] = { "name", name, "when", when, NULL };
        mp_tf(&t, pg, "minion_saves_delete_confirm", "Delete the backup of {name} from {when}? It is gone for good.", vars);
    }
    mp_note(&b, "warn", mb_str(&t));
    {
        const char *f[] = { "title_id", tid, "at", at, "backup", st, NULL };
        snprintf(at, sizeof at, "%d", where);
        mp_post_button(&b, pg, "/saves/delete", f, mp_tr(pg, "minion_saves_delete", "Delete"), "bad");
    }
    mp_link_button(&b, back, mp_tr(pg, "minion_no", "No, go back"), "alt");
    mp_page(pg, NAV_SAVES, name, &b, NULL);
    mb_free(&t);
    mb_free(&b);
}

static void delete_backup(mpg_t *pg) {
    char tid[16], st[32], path[GAME_PATH_CAP];
    const char *back;
    ms_result_t r;
    int rc, at;
    if (!mp_check(pg)) return;
    if (!restore_fields(pg, 1, tid, st, &at)) {
        say_error(pg, "no such backup", "/saves");
        return;
    }
    back = game_path(tid, path);
    rc = ms_delete(tid, at, st, &r);
    if (rc == MS_BUSY) {
        say_busy(pg, back);
    } else if (rc != MS_OK) {
        say_error(pg, r.why[0] ? r.why : "the backup could not be deleted", back);
    } else {
        mb_t t;
        mb_init(&t);
        mp_t(&t, pg, "minion_saves_deleted", "The backup is deleted.");
        mp_result(pg, NAV_SAVES, "ok", mb_str(&t), back);
        mb_free(&t);
    }
}

const mroute_t minion_routes_saves[] = {
    { MR_GET, "/saves", saves },
    { MR_GET, "/saves/game", saves_game },
    { MR_POST, "/saves/pin", saves_pin },
    { MR_POST, "/saves/backup", saves_backup },
    { MR_GET, "/saves/pick", saves_pick },
    { MR_POST, "/saves/backup-many", saves_backup_many },
    { MR_GET, "/saves/restore", restore_ask },
    { MR_POST, "/saves/restore", restore },
    { MR_POST, "/saves/where", saves_where },
    { MR_GET, "/saves/delete", delete_ask },
    { MR_POST, "/saves/delete", delete_backup },
    { 0, "", NULL },
};

#endif
