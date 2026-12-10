/* The engines connected to this helper and their Play grants: see play_mesh.h. */
#include "play_mesh.h"

#include <pthread.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "apps.h"

#define PATH_MAX_ 64

typedef struct {
    int used;
    uint8_t key[32];
    char name[64], kind[16], app[24];
    int play;              /* its last hello offered Play */
    unsigned play_port;    /* 0: not said */
    char join_ws[PATH_MAX_], app_ws[PATH_MAX_];
    uint64_t last_ms;
} engine_t;

typedef struct {
    int used;
    uint8_t key[32];
    char grant[65];
    char name[64];
    unsigned port;
    uint32_t ip;
    uint64_t until_ms;
} grant_t;

static pthread_mutex_t g_mu = PTHREAD_MUTEX_INITIALIZER;
static engine_t g_eng[PLAY_MESH_MAX];
static grant_t g_grants[PLAY_MESH_MAX];
static uint64_t g_rev;
static play_mesh_online_fn g_online;

void play_mesh_set_online(play_mesh_online_fn fn) {
    pthread_mutex_lock(&g_mu);
    g_online = fn;
    pthread_mutex_unlock(&g_mu);
}

void play_mesh_reset(void) {
    pthread_mutex_lock(&g_mu);
    memset(g_eng, 0, sizeof g_eng);
    memset(g_grants, 0, sizeof g_grants);
    g_rev = 0;
    pthread_mutex_unlock(&g_mu);
}

/* ---- output ---- */

typedef struct {
    char *p;
    size_t len, cap;
    int err;
} buf_t;

static void put(buf_t *b, const char *s) {
    size_t n = strlen(s);
    if (b->err || b->len + n + 1 > b->cap) {
        b->err = 1;
        return;
    }
    memcpy(b->p + b->len, s, n);
    b->len += n;
    b->p[b->len] = 0;
}

static void putf(buf_t *b, const char *fmt, ...) {
    char tmp[96];
    va_list ap;
    int k;
    va_start(ap, fmt);
    k = vsnprintf(tmp, sizeof tmp, fmt, ap);
    va_end(ap);
    if (k < 0 || (size_t)k >= sizeof tmp) {
        b->err = 1;
        return;
    }
    put(b, tmp);
}

/* A JSON string; control characters are never kept (clean_copy), quotes and backslashes escaped. */
static void putstr(buf_t *b, const char *s) {
    char one[3];
    put(b, "\"");
    for (; *s && !b->err; s++) {
        if (*s == '"' || *s == '\\') {
            one[0] = '\\';
            one[1] = *s;
            one[2] = 0;
        } else {
            one[0] = *s;
            one[1] = 0;
        }
        put(b, one);
    }
    put(b, "\"");
}

static void put_ip(buf_t *b, uint32_t ip_net) {
    const uint8_t *q = (const uint8_t *)&ip_net;
    putf(b, "\"%u.%u.%u.%u\"", q[0], q[1], q[2], q[3]);
}

static void to_hex(const uint8_t key[32], char hex[65]) {
    static const char d[] = "0123456789abcdef";
    int i;
    for (i = 0; i < 32; i++) {
        hex[i * 2] = d[key[i] >> 4];
        hex[i * 2 + 1] = d[key[i] & 15];
    }
    hex[64] = 0;
}

static int answer(size_t cap, int k) { return k < 0 || (size_t)k >= cap ? -1 : k; }

static int refuse(char *out, size_t cap, const char *err) {
    return answer(cap, snprintf(out, cap, "{\"ok\":false,\"err\":\"%s\"}", err));
}

/* ---- input ---- */

/* src into dst (dcap bytes with the NUL): control characters dropped, cut at a character boundary. */
static void clean_copy(char *dst, size_t dcap, const char *src) {
    size_t o = 0, s;
    unsigned char lead;
    size_t want;
    for (; *src && o + 1 < dcap; src++) {
        unsigned char c = (unsigned char)*src;
        if (c < 0x20 || c == 0x7f) continue;
        dst[o++] = (char)c;
    }
    /* a last character cut short loses its first bytes too */
    s = o;
    while (s > 0 && ((unsigned char)dst[s - 1] & 0xC0) == 0x80) s--;
    if (s > 0 && (unsigned char)dst[s - 1] >= 0xC0) {
        s--;
        lead = (unsigned char)dst[s];
        want = lead >= 0xF0 ? 4 : lead >= 0xE0 ? 3 : 2;
        if (o - s < want) o = s;
    }
    dst[o] = 0;
}

