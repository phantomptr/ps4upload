/* See users_manage.h. The logic is host-tested with fake calls and temporary folders
 * (tests/users_manage_selftest.c); the console's table is at the end. */
#include "users_manage.h"

#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

#include "apps.h"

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

static int refuse(char *out, size_t cap, size_t *out_len, const char *err, int code) {
    size_t at = 0;
    if (put(out, cap, &at, "{\"ok\":false,\"err\":\"%s\",\"code\":\"0x%08x\"}", err, (unsigned)code) != 0) return -1;
    *out_len = at;
    return 0;
}
#define REFUSE(e, c) (refuse(out, cap, out_len, (e), (c)))

int um_user_name_ok(const char *name) {
    size_t n = name ? strlen(name) : 0, i;
    if (n == 0 || n > UM_NAME_MAX) return 0;
    for (i = 0; i < n; i++) {
        unsigned char c = (unsigned char)name[i];
        if (c < 0x20 || c > 0x7e || c == '"' || c == '\\') return 0;
    }
    return name[0] != ' ' && name[n - 1] != ' ';
}

int um_avatar_name_ok(const char *name) {
    const char *p = name, *ext;
    if (!name) return 0;
    if (strcmp(name, "online.json") == 0 || strcmp(name, "version.json") == 0) return 1;
    if (strncmp(p, "avatar", 6) == 0) p += 6;
    else if (strncmp(p, "picture", 7) == 0) p += 7;
    else return 0;
    while (*p >= '0' && *p <= '9') p++;
    ext = p;
    return strcmp(ext, ".png") == 0 || strcmp(ext, ".dds") == 0;
}

/* A registry string as JSON-safe text: printable ASCII kept, '"' '\' and the rest as '?'. */
static void clean(char *s) {
    for (; *s; s++)
        if ((unsigned char)*s < 0x20 || (unsigned char)*s > 0x7e || *s == '"' || *s == '\\') *s = '?';
}

/* The slot's user must be `user_id` (when given): 0, or the refusal already written (1), or -1. */
static int slot_user(const um_env_t *env, const char *body, size_t len, unsigned *slot, int32_t *uid, char *out,
                     size_t cap, size_t *out_len) {
    long long s = 0, u = 0;
    int32_t now = 0;
    if (apps_json_int(body, len, "slot", &s) != 0 || s < 1 || s > (long long)ACC_SLOTS) return REFUSE("bad_request", 0) ? -1 : 1;
    if (apps_json_int(body, len, "user_id", &u) != 0 || u <= 0 || u > 0x7fffffffLL) return REFUSE("bad_request", 0) ? -1 : 1;
    if (env->reg->get_int(acc_key(ACC_USER_ID, (unsigned)s), &now) != 0 || now <= 0) return REFUSE("no_user", 0) ? -1 : 1;
    /* The list the app showed is old: that slot holds someone else now. */
    if (now != (int32_t)u) return REFUSE("changed", 0) ? -1 : 1;
    *slot = (unsigned)s;
    *uid = now;
    return 0;
}

/* The user's name now: the service's when it answers, else the registry's. */
static void name_now(const um_env_t *env, unsigned slot, int32_t uid, char out[UM_NAME_MAX + 1]) {
    memset(out, 0, UM_NAME_MAX + 1);
    if (env->get_name && env->get_name(uid, out, UM_NAME_MAX + 1) == 0) {
        out[UM_NAME_MAX] = 0;
        return;
    }
    if (env->reg->get_str(acc_key(ACC_USER_NAME, slot), out, ACC_NAME_SIZE) != 0) out[0] = 0;
    out[UM_NAME_MAX] = 0;
}

int um_rename_json(const um_env_t *env, const char *body, size_t len, char *out, size_t cap, size_t *out_len) {
    unsigned slot = 0;
    int32_t uid = 0;
    char name[64], before[UM_NAME_MAX + 1], after[UM_NAME_MAX + 1];
    size_t at = 0;
    int r = slot_user(env, body, len, &slot, &uid, out, cap, out_len), rc;
    if (r != 0) return r < 0 ? -1 : 0;
    if (apps_json_str(body, len, "name", name, sizeof name) != 0 || !um_user_name_ok(name)) return REFUSE("bad_request", 0);
    if (!env->set_name) return REFUSE("not_available", 0);
    name_now(env, slot, uid, before);
    rc = env->set_name(uid, name);
    if (rc != 0) return REFUSE("refused", rc);
    name_now(env, slot, uid, after);
    if (strcmp(after, name) != 0) {
        /* It did not stick as asked: the old name goes back (best effort). */
        if (before[0]) (void)env->set_name(uid, before);
        return REFUSE("readback_mismatch", 0);
    }
    fprintf(stderr, "[users] slot %u (user %d): renamed\n", slot, (int)uid);
    clean(before);
    clean(after);
    if (put(out, cap, &at, "{\"ok\":true,\"slot\":%u,\"user_id\":%d,\"before\":\"%s\",\"after\":\"%s\"}", slot,
            (int)uid, before, after) != 0)
        return -1;
    *out_len = at;
    return 0;
}

