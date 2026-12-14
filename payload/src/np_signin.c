/* See np_signin.h. The logic is host-tested with a fake registry and temporary folders
 * (tests/np_signin_selftest.c); the console's table is at the end. */
#include "np_signin.h"

#include <errno.h>
#include <fcntl.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

#include "apps.h"
#include "config.h"

typedef struct {
    uint32_t base; /* slot 1's key; slot n adds (n - 1) * 0x10000 */
    uint8_t width; /* 0 = int, else the fixed string width the sign-in payload writes */
} np_key_t;

/* write_registry_state() of the sign-in payload, in its order (names from its source). */
static const np_key_t NP_KEYS[] = {
    {125830656u, 65}, /* REG_KEY_EMAIL (sign-in id) */
    {125874188u, 17}, /* REG_KEY_ONLINE_ID (0x0780B00C) */
    {125874183u, 17}, /* REG_KEY_NP_ENV (0x0780B007) */
    {125874190u, 3},  /* REG_KEY_COUNTRY */
    {125874191u, 6},  /* REG_KEY_LANGUAGE */
    {125874192u, 36}, /* REG_KEY_LOCALE */
    {125874189u, 65}, /* REG_KEY_EXT_0x1100 (np id) */
    {125874193u, 11}, /* REG_KEY_EXT_0x1141 (date of birth) */
    {125874195u, 65}, /* REG_KEY_EXT_0x114C */
    {125830144u, 0},  /* REG_KEY_FLAG_1 */
    {125831424u, 0},  /* REG_KEY_FLAG_3 */
    {125831168u, 0},  /* REG_KEY_FLAG_2 (login_flag, 0x07800800) */
    {125832960u, 0},  /* REG_KEY_FLAG_5C */
    {125874194u, 0},  /* REG_KEY_FIELD_1F4 (age) */
    {125874185u, 0},  /* REG_KEY_SIGNIN_FLAG (sub account) */
    {125874186u, 0},  /* REG_KEY_FIELD_1FC (offline adult) */
    {125830912u, 0},  /* REG_KEY_NP_0xA4 */
    {125831936u, 0},  /* REG_KEY_NP_0xB4 */
    {125832704u, 0},  /* REG_KEY_NP_0xD0 */
    {125882625u, 0},  /* REG_KEY_NP_0xD4 */
    {125854723u, 0},  /* REG_KEY_NP_0xDC */
    {125833216u, 0},  /* REG_KEY_NP_0xF4 */
};
#define NP_KEY_COUNT (sizeof(NP_KEYS) / sizeof(NP_KEYS[0]))
#define NP_STR_MAX 65
#define K_ONLINE_ID 125874188u
#define K_DOB 125874193u
#define K_SUB 125874185u
#define K_ADULT 125874186u
#define K_AGE 125874194u
#define HEADER "ps4upload-np-backup 1"
/* A file row holds up to NP_FILE_MAX bytes as hex. */
#define LINE_MAX_BYTES (NP_FILE_MAX * 2 + 64)

static const char *const FILE_NAMES[NP_FILE_COUNT] = {"auth_dat", "config_dat", "account_dat", "token_dat"};

static int put(char *out, size_t cap, size_t *at, const char *fmt, ...) __attribute__((format(printf, 4, 5)));
static int put(char *out, size_t cap, size_t *at, const char *fmt, ...) {
    va_list ap;
    int n;
    va_start(ap, fmt);
    n = vsnprintf(out + *at, cap - *at, fmt, ap);
    va_end(ap);
    if (n < 0 || (size_t)n >= cap - *at) return -1;
    *at += (size_t)n;
    return 0;
}

static int refuse(char *out, size_t cap, size_t *out_len, const char *err) {
    size_t at = 0;
    if (put(out, cap, &at, "{\"ok\":false,\"err\":\"%s\"}", err) != 0) return -1;
    *out_len = at;
    return 0;
}

/* 0: auth.dat, 1: config.dat (system home); 2: account.dat, 3: token.dat (user home). */
static void file_path(const np_env_t *env, char *out, size_t cap, uint32_t uid, int which) {
    switch (which) {
    case 0: snprintf(out, cap, "%s/%x/np/auth.dat", env->sys_home, uid); break;
    case 1: snprintf(out, cap, "%s/%x/config.dat", env->sys_home, uid); break;
    case 2: snprintf(out, cap, "%s/%x/np/account.dat", env->user_home, uid); break;
    default: snprintf(out, cap, "%s/%x/np/token.dat", env->user_home, uid); break;
    }
}

