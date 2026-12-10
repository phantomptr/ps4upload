/* See accounts.h. The logic is host-tested with a fake registry (tests/accounts_selftest.c); the
 * console's table is at the end. */
#include "accounts.h"

#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "apps.h"

uint32_t acc_key(uint32_t base, unsigned slot) { return base + (uint32_t)(slot - 1) * ACC_STRIDE; }

int acc_parse_id(const char *hex, uint8_t out[8]) {
    uint64_t v = 0;
    int i;
    if (!hex || strlen(hex) != 16) return -1;
    for (i = 0; i < 16; i++) {
        char c = hex[i];
        int d = c >= '0' && c <= '9' ? c - '0' : c >= 'a' && c <= 'f' ? c - 'a' + 10 : c >= 'A' && c <= 'F' ? c - 'A' + 10 : -1;
        if (d < 0) return -1;
        v = (v << 4) | (uint64_t)d;
    }
    if (v == 0) return -1;
    for (i = 0; i < 8; i++) out[i] = (uint8_t)(v >> (8 * i)); /* little-endian, as a u64 in memory */
    return 0;
}

static void id_hex(const uint8_t b[8], char out[17]) {
    uint64_t v = 0;
    int i;
    for (i = 7; i >= 0; i--) v = (v << 8) | b[i];
    snprintf(out, 17, "%016llx", (unsigned long long)v);
}

/* A registry string as JSON-safe text: printable ASCII kept, '"' '\' and the rest as '?'. */
static void clean(char *s) {
    for (; *s; s++)
        if ((unsigned char)*s < 0x20 || (unsigned char)*s > 0x7e || *s == '"' || *s == '\\') *s = '?';
}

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

typedef struct {
    uint8_t id[8];
    int id_rc;
    char env[ACC_ENV_SIZE + 1];     /* JSON-safe (clean()): what the answer shows */
    char env_raw[ACC_ENV_SIZE + 1]; /* as the registry had it: what a put-back writes */
    int env_rc;
    int32_t flag;
    int flag_rc;
} acc_state_t;

static void read_state(const acc_ops_t *ops, unsigned slot, acc_state_t *s) {
    memset(s, 0, sizeof *s);
    s->id_rc = ops->get_bin(acc_key(ACC_ACCOUNT_ID, slot), s->id, sizeof s->id);
    s->env_rc = ops->get_str(acc_key(ACC_NP_ENV, slot), s->env_raw, ACC_ENV_SIZE);
    s->env_raw[ACC_ENV_SIZE] = 0;
    memcpy(s->env, s->env_raw, sizeof s->env);
    clean(s->env);
    s->flag_rc = ops->get_int(acc_key(ACC_LOGIN_FLAG, slot), &s->flag);
}

static int any(const uint8_t *b, size_t n) {
    size_t i;
    for (i = 0; i < n; i++)
        if (b[i]) return 1;
    return 0;
}

/* {"account_id":"..","np_env":"..","login_flag":n} with null for what could not be read. */
static int put_state(char *out, size_t cap, size_t *at, const acc_state_t *s) {
    char hex[17];
    id_hex(s->id, hex);
    if (put(out, cap, at, "{\"account_id\":") != 0) return -1;
    if (s->id_rc == 0 ? put(out, cap, at, "\"%s\"", hex) : put(out, cap, at, "null")) return -1;
    if (put(out, cap, at, ",\"np_env\":") != 0) return -1;
    if (s->env_rc == 0 ? put(out, cap, at, "\"%s\"", s->env) : put(out, cap, at, "null")) return -1;
    if (put(out, cap, at, ",\"login_flag\":") != 0) return -1;
    if (s->flag_rc == 0 ? put(out, cap, at, "%d}", (int)s->flag) : put(out, cap, at, "null}")) return -1;
    return 0;
}

