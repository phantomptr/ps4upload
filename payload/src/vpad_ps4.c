/* See vpad_ps4.h. SPIKE: not tested on a PS4 yet. The logic is host-tested with a fake env
 * (tests/vpad_ps4_selftest.c); the console's env and the watchdog thread are at the end. */
#include "vpad_ps4.h"

#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "apps.h"

typedef struct {
    int open;
    char token[VPAD_TOKEN_HEX + 1];
    int32_t handle;
    uint64_t device_id;
    int32_t type;
    int32_t bound;           /* the user it was seated in by a bind, 0 none */
    long long since_ms;
    long long last_state_ms; /* -1: none yet */
    long long last_seen_ms;  /* last state or hb */
    long long live_ms;       /* last "live" hb, -1 none */
    long long last_insert_ms;
    int have_seq;
    uint32_t seq;
    int neutral;
    uint32_t inserts, insert_fails;
    int last_code;
    uint8_t count;
    vpad_pad_data_t data;
} seat_t;

static seat_t g_seats[VPAD_SLOTS];
static int g_adding; /* an add is running */
static long long g_last_add_ms = -1;

FILE *vpad_log_fp;
int vpad_log_echo;

void vpad_log(const char *fmt, ...) {
    FILE *f = vpad_log_fp ? vpad_log_fp : stderr;
    va_list ap;
    fputs("[vpad] ", f);
    va_start(ap, fmt);
    vfprintf(f, fmt, ap);
    va_end(ap);
    fputc('\n', f);
    fflush(f);
    if (vpad_log_echo && f != stdout) {
        fputs("[vpad] ", stdout);
        va_start(ap, fmt);
        vfprintf(stdout, fmt, ap);
        va_end(ap);
        fputc('\n', stdout);
        fflush(stdout);
    }
}

void vpad_reset(void) {
    memset(g_seats, 0, sizeof g_seats);
    g_last_add_ms = -1;
    g_adding = 0;
}

/* ── Answers ──────────────────────────────────────────────────────────────────────────────────── */