static void backup_path(const np_env_t *env, char *out, size_t cap, uint32_t uid) {
    snprintf(out, cap, "%s/0x%08X.txt", env->backup_dir, uid);
}

/* The slot from the body (1..16) and its user id; 0, or the refusal already written (1), or -1. */
static int slot_user(const np_env_t *env, const char *body, size_t len, unsigned *slot, uint32_t *uid, char *out,
                     size_t cap, size_t *out_len) {
    long long s = 0;
    int32_t u = 0;
    if (apps_json_int(body, len, "slot", &s) != 0 || s < 1 || s > (long long)ACC_SLOTS)
        return refuse(out, cap, out_len, "bad_request") == 0 ? 1 : -1;
    if (env->reg->get_int(acc_key(ACC_USER_ID, (unsigned)s), &u) != 0 || u <= 0)
        return refuse(out, cap, out_len, "no_user") == 0 ? 1 : -1;
    *slot = (unsigned)s;
    *uid = (uint32_t)u;
    return 0;
}

static void hex_out(FILE *f, const uint8_t *p, size_t n) {
    size_t i;
    for (i = 0; i < n; i++) fprintf(f, "%02x", p[i]);
}

static int nib(char c) {
    if (c >= '0' && c <= '9') return c - '0';
    if (c >= 'a' && c <= 'f') return c - 'a' + 10;
    if (c >= 'A' && c <= 'F') return c - 'A' + 10;
    return -1;
}

/* Up to cap bytes of hex, ending at the line's end; -1 on a bad digit, odd length or overflow. */
static long hex_in(const char *s, uint8_t *out, size_t cap) {
    size_t n = 0;
    while (s[0] && s[0] != '\n') {
        int hi = nib(s[0]), lo = s[1] ? nib(s[1]) : -1;
        if (hi < 0 || lo < 0 || n >= cap) return -1;
        out[n++] = (uint8_t)((hi << 4) | lo);
        s += 2;
    }
    return (long)n;
}

/* The whole file: its size, -1 when absent, -2 when unreadable or bigger than NP_FILE_MAX. */
static long read_whole(const char *path, uint8_t *buf, size_t cap) {
    int fd = open(path, O_RDONLY | O_NOFOLLOW);
    long total = 0;
    if (fd < 0) return errno == ENOENT ? -1 : -2;
    for (;;) {
        ssize_t n = read(fd, buf + total, cap - (size_t)total);
        if (n < 0) {
            close(fd);
            return -2;
        }
        if (n == 0) break;
        total += n;
        if ((size_t)total == cap) {
            char extra;
            n = read(fd, &extra, 1);
            close(fd);
            return n == 0 ? total : -2;
        }
    }
    close(fd);
    return total;
}

/* Written whole to <path>.ps4upload-tmp, on disk, then renamed over path. */
static int write_whole(const char *path, const uint8_t *data, size_t n, int mode) {
    char tmp[200];
    int fd, ok;
    size_t done = 0;
    snprintf(tmp, sizeof tmp, "%s.ps4upload-tmp", path);
    unlink(tmp);
    fd = open(tmp, O_WRONLY | O_CREAT | O_TRUNC | O_NOFOLLOW, mode);
    if (fd < 0) return -1;
    while (done < n) {
        ssize_t w = write(fd, data + done, n - done);
        if (w <= 0) break;
        done += (size_t)w;
    }
    ok = done == n && fsync(fd) == 0;
    if (close(fd) != 0) ok = 0;
    if (!ok || rename(tmp, path) != 0) {
        unlink(tmp);
        return -1;
    }
    return 0;
}

/* The registry rows of one slot's offset: "i <key> <ok> <value>" / "s <key> <ok> <hex of width>". */
static void write_rows(const np_env_t *env, FILE *f, unsigned slot) {
    size_t k;
    for (k = 0; k < NP_KEY_COUNT; k++) {
        uint32_t key = acc_key(NP_KEYS[k].base, slot);
        if (NP_KEYS[k].width == 0) {
            int32_t v = 0;
            int ok = env->reg->get_int(key, &v) == 0;
            fprintf(f, "i %u %d %d\n", (unsigned)key, ok, ok ? (int)v : 0);
        } else {
            char buf[NP_STR_MAX + 1];
            int ok;
            memset(buf, 0, sizeof buf);
            ok = env->reg->get_str(key, buf, NP_KEYS[k].width) == 0;
            if (!ok) memset(buf, 0, sizeof buf);
            fprintf(f, "s %u %d ", (unsigned)key, ok);
            hex_out(f, (const uint8_t *)buf, NP_KEYS[k].width);
            fputc('\n', f);
        }
    }
}

