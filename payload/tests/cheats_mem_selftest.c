/* Host self-test for cheats_mem.c: which game, what is refused, all or nothing. */
#include "cheats_mem.h"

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

/* The game: 4 KiB at 0x400000. */
#define BASE 0x400000ULL
static uint8_t mem[4096];
static int sup = 1, run = 1, pid = 77, writes, fail_at = -1, fail_half, fail_undo, gone_after = -1;
static char title[16] = "CUSA00001";
static uint64_t order[16];

static int t_sup(const char **why) {
    *why = "firmware";
    return sup;
}
static int t_game(cm_game_t *g) {
    if (run != 1) return run;
    g->pid = pid;
    snprintf(g->title, sizeof g->title, "%s", title);
    return 1;
}
static uint64_t t_base(int p, uint32_t h) { return p == 77 && h == 0 ? BASE : 0; }
static int in(uint64_t a, size_t n) { return a >= BASE && a + n <= BASE + sizeof mem; }
static int t_read(int p, uint64_t a, uint8_t *o, size_t n) {
    if (p != 77 || !in(a, n)) return -1;
    memcpy(o, mem + (a - BASE), n);
    return 0;
}
static int t_write(int p, uint64_t a, const uint8_t *b, size_t n) {
    int i = writes++;
    if (p != 77 || !in(a, n)) return -1;
    if (i < 16) order[i] = a;
    if (gone_after >= 0 && i >= gone_after) {
        run = 0;
        return -1;
    }
    if (fail_at >= 0 && (i == fail_at || (fail_undo && i > fail_at))) {
        if (fail_half) memcpy(mem + (a - BASE), b, n / 2);
        return -1;
    }
    memcpy(mem + (a - BASE), b, n);
    return 0;
}
static void t_writing(const cm_game_t *g, int locs, int on) {
    (void)g;
    (void)locs;
    (void)on;
}
static const cm_ops_t OPS = { t_sup, t_game, t_base, t_read, t_write, t_writing };

static void fresh(void) {
    int i;
    for (i = 0; i < (int)sizeof mem; i++) mem[i] = (uint8_t)(i * 7 + 1);
    memset(mem + 0x100, 0xCC, 16); /* a cave */
    memcpy(mem + 0x10, "\x74\x05", 2);
    memset(mem + 0x800, 0, 16);
    sup = run = 1;
    pid = 77;
    strcpy(title, "CUSA00001");
    writes = fail_half = fail_undo = 0;
    fail_at = gone_after = -1;
}

static char out[512];
static const char *tog(int on, const char *w) {
    static char body[60000];
    size_t n = 0;
    snprintf(body, sizeof body, "{\"title_id\":\"CUSA00001\",\"pid\":77,\"on\":%d,\"w\":\"%s\"}", on, w);
    out[0] = 0;
    CHECK(cheats_mem_toggle(&OPS, body, strlen(body), out, sizeof out, &n) == 0);
    CHECK(n == strlen(out));
    return out;
}
#define ERR(r, e) (strstr((r), "\"ok\":false") && strstr((r), "\"err\":\"" e "\""))