int um_delete_json(const um_env_t *env, const char *body, size_t len, char *out, size_t cap, size_t *out_len) {
    unsigned slot = 0;
    int32_t uid = 0, fg = 0, ids[4], now = 0;
    size_t at = 0, i;
    int r = slot_user(env, body, len, &slot, &uid, out, cap, out_len), rc;
    if (r != 0) return r < 0 ? -1 : 0;
    if (!env->destroy || !env->login_list) return REFUSE("not_available", 0);
    /* The PS4's own menu refuses a user who is signed in, and a delete takes the user's saves
     * with it: refused here first. A list that cannot be read says nothing: no. */
    if (env->foreground && env->foreground(&fg) == 0 && fg == uid) return REFUSE("user_signed_in", 0);
    for (i = 0; i < 4; i++) ids[i] = -1;
    if (env->login_list(ids) != 0) return REFUSE("user_state_unknown", 0);
    for (i = 0; i < 4; i++)
        if (ids[i] == uid) return REFUSE("user_signed_in", 0);
    rc = env->destroy(uid);
    if (rc != 0) return REFUSE("refused", rc);
    fprintf(stderr, "[users] slot %u (user %d): deleted\n", slot, (int)uid);
    r = env->reg->get_int(acc_key(ACC_USER_ID, slot), &now);
    if (put(out, cap, &at, "{\"ok\":true,\"slot\":%u,\"user_id\":%d,\"slot_now_empty\":%s}", slot, (int)uid,
            (r != 0 || now <= 0) ? "true" : "false") != 0)
        return -1;
    *out_len = at;
    return 0;
}

/* ── Avatar ─────────────────────────────────────────────────────────── */

/* The user id must be one of the registry's users. */
static int known_user(const um_env_t *env, int32_t uid) {
    unsigned s;
    for (s = 1; s <= ACC_SLOTS; s++) {
        int32_t u = 0;
        if (env->reg->get_int(acc_key(ACC_USER_ID, s), &u) == 0 && u == uid) return 1;
    }
    return 0;
}

/* The user's profile cache folder: 0x<UID> as the PS4 spells it (capitals, or small letters when
 * only that one exists). */
static void profile_dir(const um_env_t *env, int32_t uid, char *out, size_t cap) {
    struct stat st;
    snprintf(out, cap, "%s/0x%08X", env->profile_root, (unsigned)uid);
    if (stat(out, &st) == 0) return;
    snprintf(out, cap, "%s/0x%08x", env->profile_root, (unsigned)uid);
    if (stat(out, &st) == 0) return;
    snprintf(out, cap, "%s/0x%08X", env->profile_root, (unsigned)uid);
}

/* 0 copied, -1 failed, -2 `src` is not a regular file (a link, folder or other: left alone). The
 * check is on the opened file, so what is copied is what was checked. */
static int copy_into(const char *src, const char *dir, const char *name) {
    char dst[600], tmp[620];
    int in, o, ok = 1;
    size_t total = 0;
    char *buf;
    struct stat st;
    snprintf(dst, sizeof dst, "%s/%s", dir, name);
    snprintf(tmp, sizeof tmp, "%s.ps4upload-tmp", dst);
    in = open(src, O_RDONLY | O_NOFOLLOW | O_NONBLOCK);
    if (in < 0) return errno == ELOOP || errno == EMLINK ? -2 : -1;
    if (fstat(in, &st) != 0 || !S_ISREG(st.st_mode)) {
        close(in);
        return -2;
    }
    if (st.st_size > (off_t)UM_AVATAR_MAX) { /* no picture is this big: not onto the system drive */
        close(in);
        return -1;
    }
    (void)unlink(tmp);
    o = open(tmp, O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW, 0644);
    buf = malloc(65536);
    if (o < 0 || !buf) {
        if (o >= 0) close(o);
        close(in);
        free(buf);
        return -1;
    }
    for (;;) {
        ssize_t n = read(in, buf, 65536), w = 0, done = 0;
        if (n < 0) ok = 0;
        if (n <= 0) break;
        if ((total += (size_t)n) > UM_AVATAR_MAX) { /* it grew since the check */
            ok = 0;
            break;
        }
        while (done < n && (w = write(o, buf + done, (size_t)(n - done))) > 0) done += w;
        if (done < n) {
            ok = 0;
            break;
        }
    }
    free(buf);
    close(in);
    if (fsync(o) != 0) ok = 0;
    if (close(o) != 0) ok = 0;
    if (!ok || rename(tmp, dst) != 0) {
        unlink(tmp);
        return -1;
    }
    return 0;
}