static void field(const char *body, size_t n, const char *key, char *dst, size_t dcap) {
    char tmp[256];
    dst[0] = 0;
    if (apps_json_str(body, n, key, tmp, sizeof tmp) == 0) clean_copy(dst, dcap, tmp);
}

/* The object value of top-level-ish "key" (the engine's own flat JSON): 1 with *v / *vl, else 0. */
static int object_value(const char *body, size_t n, const char *key, const char **v, size_t *vl) {
    char pat[24];
    size_t pl, i;
    int k = snprintf(pat, sizeof pat, "\"%s\"", key);
    if (k < 0 || (size_t)k >= sizeof pat) return 0;
    pl = (size_t)k;
    for (i = 0; i + pl <= n; i++) {
        size_t j;
        int depth = 0, in_str = 0;
        if (memcmp(body + i, pat, pl) != 0) continue;
        j = i + pl;
        while (j < n && (body[j] == ' ' || body[j] == '\t')) j++;
        if (j >= n || body[j] != ':') return 0;
        j++;
        while (j < n && (body[j] == ' ' || body[j] == '\t')) j++;
        if (j >= n || body[j] != '{') return 0;
        *v = body + j;
        for (; j < n; j++) {
            char c = body[j];
            if (in_str) {
                if (c == '\\' && j + 1 < n) j++;
                else if (c == '"') in_str = 0;
                continue;
            }
            if (c == '"') in_str = 1;
            else if (c == '{') depth++;
            else if (c == '}' && --depth == 0) {
                *vl = (size_t)(body + j + 1 - *v);
                return 1;
            }
        }
        return 0;
    }
    return 0;
}

/* "key": null in body: 1, else 0. */
static int is_null(const char *body, size_t n, const char *key) {
    char pat[24];
    size_t pl, i;
    int k = snprintf(pat, sizeof pat, "\"%s\"", key);
    if (k < 0 || (size_t)k >= sizeof pat) return 0;
    pl = (size_t)k;
    for (i = 0; i + pl <= n; i++) {
        size_t j;
        if (memcmp(body + i, pat, pl) != 0) continue;
        j = i + pl;
        while (j < n && (body[j] == ' ' || body[j] == '\t')) j++;
        if (j >= n || body[j] != ':') return 0;
        j++;
        while (j < n && (body[j] == ' ' || body[j] == '\t')) j++;
        return j + 4 <= n && memcmp(body + j, "null", 4) == 0;
    }
    return 0;
}

static unsigned port_of(const char *body, size_t n) {
    long long p = 0;
    return apps_json_int(body, n, "port", &p) == 0 && p > 0 && p < 65536 ? (unsigned)p : 0;
}

/* A path for the app: starts with '/', printable, no quote or backslash; else "". */
static void path_of(const char *body, size_t n, const char *key, char *dst, size_t dcap) {
    size_t i;
    dst[0] = 0;
    if (apps_json_str(body, n, key, dst, dcap) != 0 || dst[0] != '/') {
        dst[0] = 0;
        return;
    }
    for (i = 0; dst[i]; i++)
        if ((unsigned char)dst[i] < 0x21 || dst[i] == '"' || dst[i] == '\\' || dst[i] == 0x7f) {
            dst[0] = 0;
            return;
        }
}

static int hex64(char *s) {
    int i;
    for (i = 0; i < 64; i++) {
        char c = s[i];
        if (c >= 'A' && c <= 'F') s[i] = c = (char)(c - 'A' + 'a');
        if (!((c >= '0' && c <= '9') || (c >= 'a' && c <= 'f'))) return 0;
    }
    return s[64] == 0;
}

