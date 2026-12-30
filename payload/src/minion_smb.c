/* Minion on the PS4: network shares (SMB), read-only, with libsmb2 linked into the helper. See
 * minion_smb.h. After PS5Upload's share code (smb_shares.c, smbd_path.c, smbd_smbfs.c,
 * smbd_serve.c), cut to what Minion needs: no separate program, one sign-in per call.
 *
 * libsmb2 keeps one process-wide list of live contexts (init.c active_contexts), changed only by
 * smb2_init_context and smb2_destroy_context: those two are serialized here. A context is used by
 * one thread only, so calls on different threads run side by side. */
#include "minion_smb.h"

#include "log_files.h"

#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <strings.h>
#include <sys/stat.h>
#include <sys/types.h>
#include <time.h>
#include <unistd.h>

#include "config.h"
#include "minion_conf.h"
#include "monocypher.h"

#ifndef MINION_SMB_HOST_TEST
#include <arpa/inet.h>
#include <netdb.h>
#include <netinet/in.h>
#include <netinet/tcp.h>
#include <poll.h>
#include <sys/select.h>
#include <sys/socket.h>
#include <sys/sysctl.h>
#include <sys/uio.h>

#include <smb2/smb2.h>
#include <smb2/libsmb2.h>
#include <smb2/libsmb2-raw.h>
#include <smb2/libsmb2-share-enum.h>
#include <smb2/smb2-errors.h>
/* From the library's private header (the vendored copy is pinned: third_party/libsmb2/README.md). */
void smb2_set_nterror(struct smb2_context *smb2, int nterror, const char *error_string, ...);
#endif

#define LOG(...)                                                                                                       \
    do {                                                                                                               \
        fprintf(stderr, "[smb] " __VA_ARGS__);                                                                         \
        fputc('\n', stderr);                                                                                           \
    } while (0)

#define NAME_MAX_BYTES 256 /* one name in a path, with its NUL */
#define REL_MAX 512        /* a path inside a share, with its NUL (msmb_share_t.start) */
#define LINE_MAX_BYTES 4096
#define FILE_MAX_BYTES (MSMB_MAX_SHARES * LINE_MAX_BYTES + 256)

/* A saved share with its password (only inside this file). */
typedef struct {
    msmb_share_t s;
    char pw[MSMB_PASSWORD_MAX + 1];
} rec_t;

static void wipe(void *p, size_t n) { crypto_wipe(p, n); }

static void set_err(char *err, size_t ecap, const char *tok) {
    if (err && ecap) snprintf(err, ecap, "%s", tok);
}

static uint64_t mono_ms(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (uint64_t)ts.tv_sec * 1000u + (uint64_t)ts.tv_nsec / 1000000u;
}

#ifndef MINION_SMB_HOST_TEST
static int64_t real_ms(void) {
    struct timespec ts;
    clock_gettime(CLOCK_REALTIME, &ts);
    return (int64_t)ts.tv_sec * 1000 + (int64_t)ts.tv_nsec / 1000000;
}

static void nap_ms(unsigned ms) { usleep((useconds_t)ms * 1000u); }
#endif

/* ---- randomness ---- */

#ifndef MINION_SMB_HOST_TEST
#ifndef KERN_ARND
#define KERN_ARND 37
#endif
/* kern.arandom, the kernel's CSPRNG (src/platform_ps4.c does the same): 0, or -1. */
static int rnd(void *buf, size_t n) {
    uint8_t *p = buf;
    while (n > 0) {
        int mib[2] = { CTL_KERN, KERN_ARND };
        size_t want = n > 256 ? 256 : n, got = want;
        if (sysctl(mib, 2, p, &got, NULL, 0) != 0 || got == 0) return -1;
        p += got;
        n -= got;
    }
    return 0;
}
#else
static int rnd(void *buf, size_t n) {
    int fd = open("/dev/urandom", O_RDONLY);
    size_t got = 0;
    if (fd < 0) return -1;
    while (got < n) {
        ssize_t k = read(fd, (uint8_t *)buf + got, n - got);
        if (k < 0 && errno == EINTR) continue;
        if (k <= 0) break;
        got += (size_t)k;
    }
    close(fd);
    return got == n ? 0 : -1;
}
#endif

/* ---- names and paths (PS5Upload's smbd_path.c rules) ---- */

/* The length of the valid UTF-8 sequence at s (1-4; overlongs, surrogates and > U+10FFFF refused),
 * or 0. */
static size_t u8len(const unsigned char *s) {
    unsigned long cp;
    size_t n, i;
    if (s[0] < 0x80) return 1;
    if ((s[0] & 0xe0) == 0xc0) {
        n = 2;
        cp = s[0] & 0x1f;
    } else if ((s[0] & 0xf0) == 0xe0) {
        n = 3;
        cp = s[0] & 0x0f;
    } else if ((s[0] & 0xf8) == 0xf0) {
        n = 4;
        cp = s[0] & 0x07;
    } else {
        return 0;
    }
    for (i = 1; i < n; i++) {
        if ((s[i] & 0xc0) != 0x80) return 0; /* also stops at the NUL */
        cp = (cp << 6) | (s[i] & 0x3f);
    }
    if ((n == 2 && cp < 0x80) || (n == 3 && cp < 0x800) || (n == 4 && cp < 0x10000) || cp > 0x10ffff ||
        (cp >= 0xd800 && cp <= 0xdfff))
        return 0;
    return n;
}

static int utf8_ok(const char *s) {
    const unsigned char *p = (const unsigned char *)s;
    while (*p) {
        size_t n = u8len(p);
        if (!n) return 0;
        p += n;
    }
    return 1;
}

/* A name that exists on a server: no separator, no control byte, not "." or "..", UTF-8. */
static int name_readable(const char *name) {
    const unsigned char *p = (const unsigned char *)name;
    size_t len = strlen(name);
    if (len == 0 || len >= NAME_MAX_BYTES) return 0;
    if (strcmp(name, ".") == 0 || strcmp(name, "..") == 0) return 0;
    for (; *p; p++)
        if (*p < 0x20 || *p == 0x7f || *p == '/' || *p == '\\') return 0;
    return utf8_ok(name);
}

int msmb_rel_normalize(const char *in, char *out, size_t cap) {
    const char *p = in, *e;
    size_t o = 0;
    if (!in || !out || !cap) return -1;
    out[0] = '\0';
    if (p[0] == '/' && p[1] == '/') return -1; /* "//server/..." is not a path inside a share */
    while (*p == '/') p++;
    e = p + strlen(p);
    while (e > p && e[-1] == '/') e--;
    while (p < e) {
        const char *s = p;
        char comp[NAME_MAX_BYTES];
        size_t n;
        while (p < e && *p != '/') p++;
        n = (size_t)(p - s);
        if (n == 0 || n >= sizeof comp) goto bad; /* "a//b" or an over-long name */
        memcpy(comp, s, n);
        comp[n] = '\0';
        if (!name_readable(comp)) goto bad;
        if (o + (o ? 1 : 0) + n + 1 > cap || o + (o ? 1 : 0) + n + 1 > REL_MAX) goto bad;
        if (o) out[o++] = '/';
        memcpy(out + o, comp, n);
        o += n;
        out[o] = '\0';
        if (p < e) p++; /* the '/' */
    }
    return 0;
bad:
    out[0] = '\0';
    return -1;
}

static int nib(char c) {
    if (c >= '0' && c <= '9') return c - '0';
    if (c >= 'a' && c <= 'f') return c - 'a' + 10;
    if (c >= 'A' && c <= 'F') return c - 'A' + 10;
    return -1;
}

static int id_ok(const char *id) {
    size_t i;
    if (strlen(id) != 8) return 0;
    for (i = 0; i < 8; i++)
        if (!((id[i] >= '0' && id[i] <= '9') || (id[i] >= 'a' && id[i] <= 'f'))) return 0;
    return 1;
}

int msmb_split(const char *src, char id[9], char *rel, size_t rcap) {
    const char *s, *slash;
    size_t n;
    if (!src || !id || !rel || !rcap || strncmp(src, "smb://", 6) != 0) return -1;
    s = src + 6;
    slash = strchr(s, '/');
    n = slash ? (size_t)(slash - s) : strlen(s);
    if (n != 8) return -1;
    memcpy(id, s, 8);
    id[8] = '\0';
    if (!id_ok(id)) {
        id[0] = '\0';
        return -1;
    }
    if (!slash) {
        rel[0] = '\0';
        return 0;
    }
    if (slash[1] == '/') return -1; /* "smb://id//x" */
    return msmb_rel_normalize(slash, rel, rcap);
}

