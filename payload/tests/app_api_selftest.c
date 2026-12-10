/* Host self-test for app_api.c (request checks, routing, answers) and play_mesh.c (mesh.hello,
 * play.grant and what the app API reads from them), with fake operations. */
#include "app_api.h"
#include "play_mesh.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int failures;
#define CHECK(c)                                                         \
    do {                                                                 \
        if (!(c)) {                                                      \
            fprintf(stderr, "FAIL %s:%d: %s\n", __FILE__, __LINE__, #c); \
            failures++;                                                  \
        }                                                                \
    } while (0)

#define PORT 9132u

static const char *g_rp_raw = "{\"ok\":true,\"foreground\":268435456,\"slot\":1,\"account_id\":\"AAECAwQFBgc=\",\"slots\":[]}";
static unsigned g_grant_reads_left = 100;
static uint64_t g_now = 1000000;

static int fake_rp(void *ctx, char *out, size_t cap) {
    (void)ctx;
    if (!g_rp_raw) return -1;
    return snprintf(out, cap, "%s", g_rp_raw);
}
static int fake_mesh(void *ctx, char *out, size_t cap) {
    (void)ctx;
    return play_mesh_engines_json(g_now, out, cap);
}
static int fake_grants(void *ctx, char *out, size_t cap) {
    (void)ctx;
    return play_mesh_grants_take_json(g_now, out, cap);
}
static int fake_allow(void *ctx) {
    (void)ctx;
    if (!g_grant_reads_left) return 0;
    g_grant_reads_left--;
    return 1;
}

static const app_api_ops_t OPS = { NULL, "0.1.0", fake_rp, fake_mesh, fake_grants, fake_allow };

static uint8_t K1[32], K2[32], K3[32];
static int g_online_n;
static int fake_online(play_mesh_online_t *out, int max) {
    play_mesh_online_t all[3];
    int i, n = g_online_n < max ? g_online_n : max;
    memset(all, 0, sizeof all);
    memcpy(all[0].key, K1, 32);
    all[0].ip = 0x0A01A8C0u; /* 192.168.1.10 in network order on a little-endian host */
    snprintf(all[0].name, sizeof all[0].name, "Desk");
    memcpy(all[1].key, K2, 32);
    all[1].ip = 0x05040364u; /* 100.3.4.5: not the tailnet range */
    snprintf(all[1].name, sizeof all[1].name, "Laptop");
    memcpy(all[2].key, K3, 32);
    all[2].ip = 0x09084164u; /* 100.65.8.9: tailnet */
    snprintf(all[2].name, sizeof all[2].name, "Far");
    for (i = 0; i < n; i++) out[i] = all[i];
    return n;
}

static char g_out[APP_API_RESP_MAX];

/* One request through app_api_handle; the status, the body in *body. */
static int req(const char *method, const char *path, const char *host, const char *extra, const char *body,
               const char **out_body) {
    char r[APP_API_REQ_MAX + 64];
    size_t n, total = 0;
    int k, status = 0;
    const char *b;
    k = snprintf(r, sizeof r, "%s %s HTTP/1.1\r\nHost: %s\r\n%sContent-Length: %u\r\n\r\n%s", method, path, host,
                 extra ? extra : "", (unsigned)(body ? strlen(body) : 0), body ? body : "");
    if (k < 0 || (size_t)k >= sizeof r) return -1;
    if (app_api_request_ready(r, (size_t)k, &total) != 1 || total != (size_t)k) return -2;
    n = app_api_handle(r, (size_t)k, PORT, &OPS, g_out, sizeof g_out - 1);
    g_out[n] = 0;
    if (sscanf(g_out, "HTTP/1.1 %d", &status) != 1) return -3;
    b = strstr(g_out, "\r\n\r\n");
    if (out_body) *out_body = b ? b + 4 : "";
    return status;
}

static int get(const char *path, const char **body) { return req("GET", path, "127.0.0.1:9132", NULL, NULL, body); }
static int post(const char *path, const char *json, const char **body) {
    return req("POST", path, "127.0.0.1:9132", NULL, json, body);
}

static void test_parse(void) {
    app_api_req_t r;
    size_t total = 0;
    const char *ok = "GET /v1/mesh?x=1 HTTP/1.1\r\nHOST:  localhost:9132 \r\nContent-Length: 0\r\n\r\n";
    CHECK(app_api_parse(ok, strlen(ok), &r) == APP_API_PARSE_OK);
    CHECK(!strcmp(r.method, "GET") && !strcmp(r.path, "/v1/mesh") && !strcmp(r.host, "localhost:9132"));
    CHECK(app_api_host_ok(r.host, PORT));
    CHECK(app_api_host_ok("LocalHost:9132", PORT));
    CHECK(!app_api_host_ok("127.0.0.1", PORT));
    CHECK(!app_api_host_ok("127.0.0.1:9131", PORT));
    CHECK(!app_api_host_ok("evil.example:9132", PORT));
    CHECK(!app_api_host_ok("127.0.0.1.evil:9132", PORT));
    CHECK(app_api_request_ready("GET / HTTP/1.1\r\nHost: x", 23, &total) == 0); /* not yet */
    CHECK(app_api_request_ready("GARBAGE\r\n\r\n", 11, &total) == -1);
    {
        const char *big = "POST /v1/rp/pin HTTP/1.1\r\nHost: 127.0.0.1:9132\r\nContent-Length: 5000\r\n\r\n";
        CHECK(app_api_request_ready(big, strlen(big), &total) == -2);
    }
    {
        const char *part = "POST /v1/rp/pin HTTP/1.1\r\nHost: 127.0.0.1:9132\r\nContent-Length: 4\r\n\r\n{}";
        CHECK(app_api_request_ready(part, strlen(part), &total) == 0 && total == strlen(part) + 2);
    }
    {
        const char *ch = "POST /v1/rp/pin HTTP/1.1\r\nHost: 127.0.0.1:9132\r\nTransfer-Encoding: chunked\r\n\r\n";
        CHECK(app_api_request_ready(ch, strlen(ch), &total) == -1);
    }
    {
        /* a head that never ends, past the bound */
        char *junk = malloc(APP_API_REQ_MAX + 1);
        memset(junk, 'a', APP_API_REQ_MAX);
        junk[APP_API_REQ_MAX] = 0;
        CHECK(app_api_request_ready(junk, APP_API_REQ_MAX, &total) == -2);
        free(junk);
    }
}

static void test_checks(void) {
    const char *b;
    CHECK(req("GET", "/v1/version", "rebind.example:9132", NULL, NULL, &b) == 403 && strstr(b, "bad_host"));
    CHECK(req("GET", "/v1/version", "127.0.0.1:9132", "Origin: http://x\r\n", NULL, &b) == 403 &&
          strstr(b, "origin_refused"));
    CHECK(get("/v1/nothing", &b) == 404 && strstr(b, "not_found"));
    CHECK(post("/v1/version", "{}", &b) == 405 && strstr(b, "method_not_allowed"));
    CHECK(req("DELETE", "/v1/mesh", "127.0.0.1:9132", NULL, NULL, &b) == 405);
    CHECK(strstr(g_out, "Content-Type: application/json\r\n") && strstr(g_out, "Connection: close\r\n"));
}

static void test_routes(void) {
    const char *b;
    CHECK(get("/v1/version", &b) == 200 && !strcmp(b, "{\"helper\":\"0.1.0\",\"api\":2}"));
    CHECK(get("/v1/intent", &b) == 200 && !strcmp(b, "{\"intent\":null}"));
    CHECK(get("/v1/room", &b) == 200 && !strcmp(b, "{\"room\":null,\"rooms\":[]}"));
    /* Remote Play: the readiness the PS4 can tell */
    CHECK(get("/v1/rp", &b) == 200);
    CHECK(strstr(b, "\"ready\":true,") && strstr(b, "\"service_on\":true,") && strstr(b, "\"service_known\":false"));
    CHECK(strstr(b, "\"signed_in\":true") && strstr(b, "\"psn_activated\":true") && strstr(b, "\"readiness\":{\"ok\":true"));
    g_rp_raw = "{\"ok\":true,\"foreground\":268435456,\"slot\":1,\"account_id\":\"\",\"slots\":[]}";
    CHECK(get("/v1/rp", &b) == 200 && strstr(b, "\"ready\":false") && strstr(b, "\"psn_activated\":false") &&
          strstr(b, "\"signed_in\":true"));
    g_rp_raw = "{\"ok\":true,\"foreground\":-1,\"slot\":-1,\"account_id\":\"\",\"slots\":[]}";
    CHECK(get("/v1/rp", &b) == 200 && strstr(b, "\"signed_in\":false"));
    g_rp_raw = NULL;
    CHECK(get("/v1/rp", &b) == 503 && strstr(b, "rp_unreadable"));
    g_rp_raw = "{\"ok\":true,\"foreground\":268435456,\"slot\":1,\"account_id\":\"AAECAwQFBgc=\",\"slots\":[]}";
    /* what a PS4 helper cannot do: a token the app shows */
    CHECK(post("/v1/rp/enable", "{}", &b) == 400 && strstr(b, "confirm_required"));
    CHECK(post("/v1/rp/enable", "{\"confirm\":true}", &b) == 409 && !strcmp(b, "{\"error\":\"unsupported\"}"));
    CHECK(post("/v1/rp/pin", "{}", &b) == 409 && !strcmp(b, "{\"error\":\"unsupported\"}"));
    CHECK(get("/v1/rp/pin", &b) == 200 && strstr(b, "\"state\":\"idle\""));
    CHECK(post("/v1/rp/pin/cancel", "{}", &b) == 200 && !strcmp(b, "{\"ok\":true}"));
    CHECK(post("/v1/tailnet/forward", "{\"peer\":\"100.64.0.1\",\"port\":19123}", &b) == 409 &&
          !strcmp(b, "{\"error\":\"unsupported\"}"));
    CHECK(get("/v1/tailnet/forward", &b) == 200 && !strcmp(b, "{\"state\":\"tailnet_off\"}"));
    CHECK(post("/v1/tailnet/forward/close", "{}", &b) == 200);
    CHECK(get("/v1/status", &b) == 200 && !strncmp(b, "{\"helper\":{\"version\":\"0.1.0\",\"api\":2},\"rp\":{",
                                        strlen("{\"helper\":{\"version\":\"0.1.0\",\"api\":2},\"rp\":{")) &&
          strstr(b, ",\"mesh\":{\"engine\":") && strstr(b, "\"forward\":{\"state\":\"tailnet_off\"},\"room\":null}"));
    g_rp_raw = NULL;
    CHECK(get("/v1/status", &b) == 200 && strstr(b, "\"rp\":null,\"mesh\":"));
    g_rp_raw = "{\"ok\":true,\"foreground\":268435456,\"slot\":1,\"account_id\":\"AAECAwQFBgc=\",\"slots\":[]}";
}

static void test_mesh(void) {
    char out[4096];
    const char *b;
    int n;
    memset(K1, 0x11, 32);
    memset(K2, 0x22, 32);
    memset(K3, 0xab, 32);
    play_mesh_reset();
    play_mesh_set_online(fake_online);
    g_online_n = 0;
    CHECK(get("/v1/mesh", &b) == 200 && !strcmp(b, "{\"engine\":null,\"online\":[]}"));

    /* hello: who it is and where the app reaches it */
    {
        const char *h1 = "{\"name\":\"Desk \\\"PC\\\"\",\"kind\":\"desktop\",\"os\":\"macOS\",\"app\":\"0.1.0\","
                         "\"play\":{\"port\":19123,\"join_ws\":\"/api/join/ws\",\"app_ws\":\"/api/play/app\"}}";
        n = play_mesh_hello_json(K1, h1, strlen(h1), g_now, "0.1.0", out, sizeof out);
    }
    /* the name has escapes: not read, the handshake's name stands in */
    CHECK(n > 0 && strstr(out, "\"ok\":true,\"you\":\"1111") && strstr(out, "\"app_api\":true") && strstr(out, "\"new\":true"));
    n = play_mesh_hello_json(K1,
                             "{\"name\":\"Desk\",\"kind\":\"desktop\",\"os\":\"macOS\",\"app\":\"0.1.0\","
                             "\"play\":{\"port\":19123,\"join_ws\":\"/api/join/ws\",\"app_ws\":\"/api/play/app\"}}",
                             strlen("{\"name\":\"Desk\",\"kind\":\"desktop\",\"os\":\"macOS\",\"app\":\"0.1.0\","
                                    "\"play\":{\"port\":19123,\"join_ws\":\"/api/join/ws\",\"app_ws\":\"/api/play/app\"}}"),
                             g_now, "0.1.0", out, sizeof out);
    CHECK(n > 0 && strstr(out, "\"new\":false"));
    {
        const char *h2 = "{\"name\":\"Laptop\",\"kind\":\"desktop\",\"app\":\"0.1.0\"}";
        CHECK(play_mesh_hello_json(K2, h2, strlen(h2), g_now + 10, "0.1.0", out, sizeof out) > 0);
    }
    {
        const char *bad = "{\"name\":\"X\",\"play\":{\"port\":70000,\"join_ws\":\"no-slash\",\"app_ws\":\"/a b\"}}";
        CHECK(play_mesh_hello_json(K3, bad, strlen(bad), g_now + 20, "0.1.0", out, sizeof out) > 0);
    }
    g_online_n = 3;
    CHECK(get("/v1/mesh", &b) == 200);
    /* the engine: the online one offering Play heard from last (K3's play object is all invalid, but
     * it still offered Play: it is newest) */
    CHECK(!strncmp(b, "{\"engine\":{\"id\":\"abab", 21));
    CHECK(strstr(b, "\"addr\":\"100.65.8.9\",\"tailnet\":true,\"port\":null,\"join_ws\":null,\"app_ws\":null"));
    CHECK(strstr(b, "{\"id\":\"1111111111111111111111111111111111111111111111111111111111111111\",\"name\":\"Desk\","
                    "\"kind\":\"desktop\",\"version\":\"0.1.0\",\"addr\":\"192.168.1.10\",\"tailnet\":false,"
                    "\"port\":19123,\"join_ws\":\"/api/join/ws\",\"app_ws\":\"/api/play/app\"}"));
    CHECK(strstr(b, "\"name\":\"Laptop\",\"kind\":\"desktop\",\"version\":\"0.1.0\",\"addr\":\"100.3.4.5\","
                    "\"tailnet\":false,\"port\":null"));
    /* a hello without play clears it: K1 becomes the engine */
    {
        const char *h3 = "{\"name\":\"Far\",\"kind\":\"docker\",\"app\":\"0.1.0\"}";
        CHECK(play_mesh_hello_json(K3, h3, strlen(h3), g_now + 30, "0.1.0", out, sizeof out) > 0);
    }
    CHECK(get("/v1/mesh", &b) == 200 && !strncmp(b, "{\"engine\":{\"id\":\"1111", 21));
    /* offline: not listed */
    g_online_n = 1;
    CHECK(get("/v1/mesh", &b) == 200 && !strstr(b, "Laptop"));
    g_online_n = 2;
    {
        /* a long name is cut on a character boundary (é is 2 bytes) */
        char h[512];
        int i, at = snprintf(h, sizeof h, "{\"name\":\"");
        for (i = 0; i < 31; i++) at += snprintf(h + at, sizeof h - (size_t)at, "a");
        for (i = 0; i < 20; i++) at += snprintf(h + at, sizeof h - (size_t)at, "\xc3\xa9");
        at += snprintf(h + at, sizeof h - (size_t)at, "\",\"kind\":\"desktop\"}");
        CHECK(play_mesh_hello_json(K2, h, (size_t)at, g_now + 40, "0.1.0", out, sizeof out) > 0);
        CHECK(get("/v1/mesh", &b) == 200);
        /* 63 bytes room: 31 a's + 16 é's = 63 */
        {
            char want[128];
            int w = snprintf(want, sizeof want, "\"name\":\"");
            for (i = 0; i < 31; i++) w += snprintf(want + w, sizeof want - (size_t)w, "a");
            for (i = 0; i < 16; i++) w += snprintf(want + w, sizeof want - (size_t)w, "\xc3\xa9");
            snprintf(want + w, sizeof want - (size_t)w, "\",");
            CHECK(strstr(b, want) != NULL);
        }
    }
    /* too big a body */
    {
        char *big = malloc(PLAY_MESH_REQ_MAX + 2);
        memset(big, ' ', PLAY_MESH_REQ_MAX + 1);
        big[PLAY_MESH_REQ_MAX + 1] = 0;
        CHECK(play_mesh_hello_json(K1, big, PLAY_MESH_REQ_MAX + 1, g_now, "0.1.0", out, sizeof out) > 0 &&
              strstr(out, "bad_request"));
        free(big);
    }
}

static void test_grants(void) {
    char out[2048];
    const char *b;
    const char *g1 = "{\"engine_id\":\"ignored\",\"engine_name\":\"Desk\",\"grant\":"
                     "\"ABCDEF0123456789abcdef0123456789abcdef0123456789abcdef0123456789\",\"ttl_s\":120,\"port\":19123}";
    g_grant_reads_left = 100;
    CHECK(get("/v1/play/grants", &b) == 200 && !strcmp(b, "{\"grants\":[]}"));
    CHECK(play_mesh_grant_json(K1, 0x0A01A8C0u, g1, strlen(g1), g_now, out, sizeof out) > 0 &&
          !strcmp(out, "{\"ok\":true,\"expires_s\":120}"));
    CHECK(get("/v1/play/grants", &b) == 200);
    CHECK(!strcmp(b, "{\"grants\":[{\"engine_id\":\"1111111111111111111111111111111111111111111111111111111111111111\","
                     "\"name\":\"Desk\",\"kind\":\"desktop\",\"addr\":\"192.168.1.10\",\"port\":19123,"
                     "\"app_ws\":\"/api/play/app\",\"grant\":\"abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789\","
                     "\"expires_s\":120}]}"));
    /* one time */
    CHECK(post("/v1/play/grants", "{}", &b) == 200 && !strcmp(b, "{\"grants\":[]}"));
    /* ttl bounds, expiry, and null clears */
    {
        const char *g2 = "{\"grant\":\"0000000000000000000000000000000000000000000000000000000000000000\",\"ttl_s\":1}";
        CHECK(play_mesh_grant_json(K2, 0, g2, strlen(g2), g_now, out, sizeof out) > 0 && strstr(out, "\"expires_s\":30"));
        g_now += 31000;
        CHECK(get("/v1/play/grants", &b) == 200 && !strcmp(b, "{\"grants\":[]}"));
        CHECK(play_mesh_grant_json(K2, 0, g2, strlen(g2), g_now, out, sizeof out) > 0);
        CHECK(play_mesh_grant_json(K2, 0, "{\"grant\":null}", 14, g_now, out, sizeof out) > 0 &&
              strstr(out, "\"expires_s\":0"));
        CHECK(get("/v1/play/grants", &b) == 200 && !strcmp(b, "{\"grants\":[]}"));
    }
    /* an answer that could not be sent: the grant is offered again, once, unless it was withdrawn */
    CHECK(play_mesh_grant_json(K1, 0, g1, strlen(g1), g_now, out, sizeof out) > 0);
    CHECK(get("/v1/play/grants", &b) == 200 && strstr(b, "abcdef0123456789"));
    play_mesh_grants_sent(0, g_now);
    CHECK(get("/v1/play/grants", &b) == 200 && strstr(b, "abcdef0123456789"));
    play_mesh_grants_sent(1, g_now);
    CHECK(get("/v1/play/grants", &b) == 200 && !strcmp(b, "{\"grants\":[]}"));
    CHECK(play_mesh_grant_json(K1, 0, g1, strlen(g1), g_now, out, sizeof out) > 0);
    CHECK(get("/v1/play/grants", &b) == 200 && strstr(b, "abcdef0123456789"));
    CHECK(play_mesh_grant_json(K1, 0, "{\"grant\":null}", 14, g_now, out, sizeof out) > 0);
    play_mesh_grants_sent(0, g_now);
    CHECK(get("/v1/play/grants", &b) == 200 && !strcmp(b, "{\"grants\":[]}"));
    /* bad grants */
    CHECK(play_mesh_grant_json(K1, 0, "{\"grant\":\"xyz\"}", 15, g_now, out, sizeof out) > 0 && strstr(out, "bad_request"));
    CHECK(play_mesh_grant_json(K1, 0, "{}", 2, g_now, out, sizeof out) > 0 && strstr(out, "bad_request"));
    /* reads a minute */
    g_grant_reads_left = 0;
    CHECK(get("/v1/play/grants", &b) == 429 && strstr(b, "slow_down"));
}

int main(void) {
    test_parse();
    test_checks();
    test_routes();
    test_mesh();
    test_grants();
    if (failures) {
        fprintf(stderr, "app_api_selftest: %d failure(s)\n", failures);
        return 1;
    }
    printf("app_api_selftest: ok\n");
    return 0;
}
