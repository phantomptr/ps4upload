/* Host tests for a package in parts read as one file (src/pkg_parts.c) and served as one to the
 * PS4's installer (src/pkg_serve.c): which files belong together, a set that is not whole is refused
 * with the part's name, reads cross the seams, a part that changes ends the session, the server is
 * gone with its last session whatever way that ended, and nothing is ever written. The sets are
 * ../tests/pkg-parts-cases.txt, which the engine's test reads too. */
#include <arpa/inet.h>
#include <dirent.h>
#include <fcntl.h>
#include <netinet/in.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/time.h>
#include <unistd.h>
#include <utime.h>

#include "pkg_parts.h"
#include "pkg_serve.h"

static int g_fail;
#define CHECK(c)                                                 \
    do {                                                         \
        if (!(c)) {                                              \
            fprintf(stderr, "FAIL line %d: %s\n", __LINE__, #c); \
            g_fail++;                                            \
        }                                                        \
    } while (0)

static char g_dir[256];

static void clean(void) {
    DIR *d = opendir(g_dir);
    struct dirent *e;
    char p[600];
    while (d && (e = readdir(d)) != NULL) {
        if (!strcmp(e->d_name, ".") || !strcmp(e->d_name, "..")) continue;
        snprintf(p, sizeof p, "%s/%s", g_dir, e->d_name);
        unlink(p);
    }
    if (d) closedir(d);
}

static void put(const char *name, const uint8_t *b, size_t n) {
    char p[600];
    FILE *f;
    snprintf(p, sizeof p, "%s/%s", g_dir, name);
    f = fopen(p, "wb");
    if (n) fwrite(b, 1, n, f);
    fclose(f);
}

static pkg_parts_t *find(const char *name) {
    char p[600];
    const char *cause = NULL;
    snprintf(p, sizeof p, "%s/%s", g_dir, name);
    return pkg_parts_find(p, &cause);
}

/* What pkg_parts_check says of the set at `name` ("ok" = whole), and how many parts it has. */
static const char *verdict(const char *name, unsigned *n) {
    static char out[300];
    char part[PKG_PARTS_NAME_MAX];
    const char *why;
    pkg_parts_t *s = find(name);
    if (n) *n = 0;
    if (!s) return "not found";
    if (n) *n = pkg_parts_count(s);
    why = pkg_parts_check(s, part, sizeof part);
    snprintf(out, sizeof out, "%s%s%s", why ? why : "ok", why ? ": " : "", why ? part : "");
    pkg_parts_free(s);
    return out;
}

#define SIZE 100000u
#define PART 30000u /* 30000 + 30000 + 30000 + 10000 */
static uint8_t g_pkg[SIZE];

/* A PS4 package that says it is SIZE long. */
static void make_pkg(void) {
    uint32_t i, x = 7;
    for (i = 0; i < SIZE; i++) {
        x = x * 1103515245u + 12345u;
        g_pkg[i] = (uint8_t)(x >> 16);
    }
    memset(g_pkg, 0, 0x500);
    memcpy(g_pkg, "\x7f" "CNT", 4);
    memcpy(g_pkg + 0x40, "UP9000-CUSA12345_00-ABCDEFGHIJ012345", 36);
    g_pkg[0x77] = 0x1A;
    for (i = 0; i < 8; i++) g_pkg[0x430 + i] = (uint8_t)((uint64_t)SIZE >> (56 - 8 * i));
}

static void split(const char *const *names, unsigned n) {
    unsigned i;
    for (i = 0; i < n; i++) {
        size_t at = i * (size_t)PART, len = SIZE - at < PART ? SIZE - at : PART;
        put(names[i], g_pkg + at, len);
    }
}

static int dial(int port) {
    struct sockaddr_in a;
    struct timeval tv = { 10, 0 };
    int s = socket(AF_INET, SOCK_STREAM, 0);
    memset(&a, 0, sizeof a);
    a.sin_family = AF_INET;
    a.sin_port = htons((uint16_t)port);
    a.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    setsockopt(s, SOL_SOCKET, SO_RCVTIMEO, &tv, sizeof tv);
    if (connect(s, (struct sockaddr *)&a, sizeof a) == 0) return s;
    close(s);
    return -1;
}

/* One request on `s`: the status, and the body (at most *len) with its length. */
static int ask(int s, const char *method, const char *target, const char *range, uint8_t *body, size_t *len) {
    char req[500], head[1024] = "", *cl;
    size_t h = 0, cap = *len, want;
    int status = 0;
    *len = 0;
    snprintf(req, sizeof req, "%s %s HTTP/1.1\r\nHost: x\r\n%s%s%s\r\n", method, target, range ? "Range: " : "",
             range ? range : "", range ? "\r\n" : "");
    if (send(s, req, strlen(req), MSG_NOSIGNAL) != (ssize_t)strlen(req)) return 0;
    while (h < sizeof head - 1 && recv(s, head + h, 1, 0) == 1) {
        head[++h] = '\0';
        if (h >= 4 && !memcmp(head + h - 4, "\r\n\r\n", 4)) break;
    }
    sscanf(head, "HTTP/1.1 %d", &status);
    cl = strstr(head, "Content-Length: ");
    want = cl && strcmp(method, "HEAD") ? strtoul(cl + 16, NULL, 10) : 0;
    if (want > cap) want = cap;
    while (*len < want) {
        ssize_t k = recv(s, body + *len, want - *len, 0);
        if (k <= 0) break;
        *len += (size_t)k;
    }
    return status;
}

/* "http://127.0.0.1:<port>/<session>/<name>.pkg": its port, and the target. */
static int port_of(const char *url, char *target, size_t cap) {
    int port = 0;
    CHECK(sscanf(url, "http://127.0.0.1:%d", &port) == 1 && port > 0);
    snprintf(target, cap, "%s", strchr(url + 7, '/'));
    return port;
}

static int gone_within(int ms) {
    for (; ms > 0 && pkg_serve_test_running(); ms -= 20) usleep(20 * 1000);
    return !pkg_serve_test_running();
}

static int open_files(void) {
    int i, n = 0;
    for (i = 0; i < 256; i++) n += fcntl(i, F_GETFD) != -1;
    return n;
}

static const char *const NAMED[] = { "Game_0.pkg", "Game_1.pkg", "Game_2.pkg", "Game_3.pkg" };

static void test_served(void) {
    uint8_t *got = malloc(SIZE + 1);
    char url[128], url2[128], target[128];
    const char *err;
    uint32_t id, id2;
    size_t len;
    int s, port, files = open_files();
    clean();
    split(NAMED, 4);
    id = pkg_serve_start(find("Game_0.pkg"), "UP9000-CUSA12345_00-ABCDEFGHIJ012345", url, sizeof url, &err);
    CHECK(id && pkg_serve_open() == 1);
    port = port_of(url, target, sizeof target);
    s = dial(port);
    len = 20000;
    CHECK(ask(s, "GET", target, "bytes=-20000", got, &len) == 206 && len == 20000 && !memcmp(got, g_pkg + SIZE - 20000, len));
    len = 2; /* across a seam, on the same connection */
    CHECK(ask(s, "GET", target, "bytes=29999-30000", got, &len) == 206 && len == 2 && !memcmp(got, g_pkg + 29999, 2));
    len = SIZE + 1;
    CHECK(ask(s, "GET", target, "bytes=0-999999", got, &len) == 206 && len == SIZE && !memcmp(got, g_pkg, SIZE));
    len = 10;
    CHECK(ask(s, "HEAD", target, NULL, got, &len) == 200 && len == 0);
    len = SIZE + 1;
    CHECK(ask(s, "GET", target, NULL, got, &len) == 200 && len == SIZE && !memcmp(got, g_pkg, SIZE));
    CHECK(ask(s, "GET", target, "bytes=100000-", got, &len) == 416);
    /* Only this package, and nothing by another name or number. */
    CHECK(ask(s, "GET", "/etc/passwd", NULL, got, &len) == 404);
    CHECK(ask(s, "GET", "/00000000/x.pkg", NULL, got, &len) == 404);
    CHECK(ask(s, "GET", "/../../etc/passwd", NULL, got, &len) == 404);
    CHECK(ask(s, "POST", target, NULL, got, &len) == 405);
    close(s);
    /* A second one beside it: the server stays until both are over. */
    id2 = pkg_serve_start(find("Game_0.pkg"), "B", url2, sizeof url2, &err);
    CHECK(id2 && id2 != id);
    pkg_serve_task(id, 7);
    pkg_serve_task(id2, 8);
    pkg_serve_task_over(7);
    CHECK(pkg_serve_open() == 1);
    s = dial(port);
    len = 10;
    CHECK(ask(s, "GET", target, NULL, got, &len) == 404);
    CHECK(pkg_serve_test_running());
    pkg_serve_task_over(8);
    /* (With a connection still open: it is ended.) */
    CHECK(gone_within(5000) && recv(s, got, 1, 0) <= 0);
    close(s);
    CHECK(dial(port) == -1 && open_files() == files);
    free(got);
}

static int g_state = 1, g_asked;
static int state(int task) {
    CHECK(task == 5);
    __atomic_add_fetch(&g_asked, 1, __ATOMIC_ACQ_REL);
    return __atomic_load_n(&g_state, __ATOMIC_ACQUIRE);
}

/* Every way an install ends, with nobody following it. */
static int whole_state(int task) {
    (void)task;
    return __atomic_load_n(&g_state, __ATOMIC_ACQUIRE);
}

static int g_said;
static void said(void *ctx, const char *path, int mode) { g_said += mode == HOLD_USE && !strcmp(path, ctx); }

/* Which files an install may still read: Clean Up leaves them alone. */
static void test_reads(void) {
    char url[128], p[600], name[64];
    const char *err;
    uint32_t id;
    int i;
    clean();
    split(NAMED, 4);
    pkg_serve_set_state(whole_state);
    snprintf(p, sizeof p, "%s/Game_2.pkg", g_dir);
    CHECK(!pkg_serve_reads(p));
    id = pkg_serve_start(find("Game_0.pkg"), "A", url, sizeof url, &err);
    CHECK(id && pkg_serve_reads(p)); /* a later part too */
    g_said = 0;
    pkg_serve_each(said, p);
    CHECK(g_said == 1);
    snprintf(p, sizeof p, "%s/Other.pkg", g_dir);
    CHECK(!pkg_serve_reads(p));
    pkg_serve_stop(id);
    snprintf(p, sizeof p, "%s/Game_2.pkg", g_dir);
    CHECK(!pkg_serve_reads(p));

    /* A whole one: while its task goes on, or the PS4 cannot say; not once it is over. */
    pkg_serve_whole("/data/pkg/a.pkg", 21);
    __atomic_store_n(&g_state, 1, __ATOMIC_RELEASE);
    CHECK(pkg_serve_reads("/data/pkg/a.pkg") && pkg_serve_reads("/user/data/pkg/a.pkg") && !pkg_serve_reads("/data/pkg/b.pkg"));
    g_said = 0;
    pkg_serve_each(said, "/data/pkg/a.pkg");
    CHECK(g_said == 1);
    __atomic_store_n(&g_state, -1, __ATOMIC_RELEASE);
    CHECK(pkg_serve_reads("/data/pkg/a.pkg"));
    g_said = 0;
    pkg_serve_each(said, "/data/pkg/a.pkg");
    CHECK(g_said == 0);
    __atomic_store_n(&g_state, 0, __ATOMIC_RELEASE);
    CHECK(!pkg_serve_reads("/data/pkg/a.pkg"));
    __atomic_store_n(&g_state, 1, __ATOMIC_RELEASE);
    CHECK(!pkg_serve_reads("/data/pkg/a.pkg")); /* and it stays over */
    pkg_serve_whole("/data/pkg/a.pkg", 22);
    pkg_serve_whole("/data/pkg/c.pkg", 22); /* the number was handed out again */
    CHECK(!pkg_serve_reads("/data/pkg/a.pkg") && pkg_serve_reads("/data/pkg/c.pkg"));
    pkg_serve_task_over(22);
    CHECK(!pkg_serve_reads("/data/pkg/c.pkg"));
    for (i = 0; i < 40; i++) { /* more than are kept: the newest are */
        snprintf(name, sizeof name, "/data/pkg/%d.pkg", i);
        pkg_serve_whole(name, 100 + i);
    }
    CHECK(pkg_serve_reads("/data/pkg/39.pkg") && !pkg_serve_reads("/data/pkg/0.pkg"));
    for (i = 0; i < 40; i++) pkg_serve_task_over(100 + i);
    CHECK(!pkg_serve_reads("/data/pkg/39.pkg"));
    __atomic_store_n(&g_state, 1, __ATOMIC_RELEASE);
    CHECK(gone_within(5000));
}

static void test_ends(void) {
    uint8_t *got = malloc(SIZE + 1);
    char url[128], target[128], p[600];
    const char *err;
    uint32_t id, ids[PKG_SERVE_MAX];
    size_t len;
    int s, i, files = open_files();
    clean();
    split(NAMED, 4);
    pkg_serve_test_ask_ms = 50;
    pkg_serve_test_idle_ms = 600;
    pkg_serve_set_state(state);

    /* Paused on the PS4 for longer than an unread one is kept: still served. Then it is done. */
    id = pkg_serve_start(find("Game_0.pkg"), "A", url, sizeof url, &err);
    pkg_serve_task(id, 5);
    usleep(1500 * 1000);
    CHECK(pkg_serve_open() == 1 && __atomic_load_n(&g_asked, __ATOMIC_ACQUIRE) > 1);
    __atomic_store_n(&g_state, 0, __ATOMIC_RELEASE);
    CHECK(gone_within(5000) && pkg_serve_open() == 0);

    /* The PS4 does not know the task, and nobody reads it. */
    __atomic_store_n(&g_state, -1, __ATOMIC_RELEASE);
    id = pkg_serve_start(find("Game_0.pkg"), "A", url, sizeof url, &err);
    pkg_serve_task(id, 5);
    CHECK(id && gone_within(5000));

    /* The installer refused it. */
    id = pkg_serve_start(find("Game_0.pkg"), "A", url, sizeof url, &err);
    pkg_serve_stop(id);
    /* Asked for again while the last server is ending. */
    id = pkg_serve_start(find("Game_0.pkg"), "A", url, sizeof url, &err);
    CHECK(id != 0);

    /* A part that goes away while it is read: an end, never other bytes. */
    snprintf(p, sizeof p, "%s/Game_1.pkg", g_dir);
    unlink(p);
    s = dial(port_of(url, target, sizeof target));
    len = SIZE + 1;
    CHECK(ask(s, "GET", target, NULL, got, &len) == 200 && len == PART && !memcmp(got, g_pkg, len));
    close(s);
    s = dial(port_of(url, target, sizeof target));
    len = 10;
    CHECK(ask(s, "GET", target, NULL, got, &len) == 404);
    close(s);
    CHECK(gone_within(5000));

    /* Too many at once, a name that is no name, an empty set: refused, nothing kept. */
    split(NAMED, 4);
    pkg_serve_test_idle_ms = 60000;
    for (i = 0; i < PKG_SERVE_MAX; i++) CHECK((ids[i] = pkg_serve_start(find("Game_0.pkg"), "A", url, sizeof url, &err)) != 0);
    CHECK(pkg_serve_start(find("Game_0.pkg"), "A", url, sizeof url, &err) == 0 && !strcmp(err, "busy"));
    pkg_serve_stop(ids[0]);
    CHECK(pkg_serve_start(find("Game_0.pkg"), "a b", url, sizeof url, &err) == 0);
    CHECK(pkg_serve_start(find("Game_0.pkg"), "a", target, 10, &err) == 0);
    CHECK(pkg_serve_start(NULL, "a", url, sizeof url, &err) == 0);

    /* The helper stops, with a connection that reads nothing. */
    s = dial(port_of(url, target, sizeof target));
    CHECK(pkg_serve_shutdown(5000) && pkg_serve_open() == 0 && !pkg_serve_test_running());
    close(s);
    CHECK(open_files() == files);
    pkg_serve_set_state(NULL);
    free(got);
}

static void test_changed(void) {
    static const char *const names[] = { "Game.pkg", "Game.pkg.0", "Game.pkg.1", "Game.pkg.2" };
    struct utimbuf old = { 1000000000, 1000000000 };
    pkg_parts_t *s, *d;
    char p[600];
    uint8_t b[64];
    clean();
    split(names, 4);
    s = find("Game.pkg");
    CHECK(s && pkg_parts_total(s) == SIZE);
    CHECK(pkg_parts_read(s, PART - 10, b, 20) == 0 && !memcmp(b, g_pkg + PART - 10, 20));
    CHECK(pkg_parts_read(s, SIZE - 5, b, 6) == -1); /* past the end */
    /* the same size, other content written since: also for a copy of the set made before */
    d = pkg_parts_dup(s);
    snprintf(p, sizeof p, "%s/Game.pkg.1", g_dir);
    CHECK(utime(p, &old) == 0);
    CHECK(pkg_parts_pread(s, b, 8, 2 * PART) == PKG_PARTS_CHANGED);
    CHECK(pkg_parts_pread(d, b, 8, 2 * PART) == PKG_PARTS_CHANGED);
    pkg_parts_free(d);
    CHECK(pkg_parts_pread(s, b, 8, 0) == 8);
    /* a link in place of a part is never followed */
    unlink(p);
    CHECK(symlink("/etc/passwd", p) == 0);
    CHECK(pkg_parts_pread(s, b, 8, 2 * PART) == PKG_PARTS_CHANGED);
    pkg_parts_free(s);
    CHECK(!strcmp(verdict("Game.pkg", NULL), "part_missing: Game.pkg.1"));
    /* nor is a folder or a pipe one */
    unlink(p);
    CHECK(mkfifo(p, 0600) == 0);
    CHECK(!strcmp(verdict("Game.pkg", NULL), "part_missing: Game.pkg.1"));
}

/* Names no one should have given a file: shown safely, and never more than their file. */
static void test_names(void) {
    char first[200], out[PKG_PARTS_NAME_MAX], small[44];
    int i;
    clean();
    put("a\"b\\c\n%s%n_0.pkg", g_pkg, PART);
    CHECK(!strcmp(verdict("a\"b\\c\n%s%n_0.pkg", NULL), "part_missing: a?b?c?%s%n_1.pkg"));
    put("\xff\xc3(_0.pkg", g_pkg, PART);
    CHECK(!strcmp(verdict("\xff\xc3(_0.pkg", NULL), "part_missing: ?" "?(_1.pkg"));
    /* a long one keeps its end, and whole characters */
    first[0] = '\0';
    for (i = 0; i < 30; i++) strcat(first, "\xE6\xB8\xB8");
    strcat(first, "_1.pkg");
    pkg_parts_safe_name(first, out, sizeof out);
    CHECK(!strcmp(out, first));
    pkg_parts_safe_name(first, small, sizeof small);
    CHECK(strlen(small) < sizeof small && !strncmp(small, "...\xE6", 4) && !strcmp(small + strlen(small) - 6, "_1.pkg"));
    /* a name as long as a name can be: its later parts do not fit, and that is all */
    memset(first, 'x', sizeof first);
    CHECK(!pkg_parts_find("", &(const char *){ NULL }));
    CHECK(!pkg_parts_find("/", &(const char *){ NULL }));
}

static void test_later(void) {
    char p[600];
    clean();
    split(NAMED, 4);
#define LATER(n) (snprintf(p, sizeof p, "%s/%s", g_dir, n), pkg_parts_is_later(p))
    CHECK(LATER("Game_1.pkg") && LATER("Game_3.pkg"));
    CHECK(!LATER("Game_0.pkg") && !LATER("Other_1.pkg") && !LATER("Game.pkg") && !LATER("_.pkg") && !LATER("1.pkg"));
    put("Game_4.pkg", g_pkg, PART); /* a package of its own */
    CHECK(!LATER("Game_4.pkg"));
    put("Set_00.pkg", g_pkg, PART);
    put("Set_01.pkg", g_pkg + PART, PART);
    CHECK(LATER("Set_01.pkg"));
    put("Set.pkg.001", g_pkg + PART, PART);
    CHECK(!LATER("Set.pkg.001"));
    put("Set.pkg.000", g_pkg, PART);
    CHECK(LATER("Set.pkg.001") && !LATER("Set.pkg.000"));
#undef LATER
    /* Sent alone: by its name and its first bytes, whatever lies beside it. */
#define ALONE(n) (snprintf(p, sizeof p, "%s/%s", g_dir, n), pkg_parts_bare_later(p))
    {
        static const char *const later[] = { "G_1.pkg", "G_02.PKG", "G.pkg.0", "G.pkg.7", "G.pkg.10", "G.PKG.002" };
        static const char *const not[] = { "G.pkg", "G_0.pkg", "G_00.pkg", "G.pkg.001", "G.pkg.000", "G.zip.002", "_.pkg",
                                           ".pkg.2", "G_1234567890.pkg" };
        unsigned i;
        clean();
        for (i = 0; i < sizeof later / sizeof later[0]; i++) {
            CHECK(!ALONE(later[i])); /* not there */
            put(later[i], g_pkg + PART, PART);
            if (!ALONE(later[i])) fprintf(stderr, "%s is a later part\n", later[i]), g_fail++;
            put(later[i], g_pkg, PART); /* a package that only has such a name */
            CHECK(!ALONE(later[i]));
        }
        for (i = 0; i < sizeof not / sizeof not[0]; i++) {
            put(not[i], g_pkg + PART, PART);
            if (ALONE(not[i])) fprintf(stderr, "%s is no later part\n", not[i]), g_fail++;
        }
        CHECK(pkg_parts_counted_first("/x/G.pkg.001") && pkg_parts_counted_first("G.PKG.00") &&
              !pkg_parts_counted_first("G.pkg.0") && !pkg_parts_counted_first("G.pkg.010") &&
              !pkg_parts_counted_first("G.rar.001") && !pkg_parts_counted_first(".pkg.001") &&
              !pkg_parts_counted_first("G.pkg.0000000001"));
    }
#undef ALONE
}

/* One line of the shared cases: "<first>|<expected>|<n>|<file>=<from>+<len>[!] ...", see the file. */
static void test_case(char *line) {
    char *first = strtok(line, "|"), *want = strtok(NULL, "|"), *count = strtok(NULL, "|"), *files = strtok(NULL, "|");
    char *f, *save = NULL;
    unsigned n = 0;
    const char *got;
    clean();
    for (f = strtok_r(files, " \n", &save); f; f = strtok_r(NULL, " \n", &save)) {
        char name[128];
        unsigned from, len;
        CHECK(sscanf(f, "%127[^=]=%u+%u", name, &from, &len) == 3);
        if (f[strlen(f) - 1] == '!') { /* starts with a package header of its own */
            uint8_t *own = malloc(len);
            memcpy(own, g_pkg + from, len);
            memcpy(own, "\x7f" "CNT", 4);
            put(name, own, len);
            free(own);
        } else {
            put(name, g_pkg + from, len);
        }
    }
    got = verdict(first, &n);
    if (strcmp(got, want) != 0 || n != (unsigned)atoi(count)) {
        fprintf(stderr, "FAIL case %s: wanted \"%s\" with %s part(s), got \"%s\" with %u\n", first, want, count, got, n);
        g_fail++;
    }
}

int main(int argc, char **argv) {
    const char *tmp = getenv("TMPDIR");
    char line[1024];
    int cases = 0;
    FILE *f = argc > 1 ? fopen(argv[1], "r") : NULL;
    snprintf(g_dir, sizeof g_dir, "%s/ps4u-pkg-parts-%d", tmp && tmp[0] ? tmp : "/tmp", (int)getpid());
    if (!f || mkdir(g_dir, 0700) != 0) {
        fprintf(stderr, "usage: %s ../tests/pkg-parts-cases.txt\n", argv[0]);
        return 1;
    }
    make_pkg();
    while (fgets(line, sizeof line, f)) {
        if (line[0] == '#' || line[0] == '\n') continue;
        test_case(line);
        cases++;
    }
    fclose(f);
    CHECK(cases >= 20);
    test_changed();
    test_names();
    test_later();
    test_served();
    test_reads();
    test_ends();
    clean();
    rmdir(g_dir);
    if (g_fail) {
        fprintf(stderr, "%d check(s) failed\n", g_fail);
        return 1;
    }
    printf("pkg parts selftest: ok (%d cases)\n", cases);
    return 0;
}
