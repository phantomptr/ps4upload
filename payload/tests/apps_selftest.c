/* Host self-test for apps_json.c: the request bodies app.launch & co. read. */
#include "apps.h"

#include <stdio.h>
#include <string.h>

static int failures;
#define CHECK(c)                                                         \
    do {                                                                 \
        if (!(c)) {                                                      \
            fprintf(stderr, "FAIL %s:%d: %s\n", __FILE__, __LINE__, #c); \
            failures++;                                                  \
        }                                                                \
    } while (0)

static int get(const char *body, const char *key, char *out, size_t cap) {
    return apps_json_str(body, strlen(body), key, out, cap);
}

int main(void) {
    char v[16];
    CHECK(get("{\"title_id\":\"CUSA07211\"}", "title_id", v, sizeof v) == 0 && strcmp(v, "CUSA07211") == 0);
    CHECK(get("{ \"op\" : \"stop\" }", "op", v, sizeof v) == 0 && strcmp(v, "stop") == 0);
    CHECK(get("{\"op\":\"stop\"}", "title_id", v, sizeof v) == -1);
    CHECK(get("{\"op\":5}", "op", v, sizeof v) == -1);
    CHECK(get("{\"op\":\"st\\\"op\"}", "op", v, sizeof v) == -1); /* no escapes */
    CHECK(get("{\"op\":\"0123456789abcdefXYZ\"}", "op", v, sizeof v) == -1); /* too long */
    CHECK(get("{\"op\":\"stop", "op", v, sizeof v) == -1);           /* cut */
    CHECK(apps_json_str(NULL, 0, "op", v, sizeof v) == -1);
    CHECK(apps_title_id_ok("CUSA07211"));
    CHECK(apps_title_id_ok("NPXS20102"));
    CHECK(!apps_title_id_ok("cusa07211"));
    CHECK(!apps_title_id_ok("CUSA0721"));
    CHECK(!apps_title_id_ok("CUSA072111"));
    CHECK(!apps_title_id_ok("../../etc"));
    CHECK(!apps_title_id_ok(NULL));
    if (failures) {
        fprintf(stderr, "%d failure(s)\n", failures);
        return 1;
    }
    puts("apps selftest: ok");
    return 0;
}