/* A new private file (0600: the backup holds sign-in data) for writing: a stale one is removed
 * first, and a link in its place is never followed. */
static FILE *create_private(const char *path) {
    FILE *f;
    int fd;
    (void)unlink(path);
    fd = open(path, O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW, 0600);
    if (fd < 0) return NULL;
    f = fdopen(fd, "w");
    if (!f) close(fd);
    return f;
}

static int close_synced(FILE *f) {
    /* ferror: a write that failed earlier (a full drive) is not forgotten by a later one that fit */
    int ok = fflush(f) == 0 && !ferror(f) && fsync(fileno(f)) == 0;
    return (fclose(f) == 0 && ok) ? 0 : -1;
}

/* A slot's rows added to an existing backup, once: written whole to a copy, then renamed. */
static int add_slot(const np_env_t *env, const char *path, unsigned slot) {
    char tmp[200];
    FILE *in, *outf;
    char *line;
    int has = 0, rc = 0;
    if (slot <= 1) return 0; /* slot 1's rows are always the first section */
    in = fopen(path, "r");
    if (!in) return -1;
    snprintf(tmp, sizeof tmp, "%s.tmp", path);
    outf = create_private(tmp);
    line = malloc(LINE_MAX_BYTES);
    if (!outf || !line) {
        if (outf) fclose(outf);
        free(line);
        fclose(in);
        unlink(tmp);
        return -1;
    }
    while (fgets(line, LINE_MAX_BYTES, in)) {
        unsigned s = 0;
        if (sscanf(line, "slot %u", &s) == 1 && s == slot) has = 1;
        if (fputs(line, outf) == EOF) rc = -1;
    }
    free(line);
    fclose(in);
    if (rc == 0 && !has) {
        fprintf(outf, "slot %u\n", slot);
        write_rows(env, outf, slot);
    }
    if (close_synced(outf) != 0) rc = -1;
    if (rc == 0 && !has && rename(tmp, path) != 0) rc = -1;
    if (rc != 0 || has) unlink(tmp);
    return rc;
}

/* 0 with *created, or -1. */
static int take_backup(const np_env_t *env, unsigned slot, uint32_t uid, int *created) {
    char path[200], tmp[208], fp[200];
    struct stat st;
    FILE *f;
    uint8_t *buf;
    int which, rc = 0;
    *created = 0;
    backup_path(env, path, sizeof path, uid);
    /* The first backup is the state from before any sign-in: never replaced. */
    if (stat(path, &st) == 0) return add_slot(env, path, slot);
    mkdir(env->backup_dir, 0700);
    snprintf(tmp, sizeof tmp, "%s.tmp", path);
    f = create_private(tmp);
    if (!f) return -1;
    fprintf(f, HEADER "\nuid %u\nslot 1\n", (unsigned)uid);
    write_rows(env, f, 1);
    if (slot > 1) {
        fprintf(f, "slot %u\n", slot);
        write_rows(env, f, slot);
    }
    buf = malloc(NP_FILE_MAX);
    if (!buf) rc = -1;
    for (which = 0; rc == 0 && which < NP_FILE_COUNT; which++) {
        long n;
        file_path(env, fp, sizeof fp, uid, which);
        n = read_whole(fp, buf, NP_FILE_MAX);
        if (n == -2) {
            fprintf(stderr, "[np] %s: unreadable, no backup taken\n", fp);
            rc = -1;
            break;
        }
        fprintf(f, "f %d %d ", which, n >= 0);
        if (n > 0) hex_out(f, buf, (size_t)n);
        fputc('\n', f);
    }
    free(buf);
    if (close_synced(f) != 0) rc = -1;
    if (rc == 0 && rename(tmp, path) != 0) rc = -1;
    if (rc != 0) {
        unlink(tmp);
        return -1;
    }
    *created = 1;
    return 0;
}

