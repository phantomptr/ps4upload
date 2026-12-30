/* Host test for minion_games.c's own parts: the param.sfo reader, the title id rule, the version
 * order, and the list read from folders laid out as a PS4's under MG_ROOT (a folder of the build). */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

#include "minion_games.h"

static int fails;
#define CHECK(c)                                                                                                       \
    do {                                                                                                               \
        if (!(c)) {                                                                                                    \
            fprintf(stderr, "FAIL %s:%d: %s\n", __FILE__, __LINE__, #c);                                               \
            fails++;                                                                                                   \
        }                                                                                                              \
    } while (0)

typedef struct {
    const char *key;
    int is_int;
    const char *s;
    unsigned v;
    unsigned max; /* the field's room (strings) */
} field_t;

static void put16(uint8_t *p, unsigned v) {
    p[0] = (uint8_t)v;
    p[1] = (uint8_t)(v >> 8);
}
static void put32(uint8_t *p, unsigned v) {
    put16(p, v & 0xffff);
    put16(p + 2, v >> 16);
}

/* A param.sfo with these fields, as the PS4 writes one. Its length. */
static size_t make_sfo(uint8_t *out, size_t cap, const field_t *f, int n) {
    size_t keys = 20 + (size_t)n * 16, klen = 0, dlen = 0, data, i;
    for (i = 0; i < (size_t)n; i++) klen += strlen(f[i].key) + 1;
    klen = (klen + 3) & ~(size_t)3;
    data = keys + klen;
    for (i = 0; i < (size_t)n; i++) dlen += f[i].is_int ? 4 : f[i].max;
    if (data + dlen > cap) return 0;
    memset(out, 0, data + dlen);
    memcpy(out, "\0PSF", 4);
    put32(out + 4, 0x101);
    put32(out + 8, (unsigned)keys);
    put32(out + 12, (unsigned)data);
    put32(out + 16, (unsigned)n);
    {
        size_t ko = 0, d = 0;
        for (i = 0; i < (size_t)n; i++) {
            uint8_t *e = out + 20 + i * 16;
            size_t room = f[i].is_int ? 4 : f[i].max;
            put16(e, (unsigned)ko);
            put16(e + 2, f[i].is_int ? 0x0404 : 0x0204);
            put32(e + 4, f[i].is_int ? 4 : (unsigned)strlen(f[i].s) + 1);
            put32(e + 8, (unsigned)room);
            put32(e + 12, (unsigned)d);
            memcpy(out + keys + ko, f[i].key, strlen(f[i].key) + 1);
            if (f[i].is_int) put32(out + data + d, f[i].v);
            else memcpy(out + data + d, f[i].s, strlen(f[i].s));
            ko += strlen(f[i].key) + 1;
            d += room;
        }
    }
    return data + dlen;
}

static void write_file(const char *path, const void *p, size_t n) {
    FILE *f = fopen(path, "wb");
    if (!f) {
        perror(path);
        exit(2);
    }
    fwrite(p, 1, n, f);
    fclose(f);
}

static void mkdirs(const char *path) {
    char p[512];
    size_t i;
    snprintf(p, sizeof p, "%s", path);
    for (i = 1; p[i]; i++) {
        if (p[i] != '/') continue;
        p[i] = 0;
        (void)mkdir(p, 0777);
        p[i] = '/';
    }
    (void)mkdir(p, 0777);
}

static void test_sfo(void) {
    uint8_t buf[2048];
    char out[64];
    field_t f[] = {
        { "APP_VER", 0, "01.05", 0, 8 },
        { "ATTRIBUTE", 1, NULL, 12345, 0 },
        { "CATEGORY", 0, "gd", 0, 4 },
        { "CONTENT_ID", 0, "UP0102-CUSA12345_00-GAME000000000000", 0, 48 },
        { "TITLE", 0, "Caf\xc3\xa9 Game\n", 0, 128 },
        { "VERSION", 0, "01.00", 0, 8 },
    };
    size_t n = make_sfo(buf, sizeof buf, f, 6);
    CHECK(n > 0);
    CHECK(mg_sfo_field(buf, n, "APP_VER", out, sizeof out) == 1 && !strcmp(out, "01.05"));
    CHECK(mg_sfo_field(buf, n, "CATEGORY", out, sizeof out) == 1 && !strcmp(out, "gd"));
    CHECK(mg_sfo_field(buf, n, "ATTRIBUTE", out, sizeof out) == 1 && !strcmp(out, "12345"));
    CHECK(mg_sfo_field(buf, n, "CONTENT_ID", out, sizeof out) == 1 &&
          !strcmp(out, "UP0102-CUSA12345_00-GAME000000000000"));
    /* control characters become spaces */
    CHECK(mg_sfo_field(buf, n, "TITLE", out, sizeof out) == 1 && !strcmp(out, "Caf\xc3\xa9 Game "));
    /* a key that is a prefix of another is not that one */
    CHECK(mg_sfo_field(buf, n, "APP", out, sizeof out) == 0 && out[0] == 0);
    CHECK(mg_sfo_field(buf, n, "NOPE", out, sizeof out) == 0);
    /* too small a buffer: cut, never in the middle of a character */
    CHECK(mg_sfo_field(buf, n, "TITLE", out, 5) == 1 && !strcmp(out, "Caf"));
    CHECK(mg_sfo_field(buf, n, "TITLE", out, 6) == 1 && !strcmp(out, "Caf\xc3\xa9"));
    /* not an SFO, cut short, or tables pointing past the end */
    CHECK(mg_sfo_field((const uint8_t *)"hello world, not an sfo", 23, "TITLE", out, sizeof out) == 0);
    CHECK(mg_sfo_field(buf, 19, "TITLE", out, sizeof out) == 0);
    {
        size_t i;
        /* every cut length: never a read past it (the sanitizer says) */
        for (i = 0; i < n; i++) (void)mg_sfo_field(buf, i, "VERSION", out, sizeof out);
    }
    {
        uint8_t bad[2048];
        memcpy(bad, buf, n);
        put32(bad + 16, 100000); /* entries */
        CHECK(mg_sfo_field(bad, n, "TITLE", out, sizeof out) == 0);
        memcpy(bad, buf, n);
        put32(bad + 20 + 4 * 16 + 12, 0x7fffffff); /* TITLE's data offset */
        CHECK(mg_sfo_field(bad, n, "TITLE", out, sizeof out) == 0);
        memcpy(bad, buf, n);
        put32(bad + 20 + 4 * 16 + 4, 0xfffffff0); /* TITLE's length */
        CHECK(mg_sfo_field(bad, n, "TITLE", out, sizeof out) == 0);
        memcpy(bad, buf, n);
        put16(bad + 20 + 4 * 16, 0xffff); /* TITLE's key offset */
        CHECK(mg_sfo_field(bad, n, "TITLE", out, sizeof out) == 0);
    }
    CHECK(mg_sfo_field(NULL, 0, "TITLE", out, sizeof out) == 0);
}

static void test_tid(void) {
    CHECK(mg_title_id_ok("CUSA12345"));
    CHECK(mg_title_id_ok("NPXS20001"));
    CHECK(!mg_title_id_ok("cusa12345"));
    CHECK(!mg_title_id_ok("CUSA1234"));
    CHECK(!mg_title_id_ok("CUSA123456"));
    CHECK(!mg_title_id_ok("CUS112345"));
    CHECK(!mg_title_id_ok("../../etc"));
    CHECK(!mg_title_id_ok(""));
    CHECK(!mg_title_id_ok(NULL));
}

static void test_version(void) {
    CHECK(mg_version_cmp("01.05", "1.5") == 0);
    CHECK(mg_version_cmp("01.05", "01.10") < 0);
    CHECK(mg_version_cmp("01.10", "01.09") > 0);
    CHECK(mg_version_cmp("02.00", "01.99") > 0);
    CHECK(mg_version_cmp("1", "1.0") == 0);
    CHECK(mg_version_cmp("1.0.1", "1.0") > 0);
    CHECK(mg_version_cmp("", "01.00") < 0);
    CHECK(mg_version_cmp(NULL, NULL) == 0);
    CHECK(mg_version_cmp("99999999999999999999", "1") > 0);
}

static void game(const char *root, const char *tid, const char *title, const char *app_ver, int ext, size_t pkg) {
    char p[512];
    uint8_t buf[1024];
    field_t f[] = {
        { "APP_VER", 0, app_ver, 0, 8 },
        { "CATEGORY", 0, "gd", 0, 4 },
        { "TITLE", 0, title, 0, 128 },
        { "VERSION", 0, "01.00", 0, 8 },
    };
    size_t n = make_sfo(buf, sizeof buf, f, 4);
    char *zeros = calloc(1, pkg + 1);
    snprintf(p, sizeof p, "%s%s/user/app/%s", root, ext ? "/mnt/ext0" : "", tid);
    mkdirs(p);
    snprintf(p, sizeof p, "%s%s/user/app/%s/app.pkg", root, ext ? "/mnt/ext0" : "", tid);
    write_file(p, zeros, pkg);
    free(zeros);
    snprintf(p, sizeof p, "%s/user/appmeta/%s%s", root, ext ? "external/" : "", tid);
    mkdirs(p);
    snprintf(p, sizeof p, "%s/user/appmeta/%s%s/param.sfo", root, ext ? "external/" : "", tid);
    write_file(p, buf, n);
    snprintf(p, sizeof p, "%s/user/appmeta/%s%s/icon0.png", root, ext ? "external/" : "", tid);
    write_file(p, "png", 3);
}

static void test_list(void) {
    const char *root = MG_ROOT;
    mg_game_t g[8];
    char p[512];
    int n;
    snprintf(p, sizeof p, "rm -rf '%s'", root);
    if (system(p) != 0) return;
    CHECK(mg_list(g, 8) == -1); /* no /user/app at all */
    game(root, "CUSA00002", "zebra", "01.00", 0, 100);
    game(root, "CUSA00001", "Apple", "01.02", 0, 50);
    game(root, "CUSA00003", "Mango", "01.00", 1, 10);
    /* not title ids: never listed */
    snprintf(p, sizeof p, "%s/user/app/notatitle", root);
    mkdirs(p);
    snprintf(p, sizeof p, "%s/user/app/CUSA0000X", root);
    mkdirs(p);
    /* a title folder with no param.sfo anywhere: listed by its id */
    snprintf(p, sizeof p, "%s/user/app/CUSA00009", root);
    mkdirs(p);
    /* a patch with a readable param.sfo: the higher version runs */
    {
        uint8_t buf[512];
        field_t f[] = { { "APP_VER", 0, "01.07", 0, 8 } };
        size_t m = make_sfo(buf, sizeof buf, f, 1);
        snprintf(p, sizeof p, "%s/user/patch/CUSA00002/sce_sys", root);
        mkdirs(p);
        snprintf(p, sizeof p, "%s/user/patch/CUSA00002/sce_sys/param.sfo", root);
        write_file(p, buf, m);
    }
    n = mg_list(g, 8);
    CHECK(n == 4);
    if (n == 4) {
        CHECK(!strcmp(g[0].title_id, "CUSA00001") && !strcmp(g[0].name, "Apple") && !strcmp(g[0].version, "01.02"));
        CHECK(g[0].size == 50 && !g[0].extended && !strcmp(g[0].category, "gd"));
        CHECK(!strcmp(g[1].title_id, "CUSA00009") && !strcmp(g[1].name, "CUSA00009") && g[1].version[0] == 0);
        CHECK(!strcmp(g[2].title_id, "CUSA00003") && g[2].extended && !strcmp(g[2].name, "Mango"));
        CHECK(!strcmp(g[3].title_id, "CUSA00002") && !strcmp(g[3].version, "01.07"));
    }
    CHECK(mg_list(g, 2) == 2); /* never past max */
    {
        mg_game_t one;
        char icon[256];
        CHECK(mg_find("CUSA00003", &one) == 1 && one.extended && !strcmp(one.name, "Mango"));
        CHECK(mg_find("CUSA00004", &one) == 0);
        CHECK(mg_find("../user", &one) == 0);
        /* An add-on is installed when its package is there, on any drive; an empty folder is not. */
        snprintf(p, sizeof p, "%s/user/addcont/CUSA00001/DLC0000000000001", root);
        mkdirs(p);
        CHECK(mg_addon_installed("CUSA00001", "EP0001-CUSA00001_00-DLC0000000000001") == 0);
        snprintf(p, sizeof p, "%s/user/addcont/CUSA00001/DLC0000000000001/ac.pkg", root);
        write_file(p, "pkg", 3);
        CHECK(mg_addon_installed("CUSA00001", "EP0001-CUSA00001_00-DLC0000000000001") == 1);
        CHECK(mg_addon_installed("CUSA00001", "EP0001-CUSA00001_00-DLC0000000000002") == 0);
        CHECK(mg_addon_installed("CUSA00002", "EP0001-CUSA00001_00-DLC0000000000001") == 0);
        snprintf(p, sizeof p, "%s/mnt/ext1/user/addcont/CUSA00001/DLC0000000000002", root);
        mkdirs(p);
        snprintf(p, sizeof p, "%s/mnt/ext1/user/addcont/CUSA00001/DLC0000000000002/ac.pkg", root);
        write_file(p, "pkg", 3);
        CHECK(mg_addon_installed("CUSA00001", "EP0001-CUSA00001_00-DLC0000000000002") == 1);
        CHECK(mg_addon_installed("CUSA00001", "EP0001-CUSA00001_00-../../../etc/xxx") == 0);
        CHECK(mg_addon_installed("CUSA00001", "short") == 0 && mg_addon_installed("../user", "") == 0);
        /* (a label with small letters is one too) */
        snprintf(p, sizeof p, "%s/user/addcont/CUSA00001/LegoBatmanCp0003", root);
        mkdirs(p);
        snprintf(p, sizeof p, "%s/user/addcont/CUSA00001/LegoBatmanCp0003/ac.pkg", root);
        write_file(p, "pkg", 3);
        CHECK(mg_addon_installed("CUSA00001", "EP0001-CUSA00001_00-LegoBatmanCp0003") == 1);
        /* A game's package by its size: none in a title folder that an install only began. */
        CHECK(mg_app_pkg_size("CUSA00077") == 0 && mg_app_pkg_size("../user") == 0);
        snprintf(p, sizeof p, "%s/mnt/ext1/user/app/CUSA00077", root);
        mkdirs(p);
        CHECK(mg_app_pkg_size("CUSA00077") == 0);
        snprintf(p, sizeof p, "%s/mnt/ext1/user/app/CUSA00077/app.pkg", root);
        write_file(p, "12345", 5);
        CHECK(mg_app_pkg_size("CUSA00077") == 5);
        CHECK(mg_icon_path("CUSA00001", icon, sizeof icon) == 1 && strstr(icon, "/user/appmeta/CUSA00001/icon0.png"));
        CHECK(mg_icon_path("CUSA00003", icon, sizeof icon) == 1 && strstr(icon, "/appmeta/external/CUSA00003/"));
        CHECK(mg_icon_path("CUSA00009", icon, sizeof icon) == 0 && icon[0] == 0);
        CHECK(mg_icon_path("../../x", icon, sizeof icon) == 0);
    }
    snprintf(p, sizeof p, "rm -rf '%s'", root);
    if (system(p) != 0) fails++;
}

int main(void) {
    test_sfo();
    test_tid();
    test_version();
    test_list();
    if (fails) {
        fprintf(stderr, "minion_games_selftest: %d failed\n", fails);
        return 1;
    }
    printf("minion_games_selftest: ok\n");
    return 0;
}