static engine_t *find_eng(const uint8_t key[32]) {
    int i;
    for (i = 0; i < PLAY_MESH_MAX; i++)
        if (g_eng[i].used && memcmp(g_eng[i].key, key, 32) == 0) return &g_eng[i];
    return NULL;
}

/* ---- the methods ---- */

int play_mesh_hello_json(const uint8_t caller[32], const char *body, size_t n, uint64_t now_ms,
                         const char *helper_version, char *out, size_t cap) {
    engine_t e, *d;
    const char *pv = NULL;
    size_t pvl = 0;
    char hex[65];
    int isnew, i;
    uint64_t rev;
    buf_t b = { out, 0, cap, 0 };
    if (!caller || !body || !out || n > PLAY_MESH_REQ_MAX) return refuse(out, cap, "bad_request");
    memset(&e, 0, sizeof e);
    field(body, n, "name", e.name, sizeof e.name);
    field(body, n, "kind", e.kind, sizeof e.kind);
    field(body, n, "app", e.app, sizeof e.app);
    if (object_value(body, n, "play", &pv, &pvl)) {
        e.play = 1;
        e.play_port = port_of(pv, pvl);
        path_of(pv, pvl, "join_ws", e.join_ws, sizeof e.join_ws);
        path_of(pv, pvl, "app_ws", e.app_ws, sizeof e.app_ws);
    }
    pthread_mutex_lock(&g_mu);
    d = find_eng(caller);
    isnew = d == NULL;
    if (!d) {
        /* a free slot, else the one heard from longest ago */
        for (i = 0; i < PLAY_MESH_MAX && !d; i++)
            if (!g_eng[i].used) d = &g_eng[i];
        if (!d) {
            d = &g_eng[0];
            for (i = 1; i < PLAY_MESH_MAX; i++)
                if (g_eng[i].last_ms < d->last_ms) d = &g_eng[i];
        }
    }
    e.used = 1;
    memcpy(e.key, caller, 32);
    e.last_ms = now_ms;
    *d = e;
    rev = ++g_rev;
    pthread_mutex_unlock(&g_mu);
    to_hex(caller, hex);
    put(&b, "{\"ok\":true,\"you\":");
    putstr(&b, hex);
    put(&b, ",\"helper\":");
    putstr(&b, helper_version ? helper_version : "");
    /* This helper serves PS4Upload Play's app API (127.0.0.1:9132, app_api.h). */
    putf(&b, ",\"app_api\":true,\"rev\":%llu,\"new\":%s", (unsigned long long)rev, isnew ? "true" : "false");
    put(&b, ",\"settings\":{\"require_approval\":false,\"prune_days\":0}}");
    return b.err ? refuse(out, cap, "reply_too_large") : (int)b.len;
}

static void expire_locked(uint64_t now_ms) {
    int i;
    for (i = 0; i < PLAY_MESH_MAX; i++)
        if (g_grants[i].used && g_grants[i].until_ms <= now_ms) memset(&g_grants[i], 0, sizeof g_grants[i]);
}

/* The grants the last take handed out, until it is known that the answer went. */
static grant_t g_taken[PLAY_MESH_MAX];
static int g_ntaken;

/* A grant of `key` that is out is settled: a newer one, or its withdrawal, came. */
static void taken_forget_locked(const uint8_t key[32]) {
    int i;
    for (i = 0; i < g_ntaken; i++)
        if (g_taken[i].used && memcmp(g_taken[i].key, key, 32) == 0) memset(&g_taken[i], 0, sizeof g_taken[i]);
}