/* Whether a backup exists, and the first slot after slot 1 it holds (1 when only slot 1). */
static int backup_info(const np_env_t *env, uint32_t uid, unsigned *slot) {
    char path[200], line[64];
    FILE *f;
    unsigned s;
    int bol = 1; /* the chunk starts a line: a long row comes in several, only its start counts */
    *slot = 0;
    backup_path(env, path, sizeof path, uid);
    f = fopen(path, "r");
    if (!f) return 0;
    while (fgets(line, sizeof line, f)) {
        int start = bol;
        bol = strchr(line, '\n') != NULL;
        if (!start) continue;
        if (line[0] == 'f') break;
        if (sscanf(line, "slot %u", &s) == 1) *slot = s;
    }
    fclose(f);
    return 1;
}

/* A file's text as a JSON string body (only printable ASCII is ever in it; newlines as \n). */
static int put_text(char *out, size_t cap, size_t *at, const char *path) {
    FILE *f = fopen(path, "r");
    int c;
    if (!f) return -1;
    while ((c = fgetc(f)) != EOF) {
        if (*at + 3 >= cap) {
            fclose(f);
            return -1;
        }
        if (c == '\n') {
            out[(*at)++] = '\\';
            out[(*at)++] = 'n';
        } else if (c >= 0x20 && c <= 0x7e && c != '"' && c != '\\') {
            out[(*at)++] = (char)c;
        }
    }
    fclose(f);
    out[*at] = 0;
    return 0;
}

int np_backup_json(const np_env_t *env, const char *body, size_t len, char *out, size_t cap, size_t *out_len) {
    unsigned slot = 0, bslot;
    uint32_t uid = 0;
    int32_t fg = 0;
    uint8_t id[8];
    int created = 0, r, i, any = 0;
    size_t at = 0, mark;
    char path[200];
    r = slot_user(env, body, len, &slot, &uid, out, cap, out_len);
    if (r != 0) return r < 0 ? -1 : 0;
    /* The sign-in payload acts on the foreground user: a backup of anyone else would not help. */
    if (env->foreground(&fg) != 0 || fg <= 0 || (uint32_t)fg != uid) return refuse(out, cap, out_len, "not_foreground");
    /* It also stops for a user without an account id ("Not activated!"). */
    if (env->reg->get_bin(acc_key(ACC_ACCOUNT_ID, slot), id, sizeof id) != 0) return refuse(out, cap, out_len, "not_activated");
    for (i = 0; i < 8; i++) any |= id[i];
    if (!any) return refuse(out, cap, out_len, "not_activated");
    if (take_backup(env, slot, uid, &created) != 0) return refuse(out, cap, out_len, "io");
    (void)backup_info(env, uid, &bslot);
    fprintf(stderr, "[np] slot %u (user %u): backup %s\n", slot, (unsigned)uid, created ? "taken" : "kept");
    if (put(out, cap, &at, "{\"ok\":true,\"slot\":%u,\"user_id\":%u,\"created\":%s,\"text\":\"", slot, (unsigned)uid,
            created ? "true" : "false") != 0)
        return -1;
    /* The backup's text, for the computer to keep a copy; "" when it does not fit the reply. */
    mark = at;
    backup_path(env, path, sizeof path, uid);
    if (put_text(out, cap > 64 ? cap - 64 : 0, &at, path) != 0) at = mark;
    if (put(out, cap, &at, "\"}") != 0) return -1;
    *out_len = at;
    return 0;
}

static const np_key_t *key_for(uint32_t key, unsigned slot) {
    size_t k;
    for (k = 0; k < NP_KEY_COUNT; k++)
        if (key == acc_key(NP_KEYS[k].base, slot)) return &NP_KEYS[k]; /* the section's own slot only */
    return NULL;
}

