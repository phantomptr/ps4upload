/* Minion on the PS4: the pure pieces (minion_http.c, minion_tr.c, minion_conf.c), on this computer.
 * Built by `make -C payload host-test` with ASan + UBSan and -DMINION_HOST_TEST. */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#include "minion_conf.h"
#include "minion_http.h"
#include "minion_tr.h"

static int g_fail;
#define CHECK(c)                                                                                                       \
    do {                                                                                                               \
        if (!(c)) {                                                                                                    \
            fprintf(stderr, "FAIL %s:%d: %s\n", __FILE__, __LINE__, #c);                                              \
            g_fail = 1;                                                                                                \
        }                                                                                                              \
    } while (0)

static void parse_tests(void) {
    mh_req_t r;
    const char *ok = "GET /games?x=1&y=a%20b HTTP/1.1\r\nHost: 127.0.0.1:9133\r\nCookie: a=1; minion_sid=abc\r\n"
                     "Accept-Language: de-DE,de;q=0.9\r\n\r\n";
    const char *post = "POST /language HTTP/1.1\r\nHost: localhost:9133\r\nOrigin: http://localhost:9133\r\n"
                       "Content-Type: application/x-www-form-urlencoded\r\nContent-Length: 13\r\n\r\nt=ab&lang=de";
    char big[9000];
    CHECK(mh_parse(ok, strlen(ok), &r) == MH_OK);
    CHECK(!strcmp(r.method, "GET") && !strcmp(r.path, "/games") && !strcmp(r.query, "x=1&y=a%20b"));
    CHECK(!strcmp(r.host, "127.0.0.1:9133") && !r.has_origin);
    CHECK(!strcmp(r.accept_lang, "de-DE,de;q=0.9"));
    CHECK(mh_parse(ok, strlen(ok) - 2, &r) == MH_MORE);
    CHECK(mh_parse(post, strlen(post), &r) == MH_OK);
    CHECK(r.content_length == 13 && r.has_origin && !strcmp(r.origin, "http://localhost:9133"));
    CHECK(mh_parse("GET games HTTP/1.1\r\n\r\n", 22, &r) == MH_BAD);
    CHECK(mh_parse("get / HTTP/1.1\r\n\r\n", 18, &r) == MH_BAD);
    CHECK(mh_parse("GET / FTP/1.0\r\n\r\n", 17, &r) == MH_BAD);
    {
        const char *chunk = "POST / HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n";
        CHECK(mh_parse(chunk, strlen(chunk), &r) == MH_BAD);
    }
    {
        const char *two = "POST / HTTP/1.1\r\nContent-Length: 1\r\nContent-Length: 2\r\n\r\n";
        CHECK(mh_parse(two, strlen(two), &r) == MH_BAD);
    }
    {
        const char *huge = "POST / HTTP/1.1\r\nContent-Length: 999999\r\n\r\n";
        CHECK(mh_parse(huge, strlen(huge), &r) == MH_TOO_BIG);
    }
    {
        const char *neg = "POST / HTTP/1.1\r\nContent-Length: -1\r\n\r\n";
        CHECK(mh_parse(neg, strlen(neg), &r) == MH_BAD);
    }
    {
        const char *folded = "GET / HTTP/1.1\r\nHost: a\r\n b\r\n\r\n";
        CHECK(mh_parse(folded, strlen(folded), &r) == MH_BAD);
    }
    memset(big, 'a', sizeof big);
    memcpy(big, "GET / HTTP/1.1\r\nX: ", 19);
    CHECK(mh_parse(big, sizeof big, &r) == MH_TOO_BIG);
}

static void field_tests(void) {
    char v[64];
    const char *q = "a=1&name=Big+Game%21&e=&k&bad=%zz&nul=%00&dup=1&dup=2";
    CHECK(mh_field(q, strlen(q), "name", v, sizeof v) == 1 && !strcmp(v, "Big Game!"));
    CHECK(mh_field(q, strlen(q), "e", v, sizeof v) == 1 && v[0] == 0);
    CHECK(mh_field(q, strlen(q), "k", v, sizeof v) == 1 && v[0] == 0);
    CHECK(mh_field(q, strlen(q), "missing", v, sizeof v) == 0);
    CHECK(mh_field(q, strlen(q), "bad", v, sizeof v) == -1);
    {
        static const char m[] = "title_id=CUSA00001&x=1&title_id=CUSA00002&title_id=%ZZ&title_id=CUSA00003";
        CHECK(mh_field_nth(m, strlen(m), "title_id", 0, v, sizeof v) == 1 && !strcmp(v, "CUSA00001"));
        CHECK(mh_field_nth(m, strlen(m), "title_id", 1, v, sizeof v) == 1 && !strcmp(v, "CUSA00002"));
        CHECK(mh_field_nth(m, strlen(m), "title_id", 2, v, sizeof v) == -1);
        CHECK(mh_field_nth(m, strlen(m), "title_id", 3, v, sizeof v) == 1 && !strcmp(v, "CUSA00003"));
        CHECK(mh_field_nth(m, strlen(m), "title_id", 4, v, sizeof v) == 0);
        CHECK(mh_field(m, strlen(m), "title_id", v, sizeof v) == 1 && !strcmp(v, "CUSA00001"));
    }
    CHECK(mh_field(q, strlen(q), "nul", v, sizeof v) == -1);
    CHECK(mh_field(q, strlen(q), "dup", v, sizeof v) == 1 && !strcmp(v, "1"));
    CHECK(mh_field("x=%4", 4, "x", v, sizeof v) == -1);
    CHECK(mh_field("x=abcdef", 8, "x", v, 4) == -1);
    CHECK(mh_cookie("a=1; minion_sid=0123; b=2", "minion_sid", v, sizeof v) == 1 && !strcmp(v, "0123"));
    CHECK(mh_cookie("minion_sidx=1", "minion_sid", v, sizeof v) == 0);
    CHECK(mh_cookie("", "a", v, sizeof v) == 0);
    CHECK(mh_unescape("/a%20b", v, sizeof v) == 0 && !strcmp(v, "/a b"));
    CHECK(mh_unescape("/a%2", v, sizeof v) == -1);
}

static void host_origin_tests(void) {
    const char *own[] = { "192.168.1.50", "" };
    CHECK(mh_host_ok("127.0.0.1:9133", 9133, own, 2));
    CHECK(mh_host_ok("LOCALHOST:9133", 9133, own, 2));
    CHECK(mh_host_ok("192.168.1.50:9133", 9133, own, 2));
    CHECK(!mh_host_ok("192.168.1.51:9133", 9133, own, 2));
    CHECK(!mh_host_ok("127.0.0.1", 9133, own, 2));
    CHECK(!mh_host_ok("evil.example:9133", 9133, own, 2));
    CHECK(!mh_host_ok("", 9133, own, 2));
    CHECK(!mh_host_ok(":9133", 9133, own, 2));
    CHECK(mh_origin_ok(0, "", "127.0.0.1:9133"));
    CHECK(mh_origin_ok(1, "http://127.0.0.1:9133", "127.0.0.1:9133"));
    CHECK(!mh_origin_ok(1, "null", "127.0.0.1:9133"));
    CHECK(!mh_origin_ok(1, "http://evil.example", "127.0.0.1:9133"));
    CHECK(!mh_origin_ok(1, "https://127.0.0.1:9133", "127.0.0.1:9133"));
}

static void buffer_tests(void) {
    mb_t b;
    char s[32];
    const char *vars[] = { "name", "<b>&\"'", "n", "3", NULL };
    int i;
    mb_init(&b);
    CHECK(!strcmp(mb_str(&b), ""));
    mb_esc(&b, "<a href=\"x\">'&'</a>");
    CHECK(!strcmp(mb_str(&b), "&lt;a href=&quot;x&quot;&gt;&#39;&amp;&#39;&lt;/a&gt;"));
    mb_free(&b);
    mb_init(&b);
    mb_enc(&b, "remote://1/a b/\xc3\xbc.pkg");
    CHECK(!strcmp(mb_str(&b), "remote%3A%2F%2F1%2Fa%20b%2F%C3%BC.pkg"));
    mb_free(&b);
    mb_init(&b);
    mb_fill_esc(&b, "Hi {name}, {n} {unknown} <x>", vars);
    CHECK(!strcmp(mb_str(&b), "Hi &lt;b&gt;&amp;&quot;&#39;, 3 {unknown} &lt;x&gt;"));
    mb_free(&b);
    mb_init(&b);
    mb_json(&b, "a\"b\\c\n");
    CHECK(!strcmp(mb_str(&b), "\"a\\\"b\\\\c\\u000a\""));
    mb_free(&b);
    mb_init(&b);
    for (i = 0; i < 2000; i++) mb_printf(&b, "%04d|", i);
    CHECK(b.len == 10000 && !b.bad && !strncmp(mb_str(&b) + 9995, "1999|", 5));
    mb_printf(&b, "%s", "");
    mb_free(&b);
    mh_size_text(512, s);
    CHECK(!strcmp(s, "512 B"));
    mh_size_text(4971429888ull, s);
    CHECK(!strcmp(s, "4.63 GiB"));
    CHECK(mh_percent(5, 10) == 50 && mh_percent(20, 10) == 100 && mh_percent(1, 0) == 0);
}

static void tr_tests(void) {
    CHECK(minion_lang_count == 21);
    CHECK(!strcmp(minion_lang_known("PT-br"), "pt-BR"));
    CHECK(minion_lang_known("xx") == NULL && minion_lang_known("") == NULL);
    CHECK(!strcmp(minion_lang_from_accept("de-DE,de;q=0.9"), "de"));
    CHECK(!strcmp(minion_lang_from_accept("zh-TW"), "zh-TW"));
    CHECK(!strcmp(minion_lang_from_accept("zh-Hant-HK"), "zh-TW"));
    CHECK(!strcmp(minion_lang_from_accept("zh"), "zh-CN"));
    CHECK(!strcmp(minion_lang_from_accept("pt-PT"), "pt-BR"));
    CHECK(!strcmp(minion_lang_from_accept("xx, fr;q=0.5"), "fr"));
    CHECK(minion_lang_from_accept("*") == NULL && minion_lang_from_accept("") == NULL);
    CHECK(minion_lang_rtl("ar") && minion_lang_rtl("fa") && !minion_lang_rtl("en"));
    /* Sorted keys (a binary search finds them). */
    {
        unsigned i;
        for (i = 1; i < minion_key_count; i++) CHECK(strcmp(minion_keys[i - 1], minion_keys[i]) < 0);
    }
    CHECK(!strcmp(minion_tr("en", "minion_nav_home", NULL), "Home"));
    CHECK(strcmp(minion_tr("de", "minion_nav_home", NULL), "Home") != 0);
    CHECK(!strcmp(minion_tr("de", "minion_no_such_key", "Fallback"), "Fallback"));
    CHECK(!strcmp(minion_tr("xx", "minion_nav_home", NULL), "Home"));
    CHECK(!strcmp(minion_tr("en", "minion_no_such_key", NULL), "minion_no_such_key"));
    /* The assets are the engine's. */
    CHECK(minion_css_len > 1000 && strstr(minion_css, ".nav") != NULL);
    CHECK(minion_js_len > 1000 && strstr(minion_js, "data-poll") != NULL);
    CHECK(strstr(minion_icon_svg, "<svg") != NULL);
}

static void conf_tests(void) {
    minion_conf_t c;
    char text[256], path[256];
    uint8_t out[512];
    size_t n = 0;
    minion_conf_parse(NULL, 0, &c);
    CHECK(c.enabled == 1 && c.lan == 0 && c.lang[0] == 0);
    minion_conf_parse("{\"enabled\":false,\"lan\":true,\"lang\":\"DE\"}", 40, &c);
    CHECK(c.enabled == 0 && c.lan == 1 && !strcmp(c.lang, "de"));
    minion_conf_parse("{\"lang\":\"xx\",\"other\":1}", 23, &c);
    CHECK(c.enabled == 1 && c.lang[0] == 0);
    c.enabled = 0;
    c.lan = 1;
    snprintf(c.lang, sizeof c.lang, "pt-BR");
    CHECK(minion_conf_format(&c, text, sizeof text) > 0);
    {
        minion_conf_t d;
        minion_conf_parse(text, strlen(text), &d);
        CHECK(d.enabled == 0 && d.lan == 1 && !strcmp(d.lang, "pt-BR"));
    }
    snprintf(path, sizeof path, "%s/minion_selftest_%d.json", getenv("TMPDIR") ? getenv("TMPDIR") : "/tmp", (int)getpid());
    unlink(path);
    minion_conf_test_file(path);
    minion_conf_get(&c);
    CHECK(c.enabled == 1 && c.lan == 0); /* no file: on, this PS4 only */
    CHECK(minion_tile_rpc("{}", 2, out, sizeof out, &n) == 0);
    out[n] = 0;
    CHECK(strstr((char *)out, "\"supported\":true") && strstr((char *)out, "\"enabled\":true") &&
          strstr((char *)out, "\"port\":9133"));
    CHECK(minion_tile_rpc("{\"enabled\":false,\"lan\":true}", 28, out, sizeof out, &n) == 0);
    out[n] = 0;
    CHECK(strstr((char *)out, "\"enabled\":false") && strstr((char *)out, "\"lan\":true"));
    /* Kept: read again from the file. */
    minion_conf_test_file(path);
    minion_conf_get(&c);
    CHECK(c.enabled == 0 && c.lan == 1);
    CHECK(minion_tile_rpc("{\"lang\":\"xx\"}", 13, out, sizeof out, &n) == 0);
    out[n] = 0;
    CHECK(strstr((char *)out, "bad_request") != NULL);
    CHECK(minion_tile_rpc("{\"enabled\":\"yes\"}", 17, out, sizeof out, &n) == 0);
    out[n] = 0;
    CHECK(strstr((char *)out, "bad_request") != NULL);
    CHECK(minion_tile_rpc("{\"enabled\":true,\"lang\":\"\"}", 26, out, 8, &n) == -1); /* does not fit */
    unlink(path);
}

int main(void) {
    parse_tests();
    field_tests();
    host_origin_tests();
    buffer_tests();
    tr_tests();
    conf_tests();
    if (g_fail) return 1;
    printf("minion_selftest: ok\n");
    return 0;
}