static int avatar_list(const um_env_t *env, int32_t uid, char *out, size_t cap, size_t *out_len) {
    char dir[300], p[600]; /* dir + "/" + a 255-byte name */
    DIR *d;
    struct dirent *e;
    struct stat st;
    size_t at = 0;
    int n = 0, exists;
    profile_dir(env, uid, dir, sizeof dir);
    d = opendir(dir);
    exists = d != NULL;
    if (put(out, cap, &at, "{\"ok\":true,\"user_id\":%d,\"dir\":\"%s\",\"dir_exists\":%s,\"files\":[", (int)uid, dir,
            exists ? "true" : "false") != 0) {
        if (d) closedir(d);
        return -1;
    }
    while (d && (e = readdir(d)) != NULL && n < (int)UM_FILES_MAX) {
        if (!um_avatar_name_ok(e->d_name)) continue;
        snprintf(p, sizeof p, "%s/%s", dir, e->d_name);
        if (lstat(p, &st) != 0 || !S_ISREG(st.st_mode)) continue;
        if (put(out, cap, &at, "%s{\"name\":\"%s\",\"size\":%lld}", n ? "," : "", e->d_name, (long long)st.st_size) != 0) {
            closedir(d);
            return -1;
        }
        n++;
    }
    if (d) closedir(d);
    if (put(out, cap, &at, "]}") != 0) return -1;
    *out_len = at;
    return 0;
}

static int avatar_read(const um_env_t *env, int32_t uid, const char *body, size_t len, char *out, size_t cap,
                       size_t *out_len) {
    char dir[300], p[400], name[64];
    long long off = 0;
    struct stat st;
    size_t at = 0, want, i;
    ssize_t got;
    unsigned char *buf;
    int fd;
    if (apps_json_str(body, len, "name", name, sizeof name) != 0 || !um_avatar_name_ok(name)) return REFUSE("bad_request", 0);
    if (apps_json_int(body, len, "offset", &off) != 0) off = 0;
    if (off < 0) return REFUSE("bad_request", 0);
    profile_dir(env, uid, dir, sizeof dir);
    snprintf(p, sizeof p, "%s/%s", dir, name);
    fd = open(p, O_RDONLY | O_NOFOLLOW);
    if (fd < 0) return REFUSE(errno == ENOENT ? "not_found" : "io", errno);
    if (fstat(fd, &st) != 0 || !S_ISREG(st.st_mode)) {
        close(fd);
        return REFUSE("io", 0);
    }
    want = UM_READ_MAX;
    if (cap < 512 + 2 * want) want = cap > 512 ? (cap - 512) / 2 : 0;
    buf = malloc(want ? want : 1);
    if (!buf) {
        close(fd);
        return REFUSE("io", 0);
    }
    got = pread(fd, buf, want, (off_t)off);
    close(fd);
    if (got < 0) {
        free(buf);
        return REFUSE("io", errno);
    }
    if (put(out, cap, &at, "{\"ok\":true,\"name\":\"%s\",\"size\":%lld,\"offset\":%lld,\"hex\":\"", name,
            (long long)st.st_size, off) != 0) {
        free(buf);
        return -1;
    }
    for (i = 0; i < (size_t)got; i++) {
        static const char hx[] = "0123456789abcdef";
        if (at + 3 >= cap) {
            free(buf);
            return -1;
        }
        out[at++] = hx[buf[i] >> 4];
        out[at++] = hx[buf[i] & 15];
    }
    free(buf);
    if (put(out, cap, &at, "\"}") != 0) return -1;
    *out_len = at;
    return 0;
}

