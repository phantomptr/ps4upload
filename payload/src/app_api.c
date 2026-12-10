/* The loopback app API's pure part: request checks, routing and answers (see app_api.h). No
 * sockets and no Sony calls here: the operations come in through app_api_ops_t, so the host
 * self-test (tests/app_api_selftest.c) drives every route with fakes. */
#include "app_api.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "apps.h"

static char lower(char c) { return (c >= 'A' && c <= 'Z') ? (char)(c + 32) : c; }

static int same_nocase(const char *a, size_t an, const char *lit) {
    size_t i;
    if (strlen(lit) != an) return 0;
    for (i = 0; i < an; i++)
        if (lower(a[i]) != lit[i]) return 0;
    return 1;
}

int app_api_host_ok(const char *host, unsigned port) {
    char want[16];
    const char *colon;
    if (!host || !host[0] || port == 0 || port > 65535) return 0;
    colon = strrchr(host, ':');
    if (!colon) return 0; /* the app always names the port; a bare name is someone else's */
    snprintf(want, sizeof want, "%u", port);
    if (strcmp(colon + 1, want) != 0) return 0;
    return same_nocase(host, (size_t)(colon - host), "127.0.0.1") ||
           same_nocase(host, (size_t)(colon - host), "localhost");
}

/* ---- the request head ---- */

static void trim(const char **s, const char **e) {
    while (*s < *e && (**s == ' ' || **s == '\t')) (*s)++;
    while (*e > *s && ((*e)[-1] == ' ' || (*e)[-1] == '\t')) (*e)--;
}

int app_api_parse(const char *buf, size_t len, app_api_req_t *r) {
    size_t i, end = 0;
    const char *p, *e, *sp1, *sp2, *line_end;
    int have_len = 0;
    memset(r, 0, sizeof *r);
    for (i = 0; i + 3 < len; i++)
        if (buf[i] == '\r' && buf[i + 1] == '\n' && buf[i + 2] == '\r' && buf[i + 3] == '\n') {
            end = i + 4;
            break;
        }
    if (!end) return APP_API_PARSE_SHORT;
    r->header_len = end;
    /* the request line: METHOD SP PATH SP HTTP/1.x */
    p = buf;
    for (line_end = p; line_end < buf + end && *line_end != '\r'; line_end++) {
    }
    sp1 = memchr(p, ' ', (size_t)(line_end - p));
    if (!sp1 || sp1 == p || (size_t)(sp1 - p) >= sizeof r->method) return APP_API_PARSE_BAD;
    sp2 = memchr(sp1 + 1, ' ', (size_t)(line_end - sp1 - 1));
    if (!sp2 || sp2 == sp1 + 1) return APP_API_PARSE_BAD;
    if ((size_t)(line_end - sp2 - 1) < 8 || memcmp(sp2 + 1, "HTTP/1.", 7) != 0) return APP_API_PARSE_BAD;
    memcpy(r->method, p, (size_t)(sp1 - p));
    {
        const char *q = memchr(sp1 + 1, '?', (size_t)(sp2 - sp1 - 1));
        const char *pe = q ? q : sp2;
        if ((size_t)(pe - sp1 - 1) >= sizeof r->path || sp1[1] != '/') return APP_API_PARSE_BAD;
        memcpy(r->path, sp1 + 1, (size_t)(pe - sp1 - 1));
    }
    for (i = 0; r->method[i]; i++)
        if (r->method[i] < 'A' || r->method[i] > 'Z') return APP_API_PARSE_BAD;
    /* the headers */
    p = line_end + 2;
    while (p < buf + end - 2) {
        const char *colon, *vs, *ve;
        for (e = p; e < buf + end && *e != '\r'; e++) {
        }
        if (e == p) break;
        colon = memchr(p, ':', (size_t)(e - p));
        if (!colon) return APP_API_PARSE_BAD;
        vs = colon + 1;
        ve = e;
        trim(&vs, &ve);
        if (same_nocase(p, (size_t)(colon - p), "host")) {
            if ((size_t)(ve - vs) >= sizeof r->host) return APP_API_PARSE_BAD;
            memcpy(r->host, vs, (size_t)(ve - vs));
            r->host[ve - vs] = 0;
        } else if (same_nocase(p, (size_t)(colon - p), "content-length")) {
            size_t v = 0;
            const char *d;
            if (vs == ve || have_len) return APP_API_PARSE_BAD;
            for (d = vs; d < ve; d++) {
                if (*d < '0' || *d > '9') return APP_API_PARSE_BAD;
                v = v * 10 + (size_t)(*d - '0');
                if (v > APP_API_BODY_MAX) return APP_API_PARSE_TOO_BIG;
            }
            r->content_length = v;
            have_len = 1;
        } else if (same_nocase(p, (size_t)(colon - p), "transfer-encoding")) {
            r->chunked = 1;
        } else if (same_nocase(p, (size_t)(colon - p), "origin")) {
            r->has_origin = 1;
        }
        p = e + 2;
    }
    return APP_API_PARSE_OK;
}