/* Puts one registry row back and reads it back: 1 written, 0 skipped, -1 failed. */
static int restore_row(const np_env_t *env, const char *line, unsigned slot) {
    unsigned key = 0;
    int ok = 0, used = 0;
    const np_key_t *nk;
    if (sscanf(line + 2, "%u %d %n", &key, &ok, &used) < 2) return -1;
    nk = key_for((uint32_t)key, slot);
    if (!nk || (line[0] == 'i') != (nk->width == 0)) return -1;
    /* Not readable before: there is no value to put back, and writing one would invent it. */
    if (!ok) return 0;
    if (line[0] == 'i') {
        int v = 0;
        int32_t back = 0;
        if (sscanf(line + 2 + used, "%d", &v) != 1) return -1;
        /* As it was already: nothing to put back, and the PS4 refuses to write some of them. */
        if (env->reg->get_int((uint32_t)key, &back) == 0 && back == v) return 1;
        if (env->reg->set_int((uint32_t)key, v) != 0) return -1;
        if (env->reg->get_int((uint32_t)key, &back) != 0 || back != v) return -1;
    } else {
        char s[NP_STR_MAX + 1], back[NP_STR_MAX + 1];
        memset(s, 0, sizeof s);
        memset(back, 0, sizeof back);
        if (hex_in(line + 2 + used, (uint8_t *)s, nk->width) != (long)nk->width) return -1;
        if (env->reg->get_str((uint32_t)key, back, nk->width) == 0 && strncmp(s, back, nk->width) == 0) return 1;
        memset(back, 0, sizeof back);
        if (env->reg->set_str((uint32_t)key, s, nk->width) != 0) return -1;
        if (env->reg->get_str((uint32_t)key, back, nk->width) != 0 || strncmp(s, back, nk->width) != 0) return -1;
    }
    return 1;
}

/* Whether the file at `path` is exactly these bytes. */
static int same_file(const char *path, const uint8_t *data, size_t n) {
    uint8_t *now = malloc(NP_FILE_MAX);
    int same;
    if (!now) return 0;
    same = read_whole(path, now, NP_FILE_MAX) == (long)n && memcmp(now, data, n) == 0;
    free(now);
    return same;
}

static int restore_file(const np_env_t *env, const char *line, uint32_t uid, uint8_t *bin, int *seen) {
    int which = -1, present = 0, used = 0;
    long n;
    char fp[200];
    if (sscanf(line + 2, "%d %d %n", &which, &present, &used) < 2 || which < 0 || which >= NP_FILE_COUNT) return -1;
    *seen |= 1 << which;
    file_path(env, fp, sizeof fp, uid, which);
    if (!present) /* it was not there before: the sign-in made it */
        return (unlink(fp) == 0 || errno == ENOENT) ? 1 : -1;
    n = hex_in(line + 2 + used, bin, NP_FILE_MAX);
    if (n < 0) return -1;
    if (same_file(fp, bin, (size_t)n)) return 1; /* the sign-in never wrote it */
    return write_whole(fp, bin, (size_t)n, 0644) == 0 ? 1 : -1;
}

/* The online id slot `slot` has now ("" when it cannot be read). */
static void online_id_now(const np_env_t *env, unsigned slot, char out[NP_STR_MAX + 1]) {
    memset(out, 0, NP_STR_MAX + 1);
    if (env->reg->get_str(acc_key(K_ONLINE_ID, slot), out, 17) != 0) memset(out, 0, NP_STR_MAX + 1);
}

/* A sign-in of another slot's user writes slot 1's rows too, so every backup holds them. They are
 * this one's to put back only while slot 1 still has what this sign-in wrote there (the same online
 * id as the user's own slot), or already has the backup's (a restore that stopped half way). Else
 * slot 1 has changed hands since, and its rows here would bring back somebody's old sign-in. */
static int slot1_is_ours(const np_env_t *env, FILE *f, char *line, unsigned slot) {
    char now[NP_STR_MAX + 1], own[NP_STR_MAX + 1], was[NP_STR_MAX + 1];
    int ok = 0, used = 0, found = 0;
    unsigned key = 0;
    if (slot <= 1) return 1;
    online_id_now(env, 1, now);
    online_id_now(env, slot, own);
    if (strcmp(now, own) == 0) return 1;
    memset(was, 0, sizeof was);
    while (!found && fgets(line, LINE_MAX_BYTES, f)) {
        if (line[0] != 's' || sscanf(line, "s %u %d %n", &key, &ok, &used) < 2 || key != acc_key(K_ONLINE_ID, 1)) continue;
        found = ok && hex_in(line + used, (uint8_t *)was, 17) == 17;
        break;
    }
    rewind(f);
    return found && strcmp(now, was) == 0;
}