int acc_users_json(const acc_ops_t *ops, char *out, size_t cap, size_t *out_len) {
    size_t at = 0;
    unsigned slot;
    int n = 0;
    if (put(out, cap, &at, "{\"ok\":true,\"users\":[") != 0) return -1;
    for (slot = 1; slot <= ACC_SLOTS; slot++) {
        int32_t uid = 0;
        char name[ACC_NAME_SIZE + 1];
        acc_state_t s;
        if (ops->get_int(acc_key(ACC_USER_ID, slot), &uid) != 0 || uid <= 0) continue; /* -1: empty */
        memset(name, 0, sizeof name);
        if (ops->get_str(acc_key(ACC_USER_NAME, slot), name, ACC_NAME_SIZE) != 0) name[0] = 0;
        name[ACC_NAME_SIZE] = 0;
        clean(name);
        read_state(ops, slot, &s);
        if (put(out, cap, &at, "%s{\"slot\":%u,\"user_id\":%d,\"name\":\"%s\",\"state\":", n ? "," : "", slot, (int)uid,
                name) != 0 ||
            put_state(out, cap, &at, &s) != 0 ||
            put(out, cap, &at, ",\"activated\":%s}",
                s.id_rc == 0 && any(s.id, 8) && s.env_rc == 0 && strcmp(s.env, "np") == 0 ? "true" : "false") != 0)
            return -1;
        n++;
    }
    if (put(out, cap, &at, "]}") != 0) return -1;
    *out_len = at;
    return 0;
}

static int refuse(char *out, size_t cap, size_t *out_len, const char *err, uint32_t key, int code) {
    size_t at = 0;
    if (put(out, cap, &at, "{\"ok\":false,\"err\":\"%s\",\"key\":\"0x%08x\",\"code\":\"0x%08x\"}", err, key,
            (unsigned)code) != 0)
        return -1;
    *out_len = at;
    return 0;
}

#define W_ID 1u
#define W_ENV 2u
#define W_FLAG 4u

/* Puts back what was read before, for each key in `wrote` (written, so changed), each write
 * checked and read back. 1 when every one is as it was, 0 when one could not be put back (it was
 * unreadable before, or the PS4 refused or did not keep the put-back). */
static int put_back(const acc_ops_t *ops, unsigned slot, const acc_state_t *b, unsigned wrote) {
    uint32_t kid = acc_key(ACC_ACCOUNT_ID, slot), kenv = acc_key(ACC_NP_ENV, slot), kflag = acc_key(ACC_LOGIN_FLAG, slot);
    int ok = 1;
    if (wrote & W_FLAG) {
        int32_t v = 0;
        if (b->flag_rc != 0 || ops->set_int(kflag, b->flag) != 0 || ops->get_int(kflag, &v) != 0 || v != b->flag) ok = 0;
    }
    if (wrote & W_ENV) {
        char eb[ACC_ENV_SIZE + 1];
        memset(eb, 0, sizeof eb);
        if (b->env_rc != 0 || ops->set_str(kenv, b->env_raw, (uint32_t)strlen(b->env_raw) + 1) != 0 ||
            ops->get_str(kenv, eb, ACC_ENV_SIZE) != 0 || strcmp(eb, b->env_raw) != 0)
            ok = 0;
    }
    if (wrote & W_ID) {
        uint8_t ib[8];
        memset(ib, 0, sizeof ib);
        if (b->id_rc != 0 || ops->set_bin(kid, b->id, 8) != 0 || ops->get_bin(kid, ib, sizeof ib) != 0 ||
            memcmp(ib, b->id, 8) != 0)
            ok = 0;
    }
    return ok;
}

/* Writes the values asked for, each read back; on a failure or a mismatch what was there before is
 * put back, for the keys written. 0, or the refusal already written into out (returns 1):
 * {ok:false, err, key, code, slot, user_id, before:{...}, rolled_back} (the engine keeps `before`
 * as the undo; rolled_back false: a key could not be put back). */