int play_mesh_grant_json(const uint8_t caller[32], uint32_t ip, const char *body, size_t n, uint64_t now_ms,
                         char *out, size_t cap) {
    char g[80];
    long long ttl = PLAY_GRANT_TTL_DEFAULT_S;
    grant_t *slot = NULL;
    int i;
    if (!caller || !body || !out || n > PLAY_MESH_REQ_MAX) return refuse(out, cap, "bad_request");
    if (is_null(body, n, "grant")) {
        pthread_mutex_lock(&g_mu);
        taken_forget_locked(caller);
        for (i = 0; i < PLAY_MESH_MAX; i++)
            if (g_grants[i].used && memcmp(g_grants[i].key, caller, 32) == 0) memset(&g_grants[i], 0, sizeof g_grants[i]);
        pthread_mutex_unlock(&g_mu);
        return answer(cap, snprintf(out, cap, "{\"ok\":true,\"expires_s\":0}"));
    }
    if (apps_json_str(body, n, "grant", g, sizeof g) != 0 || strlen(g) != 64 || !hex64(g))
        return refuse(out, cap, "bad_request");
    if (apps_json_int(body, n, "ttl_s", &ttl) != 0) ttl = PLAY_GRANT_TTL_DEFAULT_S;
    if (ttl < (long long)PLAY_GRANT_TTL_MIN_S) ttl = PLAY_GRANT_TTL_MIN_S;
    if (ttl > (long long)PLAY_GRANT_TTL_MAX_S) ttl = PLAY_GRANT_TTL_MAX_S;
    pthread_mutex_lock(&g_mu);
    expire_locked(now_ms);
    taken_forget_locked(caller);
    for (i = 0; i < PLAY_MESH_MAX; i++)
        if (g_grants[i].used && memcmp(g_grants[i].key, caller, 32) == 0) slot = &g_grants[i];
    for (i = 0; !slot && i < PLAY_MESH_MAX; i++)
        if (!g_grants[i].used) slot = &g_grants[i];
    if (!slot) {
        /* full: the one closest to its end makes room (a grant is only an offer, renewed) */
        slot = &g_grants[0];
        for (i = 1; i < PLAY_MESH_MAX; i++)
            if (g_grants[i].until_ms < slot->until_ms) slot = &g_grants[i];
    }
    memset(slot, 0, sizeof *slot);
    slot->used = 1;
    memcpy(slot->key, caller, 32);
    memcpy(slot->grant, g, 65);
    field(body, n, "engine_name", slot->name, sizeof slot->name);
    slot->port = port_of(body, n);
    slot->ip = ip;
    slot->until_ms = now_ms + (uint64_t)ttl * 1000u;
    pthread_mutex_unlock(&g_mu);
    return answer(cap, snprintf(out, cap, "{\"ok\":true,\"expires_s\":%lld}", ttl));
}

/* ---- the readers ---- */

static int is_tailnet(uint32_t ip_net) {
    const uint8_t *q = (const uint8_t *)&ip_net;
    return q[0] == 100 && (q[1] & 0xC0) == 64; /* 100.64.0.0/10 */
}

static void put_engine(buf_t *b, const play_mesh_online_t *o, const engine_t *d) {
    char hex[65];
    to_hex(o->key, hex);
    put(b, "{\"id\":");
    putstr(b, hex);
    put(b, ",\"name\":");
    putstr(b, d && d->name[0] ? d->name : o->name);
    put(b, ",\"kind\":");
    putstr(b, d ? d->kind : "");
    put(b, ",\"version\":");
    putstr(b, d ? d->app : "");
    put(b, ",\"addr\":");
    put_ip(b, o->ip);
    putf(b, ",\"tailnet\":%s", is_tailnet(o->ip) ? "true" : "false");
    if (d && d->play_port) putf(b, ",\"port\":%u", d->play_port);
    else put(b, ",\"port\":null");
    put(b, ",\"join_ws\":");
    if (d && d->join_ws[0]) putstr(b, d->join_ws);
    else put(b, "null");
    put(b, ",\"app_ws\":");
    if (d && d->app_ws[0]) putstr(b, d->app_ws);
    else put(b, "null");
    put(b, "}");
}