int app_api_request_ready(const char *buf, size_t len, size_t *total) {
    app_api_req_t r;
    int rc = app_api_parse(buf, len, &r);
    if (rc == APP_API_PARSE_SHORT) return len >= APP_API_REQ_MAX ? -2 : 0;
    if (rc == APP_API_PARSE_TOO_BIG) return -2;
    if (rc != APP_API_PARSE_OK || r.chunked) return -1;
    if (r.header_len + r.content_length > APP_API_REQ_MAX) return -2;
    if (total) *total = r.header_len + r.content_length;
    return len >= r.header_len + r.content_length ? 1 : 0;
}

/* ---- Remote Play readiness ---- */

static int is_object(const char *s, size_t n) {
    while (n && (s[n - 1] == ' ' || s[n - 1] == '\n' || s[n - 1] == '\r')) n--;
    return n >= 2 && s[0] == '{' && s[n - 1] == '}';
}

int app_api_rp_summary(const char *raw, size_t n, char *out, size_t cap) {
    long long fg = -1;
    char acct[32] = "";
    int signed_in, activated, k;
    if (!raw || !out) return -1;
    while (n && (raw[n - 1] == ' ' || raw[n - 1] == '\n' || raw[n - 1] == '\r')) n--;
    if (!is_object(raw, n) || apps_json_int(raw, n, "foreground", &fg) != 0) return -1;
    if (apps_json_str(raw, n, "account_id", acct, sizeof acct) != 0) acct[0] = 0;
    signed_in = fg > 0;
    activated = signed_in && acct[0] != 0;
    k = snprintf(out, cap,
                 "{\"ready\":%s,\"service_on\":true,\"service_known\":false,\"user_on\":true,"
                 "\"needs_user_permission\":false,\"signed_in\":%s,\"psn_activated\":%s,\"readiness\":",
                 activated ? "true" : "false", signed_in ? "true" : "false", activated ? "true" : "false");
    if (k < 0 || (size_t)k + n + 2 > cap) return -1;
    memcpy(out + k, raw, n);
    out[k + n] = '}';
    out[k + n + 1] = 0;
    return k + (int)n + 1;
}

/* ---- routes ---- */

enum {
    R_VERSION = 1,
    R_STATUS,
    R_ROOM,
    R_GRANTS,
    R_INTENT,
    R_RP,
    R_RP_ENABLE,
    R_RP_PIN_REQ,
    R_RP_PIN_GET,
    R_RP_PIN_CANCEL,
    R_MESH,
    R_FWD_OPEN,
    R_FWD_GET,
    R_FWD_CLOSE
};

static const struct {
    const char *method, *path;
    int id;
} ROUTES[] = {
    { "GET", "/v1/version", R_VERSION },
    { "GET", "/v1/status", R_STATUS },
    { "GET", "/v1/room", R_ROOM },
    { "GET", "/v1/play/grants", R_GRANTS },
    { "POST", "/v1/play/grants", R_GRANTS },
    { "GET", "/v1/intent", R_INTENT },
    { "GET", "/v1/rp", R_RP },
    { "POST", "/v1/rp/enable", R_RP_ENABLE },
    { "POST", "/v1/rp/pin", R_RP_PIN_REQ },
    { "GET", "/v1/rp/pin", R_RP_PIN_GET },
    { "POST", "/v1/rp/pin/cancel", R_RP_PIN_CANCEL },
    { "GET", "/v1/mesh", R_MESH },
    { "POST", "/v1/tailnet/forward", R_FWD_OPEN },
    { "GET", "/v1/tailnet/forward", R_FWD_GET },
    { "POST", "/v1/tailnet/forward/close", R_FWD_CLOSE },
};

/* The route for (method, path): its id, 0 unknown path, -1 known path with another method. */
static int route_of(const char *method, const char *path) {
    size_t i;
    int known = 0;
    for (i = 0; i < sizeof ROUTES / sizeof ROUTES[0]; i++) {
        if (strcmp(path, ROUTES[i].path) != 0) continue;
        known = 1;
        if (!strcmp(method, ROUTES[i].method)) return ROUTES[i].id;
    }
    return known ? -1 : 0;
}