static int host_ok(const char *host) {
    size_t len = strlen(host), i;
    int colons = 0, pct = 0;
    if (len == 0 || len > 127) return 0;
    for (i = 0; i < len; i++) {
        unsigned char c = (unsigned char)host[i];
        if (c == ':') {
            colons++;
            continue;
        }
        if (c == '%') { /* an IPv6 zone: only after a ':' address */
            if (!colons || pct) return 0;
            pct = 1;
            continue;
        }
        if ((c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9') || c == '.' || c == '-' ||
            c == '_')
            continue;
        return 0;
    }
    if (colons == 1) return 0; /* "host:port": the port has its own field */
    if (host[0] == '-' || host[0] == '.') return 0;
    return 1;
}

static int share_ok(const char *share) {
    const unsigned char *p = (const unsigned char *)share;
    if (!name_readable(share) || strlen(share) >= sizeof((msmb_share_t *)0)->share) return 0;
    for (; *p; p++)
        if (strchr(":*?\"<>|", *p)) return 0;
    return strcasecmp(share, "IPC$") != 0; /* the RPC pipe, never a folder */
}

static int text_ok(const char *s, size_t max) {
    const unsigned char *p = (const unsigned char *)s;
    if (strlen(s) >= max) return 0;
    for (; *p; p++)
        if (*p < 0x20 || *p == 0x7f) return 0;
    return utf8_ok(s);
}

/* A share's fields checked and put in their plain form: NULL, or the error token. */
static const char *share_check(msmb_share_t *s) {
    char norm[sizeof s->start];
    if (!host_ok(s->host)) return "bad_host";
    if (!share_ok(s->share)) return "bad_share";
    if (!text_ok(s->name, sizeof s->name) || !text_ok(s->user, sizeof s->user) || !text_ok(s->domain, sizeof s->domain) ||
        strpbrk(s->user, "\\/") || strpbrk(s->domain, "\\/"))
        return "bad_name";
    if (msmb_rel_normalize(s->start, norm, sizeof norm) != 0) return "bad_path";
    memcpy(s->start, norm, sizeof norm);
    if (!s->port) s->port = 445;
    if (!s->name[0]) snprintf(s->name, sizeof s->name, "%.40s/%.20s", s->host, s->share);
    return NULL;
}

/* ---- the shares file ---- */

static pthread_mutex_t g_file_mu = PTHREAD_MUTEX_INITIALIZER;
/* A key folder (path_policy.c): no file method reads, lists or changes what is in it. */
static const char *g_dir = PS4UPLOAD_SMB_DIR;
/* Where an older helper kept the two files: Minion's own folder, which the file methods reach. They
 * are carried over once (carry_over), and the note that this was done is kept in the trust store,
 * which no delete takes: after it, a file put at the old place is never taken for the saved
 * shares. */
static const char *g_old_dir = MINION_DATA_DIR;
static const char *g_moved_note = PS4UPLOAD_AVA1_DIR "/shares-moved";
static int g_carried; /* under g_file_mu: this helper has looked */

#ifdef MINION_SMB_HOST_TEST
void msmb_test_dir(const char *dir) {
    g_dir = dir;
    g_old_dir = NULL; /* nothing to carry over, unless the test says where from */
}
void msmb_test_old_dir(const char *old_dir, const char *note) {
    g_old_dir = old_dir;
    g_moved_note = note;
    g_carried = 0;
}
#endif

static int file_path(char *out, size_t cap, const char *leaf) {
    int k = snprintf(out, cap, "%s/%s", g_dir, leaf);
    return k > 0 && (size_t)k < cap ? 0 : -1;
}

/* The folder, and really a folder: a link put at its name would keep the files where the file
 * methods still reach them, under the name it points to. */
static int ensure_dir(void) {
    struct stat st;
    if (strcmp(g_dir, PS4UPLOAD_SMB_DIR) == 0) (void)mkdir(PS4UPLOAD_ROOT, 0777);
    if (mkdir(g_dir, 0700) == 0) return 0;
    if (errno != EEXIST || lstat(g_dir, &st) != 0) return -1;
    if (S_ISDIR(st.st_mode)) return 0;
    LOG("%s is not a folder: replaced by one", g_dir);
    return unlink(g_dir) == 0 && mkdir(g_dir, 0700) == 0 ? 0 : -1;
}

/* One file of an older helper into the key folder: 0 (moved, or there is none), -1 (there, and not
 * moved: it stays where it is and the next call tries again). Only a regular file on the same drive
 * moves (a rename across drives is never tried: mgmt_fs.c says why). */
static int carry_one(const char *leaf) {
    char from[600], to[600], part[620];
    struct stat a, d;
    int k = snprintf(from, sizeof from, "%s/%s", g_old_dir, leaf);
    if (k <= 0 || (size_t)k >= sizeof from || file_path(to, sizeof to, leaf) != 0) return -1;
    /* a half-written copy an older helper left holds the same secrets */
    snprintf(part, sizeof part, "%s.tmp", from);
    (void)unlink(part);
    if (lstat(from, &a) != 0) return errno == ENOENT ? 0 : -1;
    if (!S_ISREG(a.st_mode)) return 0; /* a link or a folder: not what the helper wrote, left alone */
    /* nothing but a file belongs at the new name (a link there would be read through) */
    if (lstat(to, &d) == 0 && !S_ISREG(d.st_mode)) (void)unlink(to);
    if (stat(g_dir, &d) != 0 || d.st_dev != a.st_dev) {
        errno = EXDEV;
        return -1;
    }
    return rename(from, to);
}

/* Under g_file_mu, before the key folder is read: what an older helper saved comes along, once in
 * this console's life. 0, or -1 when a file is there and could not be moved (the shares are not
 * read then: a new key made now would lose every saved password). */
static int carry_over(void) {
    static int told;
    struct stat st;
    int fd;
    if (g_carried || !g_old_dir) return 0;
    if (lstat(g_moved_note, &st) == 0) {
        g_carried = 1;
        return 0;
    }
    if (ensure_dir() != 0) return -1;
    /* The key last: a stop between the two leaves each file whole in one of the two places. */
    if (carry_one("shares.json") != 0 || carry_one("shares.key") != 0) {
        if (!told++) LOG("the saved shares could not be moved out of %s (errno %d); tried again at the next use", g_old_dir, errno);
        return -1;
    }
    fd = open(g_moved_note, O_WRONLY | O_CREAT | O_NOFOLLOW, 0600);
    if (fd < 0) {
        if (!told++) LOG("cannot note that the saved shares were moved (errno %d); %s is looked at again next time", errno, g_old_dir);
        return 0;
    }
    close(fd);
    g_carried = 1;
    LOG("saved shares are kept in %s now", g_dir);
    return 0;
}

void msmb_carry_over(void) {
    pthread_mutex_lock(&g_file_mu);
    (void)carry_over();
    pthread_mutex_unlock(&g_file_mu);
}

static int write_whole(const char *path, const void *data, size_t len) {
    char tmp[600];
    int fd, k;
    size_t done = 0;
    k = snprintf(tmp, sizeof tmp, "%s.tmp", path);
    if (k < 0 || (size_t)k >= sizeof tmp) return -1;
    fd = open(tmp, O_WRONLY | O_CREAT | O_TRUNC, 0600);
    if (fd < 0) return -1;
    (void)fchmod(fd, 0600);
    while (done < len) {
        ssize_t w = write(fd, (const char *)data + done, len - done);
        if (w < 0 && errno == EINTR) continue;
        if (w <= 0) break;
        done += (size_t)w;
    }
    if (done != len || fsync(fd) != 0) {
        close(fd);
        unlink(tmp);
        return -1;
    }
    close(fd);
    if (rename(tmp, path) != 0) {
        unlink(tmp);
        return -1;
    }
    return 0;
}

static void hex_of(const uint8_t *b, size_t n, char *out) {
    static const char d[] = "0123456789abcdef";
    size_t i;
    for (i = 0; i < n; i++) {
        out[2 * i] = d[b[i] >> 4];
        out[2 * i + 1] = d[b[i] & 15];
    }
    out[2 * n] = '\0';
}

static int unhex(const char *s, uint8_t *out, size_t n) {
    size_t i;
    for (i = 0; i < n; i++) {
        int a = nib(s[2 * i]), b = nib(s[2 * i + 1]);
        if (a < 0 || b < 0) return -1;
        out[i] = (uint8_t)(a << 4 | b);
    }
    return 0;
}

/* The key that seals saved passwords (as PS5Upload's: a random key of this console's own, in a
 * 0600 file beside the shares, in a folder no file method reaches: with the key and the file, every
 * saved password could be opened). A key that cannot be read is an error, never a reason to make a
 * new one (that would lose every saved password); a new one only when there is none or it is not a
 * key. */
static int load_key(uint8_t key[32]) {
    char path[600], hex[65];
    int fd;
    size_t got = 0;
    if (carry_over() != 0 || ensure_dir() != 0 || file_path(path, sizeof path, "shares.key") != 0) return -1;
    fd = open(path, O_RDONLY);
    if (fd < 0) {
        if (errno != ENOENT) return -1;
    } else {
        for (;;) {
            ssize_t n = read(fd, hex + got, 64 - got);
            if (n < 0 && errno == EINTR) continue;
            if (n < 0) {
                close(fd);
                return -1;
            }
            if (n == 0) break;
            got += (size_t)n;
            if (got >= 64) break;
        }
        close(fd);
        hex[got] = '\0';
        if (got == 64 && unhex(hex, key, 32) == 0) return 0;
    }
    if (rnd(key, 32) != 0) return -1;
    hex_of(key, 32, hex);
    if (write_whole(path, hex, 64) != 0) {
        wipe(key, 32);
        return -1;
    }
    return 0;
}

/* A growing text buffer for the file (malloc'd). */
typedef struct {
    char *p;
    size_t len, cap;
    int err;
} tb_t;

static void tb_put(tb_t *b, const char *s, size_t n) {
    if (b->err) return;
    if (b->len + n + 1 > b->cap) {
        b->err = 1;
        return;
    }
    memcpy(b->p + b->len, s, n);
    b->len += n;
    b->p[b->len] = '\0';
}

static void tb_str(tb_t *b, const char *s) { tb_put(b, s, strlen(s)); }

/* A JSON string, quoted and escaped. */
static void tb_json(tb_t *b, const char *s) {
    const unsigned char *p = (const unsigned char *)s;
    char u[8];
    tb_put(b, "\"", 1);
    for (; *p; p++) {
        if (*p == '"' || *p == '\\') {
            u[0] = '\\';
            u[1] = (char)*p;
            tb_put(b, u, 2);
        } else if (*p < 0x20 || *p == 0x7f) {
            snprintf(u, sizeof u, "\\u%04x", *p);
            tb_put(b, u, 6);
        } else {
            tb_put(b, (const char *)p, 1);
        }
    }
    tb_put(b, "\"", 1);
}

static void tb_kv(tb_t *b, const char *k, const char *v) {
    tb_str(b, ",\"");
    tb_str(b, k);
    tb_str(b, "\":");
    tb_json(b, v);
}

/* One share as a line of the file (no newline). The password is sealed (XChaCha20-Poly1305 under
 * the console's key, a fresh nonce each time): "secret":"<hex nonce | mac | sealed>". 0 or -1. */
static int rec_line(const rec_t *r, const uint8_t key[32], tb_t *b) {
    char num[16];
    tb_str(b, "{\"id\":");
    tb_json(b, r->s.id);
    tb_kv(b, "name", r->s.name);
    tb_kv(b, "host", r->s.host);
    snprintf(num, sizeof num, "%u", (unsigned)(r->s.port ? r->s.port : 445));
    tb_str(b, ",\"port\":");
    tb_str(b, num);
    tb_kv(b, "share", r->s.share);
    tb_kv(b, "user", r->s.user);
    tb_kv(b, "domain", r->s.domain);
    tb_kv(b, "start", r->s.start);
    if (r->pw[0]) {
        size_t pl = strlen(r->pw);
        uint8_t nonce[24], mac[16], ct[MSMB_PASSWORD_MAX];
        char hex[2 * (24 + 16 + MSMB_PASSWORD_MAX) + 1];
        if (pl > MSMB_PASSWORD_MAX || rnd(nonce, sizeof nonce) != 0) return -1;
        crypto_aead_lock(ct, mac, key, nonce, NULL, 0, (const uint8_t *)r->pw, pl);
        hex_of(nonce, 24, hex);
        hex_of(mac, 16, hex + 48);
        hex_of(ct, pl, hex + 80);
        tb_kv(b, "secret", hex);
        wipe(ct, sizeof ct);
    }
    tb_str(b, "}");
    return b->err ? -1 : 0;
}

/* A JSON string at *pp (after its opening quote) into out: 0 (*pp after the closing quote), or -1. */
static int j_str(const char **pp, char *out, size_t cap) {
    const char *p = *pp;
    size_t o = 0;
    for (;;) {
        unsigned long c = (unsigned char)*p++;
        if (c == '"') break;
        if (c == '\0' || c < 0x20) return -1;
        if (c >= 0x80) { /* a raw UTF-8 byte: as it is (checked as text by the caller) */
            if (o + 1 >= cap) return -1;
            out[o++] = (char)c;
            continue;
        }
        if (c == '\\') {
            char e = *p++;
            switch (e) {
            case '"': c = '"'; break;
            case '\\': c = '\\'; break;
            case '/': c = '/'; break;
            case 'b': c = 8; break;
            case 'f': c = 12; break;
            case 'n': c = 10; break;
            case 'r': c = 13; break;
            case 't': c = 9; break;
            case 'u': {
                int i, v;
                c = 0;
                for (i = 0; i < 4; i++) {
                    if ((v = nib(p[i])) < 0) return -1;
                    c = c << 4 | (unsigned long)v;
                }
                p += 4;
                if (c >= 0xd800 && c <= 0xdbff && p[0] == '\\' && p[1] == 'u') { /* a surrogate pair */
                    unsigned long lo = 0;
                    for (i = 0; i < 4; i++) {
                        if ((v = nib(p[2 + i])) < 0) return -1;
                        lo = lo << 4 | (unsigned long)v;
                    }
                    if (lo < 0xdc00 || lo > 0xdfff) return -1;
                    c = 0x10000 + ((c - 0xd800) << 10) + (lo - 0xdc00);
                    p += 6;
                } else if (c >= 0xd800 && c <= 0xdfff) {
                    return -1;
                }
                if (c == 0) return -1;
                break;
            }
            default: return -1;
            }
        }
        /* c as UTF-8 */
        if (c < 0x80) {
            if (o + 1 >= cap) return -1;
            out[o++] = (char)c;
        } else if (c < 0x800) {
            if (o + 2 >= cap) return -1;
            out[o++] = (char)(0xc0 | (c >> 6));
            out[o++] = (char)(0x80 | (c & 0x3f));
        } else if (c < 0x10000) {
            if (o + 3 >= cap) return -1;
            out[o++] = (char)(0xe0 | (c >> 12));
            out[o++] = (char)(0x80 | ((c >> 6) & 0x3f));
            out[o++] = (char)(0x80 | (c & 0x3f));
        } else {
            if (o + 4 >= cap) return -1;
            out[o++] = (char)(0xf0 | (c >> 18));
            out[o++] = (char)(0x80 | ((c >> 12) & 0x3f));
            out[o++] = (char)(0x80 | ((c >> 6) & 0x3f));
            out[o++] = (char)(0x80 | (c & 0x3f));
        }
    }
    out[o] = '\0';
    *pp = p;
    return 0;
}

static const char *j_ws(const char *p) {
    while (*p == ' ' || *p == '\t' || *p == '\r' || *p == '\n') p++;
    return p;
}

/* Past one value of any kind (NUL-terminated text), or NULL. */
static const char *j_skip(const char *p) {
    int depth = 0, quoted = 0;
    const char *from = p;
    for (; *p; p++) {
        if (quoted) {
            if (*p == '\\' && p[1]) p++;
            else if (*p == '"') quoted = 0;
        } else if (*p == '"') {
            quoted = 1;
        } else if (*p == '{' || *p == '[') {
            depth++;
        } else if (depth && (*p == '}' || *p == ']')) {
            depth--;
        } else if (!depth && (*p == ',' || *p == '}' || *p == ']')) {
            return p > from ? p : NULL;
        }
    }
    return NULL;
}

/* One line of the file (NUL-terminated): 0 and the share, or -1 (dropped). */
static int rec_parse(const char *line, const uint8_t key[32], rec_t *r) {
    const char *p = j_ws(line);
    char k[16], secret[2 * (24 + 16 + MSMB_PASSWORD_MAX) + 2];
    int have_id = 0;
    memset(r, 0, sizeof *r);
    secret[0] = '\0';
    if (*p++ != '{') return -1;
    p = j_ws(p);
    if (*p == '}') return -1;
    for (;;) {
        char *dst = NULL;
        size_t cap = 0;
        p = j_ws(p);
        if (*p++ != '"' || j_str(&p, k, sizeof k) != 0) return -1;
        p = j_ws(p);
        if (*p++ != ':') return -1;
        p = j_ws(p);
        if (!strcmp(k, "port")) {
            unsigned long v = 0;
            if (*p < '0' || *p > '9') return -1;
            while (*p >= '0' && *p <= '9') {
                v = v * 10 + (unsigned long)(*p++ - '0');
                if (v > 65535) return -1;
            }
            r->s.port = (uint16_t)v;
        } else {
            if (!strcmp(k, "id")) dst = r->s.id, cap = sizeof r->s.id, have_id = 1;
            else if (!strcmp(k, "name")) dst = r->s.name, cap = sizeof r->s.name;
            else if (!strcmp(k, "host")) dst = r->s.host, cap = sizeof r->s.host;
            else if (!strcmp(k, "share")) dst = r->s.share, cap = sizeof r->s.share;
            else if (!strcmp(k, "user")) dst = r->s.user, cap = sizeof r->s.user;
            else if (!strcmp(k, "domain")) dst = r->s.domain, cap = sizeof r->s.domain;
            else if (!strcmp(k, "start")) dst = r->s.start, cap = sizeof r->s.start;
            else if (!strcmp(k, "secret")) dst = secret, cap = sizeof secret;
            if (dst) {
                if (*p++ != '"' || j_str(&p, dst, cap) != 0) return -1;
            } else if (!(p = j_skip(p))) { /* a field a newer helper wrote: its share is kept */
                return -1;
            }
        }
        p = j_ws(p);
        if (*p == ',') {
            p++;
            continue;
        }
        if (*p == '}') break;
        return -1;
    }
    if (!have_id || !id_ok(r->s.id) || share_check(&r->s) != NULL) goto bad;
    if (secret[0]) {
        size_t hl = strlen(secret), pl = hl >= 80 && hl % 2 == 0 ? (hl - 80) / 2 : 0;
        uint8_t nonce[24], mac[16], ct[MSMB_PASSWORD_MAX];
        if (pl > 0 && pl <= MSMB_PASSWORD_MAX && unhex(secret, nonce, 24) == 0 && unhex(secret + 48, mac, 16) == 0 &&
            unhex(secret + 80, ct, pl) == 0 && crypto_aead_unlock((uint8_t *)r->pw, mac, key, nonce, NULL, 0, ct, pl) == 0) {
            r->pw[pl] = '\0';
            if (strlen(r->pw) != pl) wipe(r->pw, sizeof r->pw); /* a NUL inside: not text we wrote */
        } else {
            static log_gate_t gate; /* every page that lists the shares comes here */
            int missed;
            if (log_gate(&gate, 1, &missed))
                LOG("share %s: its saved password does not open (another console's key?); signs in without one", r->s.id);
        }
        wipe(ct, sizeof ct);
    }
    wipe(secret, sizeof secret);
    r->s.has_password = r->pw[0] != '\0';
    return 0;
bad:
    wipe(secret, sizeof secret);
    wipe(r, sizeof *r);
    return -1;
}

/* Every saved share (under g_file_mu): how many, or -1. */
static int load_locked(rec_t *out, int max, const uint8_t key[32]) {
    char path[600], *buf, *p;
    int fd, n = 0;
    size_t len = 0;
    if (file_path(path, sizeof path, "shares.json") != 0) return -1;
    fd = open(path, O_RDONLY);
    if (fd < 0 && errno == ENOENT) return 0;
    if (fd < 0) {
        LOG("the saved shares could not be opened (errno %d)", errno);
        return -1;
    }
    buf = malloc(FILE_MAX_BYTES + 1);
    if (!buf) {
        close(fd);
        return -1;
    }
    /* To the end of the file, or not at all (a part read as the whole would lose the rest on the
     * next save). */
    while (len < FILE_MAX_BYTES) {
        ssize_t got = read(fd, buf + len, FILE_MAX_BYTES - len);
        if (got < 0 && errno == EINTR) continue;
        if (got < 0) {
            LOG("the saved shares could not be read (errno %d)", errno);
            close(fd);
            wipe(buf, len);
            free(buf);
            return -1;
        }
        if (got == 0) break;
        len += (size_t)got;
    }
    close(fd);
    buf[len] = '\0';
    /* One share per line: {"version":1,"shares":[\n{...},\n{...}\n]} */
    for (p = buf; *p && n < max;) {
        char *nl = strchr(p, '\n'), *q;
        if (nl) *nl = '\0';
        q = (char *)j_ws(p);
        if (q[0] == '{' && strncmp(q, "{\"version\"", 10) != 0) {
            size_t l = strlen(q);
            while (l && (q[l - 1] == ',' || q[l - 1] == ' ' || q[l - 1] == '\r')) q[--l] = '\0';
            if (rec_parse(q, key, &out[n]) == 0) {
                int i, dup = 0;
                for (i = 0; i < n; i++)
                    if (!strcmp(out[i].s.id, out[n].s.id)) dup = 1;
                if (!dup) n++;
                else wipe(&out[n], sizeof out[n]);
            }
        }
        if (!nl) break;
        p = nl + 1;
    }
    wipe(buf, len);
    free(buf);
    return n;
}

static int save_locked(const rec_t *v, int n, const uint8_t key[32]) {
    char path[600];
    tb_t b;
    int i, rc = -1;
    memset(&b, 0, sizeof b);
    b.cap = FILE_MAX_BYTES;
    b.p = malloc(b.cap);
    if (!b.p || file_path(path, sizeof path, "shares.json") != 0) {
        free(b.p);
        return -1;
    }
    b.p[0] = '\0';
    tb_str(&b, "{\"version\":1,\"shares\":[\n");
    for (i = 0; i < n; i++) {
        if (rec_line(&v[i], key, &b) != 0) break;
        tb_str(&b, i + 1 < n ? ",\n" : "\n");
    }
    tb_str(&b, "]}\n");
    if (i == n && !b.err && ensure_dir() == 0 && write_whole(path, b.p, b.len) == 0) rc = 0;
    wipe(b.p, b.cap);
    free(b.p);
    return rc;
}

/* One saved share with its password: 0, or -1 (none with that id, or the file could not be read). */
static int rec_get(const char *id, rec_t *out) {
    rec_t *v;
    uint8_t key[32];
    int n, i, rc = -1;
    if (!id || !id_ok(id)) return -1;
    v = calloc(MSMB_MAX_SHARES, sizeof *v);
    if (!v) return -1;
    pthread_mutex_lock(&g_file_mu);
    if (load_key(key) == 0) {
        n = load_locked(v, MSMB_MAX_SHARES, key);
        for (i = 0; i < n; i++)
            if (!strcmp(v[i].s.id, id)) {
                *out = v[i];
                rc = 0;
            }
    }
    wipe(key, sizeof key);
    pthread_mutex_unlock(&g_file_mu);
    wipe(v, MSMB_MAX_SHARES * sizeof *v);
    free(v);
    return rc;
}

int msmb_shares(msmb_share_t *out, int max) {
    rec_t *v;
    uint8_t key[32];
    int n = -1, i;
    if (!out || max <= 0) return 0;
    v = calloc(MSMB_MAX_SHARES, sizeof *v);
    if (!v) return -1;
    pthread_mutex_lock(&g_file_mu);
    if (load_key(key) == 0) n = load_locked(v, MSMB_MAX_SHARES, key);
    wipe(key, sizeof key);
    pthread_mutex_unlock(&g_file_mu);
    for (i = 0; i < n && i < max; i++) out[i] = v[i].s;
    if (n > max) n = max;
    wipe(v, MSMB_MAX_SHARES * sizeof *v);
    free(v);
    return n;
}

int msmb_share_get(const char *id, msmb_share_t *out) {
    rec_t r;
    if (!out || rec_get(id, &r) != 0) return -1;
    *out = r.s;
    wipe(&r, sizeof r);
    return 0;
}

#ifdef MINION_SMB_HOST_TEST
int msmb_test_password(const char *id, char *out, size_t cap) {
    rec_t r;
    if (rec_get(id, &r) != 0) return -1;
    snprintf(out, cap, "%s", r.pw);
    wipe(&r, sizeof r);
    return 0;
}
#endif

/* put (a new one when its id is ""; the id is written back), or removes remove_id: 0, or -1 with
 * err. */
static int change(rec_t *put, const char *remove_id, char *err, size_t ecap) {
    rec_t *v = calloc(MSMB_MAX_SHARES + 1, sizeof *v);
    uint8_t key[32];
    int n, i, at = -1, rc = -1;
    if (!v) {
        set_err(err, ecap, "no_memory");
        return -1;
    }
    pthread_mutex_lock(&g_file_mu);
    if (load_key(key) != 0 || (n = load_locked(v, MSMB_MAX_SHARES, key)) < 0) {
        set_err(err, ecap, "failed");
        goto out;
    }
    if (remove_id) {
        for (i = 0; i < n; i++)
            if (!strcmp(v[i].s.id, remove_id)) at = i;
        if (at < 0) {
            set_err(err, ecap, "unknown_share");
            goto out;
        }
        memmove(&v[at], &v[at + 1], (size_t)(n - at - 1) * sizeof *v);
        n--;
    } else {
        if (!put->s.id[0]) {
            int clash;
            do {
                uint8_t r4[4];
                if (rnd(r4, sizeof r4) != 0) {
                    set_err(err, ecap, "failed");
                    goto out;
                }
                hex_of(r4, 4, put->s.id);
                clash = 0;
                for (i = 0; i < n; i++)
                    if (!strcmp(v[i].s.id, put->s.id)) clash = 1;
            } while (clash);
        }
        for (i = 0; i < n; i++)
            if (!strcmp(v[i].s.id, put->s.id)) at = i;
        if (at < 0) {
            if (n >= MSMB_MAX_SHARES) {
                set_err(err, ecap, "full");
                goto out;
            }
            at = n++;
        }
        put->s.has_password = put->pw[0] != '\0';
        v[at] = *put;
    }
    if (save_locked(v, n, key) != 0) {
        set_err(err, ecap, "failed");
        goto out;
    }
    rc = 0;
out:
    wipe(key, sizeof key);
    pthread_mutex_unlock(&g_file_mu);
    wipe(v, (MSMB_MAX_SHARES + 1) * sizeof *v);
    free(v);
    return rc;
}

int msmb_share_remove(const char *id) {
    char err[32];
    if (!id || !id_ok(id)) return -1;
    return change(NULL, id, err, sizeof err);
}

/* ---- HTTP pieces for serving (pure) ---- */

int msmb_range_parse(const char *v, uint64_t size, uint64_t *a, uint64_t *b) {
    uint64_t x = 0, y = 0;
    int hx = 0, hy = 0;
    const char *p = v;
    while (*p == ' ' || *p == '\t') p++;
    if (strncasecmp(p, "bytes", 5) != 0) return 0;
    p += 5;
    while (*p == ' ' || *p == '\t') p++;
    if (*p++ != '=') return 0;
    if (strchr(p, ',')) return 0; /* several ranges: the whole file instead */
    while (*p == ' ' || *p == '\t') p++;
    while (*p >= '0' && *p <= '9') {
        if (x > (UINT64_MAX - 9) / 10) return 0;
        x = x * 10 + (uint64_t)(*p++ - '0');
        hx = 1;
    }
    if (*p++ != '-') return 0;
    while (*p >= '0' && *p <= '9') {
        if (y > (UINT64_MAX - 9) / 10) return 0;
        y = y * 10 + (uint64_t)(*p++ - '0');
        hy = 1;
    }
    while (*p == ' ' || *p == '\t' || *p == '\r' || *p == '\n') p++;
    if (*p) return 0;
    if (!hx && !hy) return 0;
    if (!hx) { /* "-N": the last N bytes */
        if (y == 0 || size == 0) return -1;
        *a = y >= size ? 0 : size - y;
        *b = size - 1;
        return 1;
    }
    if (hy && y < x) return 0; /* not a valid range: ignored */
    if (x >= size) return -1;
    *a = x;
    *b = hy && y < size ? y : size - 1;
    return 1;
}

int msmb_serve_url(uint32_t session, const char *rel, char *url, size_t cap) {
    const char *base = strrchr(rel, '/');
    char enc[3 * NAME_MAX_BYTES + 1];
    size_t n, i, o = 0;
    int k;
    base = base ? base + 1 : rel;
    n = strlen(base);
    if (n >= 4 && strcasecmp(base + n - 4, ".pkg") == 0) n -= 4;
    for (i = 0; i < n && o + 4 < sizeof enc; i++) {
        unsigned char c = (unsigned char)base[i];
        if ((c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9') || c == '-' || c == '.' ||
            c == '_' || c == '~') {
            enc[o++] = (char)c;
        } else {
            snprintf(enc + o, 4, "%%%02X", c);
            o += 3;
        }
    }
    enc[o] = '\0';
    if (!o) snprintf(enc, sizeof enc, "package");
    k = snprintf(url, cap, "http://127.0.0.1:%d/%08x/%s.pkg", (int)PS4UPLOAD_MINION_SERVE_PORT, (unsigned)session, enc);
    return k > 0 && (size_t)k < cap ? 0 : -1;
}

int msmb_target_session(const char *target, uint32_t *session) {
    uint32_t v = 0;
    int i;
    if (target[0] != '/') return -1;
    for (i = 1; i <= 8; i++) {
        int d = nib(target[i]);
        if (d < 0 || (target[i] >= 'A' && target[i] <= 'F')) return -1;
        v = v << 4 | (uint32_t)d;
    }
    if (target[9] != '/' && target[9] != '\0') return -1;
    if (!v) return -1;
    *session = v;
    return 0;
}

/* ---- the packages served to the installer: their sessions ---- */

/* A session nobody reads or keeps (msmb_serve_keep) goes after this long. */
#define SERVE_IDLE_MS (5u * 60u * 1000u)

typedef struct {
    int used;
    uint32_t id;
    rec_t r; /* with the password, wiped when the session goes */
    char rel[REL_MAX];
    uint64_t size;
    uint64_t furthest;
    uint64_t last_ms;
    int refs;  /* connections serving it now */
    int ended; /* stopped: goes once refs is 0 */
} sess_t;

static pthread_mutex_t g_srv_mu = PTHREAD_MUTEX_INITIALIZER;
static sess_t g_sess[MSMB_SERVE_MAX];

/* Under g_srv_mu. */
static sess_t *sess_find_locked(uint32_t id) {
    int i;
    for (i = 0; i < MSMB_SERVE_MAX; i++)
        if (g_sess[i].used && g_sess[i].id == id) return &g_sess[i];
    return NULL;
}

static void sess_free_locked(sess_t *s) {
    LOG("serve %08x: ended, %llu of %llu bytes read", (unsigned)s->id, (unsigned long long)s->furthest,
        (unsigned long long)s->size);
    wipe(s, sizeof *s);
}

/* Sessions stopped, or neither read nor kept for too long, go (under g_srv_mu). */
static void sess_expire_locked(uint64_t now) {
    int i;
    for (i = 0; i < MSMB_SERVE_MAX; i++) {
        sess_t *s = &g_sess[i];
        if (!s->used || s->refs) continue;
        if (s->ended || now - s->last_ms >= SERVE_IDLE_MS) sess_free_locked(s);
    }
}

void msmb_serve_keep(uint32_t session) {
    sess_t *s;
    pthread_mutex_lock(&g_srv_mu);
    s = session ? sess_find_locked(session) : NULL;
    if (s) s->last_ms = mono_ms();
    pthread_mutex_unlock(&g_srv_mu);
}

#ifdef MINION_SMB_HOST_TEST
void msmb_test_session(uint32_t id, unsigned idle_ms) {
    int i;
    pthread_mutex_lock(&g_srv_mu);
    for (i = 0; i < MSMB_SERVE_MAX && g_sess[i].used; i++) {
    }
    if (i < MSMB_SERVE_MAX) {
        g_sess[i].used = 1;
        g_sess[i].id = id;
        g_sess[i].last_ms = mono_ms() - idle_ms;
    }
    pthread_mutex_unlock(&g_srv_mu);
}

int msmb_test_session_there(uint32_t id, unsigned later_ms) {
    int there;
    pthread_mutex_lock(&g_srv_mu);
    sess_expire_locked(mono_ms() + later_ms);
    there = sess_find_locked(id) != NULL;
    pthread_mutex_unlock(&g_srv_mu);
    return there;
}
#endif

/* ================= SMB (not in the host test) ================= */

#ifndef MINION_SMB_HOST_TEST

#define CONNECT_TIMEOUT_S 5 /* the connection and the sign-in */
#define REPLY_TIMEOUT_S 15  /* each answer after that (a page's call) */
#define SERVE_TIMEOUT_S 5   /* each answer while serving the installer: the helper's stop waits on it */

static pthread_mutex_t g_lib_mu = PTHREAD_MUTEX_INITIALIZER;

static struct smb2_context *ctx_new(void) {
    struct smb2_context *ctx;
    pthread_mutex_lock(&g_lib_mu);
    ctx = smb2_init_context();
    pthread_mutex_unlock(&g_lib_mu);
    return ctx;
}

static void ctx_free(struct smb2_context *ctx) {
    if (!ctx) return;
    pthread_mutex_lock(&g_lib_mu);
    smb2_destroy_context(ctx);
    pthread_mutex_unlock(&g_lib_mu);
}

/* libsmb2 keeps the last NT status until another replaces it: cleared before each call. */
#define FRESH(ctx) smb2_set_nterror((ctx), 0, "%s", "")

static const char *map_connect(struct smb2_context *ctx, int rc) {
    uint32_t nt = (uint32_t)smb2_get_nterror(ctx);
    const char *t = smb2_get_error(ctx);
    switch (nt) {
    case SMB2_STATUS_LOGON_FAILURE:
    case SMB2_STATUS_WRONG_PASSWORD:
    case SMB2_STATUS_ACCOUNT_RESTRICTION:
    case SMB2_STATUS_ACCOUNT_DISABLED:
    case SMB2_STATUS_ACCOUNT_EXPIRED:
    case SMB2_STATUS_ACCOUNT_LOCKED_OUT:
    case SMB2_STATUS_PASSWORD_EXPIRED:
    case SMB2_STATUS_PASSWORD_MUST_CHANGE:
    case SMB2_STATUS_PASSWORD_RESTRICTION:
    case SMB2_STATUS_ACCESS_DENIED:
    case SMB2_STATUS_NETWORK_ACCESS_DENIED: return "auth";
    case SMB2_STATUS_BAD_NETWORK_NAME: return "no_share";
    case SMB2_STATUS_IO_TIMEOUT: return "timeout";
    default: break;
    }
    if (rc == -ETIMEDOUT || (t && strstr(t, "Timeout"))) return "timeout";
    if (rc == -ENOMEM) return "no_memory";
    return "unreachable";
}

static const char *map_op(struct smb2_context *ctx, int rc) {
    uint32_t nt = (uint32_t)smb2_get_nterror(ctx);
    int e = rc < 0 ? -rc : rc;
    switch (nt) {
    case SMB2_STATUS_OBJECT_NAME_NOT_FOUND:
    case SMB2_STATUS_OBJECT_PATH_NOT_FOUND:
    case SMB2_STATUS_NO_SUCH_FILE:
    case SMB2_STATUS_OBJECT_NAME_INVALID: return "not_found";
    case SMB2_STATUS_NOT_A_DIRECTORY: return "not_a_folder";
    case SMB2_STATUS_FILE_IS_A_DIRECTORY: return "not_a_file";
    case SMB2_STATUS_ACCESS_DENIED:
    case SMB2_STATUS_NETWORK_ACCESS_DENIED: return "auth";
    case SMB2_STATUS_IO_TIMEOUT: return "timeout";
    case SMB2_STATUS_NETWORK_NAME_DELETED:
    case SMB2_STATUS_USER_SESSION_DELETED:
    case SMB2_STATUS_CONNECTION_DISCONNECTED:
    case SMB2_STATUS_CONNECTION_RESET: return "unreachable";
    default: break;
    }
    if (smb2_get_fd(ctx) < 0) return "unreachable";
    switch (e) {
    case ENOENT: return "not_found";
    case ENOTDIR: return "not_a_folder";
    case EISDIR: return "not_a_file";
    case EACCES:
    case EPERM: return "auth";
    case ENOMEM: return "no_memory";
    case ETIMEDOUT: return "timeout";
    default: return "failed";
    }
}

/* One sign-in attempt. anonymous: no password at all (an anonymous NTLM session). */
static struct smb2_context *try_sign_in(const rec_t *r, const char *share, int anonymous, unsigned reply_s,
                                        const char **why) {
    char server[160];
    const char *user = r->s.user[0] ? r->s.user : "Guest";
    struct smb2_context *ctx;
    int k, rc;
    k = strchr(r->s.host, ':') ? snprintf(server, sizeof server, "[%s]:%u", r->s.host, (unsigned)(r->s.port ? r->s.port : 445))
                               : snprintf(server, sizeof server, "%s:%u", r->s.host, (unsigned)(r->s.port ? r->s.port : 445));
    if (k < 0 || (size_t)k >= sizeof server) {
        *why = "bad_host";
        return NULL;
    }
    ctx = ctx_new();
    if (!ctx) {
        *why = "no_memory";
        return NULL;
    }
    smb2_set_timeout(ctx, CONNECT_TIMEOUT_S);
    smb2_set_version(ctx, SMB2_VERSION_ANY);
    smb2_set_security_mode(ctx, SMB2_NEGOTIATE_SIGNING_ENABLED);
    smb2_set_user(ctx, user);
    smb2_set_password(ctx, anonymous ? NULL : r->pw);
    if (r->s.domain[0]) smb2_set_domain(ctx, r->s.domain);
    rc = smb2_connect_share(ctx, server, share, user);
    if (rc < 0) {
        const char *t = smb2_get_error(ctx);
        *why = map_connect(ctx, rc);
        LOG("%s/%s: not signed in (%s): %.160s", r->s.host, share, *why, t ? t : "");
        ctx_free(ctx);
        return NULL;
    }
    smb2_set_timeout(ctx, (int)reply_s);
    return ctx;
}

/* Signs in to share (the password given; with none, an anonymous session next): the context, or
 * NULL with *why. */
static struct smb2_context *sign_in(const rec_t *r, const char *share, unsigned reply_s, const char **why) {
    struct smb2_context *ctx = try_sign_in(r, share, 0, reply_s, why);
    if (!ctx && !r->pw[0] && !strcmp(*why, "auth")) ctx = try_sign_in(r, share, 1, reply_s, why);
    return ctx;
}

static void sign_out(struct smb2_context *ctx) {
    if (!ctx) return;
    if (smb2_get_fd(ctx) >= 0) (void)smb2_disconnect_share(ctx);
    ctx_free(ctx);
}

/* A name a server sent that may be shown and joined into a path: not a separator, a control byte,
 * "." or "..". */
static int entry_ok(const char *name) { return name && name_readable(name); }

/* The share's start folder is a folder there. NULL, or the error token. */
static const char *probe_share(const rec_t *r) {
    const char *why = NULL;
    struct smb2_context *ctx = sign_in(r, r->s.share, REPLY_TIMEOUT_S, &why);
    struct smb2dir *d;
    if (!ctx) return why;
    FRESH(ctx);
    d = smb2_opendir(ctx, r->s.start);
    if (!d) why = map_op(ctx, -EIO);
    else smb2_closedir(ctx, d);
    sign_out(ctx);
    return d ? NULL : why;
}
#else
static const char *probe_share(const rec_t *r) {
    (void)r;
    return NULL;
}
#endif

int msmb_share_save(msmb_share_t *s, const char *password, char *err, size_t ecap) {
    rec_t r;
    const char *why;
    int rc;
    if (!s) {
        set_err(err, ecap, "failed");
        return -1;
    }
    memset(&r, 0, sizeof r);
    r.s = *s;
    r.s.id[sizeof r.s.id - 1] = '\0';
    if ((why = share_check(&r.s)) != NULL) {
        set_err(err, ecap, why);
        return -1;
    }
    if (password && (strlen(password) > MSMB_PASSWORD_MAX || !text_ok(password, MSMB_PASSWORD_MAX + 1))) {
        set_err(err, ecap, "bad_name");
        return -1;
    }
    if (r.s.id[0]) {
        rec_t old;
        if (!id_ok(r.s.id) || rec_get(r.s.id, &old) != 0) {
            set_err(err, ecap, "unknown_share");
            return -1;
        }
        if (!password) memcpy(r.pw, old.pw, sizeof r.pw);
        wipe(&old, sizeof old);
    }
    if (password) snprintf(r.pw, sizeof r.pw, "%s", password);
    if ((why = probe_share(&r)) != NULL) {
        wipe(&r, sizeof r);
        set_err(err, ecap, why);
        return -1;
    }
    rc = change(&r, NULL, err, ecap);
    if (rc == 0) {
        *s = r.s;
        LOG("share %s saved (%s/%s)", r.s.id, r.s.host, r.s.share);
    }
    wipe(&r, sizeof r);
    return rc;
}

#ifndef MINION_SMB_HOST_TEST

/* ---- on one server / one saved share ---- */

int msmb_discover(const char *host, uint16_t port, const char *user, const char *password, const char *domain,
                  char names[][96], int max, char *err, size_t ecap) {
    rec_t r;
    const char *why = NULL;
    struct smb2_context *ctx;
    struct smb2_share_enum_reply *rep;
    uint32_t i;
    int n = 0;
    memset(&r, 0, sizeof r);
    snprintf(r.s.host, sizeof r.s.host, "%s", host ? host : "");
    snprintf(r.s.user, sizeof r.s.user, "%s", user ? user : "");
    snprintf(r.s.domain, sizeof r.s.domain, "%s", domain ? domain : "");
    snprintf(r.pw, sizeof r.pw, "%s", password ? password : "");
    r.s.port = port ? port : 445;
    if (!host || !host_ok(r.s.host) || strcmp(r.s.host, host) != 0) {
        set_err(err, ecap, "bad_host");
        return -1;
    }
    if (!text_ok(r.s.user, sizeof r.s.user) || !text_ok(r.s.domain, sizeof r.s.domain) || strpbrk(r.s.user, "\\/") ||
        strpbrk(r.s.domain, "\\/")) {
        set_err(err, ecap, "bad_name");
        return -1;
    }
    ctx = sign_in(&r, "IPC$", REPLY_TIMEOUT_S, &why);
    wipe(r.pw, sizeof r.pw);
    if (!ctx) {
        set_err(err, ecap, why);
        return -1;
    }
    FRESH(ctx);
    rep = smb2_share_enum_sync(ctx, SMB2_SHARE_INFO_1);
    if (!rep) {
        const char *t = smb2_get_error(ctx);
        set_err(err, ecap, map_op(ctx, -EIO));
        LOG("%s: the share list was refused: %.160s", host, t ? t : "");
        sign_out(ctx);
        return -1;
    }
    for (i = 0; i < rep->entries_read && n < max; i++) {
        struct smb2_share_info_1 *s = &rep->share_info.info_1[i];
        size_t len;
        if (!s->netname || (s->type & 3) != SMB2_SHARE_TYPE_DISKTREE || (s->type & SMB2_SHARE_TYPE_HIDDEN)) continue;
        len = strlen(s->netname);
        if (len == 0 || len >= 96 || s->netname[len - 1] == '$' || !share_ok(s->netname)) continue;
        memcpy(names[n], s->netname, len + 1);
        n++;
    }
    smb2_free_data(ctx, rep);
    sign_out(ctx);
    return n;
}

/* A saved share signed in to: the context, or NULL with err. r gets the share (with its password:
 * the caller wipes it). */
static struct smb2_context *open_saved(const char *id, rec_t *r, unsigned reply_s, char *err, size_t ecap) {
    const char *why = NULL;
    struct smb2_context *ctx;
    if (!id || rec_get(id, r) != 0) {
        set_err(err, ecap, "unknown_share");
        return NULL;
    }
    ctx = sign_in(r, r->s.share, reply_s, &why);
    if (!ctx) set_err(err, ecap, why);
    return ctx;
}

static int rel_arg(const char *rel, char *norm, size_t cap, char *err, size_t ecap) {
    if (msmb_rel_normalize(rel ? rel : "", norm, cap) != 0) {
        set_err(err, ecap, "bad_path");
        return -1;
    }
    return 0;
}

static int entry_cmp(const void *a, const void *b) {
    const msmb_entry_t *x = a, *y = b;
    int c;
    if (x->is_dir != y->is_dir) return x->is_dir ? -1 : 1;
    c = strcasecmp(x->name, y->name);
    return c ? c : strcmp(x->name, y->name);
}

/* A folder's entries kept for sorting at most (a bigger folder shows its first ones by name). */
#define LIST_KEEP 2048

int msmb_list(const char *id, const char *rel, msmb_entry_t *out, int max, int *more, char *err, size_t ecap) {
    char norm[REL_MAX];
    rec_t r;
    struct smb2_context *ctx;
    struct smb2dir *d;
    struct smb2dirent *ent;
    msmb_entry_t *all;
    int n = 0, cap, extra = 0;
    if (more) *more = 0;
    if (!out || max <= 0) {
        set_err(err, ecap, "failed");
        return -1;
    }
    if (rel_arg(rel, norm, sizeof norm, err, ecap) != 0) return -1;
    cap = max > LIST_KEEP ? max : LIST_KEEP;
    all = malloc((size_t)cap * sizeof *all);
    if (!all) {
        set_err(err, ecap, "no_memory");
        return -1;
    }
    ctx = open_saved(id, &r, REPLY_TIMEOUT_S, err, ecap);
    wipe(r.pw, sizeof r.pw);
    if (!ctx) {
        free(all);
        return -1;
    }
    FRESH(ctx);
    d = smb2_opendir(ctx, norm);
    if (!d) {
        set_err(err, ecap, map_op(ctx, -EIO));
        sign_out(ctx);
        free(all);
        return -1;
    }
    while ((ent = smb2_readdir(ctx, d)) != NULL) {
        if (!entry_ok(ent->name)) continue;
        if (ent->st.smb2_type != SMB2_TYPE_DIRECTORY && ent->st.smb2_type != SMB2_TYPE_FILE) continue;
        if (n >= cap) {
            extra = 1;
            continue;
        }
        memset(&all[n], 0, sizeof all[n]);
        snprintf(all[n].name, sizeof all[n].name, "%s", ent->name);
        all[n].is_dir = ent->st.smb2_type == SMB2_TYPE_DIRECTORY;
        all[n].size = all[n].is_dir ? 0 : ent->st.smb2_size;
        all[n].mtime = (int64_t)ent->st.smb2_mtime;
        n++;
    }
    smb2_closedir(ctx, d);
    sign_out(ctx);
    qsort(all, (size_t)n, sizeof *all, entry_cmp);
    if (n > max || extra) {
        if (more) *more = 1;
        if (n > max) n = max;
    }
    memcpy(out, all, (size_t)n * sizeof *all);
    free(all);
    return n;
}

int msmb_stat(const char *id, const char *rel, msmb_entry_t *out, char *err, size_t ecap) {
    char norm[REL_MAX];
    rec_t r;
    struct smb2_context *ctx;
    struct smb2_stat_64 st;
    const char *base;
    int rc;
    if (!out) {
        set_err(err, ecap, "failed");
        return -1;
    }
    if (rel_arg(rel, norm, sizeof norm, err, ecap) != 0) return -1;
    ctx = open_saved(id, &r, REPLY_TIMEOUT_S, err, ecap);
    wipe(r.pw, sizeof r.pw);
    if (!ctx) return -1;
    memset(out, 0, sizeof *out);
    if (!norm[0]) { /* the share's top */
        sign_out(ctx);
        out->is_dir = 1;
        return 0;
    }
    memset(&st, 0, sizeof st);
    FRESH(ctx);
    rc = smb2_stat(ctx, norm, &st);
    if (rc < 0) {
        set_err(err, ecap, map_op(ctx, rc));
        sign_out(ctx);
        return -1;
    }
    sign_out(ctx);
    base = strrchr(norm, '/');
    snprintf(out->name, sizeof out->name, "%s", base ? base + 1 : norm);
    out->is_dir = st.smb2_type == SMB2_TYPE_DIRECTORY;
    out->size = out->is_dir ? 0 : st.smb2_size;
    out->mtime = (int64_t)st.smb2_mtime;
    return 0;
}

/* Reads [off, off+len) of an open file: how many (short only at its end), or -1 with why. */
static long read_at(struct smb2_context *ctx, struct smb2fh *fh, uint64_t off, uint8_t *buf, size_t len,
                    const char **why) {
    size_t got = 0;
    uint32_t max = smb2_get_max_read_size(ctx);
    if (!max || max > 1024u * 1024u) max = 1024u * 1024u;
    while (got < len) {
        size_t want = len - got;
        int rc;
        if (want > max) want = max;
        FRESH(ctx);
        rc = smb2_pread(ctx, fh, buf + got, (uint32_t)want, off + got);
        if (rc < 0) {
            *why = map_op(ctx, rc);
            return -1;
        }
        if (rc == 0) break;
        got += (size_t)rc;
    }
    return (long)got;
}

long msmb_read(const char *id, const char *rel, uint64_t off, void *buf, size_t len, char *err, size_t ecap) {
    char norm[REL_MAX];
    rec_t r;
    struct smb2_context *ctx;
    struct smb2fh *fh;
    const char *why = "failed";
    long got;
    if (!buf || len > 0x7fffffffu) {
        set_err(err, ecap, "failed");
        return -1;
    }
    if (rel_arg(rel, norm, sizeof norm, err, ecap) != 0) return -1;
    if (!norm[0]) {
        set_err(err, ecap, "not_a_file");
        return -1;
    }
    ctx = open_saved(id, &r, REPLY_TIMEOUT_S, err, ecap);
    wipe(r.pw, sizeof r.pw);
    if (!ctx) return -1;
    FRESH(ctx);
    fh = smb2_open(ctx, norm, O_RDONLY);
    if (!fh) {
        set_err(err, ecap, map_op(ctx, -EIO));
        sign_out(ctx);
        return -1;
    }
    got = len ? read_at(ctx, fh, off, buf, len, &why) : 0;
    if (got < 0) set_err(err, ecap, why);
    if (smb2_get_fd(ctx) >= 0) (void)smb2_close(ctx, fh);
    sign_out(ctx);
    return got;
}

/* ---- serving a package to the installer (127.0.0.1:PS4UPLOAD_MINION_SERVE_PORT) ---- */

#define SERVE_WORKERS 4
#define SERVE_PENDING 8
#define SERVE_CHUNK (256u * 1024u)
#define SERVE_WATCH_MS 5000u  /* how often the clocks are looked at */
#define SERVE_BROKEN_MS 5000u /* a listener failing this long is bound again */
#define REQ_MAX 8192
#define IO_TIMEOUT_S 30

typedef struct {
    pthread_t thr;
    volatile int running;
    int fd; /* the connection it serves, -1 none (under g_srv_mu) */
} sworker_t;

static pthread_mutex_t g_life_mu = PTHREAD_MUTEX_INITIALIZER; /* start and shutdown */
static pthread_cond_t g_srv_cv = PTHREAD_COND_INITIALIZER;
static int g_srv_started;
static volatile int g_srv_stop;
static volatile int g_accept_done;
static pthread_t g_accept_thr;
static sworker_t g_sw[SERVE_WORKERS];
static int g_pending[SERVE_PENDING];
static int g_npending;

static int stopping(void) { return __atomic_load_n(&g_srv_stop, __ATOMIC_ACQUIRE); }

static int send_all(int fd, const void *p, size_t n) {
    const char *c = p;
    while (n) {
        ssize_t k = send(fd, c, n, MSG_NOSIGNAL);
        if (k < 0 && errno == EINTR) continue;
        if (k <= 0) return -1;
        c += k;
        n -= (size_t)k;
    }
    return 0;
}

static int send_head(int fd, const char *status, const char *extra, uint64_t clen, int keep) {
    char h[640];
    int k = snprintf(h, sizeof h,
                     "HTTP/1.1 %s\r\nContent-Type: application/octet-stream\r\nAccept-Ranges: bytes\r\n"
                     "Last-Modified: Wed, 01 Jan 2025 00:00:00 GMT\r\nContent-Length: %llu\r\n%sConnection: %s\r\n\r\n",
                     status, (unsigned long long)clen, extra ? extra : "", keep ? "keep-alive" : "close");
    if (k <= 0 || (size_t)k >= sizeof h) return -1;
    return send_all(fd, h, (size_t)k);
}

/* One HTTP connection's link to the share (kept across its requests, made again after an error). */
typedef struct {
    struct smb2_context *ctx;
    struct smb2fh *fh;
    uint32_t sid;
} slink_t;

static void link_drop(slink_t *l) {
    if (l->ctx) {
        if (l->fh && smb2_get_fd(l->ctx) >= 0) (void)smb2_close(l->ctx, l->fh);
        sign_out(l->ctx); /* frees any handle still open */
    }
    l->ctx = NULL;
    l->fh = NULL;
    l->sid = 0;
}

/* The share signed in to and the file open for session s (a copy of its fields, taken under the
 * lock: the session cannot go while this connection holds a ref). 0, or -1. */
static int link_open(slink_t *l, const sess_t *s) {
    const char *why = NULL;
    if (l->ctx && l->sid == s->id && l->fh) return 0;
    link_drop(l);
    l->ctx = sign_in(&s->r, s->r.s.share, SERVE_TIMEOUT_S, &why);
    if (!l->ctx) return -1;
    FRESH(l->ctx);
    l->fh = smb2_open(l->ctx, s->rel, O_RDONLY);
    if (!l->fh) {
        LOG("serve %08x: the file did not open (%s)", (unsigned)s->id, map_op(l->ctx, -EIO));
        link_drop(l);
        return -1;
    }
    l->sid = s->id;
    return 0;
}

/* [a, b] of the session's file to the connection. 0 when all went, -1 (the connection ends). */
static int send_body(int fd, slink_t *l, sess_t *s, uint64_t a, uint64_t b, uint8_t *buf) {
    uint64_t off = a;
    int tries = 0;
    while (off <= b) {
        size_t want = b - off + 1 > SERVE_CHUNK ? SERVE_CHUNK : (size_t)(b - off + 1);
        const char *why = "failed";
        long got;
        if (stopping() || __atomic_load_n(&s->ended, __ATOMIC_ACQUIRE)) return -1;
        if (link_open(l, s) != 0) {
            got = -1;
        } else {
            got = read_at(l->ctx, l->fh, off, buf, want, &why);
            if (got < 0) LOG("serve %08x: read at %llu failed (%s)", (unsigned)s->id, (unsigned long long)off, why);
        }
        if (got <= 0) {
            /* a dropped link or a server that went away a moment: signed in again, a few times */
            link_drop(l);
            if (got == 0 || ++tries > 3) return -1;
            nap_ms(1000u * (unsigned)tries);
            continue;
        }
        tries = 0;
        if (send_all(fd, buf, (size_t)got) != 0) return -1;
        off += (uint64_t)got;
        pthread_mutex_lock(&g_srv_mu);
        if (off > s->furthest) s->furthest = off;
        s->last_ms = mono_ms();
        pthread_mutex_unlock(&g_srv_mu);
        if ((size_t)got < want) return -1; /* shorter than when the session started */
    }
    return 0;
}

/* A header's value from a request head (case-insensitive name): 1 and val, or 0. */
static int header_val(const char *req, const char *name, char *val, size_t cap) {
    const char *p = strstr(req, "\r\n");
    size_t nl = strlen(name);
    while (p && p[2] && !(p[2] == '\r' && p[3] == '\n')) {
        const char *line = p + 2, *end = strstr(line, "\r\n");
        if (!end) break;
        if ((size_t)(end - line) > nl && strncasecmp(line, name, nl) == 0 && line[nl] == ':') {
            const char *v = line + nl + 1;
            size_t n;
            while (*v == ' ' || *v == '\t') v++;
            n = (size_t)(end - v);
            if (n >= cap) n = cap - 1;
            memcpy(val, v, n);
            val[n] = '\0';
            return 1;
        }
        p = end;
    }
    return 0;
}

/* One request (its head, NUL-terminated): 1 when the connection may carry another. */
static int serve_one(int fd, const char *req, slink_t *l, uint8_t *buf) {
    char method[8], target[600], ver[16], v[128], extra[128];
    uint32_t sid;
    uint64_t a = 0, b = 0, size;
    sess_t *s;
    int head, keep, rr = 0, rc;
    if (sscanf(req, "%7s %599s %15s", method, target, ver) != 3) {
        (void)send_head(fd, "400 Bad Request", NULL, 0, 0);
        return 0;
    }
    keep = strcmp(ver, "HTTP/1.1") == 0;
    if (header_val(req, "Connection", v, sizeof v) && strcasecmp(v, "close") == 0) keep = 0;
    head = strcmp(method, "HEAD") == 0;
    if (!head && strcmp(method, "GET") != 0) {
        (void)send_head(fd, "405 Method Not Allowed", "Allow: GET, HEAD\r\n", 0, 0);
        return 0;
    }
    pthread_mutex_lock(&g_srv_mu);
    s = msmb_target_session(target, &sid) == 0 ? sess_find_locked(sid) : NULL;
    if (s && s->ended) s = NULL;
    if (s) {
        s->refs++;
        s->last_ms = mono_ms();
    }
    pthread_mutex_unlock(&g_srv_mu);
    if (!s) return send_head(fd, "404 Not Found", NULL, 0, keep) == 0 ? keep : 0;
    size = s->size;
    if (header_val(req, "Range", v, sizeof v)) rr = msmb_range_parse(v, size, &a, &b);
    if (rr < 0) {
        snprintf(extra, sizeof extra, "Content-Range: bytes */%llu\r\n", (unsigned long long)size);
        rc = send_head(fd, "416 Range Not Satisfiable", extra, 0, keep) == 0 ? keep : 0;
    } else {
        if (rr == 0) {
            a = 0;
            b = size ? size - 1 : 0;
            rc = send_head(fd, "200 OK", NULL, size, keep);
        } else {
            snprintf(extra, sizeof extra, "Content-Range: bytes %llu-%llu/%llu\r\n", (unsigned long long)a,
                     (unsigned long long)b, (unsigned long long)size);
            rc = send_head(fd, "206 Partial Content", extra, b - a + 1, keep);
        }
        if (rc != 0) rc = 0;
        else if (head || !size) rc = keep;
        else rc = send_body(fd, l, s, a, b, buf) == 0 ? keep : 0;
    }
    pthread_mutex_lock(&g_srv_mu);
    s->refs--;
    s->last_ms = mono_ms();
    pthread_mutex_unlock(&g_srv_mu);
    return rc;
}

static void serve_conn(int fd, uint8_t *buf, char *req) {
    slink_t l;
    size_t rlen = 0;
    struct timeval tv = { IO_TIMEOUT_S, 0 };
    int one = 1;
    memset(&l, 0, sizeof l);
    (void)setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &tv, sizeof tv);
    (void)setsockopt(fd, SOL_SOCKET, SO_SNDTIMEO, &tv, sizeof tv);
    (void)setsockopt(fd, IPPROTO_TCP, TCP_NODELAY, &one, sizeof one);
    while (!stopping()) {
        char *e = NULL;
        size_t used;
        int keep;
        req[rlen] = '\0';
        while ((e = strstr(req, "\r\n\r\n")) == NULL && rlen < REQ_MAX) {
            ssize_t n = recv(fd, req + rlen, REQ_MAX - rlen, 0);
            if (n < 0 && errno == EINTR) continue;
            if (n <= 0) break;
            rlen += (size_t)n;
            req[rlen] = '\0';
        }
        if (!e) break;
        used = (size_t)(e + 4 - req);
        {
            char saved = req[used];
            req[used] = '\0';
            keep = serve_one(fd, req, &l, buf);
            req[used] = saved;
        }
        if (!keep) break;
        memmove(req, req + used, rlen - used);
        rlen -= used;
    }
    link_drop(&l);
}

static void *sworker_main(void *arg) {
    sworker_t *w = arg;
    uint8_t *buf = malloc(SERVE_CHUNK);
    char *req = malloc(REQ_MAX + 1);
    for (;;) {
        int fd = -1;
        pthread_mutex_lock(&g_srv_mu);
        while (!stopping() && g_npending == 0) pthread_cond_wait(&g_srv_cv, &g_srv_mu);
        if (!stopping() && g_npending > 0) {
            fd = g_pending[0];
            memmove(g_pending, g_pending + 1, (size_t)(g_npending - 1) * sizeof g_pending[0]);
            g_npending--;
            w->fd = fd;
        }
        pthread_mutex_unlock(&g_srv_mu);
        if (fd < 0) break;
        if (buf && req) serve_conn(fd, buf, req);
        pthread_mutex_lock(&g_srv_mu);
        w->fd = -1;
        pthread_mutex_unlock(&g_srv_mu);
        close(fd);
    }
    free(buf);
    free(req);
    __atomic_store_n(&w->running, 0, __ATOMIC_RELEASE);
    return NULL;
}

/* The listener on 127.0.0.1 only, or -1. */
static int serve_listen(void) {
    struct sockaddr_in a;
    int one = 1, e, fd = socket(AF_INET, SOCK_STREAM, 0);
    if (fd < 0) return -1;
    (void)setsockopt(fd, SOL_SOCKET, SO_REUSEADDR, &one, sizeof one);
    memset(&a, 0, sizeof a);
    a.sin_family = AF_INET;
    a.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    a.sin_port = htons((uint16_t)PS4UPLOAD_MINION_SERVE_PORT);
    if (bind(fd, (struct sockaddr *)&a, sizeof a) != 0 || listen(fd, SERVE_PENDING) != 0) {
        e = errno;
        close(fd);
        errno = e;
        return -1;
    }
    return fd;
}

/* The listener (arg) is this thread's from here on: after rest mode (a clock gap), or when it keeps
 * failing, it is bound again, as minion_server.c does; only this thread ever closes it. */
static void *saccept_main(void *arg) {
    int lfd = (int)(intptr_t)arg, logged_fail = 0;
    uint64_t err_since = 0, watch_at = mono_ms(), mono_prev = watch_at;
    int64_t real_prev = real_ms();
    while (!stopping()) {
        struct pollfd pf;
        int r, c, broken = 0;
        if (mono_ms() - watch_at >= SERVE_WATCH_MS) {
            uint64_t m = mono_ms();
            int64_t t = real_ms();
            watch_at = m;
            if ((t - real_prev) - (int64_t)(m - mono_prev) > 30000 && lfd >= 0) {
                LOG("serve: resumed (clock gap); binding port %d again", (int)PS4UPLOAD_MINION_SERVE_PORT);
                close(lfd);
                lfd = -1;
            }
            mono_prev = m;
            real_prev = t;
        }
        if (lfd < 0 && (lfd = serve_listen()) < 0) {
            if (!logged_fail++) LOG("serve: 127.0.0.1:%d not bound again (errno %d); retrying", (int)PS4UPLOAD_MINION_SERVE_PORT, errno);
            nap_ms(250);
            continue;
        }
        logged_fail = 0;
        pf.fd = lfd;
        pf.events = POLLIN;
        pf.revents = 0;
        r = poll(&pf, 1, 250);
        pthread_mutex_lock(&g_srv_mu);
        sess_expire_locked(mono_ms());
        pthread_mutex_unlock(&g_srv_mu);
        if (r == 0) {
            err_since = 0;
            continue;
        }
        c = -1;
        if (r < 0) broken = errno != EINTR;
        else if (pf.revents & (POLLERR | POLLHUP | POLLNVAL)) broken = 1;
        else if ((c = accept(lfd, NULL, NULL)) < 0)
            broken = errno != EAGAIN && errno != EWOULDBLOCK && errno != EINTR && errno != ECONNABORTED && errno != EMFILE &&
                     errno != ENFILE && errno != ENOBUFS && errno != ENOMEM;
        if (c < 0) {
            if (broken && !err_since) err_since = mono_ms();
            else if (broken && mono_ms() - err_since >= SERVE_BROKEN_MS) {
                LOG("serve: listener failing; binding again");
                close(lfd);
                lfd = -1;
                err_since = 0;
            }
            nap_ms(50);
            continue;
        }
        err_since = 0;
        pthread_mutex_lock(&g_srv_mu);
        if (g_npending >= SERVE_PENDING) {
            pthread_mutex_unlock(&g_srv_mu);
            close(c);
            continue;
        }
        g_pending[g_npending++] = c;
        pthread_cond_signal(&g_srv_cv);
        pthread_mutex_unlock(&g_srv_mu);
    }
    if (lfd >= 0) close(lfd);
    __atomic_store_n(&g_accept_done, 1, __ATOMIC_RELEASE);
    return NULL;
}

/* The server's threads and its listener: 0, or -1. Under g_life_mu. */
static int srv_start_locked(void) {
    pthread_attr_t attr;
    int i, fd;
    if (g_srv_started) return 0;
    fd = serve_listen();
    if (fd < 0) {
        LOG("serve: 127.0.0.1:%d not bound (errno %d)", (int)PS4UPLOAD_MINION_SERVE_PORT, errno);
        return -1;
    }
    __atomic_store_n(&g_srv_stop, 0, __ATOMIC_RELEASE);
    __atomic_store_n(&g_accept_done, 0, __ATOMIC_RELEASE);
    g_npending = 0;
    if (pthread_attr_init(&attr) != 0) {
        close(fd);
        return -1;
    }
    (void)pthread_attr_setstacksize(&attr, 256 * 1024);
    for (i = 0; i < SERVE_WORKERS; i++) {
        g_sw[i].fd = -1;
        __atomic_store_n(&g_sw[i].running, 1, __ATOMIC_RELEASE);
        if (pthread_create(&g_sw[i].thr, &attr, sworker_main, &g_sw[i]) != 0)
            __atomic_store_n(&g_sw[i].running, 0, __ATOMIC_RELEASE);
    }
    if (pthread_create(&g_accept_thr, &attr, saccept_main, (void *)(intptr_t)fd) != 0) {
        pthread_attr_destroy(&attr);
        __atomic_store_n(&g_srv_stop, 1, __ATOMIC_RELEASE);
        pthread_mutex_lock(&g_srv_mu);
        pthread_cond_broadcast(&g_srv_cv);
        pthread_mutex_unlock(&g_srv_mu);
        for (i = 0; i < SERVE_WORKERS; i++) {
            int k;
            for (k = 0; k < 20 && __atomic_load_n(&g_sw[i].running, __ATOMIC_ACQUIRE); k++) nap_ms(50);
            if (!__atomic_load_n(&g_sw[i].running, __ATOMIC_ACQUIRE)) pthread_join(g_sw[i].thr, NULL);
            else pthread_detach(g_sw[i].thr);
        }
        close(fd);
        return -1;
    }
    pthread_attr_destroy(&attr);
    g_srv_started = 1;
    LOG("serve: listening on 127.0.0.1:%d", (int)PS4UPLOAD_MINION_SERVE_PORT);
    return 0;
}

uint32_t msmb_serve_start(const char *id, const char *rel, char *url, size_t ucap, uint64_t *size, char *err,
                          size_t ecap) {
    char norm[REL_MAX];
    rec_t r;
    struct smb2_context *ctx;
    struct smb2_stat_64 st;
    sess_t *s = NULL;
    uint32_t sid = 0;
    int rc, i;
    if (!url || !ucap) {
        set_err(err, ecap, "failed");
        return 0;
    }
    url[0] = '\0';
    if (rel_arg(rel, norm, sizeof norm, err, ecap) != 0) return 0;
    if (!norm[0]) {
        set_err(err, ecap, "not_a_file");
        return 0;
    }
    ctx = open_saved(id, &r, REPLY_TIMEOUT_S, err, ecap);
    if (!ctx) {
        wipe(&r, sizeof r);
        return 0;
    }
    memset(&st, 0, sizeof st);
    FRESH(ctx);
    rc = smb2_stat(ctx, norm, &st);
    if (rc < 0) set_err(err, ecap, map_op(ctx, rc));
    else if (st.smb2_type != SMB2_TYPE_FILE) set_err(err, ecap, "not_a_file");
    sign_out(ctx);
    if (rc < 0 || st.smb2_type != SMB2_TYPE_FILE) {
        wipe(&r, sizeof r);
        return 0;
    }
    pthread_mutex_lock(&g_life_mu);
    rc = srv_start_locked();
    pthread_mutex_unlock(&g_life_mu);
    if (rc != 0) {
        wipe(&r, sizeof r);
        set_err(err, ecap, "failed");
        return 0;
    }
    pthread_mutex_lock(&g_srv_mu);
    sess_expire_locked(mono_ms());
    for (i = 0; i < MSMB_SERVE_MAX && !s; i++)
        if (!g_sess[i].used) s = &g_sess[i];
    if (s) {
        do {
            if (rnd(&sid, sizeof sid) != 0) sid = (uint32_t)mono_ms() ^ 0x5a5a5a5au;
        } while (!sid || sess_find_locked(sid));
        memset(s, 0, sizeof *s);
        s->used = 1;
        s->id = sid;
        s->r = r;
        memcpy(s->rel, norm, sizeof norm);
        s->size = st.smb2_size;
        s->last_ms = mono_ms();
    }
    pthread_mutex_unlock(&g_srv_mu);
    wipe(&r, sizeof r);
    if (!s) {
        set_err(err, ecap, "busy");
        return 0;
    }
    if (msmb_serve_url(sid, norm, url, ucap) != 0) {
        msmb_serve_stop(sid);
        set_err(err, ecap, "failed");
        return 0;
    }
    if (size) *size = st.smb2_size;
    LOG("serve %08x: %llu bytes", (unsigned)sid, (unsigned long long)st.smb2_size);
    return sid;
}

void msmb_serve_stop(uint32_t session) {
    sess_t *s;
    pthread_mutex_lock(&g_srv_mu);
    s = session ? sess_find_locked(session) : NULL;
    if (s) {
        __atomic_store_n(&s->ended, 1, __ATOMIC_RELEASE);
        if (!s->refs) sess_free_locked(s);
    }
    pthread_mutex_unlock(&g_srv_mu);
}

uint64_t msmb_serve_read(uint32_t session) {
    sess_t *s;
    uint64_t v = 0;
    pthread_mutex_lock(&g_srv_mu);
    s = session ? sess_find_locked(session) : NULL;
    if (s) v = s->furthest;
    pthread_mutex_unlock(&g_srv_mu);
    return v;
}

void msmb_shutdown(void) {
    int i, k;
    pthread_mutex_lock(&g_life_mu);
    if (g_srv_started) {
        __atomic_store_n(&g_srv_stop, 1, __ATOMIC_RELEASE);
        pthread_mutex_lock(&g_srv_mu);
        for (i = 0; i < SERVE_WORKERS; i++)
            if (g_sw[i].fd >= 0) shutdown(g_sw[i].fd, SHUT_RDWR);
        pthread_cond_broadcast(&g_srv_cv);
        pthread_mutex_unlock(&g_srv_mu);
        for (k = 0; k < 20 && !__atomic_load_n(&g_accept_done, __ATOMIC_ACQUIRE); k++) nap_ms(100);
        if (__atomic_load_n(&g_accept_done, __ATOMIC_ACQUIRE)) pthread_join(g_accept_thr, NULL);
        else pthread_detach(g_accept_thr);
        /* A worker in the middle of a read from the share ends within one answer's time limit
         * (SERVE_TIMEOUT_S, polled each second by libsmb2). */
        for (i = 0; i < SERVE_WORKERS; i++) {
            for (k = 0; k < (SERVE_TIMEOUT_S + 2) * 10 && __atomic_load_n(&g_sw[i].running, __ATOMIC_ACQUIRE); k++)
                nap_ms(100);
            if (!__atomic_load_n(&g_sw[i].running, __ATOMIC_ACQUIRE)) pthread_join(g_sw[i].thr, NULL);
            else {
                LOG("serve: worker %d still busy at the stop; left to finish", i);
                pthread_detach(g_sw[i].thr);
            }
        }
        pthread_mutex_lock(&g_srv_mu);
        for (i = 0; i < g_npending; i++) close(g_pending[i]);
        g_npending = 0;
        pthread_mutex_unlock(&g_srv_mu);
        g_srv_started = 0;
    }
    pthread_mutex_lock(&g_srv_mu);
    for (i = 0; i < MSMB_SERVE_MAX; i++)
        if (g_sess[i].used && !g_sess[i].refs) sess_free_locked(&g_sess[i]);
    pthread_mutex_unlock(&g_srv_mu);
    pthread_mutex_unlock(&g_life_mu);
}

/* ---- the PS4's missing calls, for libsmb2 (third_party/libsmb2/config.h renames them) ---- */

#ifdef __ORBIS__
int sceKernelLoadStartModule(const char *path, size_t argc, const void *argv, uint32_t flags, void *opt, int *res);
int sceKernelDlsym(int handle, const char *symbol, void **addr);

void msmb_ps4_random_buf(void *buf, size_t n);
int msmb_ps4_getaddrinfo(const char *node, const char *service, const struct addrinfo *hints, struct addrinfo **res);
void msmb_ps4_freeaddrinfo(struct addrinfo *ai);
int msmb_ps4_getlogin_r(char *buf, int len);
ssize_t msmb_ps4_writev(int fd, const struct iovec *iov, int cnt);
ssize_t msmb_ps4_readv(int fd, const struct iovec *iov, int cnt);
int msmb_ps4_gethostname(char *name, size_t len);
int msmb_ps4_select(int n, fd_set *r, fd_set *w, fd_set *e, struct timeval *t);

void msmb_ps4_random_buf(void *buf, size_t n) {
    if (rnd(buf, n) == 0) return;
    /* kern.arandom failed (never seen): never leave the NTLM challenge or a nonce as zeros */
    {
        uint8_t *p = buf;
        size_t i;
        LOG("kern.arandom failed; a weaker source is used");
        for (i = 0; i < n; i++) p[i] = (uint8_t)(random() ^ (long)(mono_ms() >> (i & 7)));
    }
}

/* A name through Sony's resolver (libSceNet, looked up when first needed: a firmware without it
 * gives "unreachable", never a failed start). 0 and the IPv4 address, or -1. Not tested on a PS4
 * yet. */
static int resolve_name(const char *name, struct in_addr *out) {
    static pthread_mutex_t mu = PTHREAD_MUTEX_INITIALIZER;
    static int state; /* 0 not yet, 1 ready, -1 none */
    static int (*pool_create)(const char *, int, int);
    static int (*pool_destroy)(int);
    static int (*res_create)(const char *, int, int);
    static int (*res_ntoa)(int, const char *, struct in_addr *, int, int, int);
    static int (*res_destroy)(int);
    int pool, rid, rc = -1;
    pthread_mutex_lock(&mu);
    if (state == 0) {
        static const char *const paths[] = { "/system/common/lib/libSceNet.sprx", "/system/priv/lib/libSceNet.sprx" };
        size_t i;
        int h = -1;
        void *p;
        state = -1;
        for (i = 0; i < sizeof paths / sizeof paths[0] && h < 0; i++)
            h = sceKernelLoadStartModule(paths[i], 0, NULL, 0, NULL, NULL);
        if (h >= 0) {
#define SYM(var, nm) (sceKernelDlsym(h, nm, &p) == 0 && p ? (memcpy(&var, &p, sizeof p), 1) : 0)
            if (SYM(pool_create, "sceNetPoolCreate") && SYM(pool_destroy, "sceNetPoolDestroy") &&
                SYM(res_create, "sceNetResolverCreate") && SYM(res_ntoa, "sceNetResolverStartNtoa") &&
                SYM(res_destroy, "sceNetResolverDestroy"))
                state = 1;
#undef SYM
        }
        if (state != 1) LOG("names: the system's resolver is not there (0x%x); only addresses work", (unsigned)h);
    }
    pthread_mutex_unlock(&mu);
    if (state != 1) return -1;
    pool = pool_create("ps4u_smb", 4 * 1024, 0);
    if (pool < 0) return -1;
    rid = res_create("ps4u_smb", pool, 0);
    if (rid >= 0) {
        struct in_addr a;
        memset(&a, 0, sizeof a);
        if (res_ntoa(rid, name, &a, 0, 0, 0) >= 0 && a.s_addr != 0) {
            *out = a;
            rc = 0;
        }
        (void)res_destroy(rid);
    }
    (void)pool_destroy(pool);
    return rc;
}

typedef struct {
    struct addrinfo ai;
    struct sockaddr_storage ss;
} ai_block_t;

int msmb_ps4_getaddrinfo(const char *node, const char *service, const struct addrinfo *hints, struct addrinfo **res) {
    ai_block_t *b;
    unsigned long port = 0;
    struct in_addr v4;
    struct in6_addr v6;
    int fam = 0;
    (void)hints;
    *res = NULL;
    if (!node) return EAI_NONAME;
    if (service) {
        const char *p = service;
        if (!*p) return EAI_SERVICE;
        for (; *p; p++) {
            if (*p < '0' || *p > '9') return EAI_SERVICE;
            port = port * 10 + (unsigned long)(*p - '0');
            if (port > 65535) return EAI_SERVICE;
        }
    }
    if (inet_pton(AF_INET, node, &v4) == 1) fam = AF_INET;
    else if (inet_pton(AF_INET6, node, &v6) == 1) fam = AF_INET6;
    else if (resolve_name(node, &v4) == 0) fam = AF_INET;
    else return EAI_NONAME;
    b = calloc(1, sizeof *b);
    if (!b) return EAI_MEMORY;
    b->ai.ai_family = fam;
    b->ai.ai_socktype = SOCK_STREAM;
    b->ai.ai_protocol = IPPROTO_TCP;
    b->ai.ai_addr = (struct sockaddr *)&b->ss;
    if (fam == AF_INET) {
        struct sockaddr_in *sin = (struct sockaddr_in *)&b->ss;
        sin->sin_len = sizeof *sin;
        sin->sin_family = AF_INET;
        sin->sin_port = htons((uint16_t)port);
        sin->sin_addr = v4;
        b->ai.ai_addrlen = sizeof *sin;
    } else {
        struct sockaddr_in6 *sin6 = (struct sockaddr_in6 *)&b->ss;
        sin6->sin6_len = sizeof *sin6;
        sin6->sin6_family = AF_INET6;
        sin6->sin6_port = htons((uint16_t)port);
        sin6->sin6_addr = v6;
        b->ai.ai_addrlen = sizeof *sin6;
    }
    *res = &b->ai;
    return 0;
}

void msmb_ps4_freeaddrinfo(struct addrinfo *ai) {
    while (ai) {
        struct addrinfo *next = ai->ai_next;
        free(ai); /* ai is the start of its ai_block_t */
        ai = next;
    }
}

int msmb_ps4_getlogin_r(char *buf, int len) {
    (void)buf;
    (void)len;
    return ENOENT;
}

ssize_t msmb_ps4_writev(int fd, const struct iovec *iov, int cnt) {
    ssize_t total = 0;
    int i;
    for (i = 0; i < cnt; i++) {
        size_t done = 0;
        while (done < iov[i].iov_len) {
            ssize_t k = send(fd, (const char *)iov[i].iov_base + done, iov[i].iov_len - done, MSG_NOSIGNAL);
            if (k < 0 && errno == EINTR) continue;
            if (k <= 0) return total > 0 ? total : k; /* EAGAIN after some: the caller sends the rest later */
            done += (size_t)k;
            total += k;
        }
    }
    return total;
}

ssize_t msmb_ps4_readv(int fd, const struct iovec *iov, int cnt) {
    int i;
    for (i = 0; i < cnt; i++)
        if (iov[i].iov_len) return recv(fd, iov[i].iov_base, iov[i].iov_len, 0); /* a short read is allowed */
    return 0;
}

int msmb_ps4_gethostname(char *name, size_t len) {
    (void)name;
    (void)len;
    errno = ENOSYS;
    return -1;
}

int msmb_ps4_select(int n, fd_set *r, fd_set *w, fd_set *e, struct timeval *t) {
    (void)n;
    (void)r;
    (void)w;
    (void)e;
    (void)t;
    errno = ENOSYS;
    return -1;
}
#endif /* __ORBIS__ */

#endif /* !MINION_SMB_HOST_TEST */
