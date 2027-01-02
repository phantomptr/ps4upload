/* Host self-test for shell.c: words, paths, patterns, what it refuses, and the commands that change
 * files, in a temporary folder. */
#include "shell.h"

#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

#include "dir_next.h"
#include "path_hold.h"
#include "path_policy.h"

static int failures;
int dir_next_test_after = -1;
#define CHECK(c)                                                         \
    do {                                                                 \
        if (!(c)) {                                                      \
            fprintf(stderr, "FAIL %s:%d: %s\n", __FILE__, __LINE__, #c); \
            failures++;                                                  \
        }                                                                \
    } while (0)

/* ---- what the helper has elsewhere ---- */
static char g_killed[64];
int proc_list_rpc(uint8_t *out, size_t cap, size_t *n) {
    int k = snprintf((char *)out, cap, "{\"ok\":true,\"procs\":[{\"pid\":50,\"ppid\":1,\"name\":\"SceShellUI\"},{\"pid\":80,\"ppid\":1,\"name\":\"ftpsrv.elf\"}]}");
    *n = (size_t)k;
    return 0;
}
int proc_kill_rpc(const char *body, size_t len, uint8_t *out, size_t cap, size_t *n) {
    snprintf(g_killed, sizeof g_killed, "%.*s", (int)len, body);
    *n = (size_t)snprintf((char *)out, cap, "%s", strstr(g_killed, ":80}") ? "{\"ok\":true,\"pid\":80}" : "{\"ok\":false,\"err\":\"protected\"}");
    return 0;
}
int sys_log_klog_rpc(const char *body, size_t len, uint8_t *out, size_t cap, size_t *n) {
    *n = (size_t)snprintf((char *)out, cap, "%.*s", (int)len, body);
    return 0;
}
static char g_said[256];
int notify(const char *msg) {
    snprintf(g_said, sizeof g_said, "%s", msg);
    return 0;
}

static char g_cwd[1024] = "/";
/* Runs a command and says whether it ended with `code` and printed `want` (NULL: anything). */
static int ran(const char *cmd, int code, const char *want) {
    char *text = NULL;
    int rc = shell_run(g_cwd, sizeof g_cwd, cmd, &text);
    int ok = rc == code && text && (!want || strstr(text, want));
    if (!ok) fprintf(stderr, "  \"%s\" ended with %d: %s\n", cmd, rc, text ? text : "(none)");
    free(text);
    return ok;
}
static int there(const char *p) { return access(p, F_OK) == 0; }

/* A half-made copy left in `dir` (below the shell's folder). */
static int there_part(const char *dir) {
    char cmd[128], *text = NULL;
    int yes;
    snprintf(cmd, sizeof cmd, "find %s", dir);
    (void)shell_run(g_cwd, sizeof g_cwd, cmd, &text);
    yes = text && strstr(text, "ps4u-part") != NULL;
    free(text);
    return yes;
}

/* Links at the names a copy takes for its temporary file (.ps4u-part-<n>) in `dir`, each to
 * `target`; and how many of them are still links. */
static void plant_parts(const char *dir, unsigned from, unsigned to, const char *target) {
    char p[1200];
    unsigned n;
    for (n = from; n <= to; n++) {
        snprintf(p, sizeof p, "%s/.ps4u-part-%u", dir, n);
        CHECK(symlink(target, p) == 0);
    }
}
static unsigned planted_left(const char *dir, unsigned from, unsigned to, int remove_them) {
    char p[1200];
    struct stat st;
    unsigned n, links = 0;
    for (n = from; n <= to; n++) {
        snprintf(p, sizeof p, "%s/.ps4u-part-%u", dir, n);
        if (lstat(p, &st) == 0 && S_ISLNK(st.st_mode)) links++;
        if (remove_them) (void)unlink(p);
    }
    return links;
}
static int file_is(const char *path, const char *text) {
    char got[256];
    FILE *f = fopen(path, "rb");
    size_t n;
    if (!f) return 0;
    n = fread(got, 1, sizeof got - 1, f);
    fclose(f);
    got[n] = 0;
    return !strcmp(got, text);
}

/* A copy writes into a temporary file beside its target. A link put at that name must never be
 * written through: it could name any file on the PS4, the helper's list of trusted devices too. */
static void planted_links(const char *real) {
    char victim[1100], p[1200];
    FILE *f;
    int fd;
    snprintf(victim, sizeof victim, "%s-victim", real); /* beside the shell's folder: not its to write */
    f = fopen(victim, "w");
    CHECK(f != NULL);
    if (!f) return;
    fputs("trusted devices", f);
    fclose(f);
    plant_parts(real, 1, 64, victim);
    CHECK(ran("cp 'a/b/one two.txt' planted.txt", 0, "") && ran("cat planted.txt", 0, "second line"));
    CHECK(file_is(victim, "trusted devices"));
    CHECK(planted_left(real, 1, 64, 0) == 64); /* none taken, none removed */
    snprintf(p, sizeof p, "%s/planted.txt", real);
    {
        struct stat st;
        CHECK(lstat(p, &st) == 0 && S_ISREG(st.st_mode)); /* the copy is a file of its own, not a link moved there */
    }
    /* every name it would try is taken: the copy fails and says so; still nothing is written through */
    plant_parts(real, 65, 600, victim);
    CHECK(ran("cp 'a/b/one two.txt' planted2.txt", 1, ".ps4u-part-"));
    CHECK(file_is(victim, "trusted devices"));
    snprintf(p, sizeof p, "%s/planted2.txt", real);
    CHECK(!there(p));
    (void)planted_left(real, 1, 600, 1);
    CHECK(ran("cp 'a/b/one two.txt' planted2.txt", 0, "") && ran("cat planted2.txt", 0, "second line"));
    CHECK(ran("rm planted.txt planted2.txt", 0, "") && !there_part("."));
    CHECK(unlink(victim) == 0);

    /* `cp -r` keeps to the size a single copy keeps to: a file past 256 MiB is left out and named
     * (it has no bytes on the drive: only its length is that big) */
    snprintf(p, sizeof p, "%s/a/big.bin", real);
    fd = open(p, O_WRONLY | O_CREAT, 0644);
    CHECK(fd >= 0 && ftruncate(fd, 256LL * 1024 * 1024 + 1) == 0);
    if (fd >= 0) close(fd);
    CHECK(ran("cp -r a a3", 1, "more than 256 MiB; copy it in Files"));
    CHECK(ran("cat 'a3/b/one two.txt'", 0, "second line") && ran("ls a3", 0, "b"));
    snprintf(p, sizeof p, "%s/a3/big.bin", real);
    CHECK(!there(p));
    CHECK(ran("rm -rf a3 a/big.bin", 0, ""));
}

static void words(void) {
    char a[] = "cat \"/a b/c\" 'it\\s' x\\ y  z", *v[8];
    char b[] = "", c[] = "  one";
    CHECK(shell_split(a, v, 8) == 5);
    CHECK(!strcmp(v[1], "/a b/c") && !strcmp(v[2], "it\\s") && !strcmp(v[3], "x y") && !strcmp(v[4], "z"));
    CHECK(shell_split(b, v, 8) == 0);
    CHECK(shell_split(c, v, 8) == 1 && !strcmp(v[0], "one"));
}

static void paths(void) {
    char p[64];
    CHECK(shell_path("/data", "x/../y/./z//", p, sizeof p) == 0 && !strcmp(p, "/data/y/z"));
    CHECK(shell_path("/data", "../../..", p, sizeof p) == 0 && !strcmp(p, "/"));
    CHECK(shell_path("/", "a", p, sizeof p) == 0 && !strcmp(p, "/a"));
    CHECK(shell_path("/data", "//user//data", p, sizeof p) == 0 && !strcmp(p, "/user/data"));
    CHECK(shell_path("/data", "/0123456789012345678901234567890123456789012345678901234567890123456789", p, sizeof p) != 0);
}

static void patterns(void) {
    char many[200];
    CHECK(shell_glob("*.pkg", "game.pkg") && !shell_glob("*.pkg", "game.pkgs"));
    CHECK(shell_glob("CUSA?????", "CUSA12345") && !shell_glob("CUSA?????", "CUSA123"));
    CHECK(shell_glob("[a-c]x[!0-9]", "bxq") && !shell_glob("[a-c]x[!0-9]", "bx1"));
    CHECK(shell_glob("a*b*c", "aXXbYYbZc") && !shell_glob("a*b*c", "aXXbYY"));
    CHECK(shell_glob("\\*", "*") && !shell_glob("\\*", "x") && shell_glob("", "") && !shell_glob("", "x"));

    CHECK(shell_regex("b+c", "abbbc", 0) == 1 && shell_regex("b+c", "ac", 0) == 0);
    CHECK(shell_regex("^ab?c$", "ac", 0) == 1 && shell_regex("^ab?c$", "xac", 0) == 0 && shell_regex("^ab?c$", "acx", 0) == 0);
    CHECK(shell_regex("(cat|dog|bird)s?$", "two birds", 0) == 1 && shell_regex("(cat|dog|bird)s?$", "birdsong", 0) == 0);
    CHECK(shell_regex("[A-F0-9]{2}", "x", 0) == 0);
    CHECK(shell_regex("[^0-9]$", "12a", 0) == 1 && shell_regex("[^0-9]$", "123", 0) == 0);
    CHECK(shell_regex("hello", "HeLLo", 1) == 1 && shell_regex("hello", "HeLLo", 0) == 0);
    CHECK(shell_regex("[a-c]x", "Bx", 1) == 1 && shell_regex("[[:digit:]]+\\.", "v12.3", 0) == 1);
    CHECK(shell_regex("(a+)+b", "aab", 0) == 1 && shell_regex("x*", "", 0) == 1 && shell_regex("(a|b)*c", "ababc", 0) == 1);
    CHECK(shell_regex("(a", "a", 0) == -1 && shell_regex("a)", "a", 0) == -1 && shell_regex("*a", "a", 0) == -1 && shell_regex("[a", "a", 0) == -1);
    /* A pattern that would take other engines until the sun goes out. */
    memset(many, 'a', sizeof many - 1);
    many[sizeof many - 1] = 0;
    CHECK(shell_regex("(a*)*b", many, 0) == 0);
}

static void refusals(void) {
    CHECK(ran("cat /data/ps4upload/ava/identity", 1, "refused"));
    CHECK(ran("xxd /user/data/ps4upload/ava/identity", 1, "refused"));
    CHECK(ran("ls /data/ps4upload/np-backup", 1, "refused"));
    CHECK(ran("cp /data/ps4upload/ava/identity /data/x", 1, "refused"));
    CHECK(ran("cat /data/../data/ps4upload/./ava/identity", 1, "refused"));
    CHECK(ran("rm -rf /data/ps4upload", 1, "refused"));
    CHECK(ran("rm -rf /", 1, "refused"));
    CHECK(ran("rm -rf /system", 1, "refused"));
    CHECK(ran("mv /system/vsh /data/x", 1, "refused"));
    CHECK(ran("touch /preinst/x", 1, "refused"));
    CHECK(ran("mkdir -p /user/app/CUSA00001", 1, "refused"));
    CHECK(ran("chmod -R 777 /data", 1, "refused"));
    CHECK(ran("rm /user/home/10000000/savedata/CUSA00001/save", 1, "refused"));
    CHECK(ran("kill 50", 1, "refused") && ran("kill -9 80", 0, "") && !strcmp(g_killed, "{\"pid\":80}"));
    CHECK(ran("kill 1", 1, "not a pid"));
    CHECK(ran("nosuch -x", 127, "command not found"));
    CHECK(ran("cat /dev/zero", 1, "not a regular file"));
}

static void files(const char *root) {
    char cmd[4096], p[2048], q[2048], real[1024];
    FILE *f;
    CHECK(realpath(root, real) != NULL);
    path_policy_test_root(real);
    snprintf(cmd, sizeof cmd, "cd %s", real);
    CHECK(ran(cmd, 0, "") && !strcmp(g_cwd, real));
    CHECK(ran("pwd", 0, real));
    CHECK(ran("mkdir -p a/b/c", 0, "") && ran("mkdir -p a/b/c", 0, "") && ran("mkdir a", 1, "mkdir"));
    CHECK(ran("touch \"a/b/one two.txt\" a/b/c/deep.bin", 0, ""));
    snprintf(p, sizeof p, "%s/a/b/one two.txt", real);
    CHECK(there(p));
    f = fopen(p, "w");
    CHECK(f != NULL);
    if (f) {
        fputs("first line\nsecond line\nlast", f);
        fclose(f);
    }
    CHECK(ran("cat 'a/b/one two.txt'", 0, "second line\nlast"));
    CHECK(ran("head -n 1 'a/b/one two.txt'", 0, "first line\n"));
    CHECK(ran("tail -n 2 'a/b/one two.txt'", 0, "second line\nlast\n"));
    CHECK(ran("wc -l 'a/b/one two.txt'", 0, "       2 a/b"));
    CHECK(ran("grep -r 'sec.nd' a", 0, "one two.txt:second line"));
    CHECK(ran("grep -c line 'a/b/one two.txt'", 0, "2\n"));
    CHECK(ran("grep nothing 'a/b/one two.txt'", 1, ""));
    CHECK(ran("find a -type f -name '*.bin'", 0, "/a/b/c/deep.bin"));
    CHECK(ran("file a 'a/b/one two.txt'", 0, "a: directory\na/b/one two.txt: ASCII text"));
    CHECK(ran("ls a/b", 0, "one two.txt"));
    CHECK(ran("du a", 0, "\ta"));
    /* A copy: never of a file onto itself, nor of a folder into itself. */
    CHECK(ran("cp 'a/b/one two.txt' copy.txt", 0, "") && ran("cat copy.txt", 0, "second line"));
    CHECK(ran("cp copy.txt copy.txt", 1, "same file") && ran("cat copy.txt", 0, "second line"));
    CHECK(ran("cp a x", 1, "is a directory"));
    CHECK(ran("cp -r a a/b/copy", 1, "inside source"));
    CHECK(ran("cp -r a a2", 0, "") && ran("cat 'a2/b/one two.txt'", 0, "second line") && ran("ls a2/b/c", 0, "deep.bin"));
    CHECK(ran("mv copy.txt a2", 0, "") && ran("cat a2/copy.txt", 0, "last"));
    CHECK(ran("mv a2/copy.txt missing/x", 1, ""));
    /* over a file that is there: replaced whole, and nothing is left beside it */
    CHECK(ran("cp 'a/b/one two.txt' a2/copy.txt", 0, "") && ran("cat a2/copy.txt", 0, "second line"));
    CHECK(ran("ls -a a2", 0, "copy.txt"));
    CHECK(ran("find a2", 0, "copy.txt") && !there_part("a2"));
    CHECK(ran("cp a2/copy.txt missing a2/b", 1, "missing") && ran("cat a2/b/copy.txt", 0, "last"));
    planted_links(real);
    /* A link is removed, not followed; chmod -R leaves what it points at alone. */
    CHECK(ran("ln -s ../a a2/link", 0, ""));
    CHECK(ran("chmod -R 700 a2", 0, "") && ran("chmod 9z a2", 1, "invalid"));
    CHECK(ran("rm a2", 1, "is a directory") && ran("rm -rf a2 not-there", 0, ""));
    snprintf(q, sizeof q, "%s/a2", real);
    CHECK(!there(q) && there(p));
    CHECK(ran("rm not-there", 1, "rm: not-there"));
    /* A way out of the writable folders through a link. */
    CHECK(ran("ln -s /usr out", 0, ""));
    CHECK(ran("touch out/x", 1, "refused") && ran("rm -rf out/lib", 1, "refused"));
    CHECK(ran("cd nowhere", 1, "cd: nowhere") && !strcmp(g_cwd, real));
    CHECK(ran("cd a/b/..", 0, "") && ran("pwd", 0, "/a\n"));
    CHECK(ran("cd", 0, "") && !strcmp(g_cwd, "/"));
}

/* A folder that can't be read to its end: `cp -r` says so, whatever it copied, and `rm -r` too. */
static void torn(const char *root) {
    char cmd[2048];
    int i, whole = 0;
    snprintf(cmd, sizeof cmd, "cd %s", root);
    CHECK(ran(cmd, 0, "") && ran("mkdir -p t/in", 0, "") && ran("touch t/a t/in/b", 0, ""));
    for (i = 0; i < 20; i++) {
        char *text = NULL;
        int rc;
        dir_next_test_after = i;
        rc = shell_run(g_cwd, sizeof g_cwd, "cp -r t t2", &text);
        dir_next_test_after = -1;
        if (rc == 0) whole++;
        else CHECK(text && strstr(text, "cp: ") && strstr(text, strerror(EIO)));
        free(text);
        CHECK(rc != 0 || (ran("ls t2", 0, "a\n") && ran("ls t2/in", 0, "b\n")));
        CHECK(ran("rm -rf t2", 0, ""));
    }
    CHECK(whole > 0 && whole < 20);
    /* what a job here uses is not removed or moved under it */
    snprintf(cmd, sizeof cmd, "%s/t/in", root);
    i = path_hold(cmd, HOLD_USE);
    CHECK(ran("rm -rf t", 1, strerror(EBUSY)) && ran("mv t t3", 1, strerror(EBUSY)) && ran("ls t/in", 0, "b\n"));
    path_let_go(i);
    /* a link is not copied: said, not left out without a word */
    CHECK(ran("ln -s a t/link", 0, "") && ran("cp -r t t2", 1, "t/link: not a file or folder"));
    dir_next_test_after = 0;
    CHECK(ran("rm -rf t", 1, strerror(EIO)));
    dir_next_test_after = -1;
    CHECK(ran("rm -rf t t2", 0, ""));
    /* deeper than a copy goes */
    {
        char deep[1000] = "mkdir -p deep";
        for (i = 0; i < 70; i++) strcat(deep, "/d");
        CHECK(ran(deep, 0, "") && ran("cp -r deep deep2", 1, "too many folders"));
        CHECK(ran("rm -rf deep2/d/d/d/d/d/d/d/d/d/d deep/d/d/d/d/d/d/d/d/d/d", 0, "") && ran("rm -rf deep deep2", 0, ""));
    }
    CHECK(ran("cd", 0, ""));
}

static void rest(void) {
    uint8_t out[40000];
    size_t n = 0;
    const char *body;
    char many[300] = "echo";
    int i;
    CHECK(ran("help", 0, "sfoinfo") && ran("", 0, "") && ran("echo a  'b  c'", 0, "a b  c\n"));
    CHECK(ran("ps", 0, "    80  ftpsrv.elf") && ran("pid ftp", 0, "80 ftpsrv.elf") && ran("pid none", 1, ""));
    CHECK(ran("notify all done", 0, "notified") && !strcmp(g_said, "all done"));
    CHECK(ran("klog -n 10", 0, "{\"max_bytes\":10}"));
    CHECK(ran("basename /a/b", 0, "b\n") && ran("dirname /a/b", 0, "/a\n") && ran("dirname /a", 0, "/\n") && ran("dirname a", 0, ".\n"));
    CHECK(ran("date +%Y", 0, "20") && ran("true", 0, "") && ran("false", 1, "") && ran("uname -a", 0, "kern.ostype kern.hostname"));
    for (i = 0; i < 40; i++) strcat(many, " x");
    CHECK(ran(many, 1, "too many"));

    /* The reply: JSON whatever the output, the session's folder kept. */
    body = "{\"cmd\":\"cd /usr\",\"cwd\":\"/\",\"session_id\":\"one\"}";
    CHECK(shell_rpc(body, strlen(body), out, sizeof out, &n) == 0 && strstr((char *)out, "\"cwd\":\"/usr\""));
    body = "{\"cmd\":\"pwd\",\"cwd\":\"/\",\"session_id\":\"one\"}";
    CHECK(shell_rpc(body, strlen(body), out, sizeof out, &n) == 0 && strstr((char *)out, "\"stdout\":\"/usr\\n\""));
    body = "{\"cmd\":\"pwd\",\"cwd\":\"/\",\"session_id\":\"two\"}";
    CHECK(shell_rpc(body, strlen(body), out, sizeof out, &n) == 0 && strstr((char *)out, "\"stdout\":\"/\\n\""));
    body = "{\"cmd\":\"echo \\\"\\\\u00e9\\\" a\\\\\\\\b\"}";
    CHECK(shell_rpc(body, strlen(body), out, sizeof out, &n) == 0 && out[n - 1] == '}');
    body = "{\"cmd\":\"help\"}";
    CHECK(shell_rpc(body, strlen(body), out, 1200, &n) == 0 && n < 1200);
    out[n] = 0;
    CHECK(strstr((char *)out, "\"truncated\":true}") != NULL);
    body = "{\"nothing\":1}";
    CHECK(shell_rpc(body, strlen(body), out, sizeof out, &n) == 0 && strstr((char *)out, "bad_request"));
}

int main(void) {
    char at[1024], real[1024], link[1100], *dir;
    const char *tmp = getenv("TMPDIR");
    snprintf(at, sizeof at, "%s/ps4u-shell-XXXXXX", tmp && tmp[0] ? tmp : "/tmp");
    dir = mkdtemp(at);
    words();
    paths();
    patterns();
    refusals();
    rest();
    CHECK(dir && realpath(dir, real));
    if (dir) {
        files(dir);
        torn(real);
        snprintf(g_cwd, sizeof g_cwd, "%s", real);
        CHECK(ran("rm -rf a", 0, ""));
        snprintf(link, sizeof link, "%s/out", dir); /* it leads out: not the shell's to remove */
        CHECK(unlink(link) == 0 && rmdir(dir) == 0);
    }
    if (failures) {
        fprintf(stderr, "%d failure(s)\n", failures);
        return 1;
    }
    puts("shell selftest: ok");
    return 0;
}