int np_restore_json(const np_env_t *env, const char *body, size_t len, char *out, size_t cap, size_t *out_len) {
    unsigned slot = 0, row_slot = 0;
    uint32_t uid = 0, file_uid = 0;
    int written = 0, failed = 0, skipped = 0, header = 0, seen = 0, r, ours;
    char path[200], done[216]; /* path + ".restored" */
    char *line;
    uint8_t *bin;
    FILE *f;
    size_t at = 0;
    r = slot_user(env, body, len, &slot, &uid, out, cap, out_len);
    if (r != 0) return r < 0 ? -1 : 0;
    backup_path(env, path, sizeof path, uid);
    f = fopen(path, "r");
    if (!f) return refuse(out, cap, out_len, "no_backup");
    line = malloc(LINE_MAX_BYTES);
    bin = malloc(NP_FILE_MAX);
    if (!line || !bin) {
        free(line);
        free(bin);
        fclose(f);
        return refuse(out, cap, out_len, "io");
    }
    ours = slot1_is_ours(env, f, line, slot);
    if (!ours) fprintf(stderr, "[np] slot 1 changed since: its values are left alone\n");
    while (fgets(line, LINE_MAX_BYTES, f)) {
        size_t n = strlen(line);
        /* Every row ends in a newline: without one the file was cut here. Stop and keep it. */
        if (n == 0 || line[n - 1] != '\n') {
            failed++;
            break;
        }
        if (strncmp(line, HEADER "\n", sizeof(HEADER)) == 0) {
            header = 1;
        } else if (sscanf(line, "uid %u", &file_uid) == 1) {
            if (file_uid != uid) break;
        } else if (sscanf(line, "slot %u", &row_slot) == 1) {
            if (row_slot < 1 || row_slot > ACC_SLOTS) break;
        } else if (header && file_uid == uid && row_slot >= 1 && (line[0] == 'i' || line[0] == 's') && line[1] == ' ') {
            /* Only slot 1's rows and the user's own slot's are this restore's: a section for any
             * other slot (a backup from when the user id sat elsewhere) would write over the user
             * who is there now. */
            r = (row_slot == 1 ? !ours : row_slot != slot) ? 0 : restore_row(env, line, row_slot);
            if (r > 0) written++;
            else if (r < 0) {
                failed++;
                fprintf(stderr, "[np] restore: setting %.12s was not put back\n", line + 2); /* its number only */
            } else skipped++;
        } else if (header && file_uid == uid && line[0] == 'f' && line[1] == ' ') {
            r = restore_file(env, line, uid, bin, &seen);
            if (r > 0) written++;
            else {
                failed++;
                fprintf(stderr, "[np] restore: file %c was not put back (errno %d)\n", line[2], errno);
            }
        }
    }
    fclose(f);
    free(line);
    free(bin);
    if (!header || file_uid != uid) return refuse(out, cap, out_len, "io");
    /* A backup always holds every file row: without them the rest of it is missing. */
    if (seen != (1 << NP_FILE_COUNT) - 1) failed++;
    if (failed == 0) {
        /* Kept, renamed: a later sign-in takes a fresh backup of the state now put back. */
        snprintf(done, sizeof done, "%s.restored", path);
        rename(path, done);
    }
    fprintf(stderr, "[np] slot %u (user %u): restore, %d written, %d failed\n", slot, (unsigned)uid, written, failed);
    /* skipped: values that could not be read before the sign-in, so are left as it wrote them; and
     * slot 1's, when it changed since (slot1_is_ours). */
    if (put(out, cap, &at, "{\"ok\":%s,%s\"slot\":%u,\"user_id\":%u,\"written\":%d,\"failed\":%d,\"skipped\":%d}",
            failed ? "false" : "true", failed ? "\"err\":\"io\"," : "", slot, (unsigned)uid, written, failed,
            skipped) != 0)
        return -1;
    *out_len = at;
    return 0;
}

static int put_int_or_null(char *out, size_t cap, size_t *at, const char *name, const np_env_t *env, uint32_t key) {
    int32_t v = 0;
    if (env->reg->get_int(key, &v) == 0) return put(out, cap, at, ",\"%s\":%d", name, (int)v);
    return put(out, cap, at, ",\"%s\":null", name);
}

