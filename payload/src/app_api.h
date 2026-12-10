/* The helper's loopback app API for PS4Upload Play, on 127.0.0.1:PS4UPLOAD_APP_API_PORT (9132),
 * after PS5Upload's helper app API. The app's side: apps/play/src/app/helper.cpp.
 *
 * Always on while the helper runs and bound to 127.0.0.1 only. Loopback is the boundary, so there
 * is no token; on top of it:
 *   - the Host header must be 127.0.0.1:<port> or localhost:<port> (a page in the console's browser
 *     that points a DNS name at 127.0.0.1 sends its own name: 403 bad_host);
 *   - a request with an Origin header is refused (403 origin_refused): browsers send one on every
 *     cross-origin fetch and every POST, the app never does;
 *   - a request is at most APP_API_REQ_MAX bytes (413 too_large), no chunked bodies (400).
 *
 * JSON in and out:
 *   GET  /v1/version          {"helper":"<version>","api":2}
 *   GET  /v1/status           {"helper":{"version","api"},"rp":<GET /v1/rp or null>,"mesh":<GET /v1/mesh
 *                              or null>,"forward":{"state":"tailnet_off"},"room":null}
 *   GET  /v1/room             {"room":null,"rooms":[]} (rooms hosted here are not reported on a PS4 yet)
 *   GET|POST /v1/play/grants  {"grants":[...]} (play_mesh.h): each handed out once; at most
 *                             APP_API_GRANT_READS reads a minute (429 slow_down past that)
 *   GET  /v1/intent           {"intent":null}: nothing on a PS4 asks the app to open somewhere yet
 *   GET  /v1/rp               Remote Play readiness (app_api_rp_summary)
 *   POST /v1/rp/enable        {"confirm":true} -> 409 {"error":"unsupported"}: this helper cannot
 *                             change the PS4's Remote Play setting (400 confirm_required without the flag)
 *   POST /v1/rp/pin           409 {"error":"unsupported"}: a PS4 shows its PIN in Settings ›
 *                             Remote Play Connection Settings › Add Device; this helper cannot make one
 *   GET  /v1/rp/pin           {"state":"idle","pin":"","seconds_left":0,"err":""}
 *   POST /v1/rp/pin/cancel    {"ok":true}
 *   GET  /v1/mesh             the engines connected to this helper (play_mesh.h)
 *   POST /v1/tailnet/forward  409 {"error":"unsupported"}: PS4Upload has no tailnet
 *   GET  /v1/tailnet/forward  {"state":"tailnet_off"}
 *   POST /v1/tailnet/forward/close  {"ok":true}
 * Errors are {"error":"<token>"} with a 4xx/5xx status. Wrong method: 405 method_not_allowed;
 * unknown path: 404 not_found.
 *
 * This file is the pure part (request checks, routing, answers), host-tested with fake operations
 * (tests/app_api_selftest.c); app_api_server.c is the listener and the real operations. */
#ifndef PS4UPLOAD_APP_API_H
#define PS4UPLOAD_APP_API_H

#include <stddef.h>
#include <stdint.h>

#define APP_API_VERSION 2      /* 2: /v1/play/grants (what the app asks for before reading grants) */
#define APP_API_GRANT_READS 20 /* /v1/play/grants reads a minute */
#define APP_API_REQ_MAX 4096u  /* request line + headers + body */
#define APP_API_BODY_MAX 1024u /* a request body */
#define APP_API_OUT_MAX 16384u /* an answer's body */
#define APP_API_RESP_MAX (APP_API_OUT_MAX + 512u)

/* What the routes do. Each writes a JSON object into out and returns its length, or -1 (answered
 * 500 internal, or null inside /v1/status). */
typedef struct {
    void *ctx;
    const char *version; /* the helper's version */
    /* rp.readiness's JSON (rp_account.c): {"ok":true,"foreground":n,"slot":s,"account_id":"<b64>",..} */
    int (*rp_readiness)(void *ctx, char *out, size_t cap);
    int (*mesh)(void *ctx, char *out, size_t cap);
    /* play_mesh_grants_take_json (NULL: {"grants":[]}). */
    int (*grants_take)(void *ctx, char *out, size_t cap);
    /* 1 when another /v1/play/grants read may be made now (NULL: always). */
    int (*grants_allow)(void *ctx);
} app_api_ops_t;

/* One parsed request head. */
typedef struct {
    char method[8];
    char path[128];      /* without the query */
    char host[96];
    size_t header_len;   /* through the blank line */
    size_t content_length;
    int has_origin;
    int chunked;
} app_api_req_t;

enum { APP_API_PARSE_OK = 0, APP_API_PARSE_BAD = -1, APP_API_PARSE_TOO_BIG = -2, APP_API_PARSE_SHORT = -3 };

/* Parses the head in buf (len bytes so far): APP_API_PARSE_OK, _SHORT (no blank line yet), _BAD,
 * or _TOO_BIG (a body over APP_API_BODY_MAX). */
int app_api_parse(const char *buf, size_t len, app_api_req_t *r);

/* 1 when host is "127.0.0.1:<port>" or "localhost:<port>" (any letter case), else 0. */
int app_api_host_ok(const char *host, unsigned port);

/* Has buf (len bytes received so far) a whole request? 1 yes (*total = its length with the body),
 * 0 not yet, -1 malformed, -2 over APP_API_REQ_MAX or a body over APP_API_BODY_MAX. */
int app_api_request_ready(const char *buf, size_t len, size_t *total);

/* Remote Play readiness for the app, from rp.readiness's JSON:
 *   {"ready":bool,"service_on":true,"service_known":false,"user_on":true,"needs_user_permission":false,
 *    "signed_in":bool,"psn_activated":bool,"readiness":<raw>}
 * The helper cannot read the PS4's "Enable Remote Play" setting: service_on is reported true and
 * service_known false, so the app shows no "turn it on" step it could not do. signed_in = a
 * foreground user; psn_activated = that user's slot has a PSN account id; ready = both.
 * -1 when raw is not that JSON or out is too small. */
int app_api_rp_summary(const char *raw, size_t n, char *out, size_t cap);

/* One whole request (app_api_request_ready said 1) -> a complete HTTP response in out (at least
 * APP_API_RESP_MAX bytes). port is the port the API listens on (the Host check). Returns the
 * response's length. */
size_t app_api_handle(const char *req, size_t len, unsigned port, const app_api_ops_t *ops, char *out, size_t cap);

/* The listener (app_api_server.c): started once after the AVA1 server, stopped at the stop. */
int app_api_start(void);
void app_api_stop(void);

#endif