static int write_three(const acc_ops_t *ops, unsigned slot, int32_t uid, const acc_state_t *before, const uint8_t id[8],
                       const char *env, int has_env, int32_t flag, int has_flag, char *out, size_t cap,
                       size_t *out_len) {
    uint32_t kid = acc_key(ACC_ACCOUNT_ID, slot), kenv = acc_key(ACC_NP_ENV, slot), kflag = acc_key(ACC_LOGIN_FLAG, slot);
    uint8_t back[8];
    char eback[ACC_ENV_SIZE + 1];
    int32_t fback = 0;
    int rc = 0, rolled;
    unsigned wrote = 0; /* the keys written: only those are put back */
    const char *err = NULL;
    uint32_t bad_key = 0;
    size_t at = 0;
    if (id) {
        if ((rc = ops->set_bin(kid, id, 8)) != 0) {
            err = "refused";
            bad_key = kid;
        } else {
            wrote |= W_ID;
            memset(back, 0, sizeof back);
            if ((rc = ops->get_bin(kid, back, sizeof back)) != 0 || memcmp(back, id, 8) != 0) {
                err = "readback_mismatch";
                bad_key = kid;
            }
        }
    }
    if (!err && has_env) {
        if ((rc = ops->set_str(kenv, env, (uint32_t)strlen(env) + 1)) != 0) {
            err = "refused";
            bad_key = kenv;
        } else {
            wrote |= W_ENV;
            memset(eback, 0, sizeof eback);
            if ((rc = ops->get_str(kenv, eback, ACC_ENV_SIZE)) != 0 || strcmp(eback, env) != 0) {
                err = "readback_mismatch";
                bad_key = kenv;
            }
        }
    }
    if (!err && has_flag) {
        if ((rc = ops->set_int(kflag, flag)) != 0) {
            err = "refused";
            bad_key = kflag;
        } else {
            wrote |= W_FLAG;
            if ((rc = ops->get_int(kflag, &fback)) != 0 || fback != flag) {
                err = "readback_mismatch";
                bad_key = kflag;
            }
        }
    }
    if (!err) return 0;
    rolled = put_back(ops, slot, before, wrote);
    fprintf(stderr, "[accounts] slot %u: %s at 0x%08x (0x%08x); %s\n", slot, err, bad_key, (unsigned)rc,
            !wrote ? "nothing was changed" : rolled ? "earlier values put back" : "earlier values NOT all put back");
    if (put(out, cap, &at, "{\"ok\":false,\"err\":\"%s\",\"key\":\"0x%08x\",\"code\":\"0x%08x\",\"slot\":%u,\"user_id\":%d,\"before\":",
            err, bad_key, (unsigned)rc, slot, (int)uid) != 0 ||
        put_state(out, cap, &at, before) != 0 || put(out, cap, &at, ",\"rolled_back\":%s}", rolled ? "true" : "false") != 0)
        return -1;
    *out_len = at;
    return 1;
}