/* `name` is one of the '/'-separated names in `list`. */
static int in_list(const char *list, const char *name) {
    size_t n = strlen(name);
    const char *at = list;
    while (*at) {
        const char *end = strchr(at, '/');
        size_t l = end ? (size_t)(end - at) : strlen(at);
        if (l == n && memcmp(at, name, n) == 0) return 1;
        at += l + (end ? 1 : 0);
    }
    return 0;
}

static int avatar_apply(const um_env_t *env, int32_t uid, const char *body, size_t len, char *out, size_t cap,
                        size_t *out_len) {
    char dir[300], stage[300], p[600], remove[1024], only[1024];
    int has_only;
    DIR *d;
    struct dirent *e;
    int copied = 0, removed = 0, failed = 0, rc;
    size_t at = 0;
    char *tok, *save = NULL;
    snprintf(stage, sizeof stage, "%s/0x%08X", env->stage_root, (unsigned)uid);
    if (apps_json_str(body, len, "remove", remove, sizeof remove) != 0) remove[0] = 0;
    /* "files": the names this apply staged. A staged picture file not among them is left from an
     * apply that did not finish: it is removed, never copied (an undo must not put it in place). */
    has_only = apps_json_str(body, len, "files", only, sizeof only) == 0;
    /* Nothing staged is fine only for an undo that just removes names. */
    d = opendir(stage);
    if (!d && !remove[0]) return REFUSE("no_stage", 0);
    profile_dir(env, uid, dir, sizeof dir);
    (void)mkdir(env->profile_root, 0755);
    (void)mkdir(dir, 0755);
    while (d && (e = readdir(d)) != NULL) {
        if (!um_avatar_name_ok(e->d_name)) continue;
        snprintf(p, sizeof p, "%s/%s", stage, e->d_name);
        if (has_only && !in_list(only, e->d_name)) {
            (void)unlink(p);
            continue;
        }
        rc = copy_into(p, dir, e->d_name);
        if (rc == 0) {
            copied++;
            (void)unlink(p);
        } else if (rc == -1) {
            failed++;
        }
    }
    if (d) closedir(d);
    /* Names the earlier set did not have (an undo of an apply): only avatar file names. */
    for (tok = strtok_r(remove, "/", &save); tok && !failed; tok = strtok_r(NULL, "/", &save)) {
        if (!um_avatar_name_ok(tok) || strlen(tok) > 64) continue; /* a cut-off name is another file's */
        snprintf(p, sizeof p, "%s/%s", dir, tok);
        if (unlink(p) == 0) removed++;
        else if (errno != ENOENT) failed++;
    }
    (void)rmdir(stage);
    fprintf(stderr, "[users] user %d: avatar, %d copied, %d removed, %d failed\n", (int)uid, copied, removed, failed);
    if (failed) return REFUSE("io", 0);
    if (copied == 0 && !remove[0]) return REFUSE("no_stage", 0);
    if (put(out, cap, &at, "{\"ok\":true,\"user_id\":%d,\"copied\":%d,\"removed\":%d}", (int)uid, copied, removed) != 0)
        return -1;
    *out_len = at;
    return 0;
}

int um_avatar_json(const um_env_t *env, const char *body, size_t len, char *out, size_t cap, size_t *out_len) {
    char op[16];
    long long u = 0;
    int32_t uid;
    if (apps_json_str(body, len, "op", op, sizeof op) != 0) return REFUSE("bad_request", 0);
    if (apps_json_int(body, len, "user_id", &u) != 0 || u <= 0 || u > 0x7fffffffLL) return REFUSE("bad_request", 0);
    uid = (int32_t)u;
    if (!known_user(env, uid)) return REFUSE("no_user", 0);
    if (strcmp(op, "list") == 0) return avatar_list(env, uid, out, cap, out_len);
    if (strcmp(op, "read") == 0) return avatar_read(env, uid, body, len, out, cap, out_len);
    if (strcmp(op, "apply") == 0) return avatar_apply(env, uid, body, len, out, cap, out_len);
    return REFUSE("bad_request", 0);
}

#ifndef USERS_MANAGE_HOST_TEST

int sceKernelLoadStartModule(const char *path, size_t argc, const void *argv, uint32_t flags, void *opt, int *res);
int sceKernelDlsym(int handle, const char *symbol, void **addr);

