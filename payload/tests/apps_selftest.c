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

/* The process table, as the tests set it: 1 a game's process is there, 0 none, -1 unreadable. */
static int table, asked;
static int game_runs(void) {
    asked++;
    return table;
}
static int front(int code, int t) {
    table = t;
    return apps_front_state(code, game_runs);
}

/* Which game is in front: a read that failed is never "no game" while one may run. */
static void front_states(void) {
    CHECK(front(0x60000101, 0) == 1 && front(0x60ffffff, -1) == 1);
    CHECK(front(-1, 1) == 0 && front(0, 1) == 0 && asked == 0); /* the two plain "none"s: no look at the processes */
    CHECK(front((int)0x80020010u, 1) == -1 && asked == 1);
    CHECK(front((int)0x80020010u, -1) == -1);
    CHECK(front((int)0x80020010u, 0) == 0); /* a code, and no game's process: none */
    CHECK(front(7, 1) == -1 && front(7, 0) == 0); /* the home screen's own id, say */
    CHECK(front(0x61000001, 1) == -1);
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
    /* A key's name as another's value (a user renamed "slot", a device called "grant"). */
    CHECK(get("{\"engine\":\"grant\",\"grant\":\"abc\"}", "grant", v, sizeof v) == 0 && strcmp(v, "abc") == 0);
    CHECK(get("{\"engine\":\"grant\"}", "grant", v, sizeof v) == -1);
    {
        static const char b[] = "{\"name\":\"slot\",\"slot\":3}";
        long long n = 0;
        CHECK(apps_json_int(b, sizeof b - 1, "slot", &n) == 0 && n == 3);
    }
    front_states();
    CHECK(apps_title_id_ok("CUSA07211"));
    CHECK(apps_title_id_ok("NPXS20102"));
    CHECK(!apps_title_id_ok("cusa07211"));
    CHECK(!apps_title_id_ok("CUSA0721"));
    CHECK(!apps_title_id_ok("CUSA072111"));
    CHECK(!apps_title_id_ok("../../etc"));
    CHECK(!apps_title_id_ok(NULL));
    CHECK(apps_addon_label_ok("DLCONE0000000000"));
    CHECK(apps_addon_label_ok("LegoBatmanCp0003"));
    CHECK(!apps_addon_label_ok("DLCONE000000000"));
    CHECK(!apps_addon_label_ok("DLCONE00000000000"));
    CHECK(!apps_addon_label_ok("DLC/../000000000"));
    CHECK(!apps_addon_label_ok("DLCONE_000000000"));
    CHECK(!apps_addon_label_ok(""));
    CHECK(!apps_addon_label_ok(NULL));
    {
        long long n = 0;
        CHECK(apps_json_int("{\"pid\":42}", 11, "pid", &n) == 0 && n == 42);
        CHECK(apps_json_int("{\"pid\": \"77\"}", 14, "pid", &n) == 0 && n == 77);
        CHECK(apps_json_int("{\"a\":1,\"pid\":-3 }", 17, "pid", &n) == 0 && n == -3);
        CHECK(apps_json_int("{\"pid\":4x}", 11, "pid", &n) == -1);
        CHECK(apps_json_int("{\"pid\":\"\"}", 10, "pid", &n) == -1);
        CHECK(apps_json_int("{\"pid\":12345678901234567}", 26, "pid", &n) == -1);
        CHECK(apps_json_int("{\"x\":1}", 7, "pid", &n) == -1);
        CHECK(apps_json_int("{\"pid\":9}", 9, "pid", &n) == 0 && n == 9);
    }
    if (failures) {
        fprintf(stderr, "%d failure(s)\n", failures);
        return 1;
    }
    puts("apps selftest: ok");
    return 0;
}