static int lit(char *out, size_t cap, const char *s) {
    int k = snprintf(out, cap, "%s", s);
    return k < 0 || (size_t)k >= cap ? -1 : k;
}

static int err_body(char *out, size_t cap, const char *token) {
    int k = snprintf(out, cap, "{\"error\":\"%s\"}", token);
    return k < 0 || (size_t)k >= cap ? -1 : k;
}

/* The version as a JSON string's inside: anything but plain characters is dropped. */
static void version_text(const app_api_ops_t *ops, char *out, size_t cap) {
    const char *v = ops->version ? ops->version : "";
    size_t o = 0;
    for (; *v && o + 1 < cap; v++)
        if ((unsigned char)*v >= 0x20 && *v != '"' && *v != '\\') out[o++] = *v;
    out[o] = 0;
}

/* The readiness summary through ops; -1 when it could not be read. */
static int rp_answer(const app_api_ops_t *ops, char *out, size_t cap) {
    char *raw;
    int n, k;
    if (!ops->rp_readiness) return -1;
    raw = malloc(2048);
    if (!raw) return -1;
    n = ops->rp_readiness(ops->ctx, raw, 2048);
    k = n > 0 && (size_t)n < 2048 ? app_api_rp_summary(raw, (size_t)n, out, cap) : -1;
    free(raw);
    return k;
}

/* {"helper":{..},"rp":..,"mesh":..,"forward":..,"room":null}: a part that cannot be read is null. */
static int status_answer(const app_api_ops_t *ops, char *out, size_t cap) {
    char *part = malloc(APP_API_OUT_MAX), ver[64];
    size_t at;
    int k, pn;
    if (!part) return -1;
    version_text(ops, ver, sizeof ver);
    k = snprintf(out, cap, "{\"helper\":{\"version\":\"%s\",\"api\":%d},\"rp\":", ver, APP_API_VERSION);
    if (k < 0 || (size_t)k >= cap) goto fail;
    at = (size_t)k;
#define APPEND(call, tail)                                                     \
    do {                                                                       \
        const char *src = "null";                                              \
        size_t sl = 4;                                                         \
        pn = (call);                                                           \
        if (pn > 0 && (size_t)pn < APP_API_OUT_MAX && is_object(part, (size_t)pn)) { \
            src = part;                                                        \
            sl = (size_t)pn;                                                   \
        }                                                                      \
        if (at + sl + strlen(tail) + 1 > cap) goto fail;                       \
        memcpy(out + at, src, sl);                                             \
        at += sl;                                                              \
        memcpy(out + at, tail, strlen(tail));                                  \
        at += strlen(tail);                                                    \
    } while (0)
    APPEND(rp_answer(ops, part, APP_API_OUT_MAX), ",\"mesh\":");
    APPEND(ops->mesh ? ops->mesh(ops->ctx, part, APP_API_OUT_MAX) : -1,
           ",\"forward\":{\"state\":\"tailnet_off\"},\"room\":null}");
#undef APPEND
    out[at] = 0;
    free(part);
    return (int)at;
fail:
    free(part);
    return -1;
}

static const char *reason(int status) {
    switch (status) {
    case 200: return "OK";
    case 400: return "Bad Request";
    case 403: return "Forbidden";
    case 404: return "Not Found";
    case 405: return "Method Not Allowed";
    case 409: return "Conflict";
    case 413: return "Payload Too Large";
    case 429: return "Too Many Requests";
    case 503: return "Service Unavailable";
    default: return "Internal Server Error";
    }
}

static size_t respond(char *out, size_t cap, int status, const char *body, size_t blen) {
    int h = snprintf(out, cap,
                     "HTTP/1.1 %d %s\r\nContent-Type: application/json\r\nContent-Length: %u\r\n"
                     "Cache-Control: no-store\r\nConnection: close\r\n\r\n",
                     status, reason(status), (unsigned)blen);
    if (h < 0 || (size_t)h + blen > cap) {
        static const char k500[] = "HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        if (cap < sizeof k500) return 0;
        memcpy(out, k500, sizeof k500 - 1);
        return sizeof k500 - 1;
    }
    memcpy(out + h, body, blen);
    return (size_t)h + blen;
}

static size_t respond_err(char *out, size_t cap, int status, const char *token) {
    char b[96];
    int k = err_body(b, sizeof b, token);
    return respond(out, cap, status, b, k > 0 ? (size_t)k : 0);
}