int main(void) {
    /* The jump first in the file, its cave second. */
    static const char *W = "0:10:9090:7405;0:100:AABB:CCCC";
    uint8_t was[sizeof mem];
    size_t n = 0;
    const char *r;

    fresh();
    r = tog(1, W);
    CHECK(strstr(r, "\"ok\":true,\"changed\":2"));
    CHECK(order[0] == BASE + 0x100 && order[1] == BASE + 0x10); /* the cave first */
    CHECK(mem[0x10] == 0x90 && mem[0x100] == 0xAA);
    writes = 0;
    CHECK(strstr(tog(1, W), "\"changed\":0") && writes == 0); /* on already */
    r = tog(0, W);
    CHECK(strstr(r, "\"changed\":2") && order[0] == BASE + 0x10 && order[1] == BASE + 0x100);
    CHECK(mem[0x10] == 0x74 && mem[0x100] == 0xCC);

    /* An absolute address, lower case, the trailing separator. */
    CHECK(strstr(tog(1, "a:400010:9090:7405;"), "\"changed\":1"));

    /* Which game. Nothing is ever written. */
    fresh();
    strcpy(title, "CUSA00002");
    CHECK(ERR(tog(1, W), "other_game"));
    strcpy(title, "CUSA00001");
    pid = 78;
    CHECK(ERR(tog(1, W), "other_game"));
    pid = 77;
    run = 0;
    CHECK(ERR(tog(1, W), "no_game"));
    run = -1;
    CHECK(ERR(tog(1, W), "no_game"));
    run = 1;
    sup = 0;
    CHECK(ERR(tog(1, W), "not_supported"));
    sup = 1;
    CHECK(writes == 0);

    /* Other bytes, zeros, not readable, another module, bad text. */
    CHECK(ERR(tog(1, "0:10:9090:7406"), "mismatch"));
    CHECK(ERR(tog(1, "0:800:9090:7405"), "not_ready"));
    CHECK(ERR(tog(1, "0:ffff:9090:7405"), "unreadable"));
    CHECK(ERR(tog(1, "3:10:9090:7405"), "not_ready"));
    r = tog(1, "0:100:AABB:CCCC;0:10:9090:7406");
    CHECK(ERR(r, "mismatch") && strstr(r, "\"at\":2"));
    CHECK(ERR(tog(1, ""), "bad_request"));
    CHECK(ERR(tog(1, "0:10:9090"), "bad_request"));
    CHECK(ERR(tog(1, "0:10:9090:74"), "bad_request"));
    CHECK(ERR(tog(1, "0:10:909:740"), "bad_request"));
    CHECK(ERR(tog(1, "0:zz:9090:7405"), "bad_request"));
    CHECK(ERR(tog(1, ":10:9090:7405"), "bad_request"));
    CHECK(ERR(tog(1, "a:10:9090:7405"), "bad_request"));               /* the null page */
    CHECK(ERR(tog(1, "a:ffffffffffffffff:9090:7405"), "bad_request")); /* it wraps */
    CHECK(ERR(tog(1, "0:ffffffffffffffff:9090:7405"), "bad_request"));
    CHECK(ERR(tog(1, "a:11111111111111111:90:74"), "bad_request"));
    CHECK(ERR(tog(1, "0:100:AABB:CCCC;0:101:AABB:CCCC"), "bad_request")); /* over each other */
    CHECK(writes == 0);

    /* Off when nothing of it is in the game: other bytes, zeros, not readable, no such module,
     * beside a location that holds the original. Nothing is written. */
    {
        static const char *gone[] = { "0:10:9090:7406", "0:800:9090:7405", "0:ffff:9090:7405", "3:10:9090:7405",
                                      "0:100:AABB:CCCC;0:10:9090:7406", "3:10:9090:7405;3:20:9090:7405;0:100:AABB:CCCC" };
        size_t i;
        for (i = 0; i < sizeof gone / sizeof gone[0]; i++) CHECK(strstr(tog(0, gone[i]), "\"ok\":true,\"changed\":0"));
        CHECK(writes == 0);
    }
    /* Off when a part of it is in and another part does not fit: refused, the first one named. */
    mem[0x10] = mem[0x11] = 0x90;
    r = tog(0, "0:100:AABB:CDCC;0:10:9090:7405");
    CHECK(ERR(r, "mismatch") && strstr(r, "\"at\":1"));
    CHECK(ERR(tog(0, "0:10:9090:7405;3:10:9090:7405"), "not_ready"));
    CHECK(ERR(tog(0, "0:10:9090:7405;0:ffff:9090:7405"), "unreadable"));
    CHECK(ERR(tog(0, "0:10:9090"), "bad_request"));
    CHECK(writes == 0);

    /* A write that fails: everything as it was, the half-written one too. */
    for (fail_half = 0; fail_half < 2; fail_half++) {
        int half = fail_half;
        fresh();
        memcpy(was, mem, sizeof mem);
        fail_half = half;
        fail_at = 1;
        r = tog(1, W); if (!ERR(r, "write_failed")) puts(r); CHECK(ERR(r, "write_failed"));
        CHECK(memcmp(was, mem, sizeof mem) == 0);
    }
    fresh();
    fail_at = 1;
    fail_undo = 1;
    CHECK(ERR(tog(1, W), "write_lost"));
    /* The game closes between two writes: no more are tried. */
    fresh();
    gone_after = 1;
    CHECK(ERR(tog(1, W), "no_game") && writes == 2);

    /* More locations than it takes. */
    {
        char *w = malloc(60000);
        size_t len = 0;
        int i;
        fresh();
        for (i = 0; i < CM_LOCS_MAX + 1; i++) len += (size_t)snprintf(w + len, 60000 - len, "0:%x:90:74;", 0x200 + i);
        CHECK(ERR(tog(1, w), "bad_request") && writes == 0);
        free(w);
    }

    fresh();
    CHECK(cheats_mem_status(&OPS, out, sizeof out, &n) == 0);
    CHECK(strstr(out, "\"supported\":true") && strstr(out, "\"game_title_id\":\"CUSA00001\",\"game_pid\":77"));
    run = sup = 0;
    CHECK(cheats_mem_status(&OPS, out, sizeof out, &n) == 0);
    CHECK(strstr(out, "\"supported\":false,\"why\":\"firmware\",\"game_running\":false,\"game_title_id\":\"\""));
    CHECK(cheats_mem_status(&OPS, out, 20, &n) == -1);
    {
        static const char *bad[] = { "{}", "{\"title_id\":\"CUSA1\",\"pid\":77,\"on\":1,\"w\":\"x\"}",
                                     "{\"title_id\":\"CUSA00001\",\"pid\":1,\"on\":1,\"w\":\"x\"}",
                                     "{\"title_id\":\"CUSA00001\",\"pid\":77,\"on\":2,\"w\":\"x\"}" };
        size_t i;
        for (i = 0; i < sizeof bad / sizeof bad[0]; i++) {
            CHECK(cheats_mem_toggle(&OPS, bad[i], strlen(bad[i]), out, sizeof out, &n) == 0);
            CHECK(ERR(out, "bad_request"));
        }
    }
    if (failures) {
        fprintf(stderr, "%d failure(s)\n", failures);
        return 1;
    }
    puts("cheats_mem selftest: ok");
    return 0;
}