int play_mesh_engines_json(uint64_t now_ms, char *out, size_t cap) {
    play_mesh_online_t *on;
    play_mesh_online_fn fn;
    int non = 0, i, best = -1;
    uint64_t best_at = 0;
    buf_t b = { out, 0, cap, 0 };
    (void)now_ms;
    if (!out || cap < 64) return -1;
    if (!(on = calloc(PLAY_MESH_MAX * 2, sizeof *on))) return -1;
    pthread_mutex_lock(&g_mu);
    fn = g_online;
    pthread_mutex_unlock(&g_mu);
    /* the hook takes the AVA1 server's own lock: never called under ours */
    if (fn) non = fn(on, PLAY_MESH_MAX * 2);
    if (non < 0) non = 0;
    pthread_mutex_lock(&g_mu);
    for (i = 0; i < non; i++) {
        const engine_t *d = find_eng(on[i].key);
        if (!d || !d->play || !on[i].ip) continue;
        if (best < 0 || d->last_ms > best_at) {
            best = i;
            best_at = d->last_ms;
        }
    }
    put(&b, "{\"engine\":");
    if (best >= 0) put_engine(&b, &on[best], find_eng(on[best].key));
    else put(&b, "null");
    put(&b, ",\"online\":[");
    for (i = 0; i < non; i++) {
        if (i) put(&b, ",");
        put_engine(&b, &on[i], find_eng(on[i].key));
    }
    put(&b, "]}");
    pthread_mutex_unlock(&g_mu);
    free(on);
    return b.err ? -1 : (int)b.len;
}

void play_mesh_grants_sent(int sent, uint64_t now_ms) {
    int i, k;
    pthread_mutex_lock(&g_mu);
    for (i = 0; !sent && i < g_ntaken; i++) {
        if (!g_taken[i].used || g_taken[i].until_ms <= now_ms) continue;
        for (k = 0; k < PLAY_MESH_MAX; k++)
            if (!g_grants[k].used) {
                g_grants[k] = g_taken[i];
                break;
            }
    }
    memset(g_taken, 0, sizeof g_taken);
    g_ntaken = 0;
    pthread_mutex_unlock(&g_mu);
}

int play_mesh_grants_take_json(uint64_t now_ms, char *out, size_t cap) {
    grant_t got[PLAY_MESH_MAX];
    engine_t who[PLAY_MESH_MAX];
    int n = 0, i;
    buf_t b = { out, 0, cap, 0 };
    if (!out || cap < 32) return -1;
    pthread_mutex_lock(&g_mu);
    expire_locked(now_ms);
    for (i = 0; i < PLAY_MESH_MAX; i++)
        if (g_grants[i].used) {
            const engine_t *d = find_eng(g_grants[i].key);
            if (d) who[n] = *d;
            else memset(&who[n], 0, sizeof who[n]);
            got[n++] = g_grants[i];
            /* one time: handed out once, then gone (the engine sends a fresh one later) */
            memset(&g_grants[i], 0, sizeof g_grants[i]);
        }
    memset(g_taken, 0, sizeof g_taken);
    memcpy(g_taken, got, (size_t)n * sizeof got[0]);
    g_ntaken = n;
    pthread_mutex_unlock(&g_mu);
    put(&b, "{\"grants\":[");
    for (i = 0; i < n; i++) {
        char hex[65];
        unsigned port = got[i].port ? got[i].port : who[i].play_port;
        to_hex(got[i].key, hex);
        if (i) put(&b, ",");
        put(&b, "{\"engine_id\":");
        putstr(&b, hex);
        put(&b, ",\"name\":");
        putstr(&b, got[i].name[0] ? got[i].name : who[i].name);
        put(&b, ",\"kind\":");
        putstr(&b, who[i].kind);
        put(&b, ",\"addr\":");
        if (got[i].ip) put_ip(&b, got[i].ip);
        else put(&b, "null");
        if (port) putf(&b, ",\"port\":%u", port);
        else put(&b, ",\"port\":null");
        put(&b, ",\"app_ws\":");
        if (who[i].app_ws[0]) putstr(&b, who[i].app_ws);
        else put(&b, "null");
        put(&b, ",\"grant\":");
        putstr(&b, got[i].grant);
        putf(&b, ",\"expires_s\":%llu}", (unsigned long long)((got[i].until_ms - now_ms + 999u) / 1000u));
    }
    put(&b, "]}");
    if (b.err) {
        /* never lost to a short buffer: put them back */
        play_mesh_grants_sent(0, now_ms);
        return -1;
    }
    return (int)b.len;
}
