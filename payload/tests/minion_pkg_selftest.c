/* Host self-test for minion_pkg.c: a package's facts through a reader, which sources Minion takes,
 * the JSON reader for its files, and the Collection's grouping and next step. */
#include "minion_pkg.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "minion_fakepkg.h"

static int failures;
#define CHECK(c)                                                         \
    do {                                                                 \
        if (!(c)) {                                                      \
            fprintf(stderr, "FAIL %s:%d: %s\n", __FILE__, __LINE__, #c); \
            failures++;                                                  \
        }                                                                \
    } while (0)

static uint8_t *g_file;
static size_t g_len;
static int g_reads;

static int rd(void *arg, uint64_t off, void *buf, size_t len) {
    (void)arg;
    g_reads++;
    if (off > g_len || len > g_len - off) return -1;
    memcpy(buf, g_file + off, len);
    return 0;
}

#define CID "UP9000-CUSA12345_00-ABCDEFGHIJ012345"

static void test_info(void) {
    mpk_info_t i;
    const char *why = NULL;
    uint8_t sfo[1024];
    char v[64];
    size_t n;
    g_file = malloc(FAKE_SIZE);
    g_len = FAKE_SIZE;
    fp_make(g_file, CID, 0x1A, 0x0A000000, "Fake \"Game\" <One>", "01.00", "gd", 0);
    CHECK(mpk_read_info(rd, NULL, FAKE_SIZE, &i, &why) == 0);
    CHECK(!strcmp(i.h.title_id, "CUSA12345"));
    CHECK(!strcmp(i.title, "Fake \"Game\" <One>"));
    CHECK(!strcmp(i.version, "01.00"));
    CHECK(!strcmp(i.category, "gd"));
    CHECK(!strcmp(i.system_ver, "5.05"));
    CHECK(i.kind == MPK_GAME);
    CHECK(i.icon_off == FAKE_ICON_AT && i.icon_len == FAKE_ICON_LEN);
    CHECK(!strcmp(i.h.bgft_type, "PS4GD"));

    /* A patch by its flags; an encrypted icon is not offered. */
    fp_make(g_file, CID, 0x1A, 0x00400000, "Fake", "01.05", "gp", 1);
    CHECK(mpk_read_info(rd, NULL, FAKE_SIZE, &i, &why) == 0 && i.kind == MPK_UPDATE && i.h.is_patch && !i.icon_len);
    /* An add-on. */
    fp_make(g_file, CID, 0x1B, 0, "DLC", "01.00", "ac", 0);
    CHECK(mpk_read_info(rd, NULL, FAKE_SIZE, &i, &why) == 0 && i.kind == MPK_ADDON);
    /* An icon past the file's end is not offered; nor a table past it. */
    fp_make(g_file, CID, 0x1A, 0, "Fake", "01.00", "gd", 0);
    CHECK(mpk_read_info(rd, NULL, FAKE_ICON_AT + 10, &i, &why) == 0 && !i.icon_len && !strcmp(i.title, "Fake"));
    /* A package without a readable param.sfo still has its header. */
    fp_be32(g_file + 0x2020 + 20, 0x7fffffff);
    CHECK(mpk_read_info(rd, NULL, FAKE_SIZE, &i, &why) == 0 && !i.title[0] && i.kind == MPK_GAME);
    /* Not a package; too short. */
    fp_make(g_file, CID, 0x1A, 0, "Fake", "01.00", "gd", 0);
    g_file[1] = 'X';
    CHECK(mpk_read_info(rd, NULL, FAKE_SIZE, &i, &why) == -1 && !strcmp(why, "not a PS4 package"));
    CHECK(mpk_read_info(rd, NULL, 100, &i, &why) == -1 && !strcmp(why, "too short"));
    /* A hostile entry count is bounded. */
    fp_make(g_file, CID, 0x1A, 0, "Fake", "01.00", "gd", 0);
    fp_be32(g_file + 0x10, 0xffffffffu);
    g_reads = 0;
    CHECK(mpk_read_info(rd, NULL, FAKE_SIZE, &i, &why) == 0 && g_reads < 80);

    /* param.sfo fields, and malformed ones. */
    n = fp_sfo(sfo, "T", "02.10", "gd", 0x09000000);
    CHECK(mpk_sfo_get(sfo, n, "APP_VER", v, sizeof v) == 1 && !strcmp(v, "02.10"));
    CHECK(mpk_sfo_get(sfo, n, "SYSTEM_VER", v, sizeof v) == 1 && !strcmp(v, "150994944"));
    CHECK(mpk_sfo_get(sfo, n, "NOPE", v, sizeof v) == 0);
    CHECK(mpk_sfo_get(sfo, 10, "TITLE", v, sizeof v) == -1);
    fp_le32(sfo + 16, 100000);
    CHECK(mpk_sfo_get(sfo, n, "TITLE", v, sizeof v) == -1);
    {
        char fw[8];
        mpk_firmware_text(0x05050000, fw);
        CHECK(!strcmp(fw, "5.05"));
        mpk_firmware_text(0x11000000, fw);
        CHECK(!strcmp(fw, "11.00"));
        mpk_firmware_text(0, fw);
        CHECK(!fw[0]);
    }
    free(g_file);
}

static void test_sources(void) {
    char id[9], rel[MPK_SRC_CAP], name[64];
    int https = -1;
    CHECK(mpk_local_ok("/data/pkg/x.pkg", 0));
    CHECK(mpk_local_ok("/mnt/usb3/games/x.pkg", 0));
    CHECK(mpk_local_ok("/mnt/ext0/a", 0));
    CHECK(mpk_local_ok("/data", 1) && !mpk_local_ok("/data", 0));
    CHECK(!mpk_local_ok("/data/../etc/x.pkg", 0));
    CHECK(!mpk_local_ok("/data/./x.pkg", 0));
    CHECK(!mpk_local_ok("/data//x.pkg", 0));
    CHECK(!mpk_local_ok("/data/x/", 0));
    CHECK(!mpk_local_ok("/database/x.pkg", 0));
    CHECK(!mpk_local_ok("/mnt/usb8/x.pkg", 0));
    CHECK(!mpk_local_ok("/system/x.pkg", 0));
    CHECK(!mpk_local_ok("/user/app/x.pkg", 0));
    CHECK(!mpk_local_ok("/data/ps4upload/ava/key", 0));   /* the helper's keys */
    CHECK(!mpk_local_ok("/data/a\\b.pkg", 0));
    CHECK(!mpk_local_ok("/data/a\"b.pkg", 0));
    CHECK(!mpk_local_ok("/data/a\nb.pkg", 0));
    CHECK(!mpk_local_ok("data/x.pkg", 0));

    CHECK(mpk_smb_ok("smb://0123abcd/games/x.pkg", 0, id, rel, sizeof rel) && !strcmp(id, "0123abcd") &&
          !strcmp(rel, "games/x.pkg"));
    CHECK(mpk_smb_ok("smb://0123abcd/", 1, id, rel, sizeof rel) && !rel[0]);
    CHECK(mpk_smb_ok("smb://0123abcd", 1, id, rel, sizeof rel) && !rel[0]);
    CHECK(!mpk_smb_ok("smb://0123abcd/", 0, id, rel, sizeof rel));
    CHECK(!mpk_smb_ok("smb://0123ABCD/x.pkg", 0, id, rel, sizeof rel));
    CHECK(!mpk_smb_ok("smb://0123abc/x.pkg", 0, id, rel, sizeof rel));
    CHECK(!mpk_smb_ok("smb://0123abcd/../x.pkg", 0, id, rel, sizeof rel));
    CHECK(!mpk_smb_ok("smb://0123abcd/a//x.pkg", 0, id, rel, sizeof rel));
    CHECK(!mpk_smb_ok("smb://0123abcd/a\\x.pkg", 0, id, rel, sizeof rel));

    CHECK(mpk_link_ok("http://192.168.1.5:8080/x.pkg", &https) && https == 0);
    CHECK(mpk_link_ok("https://example.com/a/b.pkg?x=1", &https) && https == 1);
    CHECK(!mpk_link_ok("ftp://x/y.pkg", &https));
    CHECK(!mpk_link_ok("http://", &https));
    CHECK(!mpk_link_ok("http:///x", &https));
    CHECK(!mpk_link_ok("http://user@host/x", &https));
    CHECK(!mpk_link_ok("http://host/a b", &https));
    CHECK(!mpk_link_ok("http://host/a\"b", &https));
    CHECK(!mpk_link_ok("javascript:alert(1)", &https));

    CHECK(mpk_src_kind("/data/x.pkg") == MPK_SRC_LOCAL);
    CHECK(mpk_src_kind("smb://0123abcd/x.pkg") == MPK_SRC_SMB);
    CHECK(mpk_src_kind("http://h/x.pkg") == MPK_SRC_LINK);
    CHECK(mpk_src_kind("/etc/passwd") == MPK_SRC_BAD);
    CHECK(mpk_src_kind("") == MPK_SRC_BAD);

    mpk_file_name("/data/pkg/Game.pkg", name, sizeof name);
    CHECK(!strcmp(name, "Game.pkg"));
    mpk_file_name("http://h/dl/Game.pkg?token=1", name, sizeof name);
    CHECK(!strcmp(name, "Game.pkg"));
    mpk_file_name("smb://0123abcd/a/", name, sizeof name);
    CHECK(!strcmp(name, "a"));
    CHECK(mpk_is_pkg_name("x.PKG") && !mpk_is_pkg_name(".pkg") && !mpk_is_pkg_name("x.pk"));
    CHECK(mpk_name_ok("Game (EU)") && !mpk_name_ok("..") && !mpk_name_ok("a/b") && !mpk_name_ok(""));
}

static void test_json(void) {
    const char *el[8];
    size_t ell[8];
    char s[64];
    int b = -1;
    uint64_t v = 0;
    const char *j = "{\"x\":{\"items\":[1]},\"items\":[\"a\\\"b\", {\"k\":\"v\\u00e9\",\"n\":12,\"t\":true}, [1,2]],"
                    "\"n\":7}";
    int k = mpk_json_array(j, strlen(j), "items", el, ell, 8);
    CHECK(k == 3);
    CHECK(mpk_json_strval(el[0], ell[0], s, sizeof s) == 1 && !strcmp(s, "a\"b"));
    CHECK(mpk_json_str(el[1], ell[1], "k", s, sizeof s) == 1 && !strcmp(s, "v\xc3\xa9"));
    CHECK(mpk_json_u64(el[1], ell[1], "n", &v) == 1 && v == 12);
    CHECK(mpk_json_bool(el[1], ell[1], "t", &b) == 1 && b == 1);
    CHECK(mpk_json_u64(el[1], ell[1], "k", &v) == -1);
    CHECK(mpk_json_u64(el[1], ell[1], "zz", &v) == 0);
    CHECK(mpk_json_strval(el[1], ell[1], s, sizeof s) == -1);
    CHECK(mpk_json_array(j, strlen(j), "n", el, ell, 8) == -1);
    CHECK(mpk_json_array("{\"items\":[]}", 12, "items", el, ell, 8) == 0);
    CHECK(mpk_json_array("{\"items\":[1,", 12, "items", el, ell, 8) == -1);
    CHECK(mpk_json_array("{\"items\":[1,2,3]}", 17, "items", el, ell, 2) == 2);
}

static mpk_copy_t cp(const char *src, const char *tid, const char *cid, int kind, const char *ver, const char *title,
                     uint64_t size) {
    mpk_copy_t c;
    memset(&c, 0, sizeof c);
    snprintf(c.src, sizeof c.src, "%s", src);
    snprintf(c.title_id, sizeof c.title_id, "%s", tid);
    snprintf(c.content_id, sizeof c.content_id, "%s", cid);
    snprintf(c.title, sizeof c.title, "%s", title);
    snprintf(c.version, sizeof c.version, "%s", ver);
    c.kind = kind;
    c.size = size;
    return c;
}

static int has_none(const char *title_id, const char *content_id) {
    (void)title_id, (void)content_id;
    return 0;
}
static int has_dlc1(const char *title_id, const char *content_id) {
    return !strcmp(title_id, "CUSA33878") && !strcmp(content_id, "UP-DLC1");
}

static void test_collection(void) {
    mpk_copy_t c[8];
    mpk_title_t t[8];
    int n = 0, nt, next[8], nn, st, re2 = -1, oth = -1, i;
    c[n++] = cp("/data/re2-u5.pkg", "CUSA33878", "UP-RE2", MPK_UPDATE, "01.05", "RE2", 5);
    c[n++] = cp("/data/re2.pkg", "CUSA33878", "UP-RE2", MPK_GAME, "01.00", "Resident Evil 2", 10);
    c[n++] = cp("/data/re2-u9.pkg", "CUSA33878", "UP-RE2", MPK_UPDATE, "01.09", "RE2", 7);
    c[n++] = cp("/data/dlc1.pkg", "CUSA33878", "UP-DLC1", MPK_ADDON, "01.00", "DLC", 1);
    c[n++] = cp("/data/dlc1b.pkg", "CUSA33878", "UP-DLC1", MPK_ADDON, "01.01", "DLC", 1);
    c[n++] = cp("/data/upd-only.pkg", "CUSA00001", "UP-X", MPK_UPDATE, "01.02", "Another", 3);
    nt = mpk_group(c, n, t, 8);
    CHECK(nt == 2);
    for (i = 0; i < nt; i++) {
        if (!strcmp(t[i].title_id, "CUSA33878")) re2 = i;
        if (!strcmp(t[i].title_id, "CUSA00001")) oth = i;
    }
    CHECK(re2 >= 0 && oth >= 0);
    CHECK(!strcmp(t[0].name, "Another")); /* by name */
    CHECK(!strcmp(t[re2].name, "Resident Evil 2") && t[re2].game == 1 && t[re2].update == 2);
    CHECK(!strcmp(t[re2].newest, "01.09") && t[re2].n_copies == 5);

    /* Not installed: the game, then the newest update, then each add-on once (its newest). */
    st = mpk_next(c, n, &t[re2], 0, "", mpk_ver_cmp, NULL, next, 8, &nn);
    CHECK(st == MPK_ST_NOT_INSTALLED && nn == 3 && next[0] == 1 && next[1] == 2 && next[2] == 4);
    /* Installed at 01.05: the newer update only. */
    st = mpk_next(c, n, &t[re2], 1, "01.05", mpk_ver_cmp, NULL, next, 8, &nn);
    CHECK(st == MPK_ST_UPDATE && nn == 1 && next[0] == 2);
    /* Installed at 01.09 (or newer): up to date. */
    st = mpk_next(c, n, &t[re2], 1, "1.9", mpk_ver_cmp, NULL, next, 8, &nn);
    CHECK(st == MPK_ST_UP_TO_DATE && nn == 0);
    st = mpk_next(c, n, &t[re2], 1, "01.10", mpk_ver_cmp, NULL, next, 8, &nn);
    CHECK(st == MPK_ST_UP_TO_DATE && nn == 0);
    /* Installed, and the PS4's add-ons are known: only the ones it lacks, after the update. */
    st = mpk_next(c, n, &t[re2], 1, "01.05", mpk_ver_cmp, has_none, next, 8, &nn);
    CHECK(st == MPK_ST_UPDATE && nn == 2 && next[0] == 2 && next[1] == 4);
    st = mpk_next(c, n, &t[re2], 1, "01.09", mpk_ver_cmp, has_none, next, 8, &nn);
    CHECK(st == MPK_ST_UP_TO_DATE && nn == 1 && next[0] == 4);
    st = mpk_next(c, n, &t[re2], 1, "01.09", mpk_ver_cmp, has_dlc1, next, 8, &nn);
    CHECK(st == MPK_ST_UP_TO_DATE && nn == 0);
    /* An update without its game. */
    st = mpk_next(c, n, &t[oth], 0, "", mpk_ver_cmp, NULL, next, 8, &nn);
    CHECK(st == MPK_ST_NEEDS_GAME && nn == 0);
    /* At most max_next. */
    st = mpk_next(c, n, &t[re2], 0, "", mpk_ver_cmp, NULL, next, 1, &nn);
    CHECK(nn == 1 && next[0] == 1);
    /* An update not newer than the game is not offered with it. */
    c[2] = cp("/data/re2-u0.pkg", "CUSA33878", "UP-RE2", MPK_UPDATE, "01.00", "RE2", 7);
    c[0] = cp("/data/re2-u0b.pkg", "CUSA33878", "UP-RE2", MPK_UPDATE, "00.90", "RE2", 7);
    nt = mpk_group(c, n, t, 8);
    for (i = 0; i < nt; i++)
        if (!strcmp(t[i].title_id, "CUSA33878")) re2 = i;
    st = mpk_next(c, n, &t[re2], 0, "", mpk_ver_cmp, NULL, next, 8, &nn);
    CHECK(st == MPK_ST_NOT_INSTALLED && nn == 2 && next[0] == 1 && next[1] == 4);
    /* Unknown versions never count as newer. */
    st = mpk_next(c, n, &t[re2], 1, "", mpk_ver_cmp, NULL, next, 8, &nn);
    CHECK(st == MPK_ST_UP_TO_DATE && nn == 0);

    CHECK(mpk_ver_cmp("01.05", "1.5") == 0);
    CHECK(mpk_ver_cmp("01.10", "01.09") > 0);
    CHECK(mpk_ver_cmp("1.2", "1.10") < 0);
    CHECK(mpk_ver_cmp("", "1.0") == MPK_VER_UNKNOWN);
    /* A full list keeps the first titles. */
    CHECK(mpk_group(c, n, t, 1) == 1);
}

int main(void) {
    test_info();
    test_sources();
    test_json();
    test_collection();
    if (failures) {
        fprintf(stderr, "minion_pkg_selftest: %d failure(s)\n", failures);
        return 1;
    }
    printf("minion_pkg_selftest: ok\n");
    return 0;
}
