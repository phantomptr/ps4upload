/* Host self-test for rp_probe.c: nothing is loaded unless asked, each library once. */
#include "rp_pair.h"
#include "rp_probe.h"

#include <stdio.h>
#include <string.h>

static int failures, loads;
#define CHECK(c)                                                         \
    do {                                                                 \
        if (!(c)) {                                                      \
            fprintf(stderr, "FAIL %s:%d: %s\n", __FILE__, __LINE__, #c); \
            failures++;                                                  \
        }                                                                \
    } while (0)

static int t_file(const char *p) { return strstr(p, "Keyboard") == NULL; }
static int t_load(const char *p) {
    loads++;
    return strstr(p, "Mouse") ? (int)0x80020002 : 5;
}
static int t_look(int h, const char *n) { return h == 5 && strcmp(n, "sceRemoteplayGeneratePinCode") != 0; }
static const rp_probe_ops_t OPS = { t_file, t_load, t_look };

static int offered = 1;
int rp_pair_offered(void) { return offered; }

static char out[4096];
static const char *ask(const char *body) {
    size_t n = 0;
    out[0] = 0;
    CHECK(rp_probe_json(&OPS, body, strlen(body), out, sizeof out, &n) == 0);
    CHECK(n == strlen(out));
    return out;
}

int main(void) {
    size_t n = 0;
    const char *r = ask("{}");
    CHECK(loads == 0 && strstr(r, "\"auto_pair\":true") && strstr(r, "not_looked"));
    offered = 0;
    CHECK(strstr(ask("{}"), "\"auto_pair\":false"));
    offered = 1;
    CHECK(strstr(r, "\"lib\":\"keyboard\",\"file\":false"));
    (void)ask("{\"look\":\"nothing\"}");
    CHECK(loads == 0);
    r = ask("{\"look\":\"remoteplay\"}");
    CHECK(loads == 1 && strstr(r, "\"state\":\"looked\"") && strstr(r, "\"missing\":[\"sceRemoteplayGeneratePinCode\"]"));
    (void)ask("{\"look\":\"remoteplay\"}");
    CHECK(loads == 1);
    r = ask("{\"look\":\"mouse\"}");
    CHECK(loads == 2 && strstr(r, "\"state\":\"not_loaded\",\"code\":\"0x80020002\""));
    r = ask("{\"look\":\"keyboard\"}");
    CHECK(loads == 2 && strstr(r, "\"state\":\"no_file\""));
    CHECK(rp_probe_json(&OPS, "{}", 2, out, 40, &n) == -1);
    if (failures) return 1;
    puts("rp_probe selftest: ok");
    return 0;
}