int acc_activate_json(const acc_ops_t *ops, const char *body, size_t len, char *out, size_t cap, size_t *out_len) {
    char op[12], hex[24], env[ACC_ENV_SIZE + 1];
    long long slot_l = 0, flag_l = 0, want_uid = 0;
    unsigned slot;
    int32_t uid = 0;
    uint8_t id[8];
    acc_state_t before, after;
    int restore, has_id = 1, has_env = 1, has_flag = 1, r;
    size_t at = 0;
    if (apps_json_str(body, len, "op", op, sizeof op) != 0 || (strcmp(op, "activate") != 0 && strcmp(op, "restore") != 0) ||
        apps_json_int(body, len, "slot", &slot_l) != 0 || slot_l < 1 || slot_l > (long long)ACC_SLOTS)
        return refuse(out, cap, out_len, "bad_request", 0, 0);
    slot = (unsigned)slot_l;
    restore = strcmp(op, "restore") == 0;
    /* activate needs the id; restore puts back only the fields it is given (what was readable). */
    if (apps_json_str(body, len, "account_id", hex, sizeof hex) != 0) has_id = 0;
    else if (acc_parse_id(hex, id) != 0) {
        /* An undo also puts back "no account id": sixteen zeros, as a user never activated reads. */
        if (!restore || strcmp(hex, "0000000000000000") != 0) return refuse(out, cap, out_len, "bad_request", 0, 0);
        memset(id, 0, sizeof id);
    }
    if (!has_id && !restore) return refuse(out, cap, out_len, "bad_request", 0, 0);
    strcpy(env, "np");
    if (restore) {
        /* Only what was readable before is put back: an absent field is left as it is now. */
        has_env = apps_json_str(body, len, "np_env", env, sizeof env) == 0;
        has_flag = apps_json_int(body, len, "login_flag", &flag_l) == 0;
        if (has_env) {
            char *p;
            for (p = env; *p; p++)
                if ((unsigned char)*p < 0x20 || (unsigned char)*p > 0x7e) return refuse(out, cap, out_len, "bad_request", 0, 0);
        }
        if (has_flag && (flag_l < -2147483647LL || flag_l > 2147483647LL)) return refuse(out, cap, out_len, "bad_request", 0, 0);
        if (!has_id && !has_env && !has_flag) return refuse(out, cap, out_len, "bad_request", 0, 0);
    } else {
        flag_l = 6;
    }
    if (ops->get_int(acc_key(ACC_USER_ID, slot), &uid) != 0 || uid <= 0)
        return refuse(out, cap, out_len, "no_user", acc_key(ACC_USER_ID, slot), 0);
    /* The user the caller listed: another one in the slot now (deleted and added since) is refused. */
    if (apps_json_int(body, len, "user_id", &want_uid) == 0 && want_uid != (long long)uid)
        return refuse(out, cap, out_len, "changed", acc_key(ACC_USER_ID, slot), 0);
    read_state(ops, slot, &before);
    r = write_three(ops, slot, uid, &before, has_id ? id : NULL, env, has_env, (int32_t)flag_l, has_flag, out, cap, out_len);
    if (r != 0) return r < 0 ? -1 : 0;
    read_state(ops, slot, &after);
    fprintf(stderr, "[accounts] slot %u (user %d): %s done\n", slot, (int)uid, op);
    if (put(out, cap, &at, "{\"ok\":true,\"slot\":%u,\"user_id\":%d,\"before\":", slot, (int)uid) != 0 ||
        put_state(out, cap, &at, &before) != 0 || put(out, cap, &at, ",\"after\":") != 0 ||
        put_state(out, cap, &at, &after) != 0 || put(out, cap, &at, "}") != 0)
        return -1;
    *out_len = at;
    return 0;
}

#ifndef ACCOUNTS_HOST_TEST
#include <pthread.h>

int sceRegMgrGetInt(uint32_t key, int32_t *val);
int sceRegMgrGetStr(uint32_t key, char *buf, uint32_t size);
int sceRegMgrGetBin(uint32_t key, void *buf, uint32_t size);
int sceRegMgrSetInt(uint32_t key, int32_t val);
int sceRegMgrSetStr(uint32_t key, const char *s, uint32_t size);
int sceRegMgrSetBin(uint32_t key, const void *buf, uint32_t size);

static const acc_ops_t CONSOLE = { sceRegMgrGetInt, sceRegMgrGetStr, sceRegMgrGetBin,
                                   sceRegMgrSetInt, sceRegMgrSetStr, sceRegMgrSetBin };

const acc_ops_t *acc_console_ops(void) { return &CONSOLE; }

/* The helper's one registry lock: every writer (activation here, the sign-in backup and restore in
 * np_signin.c) and the readers (the user list, reg_scan.c, rp_account.c) take it, so writes,
 * read-backs and put-backs of the same keys never interleave and a read never sees half of one. */
static pthread_mutex_t g_acc = PTHREAD_MUTEX_INITIALIZER;

void acc_reg_lock(void) { pthread_mutex_lock(&g_acc); }
void acc_reg_unlock(void) { pthread_mutex_unlock(&g_acc); }

int acc_users_rpc(uint8_t *out, size_t cap, size_t *out_len) {
    int rc;
    pthread_mutex_lock(&g_acc);
    rc = acc_users_json(&CONSOLE, (char *)out, cap, out_len);
    pthread_mutex_unlock(&g_acc);
    return rc;
}

int acc_activate_rpc(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len) {
    int rc;
    if (len > 1024) return -1;
    pthread_mutex_lock(&g_acc);
    rc = acc_activate_json(&CONSOLE, body, len, (char *)out, cap, out_len);
    pthread_mutex_unlock(&g_acc);
    return rc;
}
#endif