/* "confirm": true in body: 1, else 0. */
static int confirmed(const char *body, size_t n) {
    static const char key[] = "\"confirm\"";
    size_t i, j;
    for (i = 0; i + sizeof key - 1 <= n; i++) {
        if (memcmp(body + i, key, sizeof key - 1) != 0) continue;
        j = i + sizeof key - 1;
        while (j < n && (body[j] == ' ' || body[j] == '\t')) j++;
        if (j >= n || body[j] != ':') return 0;
        j++;
        while (j < n && (body[j] == ' ' || body[j] == '\t')) j++;
        return j + 4 <= n && memcmp(body + j, "true", 4) == 0;
    }
    return 0;
}

size_t app_api_handle(const char *req, size_t len, unsigned port, const app_api_ops_t *ops, char *out, size_t cap) {
    app_api_req_t r;
    const char *body;
    size_t blen, resp;
    char *b;
    int id, http = 200, n = -1, rc;
    if (len > APP_API_REQ_MAX) return respond_err(out, cap, 413, "too_large");
    rc = app_api_parse(req, len, &r);
    if (rc == APP_API_PARSE_TOO_BIG) return respond_err(out, cap, 413, "too_large");
    if (rc != APP_API_PARSE_OK || r.chunked || r.header_len + r.content_length > len)
        return respond_err(out, cap, 400, "bad_request");
    if (!app_api_host_ok(r.host, port)) return respond_err(out, cap, 403, "bad_host");
    if (r.has_origin) return respond_err(out, cap, 403, "origin_refused");
    id = route_of(r.method, r.path);
    if (id == 0) return respond_err(out, cap, 404, "not_found");
    if (id < 0) return respond_err(out, cap, 405, "method_not_allowed");
    body = req + r.header_len;
    blen = r.content_length;
    b = malloc(APP_API_OUT_MAX);
    if (!b) return respond_err(out, cap, 500, "out_of_memory");
    switch (id) {
    case R_VERSION: {
        char ver[64];
        version_text(ops, ver, sizeof ver);
        n = snprintf(b, APP_API_OUT_MAX, "{\"helper\":\"%s\",\"api\":%d}", ver, APP_API_VERSION);
        break;
    }
    case R_STATUS: n = status_answer(ops, b, APP_API_OUT_MAX); break;
    case R_ROOM: n = lit(b, APP_API_OUT_MAX, "{\"room\":null,\"rooms\":[]}"); break;
    case R_INTENT: n = lit(b, APP_API_OUT_MAX, "{\"intent\":null}"); break;
    case R_GRANTS:
        if (ops->grants_allow && !ops->grants_allow(ops->ctx)) {
            free(b);
            return respond_err(out, cap, 429, "slow_down");
        }
        n = ops->grants_take ? ops->grants_take(ops->ctx, b, APP_API_OUT_MAX) : lit(b, APP_API_OUT_MAX, "{\"grants\":[]}");
        break;
    case R_RP:
        n = rp_answer(ops, b, APP_API_OUT_MAX);
        if (n < 0) {
            http = 503;
            n = err_body(b, APP_API_OUT_MAX, "rp_unreadable");
        }
        break;
    case R_RP_ENABLE:
        /* The PS4's Remote Play setting is not this helper's to change. */
        http = blen && confirmed(body, blen) ? 409 : 400;
        n = err_body(b, APP_API_OUT_MAX, http == 409 ? "unsupported" : "confirm_required");
        break;
    case R_RP_PIN_REQ:
        /* A PS4 shows the PIN itself (Settings › Remote Play Connection Settings › Add Device). */
        http = 409;
        n = err_body(b, APP_API_OUT_MAX, "unsupported");
        break;
    case R_RP_PIN_GET:
        n = lit(b, APP_API_OUT_MAX, "{\"state\":\"idle\",\"pin\":\"\",\"seconds_left\":0,\"err\":\"\"}");
        break;
    case R_RP_PIN_CANCEL:
    case R_FWD_CLOSE: n = lit(b, APP_API_OUT_MAX, "{\"ok\":true}"); break;
    case R_MESH:
        if (ops->mesh) n = ops->mesh(ops->ctx, b, APP_API_OUT_MAX);
        break;
    case R_FWD_OPEN:
        /* PS4Upload has no tailnet: the app falls back to the other ways. */
        http = 409;
        n = err_body(b, APP_API_OUT_MAX, "unsupported");
        break;
    case R_FWD_GET: n = lit(b, APP_API_OUT_MAX, "{\"state\":\"tailnet_off\"}"); break;
    default: break;
    }
    if (n < 0 || (size_t)n >= APP_API_OUT_MAX || !is_object(b, (size_t)n)) {
        free(b);
        return respond_err(out, cap, 500, "internal");
    }
    resp = respond(out, cap, http, b, (size_t)n);
    free(b);
    return resp;
}