static int put(char *out, size_t cap, size_t *at, const char *fmt, ...) __attribute__((format(printf, 4, 5)));
static int put(char *out, size_t cap, size_t *at, const char *fmt, ...) {
    va_list ap;
    int n;
    if (*at >= cap) return -1;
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

static int refuse_code(char *out, size_t cap, size_t *out_len, const char *err, int code) {
    size_t at = 0;
    if (put(out, cap, &at, "{\"ok\":false,\"err\":\"%s\",\"code\":\"0x%08x\"}", err, (unsigned)code) != 0) return -1;
    *out_len = at;
    return 0;
}

/* ── Request fields ───────────────────────────────────────────────────────────────────────────── */

static const char *find_key(const char *b, size_t n, const char *key) {
    char pat[40];
    size_t k = (size_t)snprintf(pat, sizeof pat, "\"%s\"", key), i;
    if (k >= sizeof pat || n < k) return NULL;
    for (i = 0; i + k <= n; i++)
        if (memcmp(b + i, pat, k) == 0) return b + i + k;
    return NULL;
}

static int bool_field(const char *b, size_t n, const char *key, int dflt) {
    const char *p = find_key(b, n, key), *e = b + n;
    if (!p) return dflt;
    while (p < e && (*p == ' ' || *p == ':' || *p == '\t')) p++;
    if (e - p >= 4 && memcmp(p, "true", 4) == 0) return 1;
    if (e - p >= 5 && memcmp(p, "false", 5) == 0) return 0;
    return dflt;
}

/* The slot's index (0..2) from "slot", or -1. */
static int slot_index(const char *b, size_t n) {
    long long s;
    if (apps_json_int(b, n, "slot", &s) != 0 || s < VPAD_FIRST_SLOT || s > VPAD_LAST_SLOT) return -1;
    return (int)(s - VPAD_FIRST_SLOT);
}

/* The owner token: exactly 32 hex characters, kept in lower case. 0, or -1. */
static int token_of(const char *b, size_t n, char tok[VPAD_TOKEN_HEX + 1]) {
    char raw[VPAD_TOKEN_HEX + 2];
    int i;
    if (apps_json_str(b, n, "token", raw, sizeof raw) != 0 || strlen(raw) != VPAD_TOKEN_HEX) return -1;
    for (i = 0; i < VPAD_TOKEN_HEX; i++) {
        char c = raw[i];
        if (c >= 'A' && c <= 'F') c = (char)(c - 'A' + 'a');
        if (!((c >= '0' && c <= '9') || (c >= 'a' && c <= 'f'))) return -1;
        tok[i] = c;
    }
    tok[VPAD_TOKEN_HEX] = 0;
    return 0;
}

static int token_eq(const char *a, const char *b) {
    unsigned d = 0;
    int i;
    for (i = 0; i < VPAD_TOKEN_HEX; i++) d |= (unsigned)(a[i] ^ b[i]);
    return d == 0;
}

static uint32_t token_hash(const char *t) {
    uint32_t h = 2166136261u;
    int i;
    for (i = 0; i < VPAD_TOKEN_HEX; i++) h = (h ^ (uint8_t)t[i]) * 16777619u;
    return h;
}

/* An optional 0..255 field: 0 ok (absent keeps *v), -1 bad. */
static int opt_u8(const char *b, size_t n, const char *key, uint8_t *v) {
    long long x;
    if (!find_key(b, n, key)) return 0;
    if (apps_json_int(b, n, key, &x) != 0 || x < 0 || x > 255) return -1;
    *v = (uint8_t)x;
    return 0;
}

/* ── Pad data ─────────────────────────────────────────────────────────────────────────────────── */

static void data_at_rest(vpad_pad_data_t *d) {
    memset(d, 0, sizeof *d);
    d->lx = d->ly = d->rx = d->ry = 128;
    d->orientation[3] = 1.0f;
    d->accel[1] = 1.0f; /* lying flat: gravity on y, as a real pad at rest reads */
    d->connected = 1;
}

static int is_rest(const vpad_pad_data_t *d) {
    return d->buttons == 0 && d->lx == 128 && d->ly == 128 && d->rx == 128 && d->ry == 128 && d->l2 == 0 &&
           d->r2 == 0;
}

/* Stamps and inserts the seat's state. 0, or the console's code. */
static int insert_now(const vpad_env_t *env, seat_t *s, long long now) {
    int rc;
    s->data.timestamp = (uint64_t)now * 1000u;
    s->data.count = ++s->count;
    rc = env->insert(s->handle, &s->data);
    s->last_insert_ms = now;
    s->last_code = rc;
    if (rc == 0) s->inserts++;
    else s->insert_fails++;
    return rc;
}

static void remove_seat(const vpad_env_t *env, seat_t *s, const char *why) {
    if (!s->open) return;
    data_at_rest(&s->data);
    (void)insert_now(env, s, env->now_ms());
    (void)env->remove(s->handle);
    vpad_log("pad 0x%08x removed (%s)", (unsigned)s->handle, why);
    memset(s, 0, sizeof *s);
}

int vpad_parse_device_added(const char *line, uint64_t *id) {
    const char *p = strstr(line, "DEVICE_ADDED"), *type;
    char *end;
    unsigned long long v;
    if (!p) return 0;
    /* Pads are type 1 (seen on 9.00: a virtual pad [type:1][subType:2]); type 2 is the console's
     * own devices, which come and go at wake. A line that names no type is taken. */
    type = strstr(p, "[type:");
    if (type && strtol(type + 6, NULL, 10) != 1) return 0;
    p = strstr(p, "DeviceId:0x");
    if (!p) return 0;
    p += 11;
    v = strtoull(p, &end, 16);
    if (end == p || v == 0) return 0;
    *id = (uint64_t)v;
    return 1;
}

/* ── The methods ──────────────────────────────────────────────────────────────────────────────── */

int vpad_open_json(const vpad_env_t *env, const char *b, size_t n, char *out, size_t cap, size_t *out_len) {
    char tok[VPAD_TOKEN_HEX + 1];
    long long type = VPAD_DEFAULT_TYPE, bind_user = 0, now = env->now_ms();
    int idx = slot_index(b, n), want_bind, bound = 0, bind_code = 0, rc;
    uint64_t dev = 0;
    seat_t *s;
    size_t at = 0;
    if (n > VPAD_REQ_MAX || idx < 0 || token_of(b, n, tok) != 0) return refuse(out, cap, out_len, "bad_request");
    if (find_key(b, n, "type") && (apps_json_int(b, n, "type", &type) != 0 || type < 0 || type > 15))
        return refuse(out, cap, out_len, "bad_request");
    want_bind = apps_json_int(b, n, "bind_user", &bind_user) == 0 && bind_user != 0;
    if (want_bind && (bind_user < 0 || bind_user > 0x7fffffffLL)) return refuse(out, cap, out_len, "bad_request");
    s = &g_seats[idx];
    if (s->open) {
        if (!token_eq(s->token, tok)) return refuse(out, cap, out_len, "vpad_busy");
        s->have_seq = 0;
        s->last_seen_ms = now;
        if (put(out, cap, &at, "{\"ok\":true,\"slot\":%d,\"handle\":%d,\"user\":0,\"resumed\":true}",
                idx + VPAD_FIRST_SLOT, (int)s->handle) != 0)
            return -1;
        *out_len = at;
        return 0;
    }
    if (want_bind) {
        int32_t fg = 0, ids[4];
        int i, in = 0;
        if (env->foreground && env->foreground(&fg) == 0 && fg == (int32_t)bind_user &&
            !bool_field(b, n, "bind_owner", 0))
            return refuse(out, cap, out_len, "vpad_bind_owner");
        if (env->login_list && env->login_list(ids) == 0) {
            for (i = 0; i < 4; i++) in |= ids[i] == (int32_t)bind_user;
            if (!in) return refuse(out, cap, out_len, "vpad_bind_signed_out");
        }
    }
    if (g_last_add_ms >= 0 && now - g_last_add_ms < VPAD_ADD_GAP_MS) return refuse(out, cap, out_len, "vpad_busy_adding");
    if (g_adding) return refuse(out, cap, out_len, "vpad_busy_adding");
    g_adding = 1; /* the console's add may let go of the lock: one at a time */
    rc = env->add((int32_t)type, &dev);
    g_adding = 0;
    now = env->now_ms();
    g_last_add_ms = now; /* the gap counts from the end of the add: it can take a second and more */
    if (rc == -1) return refuse(out, cap, out_len, "vpad_unsupported");
    if (rc == 0) {
        int i;
        for (i = 0; i < VPAD_SLOTS; i++)
            if (g_seats[i].open && g_seats[i].device_id == dev) {
                /* Another guest's pad: driving or closing it for this one would be theirs. */
                vpad_log("DeviceId 0x%llx is already slot %d's", (unsigned long long)dev, i + VPAD_FIRST_SLOT);
                return refuse_code(out, cap, out_len, "vpad_no_device_id", -2);
            }
    }
    if (rc != 0) return refuse_code(out, cap, out_len, dev ? "vpad_failed" : "vpad_no_device_id", rc);
    memset(s, 0, sizeof *s);
    s->open = 1;
    memcpy(s->token, tok, sizeof s->token);
    s->device_id = dev;
    s->handle = (int32_t)(dev & 0xffffffffu);
    s->type = (int32_t)type;
    s->since_ms = now;
    s->last_state_ms = -1;
    s->last_seen_ms = now;
    s->live_ms = -1;
    s->neutral = 1;
    data_at_rest(&s->data);
    (void)insert_now(env, s, now);
    if (want_bind) {
        bind_code = env->bind ? env->bind(dev, (int32_t)bind_user) : -1;
        bound = bind_code == 0;
        if (bound) s->bound = (int32_t)bind_user;
    }
    if (put(out, cap, &at, "{\"ok\":true,\"slot\":%d,\"handle\":%d,\"user\":%d,\"resumed\":false", idx + VPAD_FIRST_SLOT,
            (int)s->handle, (int)s->bound) != 0)
        return -1;
    if (want_bind && put(out, cap, &at, ",\"bound\":%s,\"bind_code\":%d", bound ? "true" : "false", bind_code) != 0)
        return -1;
    if (put(out, cap, &at, "}") != 0) return -1;
    *out_len = at;
    return 0;
}

/* One state: 1 applied, 0 stale, or -1 bad_request, -2 vpad_not_open, -3 vpad_not_owner,
 * -4 vpad_failed (*code). */
static int apply_state(const vpad_env_t *env, const char *b, size_t n, int *slot_out, int *code) {
    char tok[VPAD_TOKEN_HEX + 1];
    long long seq, btn = 0, now = env->now_ms();
    int idx = slot_index(b, n), rc;
    vpad_pad_data_t d;
    seat_t *s;
    *slot_out = idx < 0 ? 0 : idx + VPAD_FIRST_SLOT;
    if (idx < 0 || token_of(b, n, tok) != 0 || apps_json_int(b, n, "seq", &seq) != 0 || seq < 0 ||
        seq > 0xffffffffLL)
        return -1;
    s = &g_seats[idx];
    if (!s->open) return -2;
    if (!token_eq(s->token, tok)) return -3;
    data_at_rest(&d);
    if (find_key(b, n, "buttons") && (apps_json_int(b, n, "buttons", &btn) != 0 || btn < 0 || btn > 0xffffffffLL))
        return -1;
    d.buttons = (uint32_t)btn;
    if (opt_u8(b, n, "lx", &d.lx) || opt_u8(b, n, "ly", &d.ly) || opt_u8(b, n, "rx", &d.rx) ||
        opt_u8(b, n, "ry", &d.ry) || opt_u8(b, n, "l2", &d.l2) || opt_u8(b, n, "r2", &d.r2))
        return -1;
    s->last_seen_ms = now;
    if (s->have_seq && (uint32_t)seq <= s->seq) return 0;
    s->have_seq = 1;
    s->seq = (uint32_t)seq;
    s->data = d;
    s->neutral = is_rest(&d);
    s->last_state_ms = now;
    rc = insert_now(env, s, now);
    if (rc != 0) {
        *code = rc;
        return -4;
    }
    return 1;
}

static const char *state_err(int rc) {
    return rc == -2 ? "vpad_not_open" : rc == -3 ? "vpad_not_owner" : rc == -4 ? "vpad_failed" : "bad_request";
}

int vpad_state_json(const vpad_env_t *env, const char *b, size_t n, char *out, size_t cap, size_t *out_len) {
    int slot, rc, code = 0;
    size_t at = 0;
    if (n > VPAD_REQ_MAX) return refuse(out, cap, out_len, "bad_request");
    rc = apply_state(env, b, n, &slot, &code);
    if (rc == -4) return refuse_code(out, cap, out_len, "vpad_failed", code);
    if (rc < 0) return refuse(out, cap, out_len, state_err(rc));
    if (put(out, cap, &at, "{\"ok\":true,\"applied\":%s}", rc ? "true" : "false") != 0) return -1;
    *out_len = at;
    return 0;
}

/* The next {...} element of an array: 1 with *el and *el_len, 0 at its end, -1 malformed. */
static int next_item(const char **p, const char *e, const char **el, size_t *el_len) {
    const char *q = *p;
    int depth = 0, in_str = 0;
    while (q < e && (*q == ' ' || *q == ',' || *q == '\t' || *q == '\n' || *q == '\r')) q++;
    if (q >= e) return -1;
    if (*q == ']') return 0;
    if (*q != '{') return -1;
    *el = q;
    for (; q < e; q++) {
        if (in_str) {
            if (*q == '\\') q++;
            else if (*q == '"') in_str = 0;
            continue;
        }
        if (*q == '"') in_str = 1;
        else if (*q == '{') depth++;
        else if (*q == '}' && --depth == 0) {
            *el_len = (size_t)(q + 1 - *el);
            *p = q + 1;
            return 1;
        }
    }
    return -1;
}

int vpad_states_json(const vpad_env_t *env, const char *b, size_t n, char *out, size_t cap, size_t *out_len) {
    const char *p, *e = b + n, *el, *scan;
    size_t el_len, at = 0, fat = 0;
    int applied = 0, stale = 0, count = 0, rc, slot, code, k;
    char failed[512];
    failed[0] = 0;
    if (n > VPAD_REQ_MAX) return refuse(out, cap, out_len, "bad_request");
    p = find_key(b, n, "items");
    if (!p) return refuse(out, cap, out_len, "bad_request");
    while (p < e && (*p == ' ' || *p == ':' || *p == '\t')) p++;
    if (p >= e || *p != '[') return refuse(out, cap, out_len, "bad_request");
    p++;
    /* A malformed item refuses the whole batch before anything is applied. */
    for (scan = p; (k = next_item(&scan, e, &el, &el_len)) == 1;) {
        char tok[VPAD_TOKEN_HEX + 1];
        long long seq;
        if (++count > VPAD_MAX_BATCH || slot_index(el, el_len) < 0 || token_of(el, el_len, tok) != 0 ||
            apps_json_int(el, el_len, "seq", &seq) != 0)
            return refuse(out, cap, out_len, "bad_request");
    }
    if (k < 0) return refuse(out, cap, out_len, "bad_request");
    while (next_item(&p, e, &el, &el_len) == 1) {
        code = 0;
        rc = apply_state(env, el, el_len, &slot, &code);
        if (rc == 1) applied++;
        else if (rc == 0) stale++;
        else if (put(failed, sizeof failed, &fat, "%s{\"slot\":%d,\"err\":\"%s\"}", fat ? "," : "", slot,
                     state_err(rc)) != 0)
            return -1;
    }
    if (put(out, cap, &at, "{\"ok\":true,\"applied\":%d,\"stale\":%d,\"failed\":[%s]}", applied, stale, failed) != 0)
        return -1;
    *out_len = at;
    return 0;
}

int vpad_hb_json(const vpad_env_t *env, const char *b, size_t n, char *out, size_t cap, size_t *out_len) {
    char tok[VPAD_TOKEN_HEX + 1];
    int idx = slot_index(b, n);
    long long now = env->now_ms();
    seat_t *s;
    size_t at = 0;
    if (n > VPAD_REQ_MAX || idx < 0 || token_of(b, n, tok) != 0) return refuse(out, cap, out_len, "bad_request");
    s = &g_seats[idx];
    if (!s->open) return refuse(out, cap, out_len, "vpad_not_open");
    if (!token_eq(s->token, tok)) return refuse(out, cap, out_len, "vpad_not_owner");
    s->last_seen_ms = now;
    if (bool_field(b, n, "live", 0)) s->live_ms = now;
    if (put(out, cap, &at,
            "{\"ok\":true,\"neutral\":%s,\"has_user\":%s,\"user\":%d,\"made_for\":0,\"seen_ms\":-1}",
            s->neutral ? "true" : "false", s->bound ? "true" : "null", (int)s->bound) != 0)
        return -1;
    *out_len = at;
    return 0;
}

int vpad_close_json(const vpad_env_t *env, const char *b, size_t n, char *out, size_t cap, size_t *out_len) {
    char tok[VPAD_TOKEN_HEX + 1];
    int idx = slot_index(b, n);
    seat_t *s;
    size_t at = 0;
    if (n > VPAD_REQ_MAX || idx < 0 || token_of(b, n, tok) != 0) return refuse(out, cap, out_len, "bad_request");
    s = &g_seats[idx];
    if (s->open) {
        if (!token_eq(s->token, tok)) return refuse(out, cap, out_len, "vpad_not_owner");
        remove_seat(env, s, "closed");
    }
    if (put(out, cap, &at, "{\"ok\":true}") != 0) return -1;
    *out_len = at;
    return 0;
}

int vpad_output_json(const vpad_env_t *env, const char *b, size_t n, char *out, size_t cap, size_t *out_len) {
    int idx = slot_index(b, n), rc, i;
    uint8_t buf[VPAD_SETTING_SIZE];
    size_t at = 0;
    if (n > VPAD_REQ_MAX || idx < 0) return refuse(out, cap, out_len, "bad_request");
    if (!g_seats[idx].open) return refuse(out, cap, out_len, "vpad_not_open");
    if (!env->setting) return refuse(out, cap, out_len, "vpad_unsupported");
    memset(buf, 0, sizeof buf);
    rc = env->setting(g_seats[idx].handle, buf);
    if (rc != 0) return refuse_code(out, cap, out_len, "vpad_failed", rc);
    /* Bytes 3-4 rumble, 5-7 light bar: one public project's reading, not confirmed here. */
    if (put(out, cap, &at, "{\"ok\":true,\"slot\":%d,\"motors\":[%u,%u],\"color\":[%u,%u,%u],\"raw\":\"",
            idx + VPAD_FIRST_SLOT, buf[3], buf[4], buf[5], buf[6], buf[7]) != 0)
        return -1;
    for (i = 0; i < VPAD_SETTING_USED; i++)
        if (put(out, cap, &at, "%02x", buf[i]) != 0) return -1;
    if (put(out, cap, &at, "\"}") != 0) return -1;
    *out_len = at;
    return 0;
}

int vpad_status_json(const vpad_env_t *env, char *out, size_t cap, size_t *out_len) {
    long long now = env->now_ms();
    size_t at = 0;
    int i;
    if (put(out, cap, &at, "{\"ok\":true,\"slots\":[") != 0) return -1;
    for (i = 0; i < VPAD_SLOTS; i++) {
        const seat_t *s = &g_seats[i];
        if (put(out, cap, &at, "%s{\"slot\":%d,\"player\":%d,\"open\":%s", i ? "," : "", i + VPAD_FIRST_SLOT,
                i + VPAD_FIRST_SLOT, s->open ? "true" : "false") != 0)
            return -1;
        if (s->open &&
            put(out, cap, &at,
                ",\"owner\":\"%08x\",\"handle\":%d,\"device_id\":\"0x%llx\",\"type\":%d,\"since_ms\":%lld,"
                "\"last_state_ms\":%lld,\"neutral\":%s,\"bound\":%d,\"inserts\":%u,\"insert_fails\":%u,"
                "\"last_code\":\"0x%08x\"",
                (unsigned)token_hash(s->token), (int)s->handle, (unsigned long long)s->device_id, (int)s->type,
                now - s->since_ms, s->last_state_ms < 0 ? -1LL : now - s->last_state_ms,
                s->neutral ? "true" : "false", (int)s->bound, (unsigned)s->inserts, (unsigned)s->insert_fails,
                (unsigned)s->last_code) != 0)
            return -1;
        if (put(out, cap, &at, "}") != 0) return -1;
    }
    if (put(out, cap, &at, "]}") != 0) return -1;
    *out_len = at;
    return 0;
}

/* ── Watchdog ─────────────────────────────────────────────────────────────────────────────────── */

int vpad_tick(const vpad_env_t *env, long long now) {
    int i, open = 0;
    for (i = 0; i < VPAD_SLOTS; i++) {
        seat_t *s = &g_seats[i];
        long long last;
        if (!s->open) continue;
        if (now - s->last_seen_ms >= VPAD_IDLE_DELETE_MS) {
            remove_seat(env, s, "idle");
            continue;
        }
        open++;
        last = s->last_state_ms > s->live_ms ? s->last_state_ms : s->live_ms;
        if (!s->neutral && now - last >= VPAD_NEUTRAL_MS) {
            data_at_rest(&s->data);
            s->neutral = 1;
            (void)insert_now(env, s, now);
        } else if (now - s->last_insert_ms >= VPAD_REFRESH_MS) {
            (void)insert_now(env, s, now);
        }
    }
    return open;
}

void vpad_stop(const vpad_env_t *env) {
    int i;
    for (i = 0; i < VPAD_SLOTS; i++) remove_seat(env, &g_seats[i], "helper stopping");
}

/* ── Console ──────────────────────────────────────────────────────────────────────────────────── */

#ifndef VPAD_HOST_TEST

#include <arpa/inet.h>
#include <errno.h>
#include <fcntl.h>
#include <netinet/in.h>
#include <poll.h>
#include <pthread.h>
#include <sys/socket.h>
#include <time.h>
#include <unistd.h>

#include <ps4/kernel.h>

#include "ava1_app_gen.h"
#include "cred_lock.h"

int sceKernelLoadStartModule(const char *path, size_t argc, const void *argv, uint32_t flags, void *opt, int *res);
int sceKernelDlsym(int handle, const char *symbol, void **addr);
/* Linked, as apps.c links it: looked up in a copy loaded by hand, the same call crashed on 9.00. */
int sceUserServiceInitialize(void *params);

/* The prototypes as the public PS4 virtual-pad payloads declare them (payload/padtest/README.md). */
typedef struct {
    int32_t size; /* 32 */
    int32_t user_id;
    int32_t reserved[6];
} vpad_add_param_t;
_Static_assert(sizeof(vpad_add_param_t) == 32, "AddDevice parameter is 32 bytes");

#define VPAD_RAISED_AUTHID 0x3800000000010003ULL
#define VPAD_KLOG_PORT 3232 /* the HEN's kernel-log server: /dev/klog has one reader */
/* With the 200 ms spent on what was logged before, under the engine's 2 s for a pad call. The line
 * comes within a few ms on a 9.00 PS4. */
#define VPAD_ADD_WAIT_MS 1500

static struct {
    int tried, ok;
    int (*pad_init)(void);
    int (*set_privilege)(int32_t);
    int (*add)(void *param, int32_t type);
    int (*remove)(int32_t handle);
    int (*insert)(int32_t handle, const void *data);
    int (*setting)(int32_t handle, void *buf);
    int (*bind)(uint64_t device_id, int32_t uid);
    int raised;
    uint64_t old_authid;
    uint8_t old_caps[16];
} V;

static pthread_mutex_t g_mu = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t g_added = PTHREAD_COND_INITIALIZER;
static int g_in_rpc; /* vpad_rpc holds g_mu around the open (the pad test calls without it) */
static int g_thread_on;
static char g_variant = VPAD_INIT_DEFAULT;

static long long c_now(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (long long)ts.tv_sec * 1000LL + ts.tv_nsec / 1000000LL;
}

void vpad_set_init_variant(char v) {
    g_variant = (v == '0' || v == 'A' || v == 'B' || v == 'C') ? v : VPAD_INIT_DEFAULT;
}

char vpad_init_variant(void) {
    return g_variant;
}

/* The console call in progress, for a watchdog that must say where a call never came back.
 * A word-sized pointer and a time: written by the calling thread, read by the watchdog. */
static const char *volatile g_step;
static volatile long long g_step_since;

const char *vpad_current_step(long long *since_ms) {
    const char *s = g_step;
    if (since_ms) *since_ms = g_step_since;
    return s;
}

static void step_in(const char *name, int quiet) {
    g_step_since = c_now();
    g_step = name;
    if (!quiet) vpad_log("%s ...", name);
}

static int step_out(int rc, int quiet) {
    const char *name = g_step;
    g_step = NULL;
    if (!quiet) vpad_log("%s -> 0x%08x (%lld ms)", name ? name : "?", (unsigned)rc, c_now() - g_step_since);
    return rc;
}

static void creds_raise(void) {
    static const uint8_t all[16] = {0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
                                    0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff};
    pid_t pid = getpid();
    if (V.raised) return;
    cred_lock();
    V.old_authid = kernel_get_ucred_authid(pid);
    kernel_get_ucred_caps(pid, V.old_caps);
    step_in("raise authid and caps", 0);
    kernel_set_ucred_authid(pid, VPAD_RAISED_AUTHID);
    kernel_set_ucred_caps(pid, all);
    (void)step_out(0, 0);
    V.raised = 1;
    vpad_log("authid 0x%llx -> 0x%llx (caps all ff)", (unsigned long long)V.old_authid,
             (unsigned long long)kernel_get_ucred_authid(pid));
    cred_unlock();
}

static void creds_restore(void) {
    pid_t pid = getpid();
    if (!V.raised) return;
    cred_lock();
    kernel_set_ucred_authid(pid, V.old_authid);
    kernel_set_ucred_caps(pid, V.old_caps);
    V.raised = 0;
    vpad_log("authid back to 0x%llx", (unsigned long long)kernel_get_ucred_authid(pid));
    cred_unlock();
}

static int load(const char *what, const char *const *paths, size_t n) {
    int h = -1;
    size_t i;
    for (i = 0; i < n && h < 0; i++) {
        step_in(what, 0);
        h = step_out(sceKernelLoadStartModule(paths[i], 0, NULL, 0, NULL, NULL), 0);
    }
    return h;
}

static void user_service_init(void) {
    int rc;
    step_in("sceUserServiceInitialize(NULL)", 0);
    rc = step_out(sceUserServiceInitialize(NULL), 0);
    if ((unsigned)rc == 0x80960003u) vpad_log("(already initialised: fine)");
}

static void pad_init(void) {
    vpad_log("authid now 0x%llx", (unsigned long long)kernel_get_ucred_authid(getpid()));
    step_in("scePadInit()", 0);
    (void)step_out(V.pad_init(), 0);
}

/* Once: libSceMbus and libScePad, the calls, then the set-up in the order
 * of the chosen variant (vpad_ps4.h). */
static int vdev_init(void) {
    static const char *const mbus[] = {"/system/common/lib/libSceMbus.sprx", "libSceMbus.sprx"};
    static const char *const pad[] = {"/system/common/lib/libScePad.sprx", "libScePad.sprx"};
    int hm, hp, rc;
    void *p;
    if (V.tried) return V.ok ? 0 : -1;
    V.tried = 1;
    vpad_log("set-up, variant %c", g_variant);
    hm = load("load libSceMbus", mbus, 2);
    if (hm < 0) {
        vpad_log("libSceMbus did not load (0x%x): not touching libScePad", (unsigned)hm);
        return -1;
    }
    hp = load("load libScePad", pad, 2);
    if (hp < 0) {
        vpad_log("libScePad did not load (0x%x)", (unsigned)hp);
        return -1;
    }
#define LOOK(h, field, name)                                                    \
    p = NULL;                                                                   \
    if (sceKernelDlsym(h, name, &p) == 0 && p) memcpy(&V.field, &p, sizeof p); \
    vpad_log("%s: %s", name, V.field ? "found" : "not on this PS4");
    LOOK(hp, pad_init, "scePadInit");
    LOOK(hp, set_privilege, "scePadSetProcessPrivilege");
    LOOK(hp, add, "scePadVirtualDeviceAddDevice");
    LOOK(hp, remove, "scePadVirtualDeviceDeleteDevice");
    LOOK(hp, insert, "scePadVirtualDeviceInsertData");
    LOOK(hp, setting, "scePadVirtualDeviceGetRemoteSetting");
    LOOK(hm, bind, "sceMbusBindDeviceWithUserId");
#undef LOOK
    if (!V.pad_init || !V.add || !V.remove || !V.insert) return -1;
    switch (g_variant) {
    case '0':
        creds_raise();
        pad_init();
        break;
    case 'B':
        pad_init();
        creds_raise();
        break;
    case 'A':
        creds_raise();
        user_service_init();
        pad_init();
        break;
    default: /* 'C' */
        user_service_init();
        pad_init();
        creds_raise();
        break;
    }
    if (V.set_privilege) {
        step_in("scePadSetProcessPrivilege(1)", 0);
        rc = step_out(V.set_privilege(1), 0);
        if ((unsigned)rc == 0x80920005u) vpad_log("(not initialised: scePadInit did not take)");
    }
    V.ok = 1;
    return 0;
}

/* The kernel log, to see the DeviceId the console gives a new pad: the HEN's log server first
 * (it holds /dev/klog when it runs), else /dev/klog itself. A non-blocking fd, or -1. */
static int klog_open(void) {
    struct sockaddr_in a;
    int fd = socket(AF_INET, SOCK_STREAM, 0);
    if (fd >= 0) {
        memset(&a, 0, sizeof a);
        a.sin_family = AF_INET;
        a.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
        a.sin_port = htons(VPAD_KLOG_PORT);
        if (connect(fd, (struct sockaddr *)&a, sizeof a) == 0 && fcntl(fd, F_SETFL, O_NONBLOCK) == 0) return fd;
        close(fd);
    }
    return open("/dev/klog", O_RDONLY | O_NONBLOCK);
}

/* Reads lines from fd until deadline; with want set, returns 1 at the first DEVICE_ADDED line. */
static int klog_scan(int fd, long long deadline, int want, uint64_t *id) {
    char buf[2048];
    size_t have = 0;
    for (;;) {
        struct pollfd pf;
        long long left = deadline - c_now();
        ssize_t got;
        char *nl;
        if (left <= 0) return 0;
        pf.fd = fd;
        pf.events = POLLIN;
        pf.revents = 0;
        if (poll(&pf, 1, (int)(left > 100 ? 100 : left)) <= 0) continue;
        got = read(fd, buf + have, sizeof buf - 1 - have);
        if (got <= 0) {
            if (got < 0 && (errno == EAGAIN || errno == EINTR)) continue;
            return 0;
        }
        have += (size_t)got;
        buf[have] = 0;
        while ((nl = strchr(buf, '\n')) != NULL) {
            *nl = 0;
            if (want && vpad_parse_device_added(buf, id)) {
                vpad_log("klog: %s", buf);
                return 1;
            }
            have -= (size_t)(nl + 1 - buf);
            memmove(buf, nl + 1, have + 1);
        }
        if (have >= sizeof buf - 1) have = 0; /* a line too long to be ours */
    }
}

static int add_pad(int32_t type, uint64_t *device_id) {
    vpad_add_param_t param;
    int fd, rc;
    if (vdev_init() != 0) return -1;
    step_in("open the kernel log", 0);
    fd = step_out(klog_open(), 0);
    if (fd < 0) {
        /* The new pad's id is only ever said there. One added without it could not be used, and not be
         * taken away again. */
        vpad_log("no kernel log to read (errno %d): no pad is added", errno);
        return -3;
    }
    (void)klog_scan(fd, c_now() + 200, 0, NULL); /* what was already there */
    memset(&param, 0, sizeof param);
    param.size = (int32_t)sizeof param;
    param.user_id = 1; /* "pick on the console": the console asks who uses the pad */
    apps_sony_lock();
    step_in("scePadVirtualDeviceAddDevice", 0);
    vpad_log("(type %d)", (int)type);
    rc = step_out(V.add(&param, type), 0);
    apps_sony_unlock();
    *device_id = 0;
    if (!klog_scan(fd, c_now() + VPAD_ADD_WAIT_MS, 1, device_id)) *device_id = 0;
    close(fd);
    vpad_log("DeviceId from the kernel log: 0x%llx", (unsigned long long)*device_id);
    if (*device_id == 0) return rc != 0 ? rc : -2;
    return 0; /* 0x803B0006 with a DeviceId logged: added (see vpad_ps4.h) */
}

/* The other guests' pads are fed while this one is added (g_adding keeps it to one at a time). */
static int c_add(int32_t type, uint64_t *device_id) {
    int rc, unlocked = g_in_rpc;
    if (unlocked) {
        g_in_rpc = 0;
        pthread_mutex_unlock(&g_mu);
    }
    rc = add_pad(type, device_id);
    if (unlocked) {
        pthread_mutex_lock(&g_mu);
        pthread_cond_broadcast(&g_added);
    }
    return rc;
}

/* InsertData runs every 16 ms: logged only for the first few and when a pad's answer changes. */
static int c_insert(int32_t handle, const vpad_pad_data_t *d) {
    static struct { int32_t handle; int last; } seen[VPAD_SLOTS];
    static unsigned n, next;
    unsigned i;
    int rc, quiet;
    if (!V.insert) return -1;
    quiet = n >= 3;
    step_in("scePadVirtualDeviceInsertData", quiet);
    rc = V.insert(handle, d);
    for (i = 0; i < VPAD_SLOTS && seen[i].handle != handle; i++) {}
    if (i == VPAD_SLOTS) {
        i = next++ % VPAD_SLOTS;
        seen[i].handle = handle;
        seen[i].last = 0;
    }
    (void)step_out(rc, quiet && rc == seen[i].last);
    n++;
    seen[i].last = rc;
    return rc;
}

static int c_remove(int32_t handle) {
    if (!V.remove) return -1;
    step_in("scePadVirtualDeviceDeleteDevice", 0);
    return step_out(V.remove(handle), 0);
}

static int c_setting(int32_t handle, uint8_t buf[VPAD_SETTING_SIZE]) {
    if (!V.setting) return -1;
    step_in("scePadVirtualDeviceGetRemoteSetting", 1);
    return step_out(V.setting(handle, buf), 1);
}

static int c_bind(uint64_t device_id, int32_t uid) {
    if (!V.bind) return -1;
    step_in("sceMbusBindDeviceWithUserId", 0);
    vpad_log("(0x%llx, 0x%08x)", (unsigned long long)device_id, (unsigned)uid);
    return step_out(V.bind(device_id, uid), 0);
}

static int c_foreground(int32_t *uid) {
    return apps_foreground_user(uid);
}

static const vpad_env_t g_env = {
    c_now, c_foreground, NULL, c_add, c_insert, c_remove, c_setting, c_bind,
};

const vpad_env_t *vpad_console_env(void) {
    return &g_env;
}

/* Runs while any pad is open; the raised authid goes back once none is. */
static void *watchdog_main(void *arg) {
    (void)arg;
    for (;;) {
        int open;
        pthread_mutex_lock(&g_mu);
        open = vpad_tick(&g_env, c_now());
        if (!open && !g_adding) {
            creds_restore();
            V.tried = V.ok = 0; /* raised again (and init again) on the next open */
            g_thread_on = 0;
            pthread_mutex_unlock(&g_mu);
            return NULL;
        }
        pthread_mutex_unlock(&g_mu);
        usleep(VPAD_TICK_MS * 1000);
    }
}

int vpad_rpc(uint16_t method, const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len) {
    int rc;
    char *o = (char *)out;
    pthread_mutex_lock(&g_mu);
    switch (method) {
    case AVA1_METHOD_VPAD_OPEN:
        g_in_rpc = 1;
        rc = vpad_open_json(&g_env, body, len, o, cap, out_len);
        g_in_rpc = 0;
        if (!g_thread_on && vpad_tick(&g_env, c_now()) > 0) {
            pthread_t t;
            if (pthread_create(&t, NULL, watchdog_main, NULL) == 0) {
                pthread_detach(t);
                g_thread_on = 1;
            }
        }
        if (!g_thread_on && !g_adding) {
            /* No pad was added (or nothing can watch it): as before this call, so the next open
             * raises and sets up again. */
            if (vpad_tick(&g_env, c_now()) > 0) {
                vpad_stop(&g_env);
                rc = refuse(o, cap, out_len, "vpad_failed");
            }
            creds_restore();
            V.tried = V.ok = 0;
        }
        break;
    case AVA1_METHOD_VPAD_STATE: rc = vpad_state_json(&g_env, body, len, o, cap, out_len); break;
    case AVA1_METHOD_VPAD_STATES: rc = vpad_states_json(&g_env, body, len, o, cap, out_len); break;
    case AVA1_METHOD_VPAD_HB: rc = vpad_hb_json(&g_env, body, len, o, cap, out_len); break;
    case AVA1_METHOD_VPAD_CLOSE: rc = vpad_close_json(&g_env, body, len, o, cap, out_len); break;
    case AVA1_METHOD_VPAD_OUTPUT: rc = vpad_output_json(&g_env, body, len, o, cap, out_len); break;
    case AVA1_METHOD_VPAD_STATUS: rc = vpad_status_json(&g_env, o, cap, out_len); break;
    default: rc = refuse(o, cap, out_len, "bad_request"); break;
    }
    pthread_mutex_unlock(&g_mu);
    return rc;
}

void vpad_console_stop(void) {
    pthread_mutex_lock(&g_mu);
    while (g_adding) pthread_cond_wait(&g_added, &g_mu); /* under 2 s: its pad is closed below */
    vpad_stop(&g_env);
    creds_restore();
    pthread_mutex_unlock(&g_mu);
    /* The watchdog sees no pad at its next step and ends: waited for (at most 1 s), so it is not
     * still in this helper's code when main returns. */
    {
        int i, on = 1;
        for (i = 0; i < 100 && on; i++) {
            pthread_mutex_lock(&g_mu);
            on = g_thread_on;
            pthread_mutex_unlock(&g_mu);
            if (on) usleep(10 * 1000);
        }
    }
}

#endif