int np_state_json(const np_env_t *env, const char *body, size_t len, char *out, size_t cap, size_t *out_len) {
    unsigned slot = 0, bslot = 0;
    uint32_t uid = 0;
    char online[18], dob[12], fp[200];
    uint8_t id[8];
    struct stat st;
    int r, i, activated = 0, have, files[NP_FILE_COUNT];
    size_t at = 0;
    r = slot_user(env, body, len, &slot, &uid, out, cap, out_len);
    if (r != 0) return r < 0 ? -1 : 0;
    if (env->reg->get_bin(acc_key(ACC_ACCOUNT_ID, slot), id, sizeof id) == 0)
        for (i = 0; i < 8; i++) activated |= id[i];
    memset(online, 0, sizeof online);
    memset(dob, 0, sizeof dob);
    if (env->reg->get_str(acc_key(K_ONLINE_ID, slot), online, 17) != 0) online[0] = 0;
    online[17] = 0;
    if (env->reg->get_str(acc_key(K_DOB, slot), dob, 11) != 0) dob[0] = 0;
    dob[11] = 0;
    /* JSON-safe: an online id is letters, digits, '-' and '_'; a date is digits and '-'. */
    for (i = 0; online[i]; i++)
        if (!((online[i] >= '0' && online[i] <= '9') || (online[i] >= 'a' && online[i] <= 'z') ||
              (online[i] >= 'A' && online[i] <= 'Z') || online[i] == '-' || online[i] == '_'))
            online[i] = '?';
    for (i = 0; dob[i]; i++)
        if (!((dob[i] >= '0' && dob[i] <= '9') || dob[i] == '-')) {
            dob[0] = 0;
            break;
        }
    for (i = 0; i < NP_FILE_COUNT; i++) {
        file_path(env, fp, sizeof fp, uid, i);
        files[i] = stat(fp, &st) == 0;
    }
    have = backup_info(env, uid, &bslot);
    /* Signed in, as far as files and registry say: an online id and the sign-in file. */
    if (put(out, cap, &at,
            "{\"ok\":true,\"slot\":%u,\"user_id\":%u,\"activated\":%s,\"signed_in\":%s,\"online_id\":\"%s\","
            "\"dob\":\"%s\"",
            slot, (unsigned)uid, activated ? "true" : "false", (online[0] && files[0]) ? "true" : "false", online,
            dob) != 0 ||
        put_int_or_null(out, cap, &at, "sub_account", env, acc_key(K_SUB, slot)) != 0 ||
        put_int_or_null(out, cap, &at, "offline_adult", env, acc_key(K_ADULT, slot)) != 0 ||
        put_int_or_null(out, cap, &at, "age", env, acc_key(K_AGE, slot)) != 0 ||
        put_int_or_null(out, cap, &at, "login_flag", env, acc_key(ACC_LOGIN_FLAG, slot)) != 0 ||
        put(out, cap, &at, ",\"files\":{") != 0)
        return -1;
    for (i = 0; i < NP_FILE_COUNT; i++)
        if (put(out, cap, &at, "%s\"%s\":%s", i ? "," : "", FILE_NAMES[i], files[i] ? "true" : "false") != 0) return -1;
    if (put(out, cap, &at, "},\"backup\":%s,\"backup_slot\":%u}", have ? "true" : "false", bslot) != 0) return -1;
    *out_len = at;
    return 0;
}

#ifndef NP_SIGNIN_HOST_TEST

static const np_env_t *console_env(void) {
    static np_env_t env;
    env.reg = acc_console_ops();
    env.foreground = apps_foreground_user;
    env.sys_home = "/system_data/priv/home";
    env.user_home = "/user/home";
    env.backup_dir = PS4UPLOAD_NP_BACKUP_DIR;
    return &env;
}

/* One at a time, under the helper's one registry lock (accounts.c): a state read never sees half
 * of a restore, and a restore never interleaves with an activation writing the same keys. The
 * foreground check inside takes the user service's lock (registry, then user service: nothing
 * takes them the other way round). */

typedef int (*np_fn)(const np_env_t *, const char *, size_t, char *, size_t, size_t *);

static int locked(np_fn fn, const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len) {
    int rc;
    if (len > 256) return -1;
    acc_reg_lock();
    rc = fn(console_env(), body, len, (char *)out, cap, out_len);
    acc_reg_unlock();
    return rc;
}

int np_state_rpc(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len) {
    return locked(np_state_json, body, len, out, cap, out_len);
}
int np_backup_rpc(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len) {
    return locked(np_backup_json, body, len, out, cap, out_len);
}
int np_restore_rpc(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len) {
    return locked(np_restore_json, body, len, out, cap, out_len);
}
#endif
