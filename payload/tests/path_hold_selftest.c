/* Host self-test for path_hold.c (what is in use here is not deleted, moved or ejected) and room.c. */
#include "path_hold.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

#include "dir_next.h"
#include "room.h"

static int failures;
#define CHECK(c)                                                         \
    do {                                                                 \
        if (!(c)) {                                                      \
            fprintf(stderr, "FAIL %s:%d: %s\n", __FILE__, __LINE__, #c); \
            failures++;                                                  \
        }                                                                \
    } while (0)

static char g_root[1024];
static const char *at(const char *rel) {
    static char p[4][1400];
    static int i;
    i = (i + 1) % 4;
    snprintf(p[i], sizeof p[i], "%s/%s", g_root, rel);
    return p[i];
}

/* Whether `path` could be held so now (and is let go again). */
static int can(const char *path, int mode) {
    int id = path_hold(path, mode);
    path_let_go(id);
    return id != 0;
}

static const char *g_job;
static int g_job_mode;
static void jobs(path_hold_use_fn use, void *ctx) {
    if (g_job) use(ctx, g_job, g_job_mode);
}

static void holds(void) {
    int a, b, i, ids[200];
    a = path_hold("/data/games/A", HOLD_USE);
    CHECK(a > 0);
    /* the same, above, and below; the other spelling of /data */
    CHECK(!can("/data/games/A", HOLD_TAKE) && !can("/data/games/A/", HOLD_TAKE) && !can("/data/games", HOLD_TAKE));
    CHECK(!can("/data/games/A/sce_sys/x", HOLD_TAKE) && !can("/user/data/games/A", HOLD_TAKE) && !can("/", HOLD_TAKE));
    /* others, and a name that only begins alike */
    CHECK(can("/data/games/B", HOLD_TAKE) && can("/data/games/AB", HOLD_TAKE) && can("/data/game", HOLD_TAKE));
    /* two that only use */
    CHECK(can("/data/games/A", HOLD_USE) && can("/data/games/A/x", HOLD_USE));
    CHECK(!path_hold_taken("/data/games/A"));
    path_let_go(a);
    CHECK(can("/data/games/A", HOLD_TAKE));

    /* into a folder that was there: it stays where it is, what else is in it may go */
    a = path_hold("/data/pkg", HOLD_INTO);
    CHECK(a > 0 && !can("/data/pkg", HOLD_TAKE) && !can("/data", HOLD_TAKE) && can("/data/pkg/old.pkg", HOLD_TAKE));
    path_let_go(a);
    a = path_hold("/data/pkg/old.pkg", HOLD_TAKE);
    CHECK(a > 0 && can("/data/pkg", HOLD_INTO) && !can("/data/pkg/old.pkg/x", HOLD_INTO));
    CHECK(!path_hold_taken("/data/pkg") && path_hold_taken("/data/pkg/old.pkg")); /* an upload into it goes on */
    path_let_go(a);

    /* an eject: nothing begins on that drive, and capitals do not count there */
    a = path_hold("/mnt/usb0", HOLD_TAKE);
    CHECK(a > 0 && !can("/mnt/usb0/x.zip", HOLD_USE) && path_hold_taken("/mnt/usb0/x/y") && can("/mnt/usb1/x", HOLD_USE));
    path_let_go(a);
    a = path_hold("/mnt/usb0/Game", HOLD_USE);
    CHECK(!can("/mnt/usb0/GAME", HOLD_TAKE) && !can("/mnt/usb0", HOLD_TAKE));
    path_let_go(a);
    a = path_hold("/data/Game", HOLD_USE);
    CHECK(can("/data/GAME", HOLD_TAKE));
    path_let_go(a);

    /* a transfer's own question does not meet its own hold, others' do */
    a = path_hold_quiet("/data/m", HOLD_TAKE);
    CHECK(a > 0 && !path_hold_taken("/data/m") && !can("/data/m/x", HOLD_USE));
    path_let_go(a);

    /* running transfers */
    path_hold_set_jobs(jobs);
    g_job = "/data/up/Game";
    g_job_mode = HOLD_USE;
    CHECK(!can("/data/up", HOLD_TAKE) && !can("/data/up/Game/eboot.bin", HOLD_TAKE) && can("/data/up/Game", HOLD_USE));
    CHECK(can("/data/up2", HOLD_TAKE));
    g_job_mode = HOLD_TAKE; /* a move takes its source */
    CHECK(!can("/data/up/Game", HOLD_USE));
    b = path_hold("/data/up/Game", HOLD_TAKE);
    CHECK(b == 0);
    g_job = NULL;
    CHECK(can("/data/up", HOLD_TAKE)); /* what was refused left nothing behind */

    /* links: what they lead to is used; a link that is taken is the link */
    mkdir(at("real"), 0777);
    CHECK(symlink(at("real"), at("link")) == 0);
    a = path_hold(at("link/f"), HOLD_USE);
    CHECK(a > 0 && !can(at("real"), HOLD_TAKE) && !can(at("real/f"), HOLD_TAKE) && can(at("link"), HOLD_TAKE));
    path_let_go(a);

    /* more than there is room for: not held, and never refused for that */
    for (i = 0; i < 200; i++) {
        char p[64];
        snprintf(p, sizeof p, "/data/many/%d", i);
        ids[i] = path_hold(p, HOLD_USE);
        CHECK(ids[i] != 0);
    }
    CHECK(ids[199] == HOLD_NONE && !can("/data/many", HOLD_TAKE));
    for (i = 0; i < 200; i++) path_let_go(ids[i]);
    CHECK(can("/data/many", HOLD_TAKE) && can("relative", HOLD_TAKE));
}

static void put(const char *rel, size_t n) {
    FILE *f = fopen(at(rel), "w");
    CHECK(f != NULL);
    if (!f) return;
    while (n--) fputc('x', f);
    fclose(f);
}

static void rooms(void) {
    const uint64_t gib = 1024ull * 1024ull * 1024ull, mib = 1024ull * 1024ull;
    uint64_t n = 0, total = 0, avail = 0;
    CHECK(room_reserve(500 * gib) == gib && room_reserve(32 * gib) == gib / 2);
    CHECK(room_fits(9 * gib, 500 * gib, 10 * gib) && !room_fits(9 * gib + 1, 500 * gib, 10 * gib));
    CHECK(!room_fits(100 * mib, 500 * gib, 500 * mib)); /* it fits, but the drive would be full */
    CHECK(room_fits(mib, 500 * gib, 500 * mib) && !room_fits(mib, 500 * gib, mib - 1) && room_fits(0, 0, 0));
    mkdir(at("t"), 0777);
    mkdir(at("t/in"), 0777);
    put("t/a", 1000);
    put("t/in/b", 234);
    CHECK(room_of(at("t"), 60000, 0, &n) == 0 && n == 1234);
    CHECK(room_of(at("t/a"), 60000, 0, &n) == 0 && n == 1000);
    CHECK(symlink("a", at("t/l")) == 0 && symlink("in", at("t/d")) == 0); /* as a copy takes them */
    CHECK(room_of(at("t"), 60000, 0, &n) == 0 && n == 2234);
    CHECK(room_of(at("t"), 60000, 1, &n) == 0 && n == 1234); /* a snapshot takes none along */
    CHECK(room_of(at("nothing"), 60000, 0, &n) == 0 && n == 0);
    CHECK(room_on(at("not/there/yet"), &total, &avail) == 0 && total > 0 && avail <= total);
}

int main(void) {
    char tmpl[1000], cmd[1100];
    const char *tmp = getenv("TMPDIR");
    snprintf(tmpl, sizeof tmpl, "%s/ps4u-hold-XXXXXX", tmp && tmp[0] ? tmp : "/tmp");
    if (!mkdtemp(tmpl) || !realpath(tmpl, g_root)) return 2;
    holds();
    rooms();
    snprintf(cmd, sizeof cmd, "rm -rf '%s'", g_root);
    if (system(cmd) != 0) failures++;
    if (failures) return 1;
    puts("path hold selftest: ok");
    return 0;
}