/* The PS4's login list: four user ids, -1 for an unused place. */
typedef struct {
    int32_t ids[4];
} uss_login_list_t;

static struct {
    int done;
    int (*get_name)(int32_t, char *, size_t);
    int (*set_name)(int32_t, const char *);
    int (*destroy)(int32_t);
    int (*fg)(int32_t *);
    int (*login)(uss_login_list_t *);
} U;

/* Looked up once, from the user-service module the helper already has loaded (loading it again
 * answers its handle). A call the PS4 lacks stays NULL: not_available. */
static void resolve(void) {
    static const char *const paths[] = {"/system/common/lib/libSceUserService.sprx", "libSceUserService.sprx"};
    size_t i;
    int h = -1;
    void *p;
    if (U.done) return;
    U.done = 1;
    for (i = 0; i < sizeof paths / sizeof paths[0] && h < 0; i++) h = sceKernelLoadStartModule(paths[i], 0, NULL, 0, NULL, NULL);
    if (h < 0) {
        fprintf(stderr, "[users] the user service module did not load (0x%x)\n", (unsigned)h);
        return;
    }
#define LOOK(field, name)                                                       \
    p = NULL;                                                                   \
    if (sceKernelDlsym(h, name, &p) == 0 && p) memcpy(&U.field, &p, sizeof p); \
    fprintf(stderr, "[users] %s: %s\n", name, U.field ? "found" : "not on this PS4");
    LOOK(get_name, "sceUserServiceGetUserName");
    LOOK(set_name, "sceUserServiceSetUserName");
    LOOK(destroy, "sceUserServiceDestroyUser");
    LOOK(fg, "sceUserServiceGetForegroundUser");
    LOOK(login, "sceUserServiceGetLoginUserIdList");
#undef LOOK
}

/* Every user-service call under the helper's one lock for it (apps.c). */
static int c_login(int32_t ids[4]) {
    uss_login_list_t l;
    int rc, i;
    for (i = 0; i < 4; i++) l.ids[i] = -1;
    apps_sony_lock();
    rc = U.login(&l);
    apps_sony_unlock();
    for (i = 0; i < 4; i++) ids[i] = l.ids[i];
    return rc;
}
static int c_get_name(int32_t uid, char *buf, size_t size) {
    int rc;
    apps_sony_lock();
    rc = U.get_name(uid, buf, size);
    apps_sony_unlock();
    return rc;
}
static int c_set_name(int32_t uid, const char *name) {
    int rc;
    apps_sony_lock();
    rc = U.set_name(uid, name);
    apps_sony_unlock();
    return rc;
}
static int c_destroy(int32_t uid) {
    int rc;
    apps_sony_lock();
    rc = U.destroy(uid);
    apps_sony_unlock();
    return rc;
}

int um_login_ids(int32_t ids[4]) {
    int rc = -1;
    acc_reg_lock(); /* resolve() runs under it everywhere */
    resolve();
    acc_reg_unlock();
    if (U.login) rc = c_login(ids);
    return rc;
}

static const um_env_t *console_env(void) {
    static um_env_t env;
    resolve();
    env.reg = acc_console_ops();
    env.get_name = U.get_name ? c_get_name : NULL;
    env.set_name = U.set_name ? c_set_name : NULL;
    env.destroy = U.destroy ? c_destroy : NULL;
    env.foreground = U.fg ? apps_foreground_user : NULL;
    env.login_list = U.login ? c_login : NULL;
    env.profile_root = "/system_data/priv/cache/profile";
    env.stage_root = "/data/ps4upload/avatar-stage";
    return &env;
}

/* One at a time, under the helper's one registry lock (accounts.c): the slot checks read the same
 * keys an activation or sign-in restore writes. The user-service calls inside take their own lock
 * (registry, then user service, as everywhere). */

typedef int (*um_fn)(const um_env_t *, const char *, size_t, char *, size_t, size_t *);

static int locked(um_fn fn, const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len) {
    int rc;
    if (len > 2048) return -1;
    acc_reg_lock();
    rc = fn(console_env(), body, len, (char *)out, cap, out_len);
    acc_reg_unlock();
    return rc;
}

int um_rename_rpc(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len) {
    return locked(um_rename_json, body, len, out, cap, out_len);
}
int um_delete_rpc(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len) {
    return locked(um_delete_json, body, len, out, cap, out_len);
}
int um_avatar_rpc(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len) {
    return locked(um_avatar_json, body, len, out, cap, out_len);
}
#endif
