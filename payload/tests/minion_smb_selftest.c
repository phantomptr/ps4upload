/* Host self-test for minion_smb.c's pure parts (built with -DMINION_SMB_HOST_TEST: no SMB, a save
 * skips the sign-in): smb:// paths, paths inside a share, the saved shares file and its sealed
 * passwords, Range headers, the installer's URL and request targets. */
#include "minion_smb.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

static int failures;
#define CHECK(c)                                                         \
    do {                                                                 \
        if (!(c)) {                                                      \
            fprintf(stderr, "FAIL %s:%d: %s\n", __FILE__, __LINE__, #c); \
            failures++;                                                  \
        }                                                                \
    } while (0)

static int hex8(const char *s) {
    int i;
    if (strlen(s) != 8) return 0;
    for (i = 0; i < 8; i++)
        if (!((s[i] >= '0' && s[i] <= '9') || (s[i] >= 'a' && s[i] <= 'f'))) return 0;
    return 1;
}

static void test_split(void) {
    char id[9], rel[512];
    CHECK(msmb_split("smb://0123abcd/games/a b.pkg", id, rel, sizeof rel) == 0);
    CHECK(!strcmp(id, "0123abcd") && !strcmp(rel, "games/a b.pkg"));
    CHECK(msmb_split("smb://0123abcd", id, rel, sizeof rel) == 0 && rel[0] == '\0');
    CHECK(msmb_split("smb://0123abcd/", id, rel, sizeof rel) == 0 && rel[0] == '\0');
    CHECK(msmb_split("smb://0123abcd/x/", id, rel, sizeof rel) == 0 && !strcmp(rel, "x"));
    CHECK(msmb_split("smb://0123ABCD/x", id, rel, sizeof rel) == -1);
    CHECK(msmb_split("smb://0123abc/x", id, rel, sizeof rel) == -1);
    CHECK(msmb_split("smb://0123abcde/x", id, rel, sizeof rel) == -1);
    CHECK(msmb_split("smb:///x", id, rel, sizeof rel) == -1);
    CHECK(msmb_split("smb://0123abcd/../x", id, rel, sizeof rel) == -1);
    CHECK(msmb_split("smb://0123abcd/a/../../x", id, rel, sizeof rel) == -1);
    CHECK(msmb_split("smb://0123abcd/a\\b", id, rel, sizeof rel) == -1);
    CHECK(msmb_split("smb://0123abcd//x", id, rel, sizeof rel) == -1);
    CHECK(msmb_split("smb://0123abcd/a\x01" "b", id, rel, sizeof rel) == -1);
    CHECK(msmb_split("http://0123abcd/x", id, rel, sizeof rel) == -1);
    CHECK(msmb_split("/data/x", id, rel, sizeof rel) == -1);
    CHECK(msmb_split("smb://0123abcd/abcdef", id, rel, 4) == -1); /* too long for rel */
}

static void test_rel(void) {
    char out[512], longname[300];
    CHECK(msmb_rel_normalize("/a/b/", out, sizeof out) == 0 && !strcmp(out, "a/b"));
    CHECK(msmb_rel_normalize("", out, sizeof out) == 0 && out[0] == '\0');
    CHECK(msmb_rel_normalize("/", out, sizeof out) == 0 && out[0] == '\0');
    CHECK(msmb_rel_normalize("\xe6\x97\xa5\xe6\x9c\xac/God of War: Ragnarok", out, sizeof out) == 0);
    CHECK(msmb_rel_normalize("a//b", out, sizeof out) == -1);
    CHECK(msmb_rel_normalize("//server/share", out, sizeof out) == -1);
    CHECK(msmb_rel_normalize("a/./b", out, sizeof out) == -1);
    CHECK(msmb_rel_normalize("a/..", out, sizeof out) == -1);
    CHECK(msmb_rel_normalize("..", out, sizeof out) == -1);
    CHECK(msmb_rel_normalize("a\\b", out, sizeof out) == -1);
    CHECK(msmb_rel_normalize("a/\xff", out, sizeof out) == -1);
    CHECK(msmb_rel_normalize("a/\xc0\xaf", out, sizeof out) == -1); /* an overlong '/' */
    CHECK(msmb_rel_normalize("a\x7f", out, sizeof out) == -1);
    memset(longname, 'n', sizeof longname - 1);
    longname[sizeof longname - 1] = '\0';
    CHECK(msmb_rel_normalize(longname, out, sizeof out) == -1);
}

static char g_dir[512];

static size_t file_text(const char *leaf, char *buf, size_t cap) {
    char path[600];
    FILE *f;
    size_t n;
    snprintf(path, sizeof path, "%s/%s", g_dir, leaf);
    f = fopen(path, "rb");
    if (!f) return 0;
    n = fread(buf, 1, cap - 1, f);
    fclose(f);
    buf[n] = '\0';
    return n;
}

static void fill(msmb_share_t *s, const char *host, const char *share) {
    memset(s, 0, sizeof *s);
    snprintf(s->host, sizeof s->host, "%s", host);
    snprintf(s->share, sizeof s->share, "%s", share);
}

static void test_shares(void) {
    msmb_share_t s, list[MSMB_MAX_SHARES], got;
    char err[32], pw[200], first[9], text[80000], path[600];
    struct stat st;
    int n, i;
    const char *tmp = getenv("TMPDIR");
    snprintf(g_dir, sizeof g_dir, "%s/msmb_selftest_XXXXXX", tmp && tmp[0] ? tmp : "/tmp");
    if (!mkdtemp(g_dir)) {
        CHECK(0 && "mkdtemp");
        return;
    }
    msmb_test_dir(g_dir);
    CHECK(msmb_shares(list, MSMB_MAX_SHARES) == 0); /* no file yet */

    fill(&s, "192.168.1.20", "Games");
    snprintf(s.name, sizeof s.name, "My \"NAS\" \\ caf\xc3\xa9 \xf0\x9f\x8e\xae");
    snprintf(s.user, sizeof s.user, "player");
    snprintf(s.domain, sizeof s.domain, "WORKGROUP");
    snprintf(s.start, sizeof s.start, "/PS4/pkgs/");
    CHECK(msmb_share_save(&s, "se\"cr\\et w\xc3\xb6rd", err, sizeof err) == 0);
    CHECK(hex8(s.id));
    CHECK(s.port == 445 && !strcmp(s.start, "PS4/pkgs") && s.has_password);
    snprintf(first, sizeof first, "%s", s.id);

    n = msmb_shares(list, MSMB_MAX_SHARES);
    CHECK(n == 1);
    CHECK(n == 1 && !strcmp(list[0].id, first) && !strcmp(list[0].name, s.name) && !strcmp(list[0].host, "192.168.1.20") &&
          !strcmp(list[0].share, "Games") && !strcmp(list[0].user, "player") && !strcmp(list[0].domain, "WORKGROUP") &&
          !strcmp(list[0].start, "PS4/pkgs") && list[0].port == 445 && list[0].has_password);
    CHECK(msmb_test_password(first, pw, sizeof pw) == 0 && !strcmp(pw, "se\"cr\\et w\xc3\xb6rd"));

    /* the password is never in the file as text; file and key are 0600 */
    CHECK(file_text("shares.json", text, sizeof text) > 0);
    CHECK(strstr(text, "cr\\\\et") == NULL && strstr(text, "w\xc3\xb6rd") == NULL && strstr(text, "\"secret\"") != NULL);
    snprintf(path, sizeof path, "%s/shares.json", g_dir);
    CHECK(stat(path, &st) == 0 && (st.st_mode & 0777) == 0600);
    snprintf(path, sizeof path, "%s/shares.key", g_dir);
    CHECK(stat(path, &st) == 0 && (st.st_mode & 0777) == 0600);

    /* a field this helper does not know, of any kind, does not cost the share */
    {
        static const char *const extra[] = { "\"x\":\"a}b\",", "\"x\":true,", "\"x\":-1.5e3,", "\"x\":{\"a\":[1,\"}\"],\"b\":null},", "\"x\":[],",
                                             "\"x\":\"q\\\"}\"," };
        size_t k;
        FILE *f;
        char *at = strstr(text, "{\"id\"");
        snprintf(path, sizeof path, "%s/shares.json", g_dir);
        CHECK(at != NULL);
        for (k = 0; at && k < sizeof extra / sizeof extra[0]; k++) {
            f = fopen(path, "w");
            CHECK(f && fprintf(f, "%.*s%s%s", (int)(at + 1 - text), text, extra[k], at + 1) > 0 && fclose(f) == 0);
            CHECK(msmb_share_get(first, &got) == 0 && !strcmp(got.host, "192.168.1.20") && got.has_password);
        }
        f = fopen(path, "w");
        CHECK(f && fputs(text, f) >= 0 && fclose(f) == 0);
    }

    /* an edit without a password keeps it; "" clears it */
    got = list[0];
    snprintf(got.name, sizeof got.name, "Renamed");
    got.port = 1445;
    CHECK(msmb_share_save(&got, NULL, err, sizeof err) == 0 && !strcmp(got.id, first));
    CHECK(msmb_share_get(first, &got) == 0 && !strcmp(got.name, "Renamed") && got.port == 1445 && got.has_password);
    CHECK(msmb_test_password(first, pw, sizeof pw) == 0 && !strcmp(pw, "se\"cr\\et w\xc3\xb6rd"));
    CHECK(msmb_share_save(&got, "", err, sizeof err) == 0);
    CHECK(msmb_share_get(first, &got) == 0 && !got.has_password);
    CHECK(msmb_test_password(first, pw, sizeof pw) == 0 && pw[0] == '\0');

    /* refused fields */
    fill(&s, "bad host", "Games");
    CHECK(msmb_share_save(&s, NULL, err, sizeof err) == -1 && !strcmp(err, "bad_host"));
    fill(&s, "nas:445", "Games");
    CHECK(msmb_share_save(&s, NULL, err, sizeof err) == -1 && !strcmp(err, "bad_host"));
    fill(&s, "nas", "IPC$");
    CHECK(msmb_share_save(&s, NULL, err, sizeof err) == -1 && !strcmp(err, "bad_share"));
    fill(&s, "nas", "a/b");
    CHECK(msmb_share_save(&s, NULL, err, sizeof err) == -1 && !strcmp(err, "bad_share"));
    fill(&s, "nas", "Games");
    snprintf(s.start, sizeof s.start, "a/../b");
    CHECK(msmb_share_save(&s, NULL, err, sizeof err) == -1 && !strcmp(err, "bad_path"));
    fill(&s, "nas", "Games");
    snprintf(s.user, sizeof s.user, "DOM\\user");
    CHECK(msmb_share_save(&s, NULL, err, sizeof err) == -1 && !strcmp(err, "bad_name"));
    fill(&s, "nas", "Games");
    snprintf(s.id, sizeof s.id, "deadbeef");
    CHECK(msmb_share_save(&s, NULL, err, sizeof err) == -1 && !strcmp(err, "unknown_share"));
    CHECK(msmb_shares(list, MSMB_MAX_SHARES) == 1);

    /* a broken line is dropped, the rest kept */
    {
        FILE *f;
        snprintf(path, sizeof path, "%s/shares.json", g_dir);
        f = fopen(path, "ab");
        if (f) {
            fputs("{\"id\":\"zzzz\",\"host\":\"x\"}\n{\"id\":\"0000000\n", f);
            fclose(f);
        }
        CHECK(msmb_shares(list, MSMB_MAX_SHARES) == 1);
    }

    /* at most MSMB_MAX_SHARES, then "full" */
    for (i = 1; i < MSMB_MAX_SHARES; i++) {
        fill(&s, "10.0.0.2", "S");
        snprintf(s.share, sizeof s.share, "Share%d", i);
        CHECK(msmb_share_save(&s, i % 2 ? "pw" : NULL, err, sizeof err) == 0);
    }
    CHECK(msmb_shares(list, MSMB_MAX_SHARES) == MSMB_MAX_SHARES);
    fill(&s, "10.0.0.2", "OneMore");
    CHECK(msmb_share_save(&s, NULL, err, sizeof err) == -1 && !strcmp(err, "full"));
    CHECK(msmb_shares(list, 3) == 3);

    /* removing */
    CHECK(msmb_share_remove(first) == 0);
    CHECK(msmb_share_get(first, &got) == -1);
    CHECK(msmb_share_remove(first) == -1);
    CHECK(msmb_share_remove("../x") == -1);
    CHECK(msmb_shares(list, MSMB_MAX_SHARES) == MSMB_MAX_SHARES - 1);
    for (i = 0; i < MSMB_MAX_SHARES - 1; i++) CHECK(msmb_share_remove(list[i].id) == 0);
    CHECK(msmb_shares(list, MSMB_MAX_SHARES) == 0);

    snprintf(path, sizeof path, "%s/shares.json", g_dir);
    unlink(path);
    snprintf(path, sizeof path, "%s/shares.key", g_dir);
    unlink(path);
    rmdir(g_dir);
}

static int there(const char *dir, const char *leaf) {
    char path[700];
    struct stat st;
    snprintf(path, sizeof path, "%s/%s", dir, leaf);
    return lstat(path, &st) == 0;
}

static void put_file(const char *dir, const char *leaf, const char *text) {
    char path[700];
    FILE *f;
    snprintf(path, sizeof path, "%s/%s", dir, leaf);
    f = fopen(path, "wb");
    CHECK(f != NULL);
    if (!f) return;
    fputs(text, f);
    fclose(f);
}

/* An older helper kept the shares and their key in Minion's folder, where the file methods read
 * them. They move to the key folder once; afterwards the old place is never read again. */
static void test_carry_over(void) {
    static const char planted[] = "{\"version\":1,\"shares\":[\n{\"id\":\"0badc0de\",\"name\":\"planted\",\"host\":\"10.9.9.9\","
                                  "\"port\":445,\"share\":\"X\",\"user\":\"\",\"domain\":\"\",\"start\":\"\"}\n]}\n";
    static const char key0[] = "0000000000000000000000000000000000000000000000000000000000000000";
    /* static: the module keeps these names */
    static char root[400], old[420], cur[420], note[420];
    msmb_share_t s, list[MSMB_MAX_SHARES];
    char away[420], err[32], pw[200], id[9], cmd[1400];
    struct stat st;
    const char *tmp = getenv("TMPDIR");
    snprintf(root, sizeof root, "%s/msmb_carry_XXXXXX", tmp && tmp[0] ? tmp : "/tmp");
    if (!mkdtemp(root)) {
        CHECK(0 && "mkdtemp");
        return;
    }
    snprintf(old, sizeof old, "%s/minion", root);
    snprintf(cur, sizeof cur, "%s/smb", root);
    snprintf(note, sizeof note, "%s/shares-moved", root);
    snprintf(away, sizeof away, "%s/away", root);
    CHECK(mkdir(old, 0777) == 0 && mkdir(away, 0777) == 0);

    /* what the older helper left: one share with a password, and its key */
    msmb_test_dir(old);
    fill(&s, "192.168.1.20", "Games");
    CHECK(msmb_share_save(&s, "nas password", err, sizeof err) == 0);
    snprintf(id, sizeof id, "%s", s.id);
    CHECK(there(old, "shares.json") && there(old, "shares.key"));
    put_file(old, "shares.json.tmp", "half a file"); /* a write the older helper never finished */

    /* this helper starts: both files move, the password still opens, nothing stays in the old place */
    msmb_test_dir(cur);
    msmb_test_old_dir(old, note);
    msmb_carry_over();
    CHECK(!there(old, "shares.json") && !there(old, "shares.key") && !there(old, "shares.json.tmp"));
    CHECK(there(cur, "shares.json") && there(cur, "shares.key") && there(root, "shares-moved"));
    CHECK(lstat(cur, &st) == 0 && S_ISDIR(st.st_mode) && (st.st_mode & 0777) == 0700);
    CHECK(msmb_shares(list, MSMB_MAX_SHARES) == 1 && !strcmp(list[0].id, id) && list[0].has_password);
    CHECK(msmb_test_password(id, pw, sizeof pw) == 0 && !strcmp(pw, "nas password"));

    /* later, files put at the old place are not the saved shares: not read, not moved */
    put_file(old, "shares.json", planted);
    put_file(old, "shares.key", key0);
    msmb_test_old_dir(old, note); /* as after the helper's next start */
    CHECK(msmb_shares(list, MSMB_MAX_SHARES) == 1 && !strcmp(list[0].id, id));
    CHECK(msmb_test_password(id, pw, sizeof pw) == 0 && !strcmp(pw, "nas password"));
    CHECK(there(old, "shares.json") && there(old, "shares.key"));

    /* nor after the key folder was deleted as a whole ("Remove PS4Upload from this PS4") */
    snprintf(cmd, sizeof cmd, "rm -rf '%s'", cur);
    CHECK(system(cmd) == 0);
    msmb_test_old_dir(old, note);
    CHECK(msmb_shares(list, MSMB_MAX_SHARES) == 0);
    CHECK(there(old, "shares.json"));

    /* a first start again (no note): a link at the old place is not what a helper wrote, and a link
     * at the key folder's own name is replaced by a real folder (its files must not land elsewhere) */
    unlink(note);
    snprintf(cmd, sizeof cmd, "rm -rf '%s' '%s/shares.json' '%s/shares.key'", cur, old, old);
    CHECK(system(cmd) == 0);
    put_file(away, "elsewhere.json", planted);
    snprintf(cmd, sizeof cmd, "%s/shares.json", old);
    CHECK(symlink("../away/elsewhere.json", cmd) == 0);
    CHECK(symlink("away", cur) == 0);
    msmb_test_old_dir(old, note);
    CHECK(msmb_shares(list, MSMB_MAX_SHARES) == 0);
    CHECK(lstat(cur, &st) == 0 && S_ISDIR(st.st_mode));
    CHECK(there(cur, "shares.key") && !there(away, "shares.key"));
    CHECK(there(old, "shares.json")); /* the link is left where it was */

    snprintf(cmd, sizeof cmd, "rm -rf '%s'", root);
    CHECK(system(cmd) == 0);
    msmb_test_old_dir(NULL, note);
}

static void test_range(void) {
    uint64_t a = 7, b = 7;
    CHECK(msmb_range_parse("bytes=0-99", 1000, &a, &b) == 1 && a == 0 && b == 99);
    CHECK(msmb_range_parse("bytes=900-", 1000, &a, &b) == 1 && a == 900 && b == 999);
    CHECK(msmb_range_parse("bytes=-100", 1000, &a, &b) == 1 && a == 900 && b == 999);
    CHECK(msmb_range_parse("bytes=-2000", 1000, &a, &b) == 1 && a == 0 && b == 999);
    CHECK(msmb_range_parse("bytes=0-5000", 1000, &a, &b) == 1 && a == 0 && b == 999);
    CHECK(msmb_range_parse("Bytes = 10-10", 1000, &a, &b) == 1 && a == 10 && b == 10);
    CHECK(msmb_range_parse("bytes=999-999", 1000, &a, &b) == 1 && a == 999 && b == 999);
    CHECK(msmb_range_parse("bytes=1000-", 1000, &a, &b) == -1);
    CHECK(msmb_range_parse("bytes=1000-2000", 1000, &a, &b) == -1);
    CHECK(msmb_range_parse("bytes=-0", 1000, &a, &b) == -1);
    CHECK(msmb_range_parse("bytes=0-", 0, &a, &b) == -1);
    CHECK(msmb_range_parse("bytes=5-1", 1000, &a, &b) == 0);
    CHECK(msmb_range_parse("bytes=0-1,5-6", 1000, &a, &b) == 0);
    CHECK(msmb_range_parse("items=0-1", 1000, &a, &b) == 0);
    CHECK(msmb_range_parse("bytes=-", 1000, &a, &b) == 0);
    CHECK(msmb_range_parse("bytes=1x-2", 1000, &a, &b) == 0);
    CHECK(msmb_range_parse("bytes=99999999999999999999999-", 1000, &a, &b) == 0);
    CHECK(msmb_range_parse("bytes=0-99999999999999999999999", 1000, &a, &b) == 0);
    CHECK(msmb_range_parse("bytes=4294967296-", 8589934592ull, &a, &b) == 1 && a == 4294967296ull && b == 8589934591ull);
}

static void test_url(void) {
    char url[256];
    uint32_t sid = 0;
    CHECK(msmb_serve_url(0x0012abcdu, "games/My Game (EU).pkg", url, sizeof url) == 0);
    CHECK(!strcmp(url, "http://127.0.0.1:9134/0012abcd/My%20Game%20%28EU%29.pkg"));
    CHECK(msmb_serve_url(0xffffffffu, "x.PKG", url, sizeof url) == 0 && !strcmp(url, "http://127.0.0.1:9134/ffffffff/x.pkg"));
    CHECK(msmb_serve_url(1, "a/b.bin", url, sizeof url) == 0 && !strcmp(url, "http://127.0.0.1:9134/00000001/b.bin.pkg"));
    CHECK(msmb_serve_url(1, "\xc3\xa9.pkg", url, sizeof url) == 0 && !strcmp(url, "http://127.0.0.1:9134/00000001/%C3%A9.pkg"));
    CHECK(msmb_serve_url(1, ".pkg", url, sizeof url) == 0 && !strcmp(url, "http://127.0.0.1:9134/00000001/package.pkg"));
    CHECK(msmb_serve_url(1, "x.pkg", url, 20) == -1);

    CHECK(msmb_target_session("/0012abcd/My%20Game.pkg", &sid) == 0 && sid == 0x0012abcdu);
    CHECK(msmb_target_session("/ffffffff", &sid) == 0 && sid == 0xffffffffu);
    CHECK(msmb_target_session("/0012ABCD/x.pkg", &sid) == -1);
    CHECK(msmb_target_session("/00000000/x.pkg", &sid) == -1);
    CHECK(msmb_target_session("/0012abcdx/x.pkg", &sid) == -1);
    CHECK(msmb_target_session("/0012abc/x.pkg", &sid) == -1);
    CHECK(msmb_target_session("0012abcd/x.pkg", &sid) == -1);
    CHECK(msmb_target_session("/", &sid) == -1);
}

/* An install that is followed keeps its session; one nobody follows goes. */
static void test_sessions(void) {
    const unsigned min = 60u * 1000u;
    msmb_test_session(1, 4 * min);
    msmb_test_session(2, 4 * min);
    CHECK(msmb_test_session_there(1, 0) && msmb_test_session_there(2, 0));
    msmb_serve_keep(1);
    msmb_serve_keep(0);
    msmb_serve_keep(99);
    CHECK(msmb_test_session_there(1, 2 * min) && !msmb_test_session_there(2, 2 * min));
    CHECK(!msmb_test_session_there(1, 6 * min));
}

int main(void) {
    test_split();
    test_rel();
    test_shares();
    test_carry_over();
    test_range();
    test_url();
    test_sessions();
    if (failures) {
        fprintf(stderr, "%d failure(s)\n", failures);
        return 1;
    }
    puts("minion_smb selftest: ok");
    return 0;
}
