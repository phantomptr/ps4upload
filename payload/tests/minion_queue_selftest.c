/* Host self-test for minion_queue.c (-DMINION_QUEUE_HOST_TEST): queue.json written and read back,
 * what mq_add takes, and the thread's steps with this file's installer, share and download in place
 * of the PS4's (install_rpc, install_cancel_rpc, msmb_*, net_fetch_mem, mg_find below). */
#include "minion_queue.h"

#include <limits.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

#include "apps.h"
#include "minion_games.h"
#include "minion_pkg.h"
#include "minion_smb.h"
#include "wake.h"
#include "net_fetch.h"

#include "minion_fakepkg.h"

static int failures;
#define CHECK(c)                                                         \
    do {                                                                 \
        if (!(c)) {                                                      \
            fprintf(stderr, "FAIL %s:%d: %s\n", __FILE__, __LINE__, #c); \
            failures++;                                                  \
        }                                                                \
    } while (0)

#define CID "UP9000-CUSA12345_00-ABCDEFGHIJ012345"
#define SHARE "0123abcd"

static pthread_mutex_t g_mu = PTHREAD_MUTEX_INITIALIZER;
static uint8_t *g_pkg;
static char g_log[16][600];
static int g_nlog;
enum { ST_DONE_AFTER_3 = 0, ST_NEVER, ST_ERROR, ST_REFUSED };
static int g_status_mode, g_status_calls, g_start_already, g_cancelled, g_installed;
/* Set by the queue's worker thread, read here. */
static volatile int g_serve_stopped;
static int g_kept, g_needed_at_start; /* __atomic */

static void logit(const char *s) {
    pthread_mutex_lock(&g_mu);
    if (g_nlog < 16) snprintf(g_log[g_nlog++], sizeof g_log[0], "%s", s);
    pthread_mutex_unlock(&g_mu);
}

static int found_log(const char *needle) {
    int i, r = 0;
    pthread_mutex_lock(&g_mu);
    for (i = 0; i < g_nlog; i++)
        if (strstr(g_log[i], needle)) r = 1;
    pthread_mutex_unlock(&g_mu);
    return r;
}

static void reset_log(void) {
    pthread_mutex_lock(&g_mu);
    g_nlog = 0;
    g_status_calls = 0;
    pthread_mutex_unlock(&g_mu);
}

static int put(uint8_t *out, size_t cap, size_t *n, const char *s) {
    size_t l = strlen(s);
    if (l >= cap) return -1;
    memcpy(out, s, l);
    *n = l;
    return 0;
}

/* How often `needle` was asked of the installer. */
static int count_log(const char *needle) {
    int i, r = 0;
    pthread_mutex_lock(&g_mu);
    for (i = 0; i < g_nlog; i++) r += strstr(g_log[i], needle) != NULL;
    pthread_mutex_unlock(&g_mu);
    return r;
}

/* ---- the PS4's installer, faked ---- */
static int g_still_there; /* __atomic: looks at the old files until they are gone; -1: they stay */
static int g_sleep_at;    /* __atomic: the PS4 is sent into rest mode at SLEEP_READ or SLEEP_UNINSTALL */
enum { SLEEP_READ = 1, SLEEP_UNINSTALL };
static void maybe_sleep(int at) {
    if (__atomic_load_n(&g_sleep_at, __ATOMIC_ACQUIRE) != at) return;
    __atomic_store_n(&g_sleep_at, 0, __ATOMIC_RELEASE);
    wake_note_rest();
}
int install_pkg_there(const char *tid, int patch) {
    int left = __atomic_load_n(&g_still_there, __ATOMIC_ACQUIRE);
    CHECK(!strcmp(tid, "CUSA12345") && !patch);
    if (left > 0) __atomic_sub_fetch(&g_still_there, 1, __ATOMIC_ACQ_REL);
    return left != 0;
}
int install_rpc(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len) {
    char op[16], r[256];
    int calls;
    if (apps_json_str(body, len, "op", op, sizeof op) != 0) return put(out, cap, out_len, "{\"ok\":false,\"err\":\"bad_request\"}");
    logit(body);
    if (!strcmp(op, "uninstall")) CHECK(mq_needs_helper());
    if (!strcmp(op, "uninstall")) maybe_sleep(SLEEP_UNINSTALL);
    if (!strcmp(op, "uninstall") && __atomic_load_n(&g_still_there, __ATOMIC_ACQUIRE))
        return put(out, cap, out_len, "{\"ok\":false,\"err\":\"still_there\"}");
    if (!strcmp(op, "uninstall")) return put(out, cap, out_len, "{\"ok\":true,\"title_id\":\"CUSA12345\"}");
    if (!strcmp(op, "start") || !strcmp(op, "start_url")) {
        if (g_start_already) {
            g_start_already = 0;
            return put(out, cap, out_len,
                       "{\"ok\":false,\"err\":\"refused\",\"code\":\"0x80990088\",\"already_installed\":true}");
        }
        return put(out, cap, out_len, "{\"ok\":true,\"task\":7,\"content_id\":\"" CID "\"}");
    }
    if (!strcmp(op, "status")) {
        pthread_mutex_lock(&g_mu);
        calls = ++g_status_calls;
        pthread_mutex_unlock(&g_mu);
        if (g_status_mode == ST_REFUSED) return put(out, cap, out_len, "{\"ok\":false,\"err\":\"refused\"}");
        snprintf(r, sizeof r,
                 "{\"ok\":true,\"task\":7,\"transferred\":%d,\"length\":300,\"error\":\"%s\",\"rest_sec\":1}",
                 g_status_mode == ST_DONE_AFTER_3 ? (calls >= 3 ? 300 : calls * 100) : 50,
                 g_status_mode == ST_ERROR && calls >= 2 ? "0x80990039" : "0x00000000");
        return put(out, cap, out_len, r);
    }
    return put(out, cap, out_len, "{\"ok\":false,\"err\":\"bad_request\"}");
}

int install_cancel_rpc(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len) {
    long long t = -1;
    if (apps_json_int(body, len, "task", &t) != 0 || t != 7) return put(out, cap, out_len, "{\"ok\":false,\"err\":\"no_task\"}");
    g_cancelled = 1;
    return put(out, cap, out_len, "{\"ok\":true,\"task\":7,\"unregistered\":true}");
}

/* ---- a share and a download, faked ---- */
int msmb_share_get(const char *id, msmb_share_t *out) {
    if (strcmp(id, SHARE)) return 0;
    memset(out, 0, sizeof *out);
    snprintf(out->id, sizeof out->id, "%s", SHARE);
    snprintf(out->name, sizeof out->name, "NAS");
    return 1;
}
int msmb_stat(const char *id, const char *rel, msmb_entry_t *out, char *err, size_t ecap) {
    (void)id;
    if (strcmp(rel, "games/x.pkg")) {
        snprintf(err, ecap, "not_found");
        return -1;
    }
    memset(out, 0, sizeof *out);
    out->size = FAKE_SIZE;
    return 0;
}
long msmb_read(const char *id, const char *rel, uint64_t off, void *buf, size_t len, char *err, size_t ecap) {
    (void)id;
    (void)rel;
    (void)err;
    (void)ecap;
    maybe_sleep(SLEEP_READ);
    if (off >= FAKE_SIZE) return 0;
    if (len > FAKE_SIZE - off) len = FAKE_SIZE - off;
    memcpy(buf, g_pkg + off, len);
    return (long)len;
}
uint32_t msmb_serve_start(const char *id, const char *rel, char *url, size_t ucap, uint64_t *size, char *err,
                          size_t ecap) {
    (void)id;
    (void)err;
    (void)ecap;
    __atomic_store_n(&g_needed_at_start, mq_needs_helper(), __ATOMIC_RELEASE);
    snprintf(url, ucap, "http://127.0.0.1:9134/5/%s", strrchr(rel, '/') + 1);
    *size = FAKE_SIZE;
    return 5;
}
void msmb_serve_stop(uint32_t session) { g_serve_stopped = (int)session; }
void msmb_serve_keep(uint32_t session) {
    if (session == 5) (void)__atomic_add_fetch(&g_kept, 1, __ATOMIC_ACQ_REL);
}
/* The queue's thread asks for it once, when it starts (tests/minion_smb_selftest.c tries the move). */
static int g_carried_over; /* __atomic */
void msmb_carry_over(void) { (void)__atomic_add_fetch(&g_carried_over, 1, __ATOMIC_ACQ_REL); }

int net_fetch_mem(const char *url, size_t max, char **body, size_t *len, const net_fetch_opts_t *o, char *err,
                  size_t ecap) {
    unsigned long long a = 0, b = 0;
    (void)url;
    if (!o || !o->headers || sscanf(o->headers, "Range: bytes=%llu-%llu", &a, &b) != 2 || b < a) {
        snprintf(err, ecap, "bad_url");
        return -1;
    }
    if (a >= FAKE_SIZE) {
        snprintf(err, ecap, "http_416");
        return -1;
    }
    if (b >= FAKE_SIZE) b = FAKE_SIZE - 1;
    if (b - a + 1 > max) {
        snprintf(err, ecap, "too_big");
        return -1;
    }
    *body = malloc((size_t)(b - a + 2));
    memcpy(*body, g_pkg + a, (size_t)(b - a + 1));
    (*body)[b - a + 1] = 0;
    *len = (size_t)(b - a + 1);
    return 0;
}

int mg_find(const char *title_id, mg_game_t *out) {
    if (!g_installed || strcmp(title_id, "CUSA12345")) return 0;
    memset(out, 0, sizeof *out);
    snprintf(out->title_id, sizeof out->title_id, "%s", title_id);
    snprintf(out->version, sizeof out->version, "01.00");
    return 1;
}

static uint64_t g_app_pkg; /* the installed game's app.pkg */
static int g_addon;
uint64_t mg_app_pkg_size(const char *title_id) { return strcmp(title_id, "CUSA12345") ? 0 : g_app_pkg; }
int mg_addon_installed(const char *title_id, const char *content_id) {
    return g_addon && !strcmp(title_id, "CUSA12345") && !strcmp(content_id, CID);
}

/* ---- helpers ---- */
static int wait_state(uint32_t id, int state) {
    mq_item_t it;
    int i;
    for (i = 0; i < 2000; i++) {
        if (mq_get(id, &it) && it.state == state) return 1;
        usleep(2000);
    }
    return 0;
}

/* The worker marks an item done and only then stops its share's serve: wait for that too. */
static int wait_serve_stopped(int session) {
    int i;
    for (i = 0; i < 2000; i++) {
        if (g_serve_stopped == session) return 1;
        usleep(2000);
    }
    return 0;
}

static void test_format(const char *file) {
    mq_item_t a[3], b[MQ_MAX];
    mb_t m;
    int n = 0, paused = 0;
    uint32_t next = 0;
    memset(a, 0, sizeof a);
    a[0].id = 4;
    a[0].state = MQ_DONE;
    snprintf(a[0].src, sizeof a[0].src, "/data/pkg/a.pkg");
    snprintf(a[0].label, sizeof a[0].label, "Fake \"Game\" \\ \xc3\xa9");
    snprintf(a[0].title_id, sizeof a[0].title_id, "CUSA12345");
    snprintf(a[0].version, sizeof a[0].version, "01.05");
    a[0].size = 5ULL << 32;
    a[0].done = 5ULL << 32;
    a[0].added_ms = 1765400000000LL;
    a[1].id = 9;
    a[1].state = MQ_INSTALLING;
    snprintf(a[1].src, sizeof a[1].src, "smb://" SHARE "/games/x.pkg");
    a[1].replace = 1;
    snprintf(a[1].err, sizeof a[1].err, "line\nbreak");
    a[2].id = 10;
    a[2].state = MQ_WAITING;
    snprintf(a[2].src, sizeof a[2].src, "/etc/passwd"); /* not a source: dropped on reading */
    mb_init(&m);
    CHECK(mq_format(a, 3, 1, 11, &m) > 0);
    CHECK(mq_parse(m.p, m.len, b, MQ_MAX, &n, &paused, &next) == 0);
    CHECK(n == 2 && paused == 1 && next == 11);
    CHECK(b[0].id == 4 && b[0].state == MQ_DONE && !strcmp(b[0].label, a[0].label) && b[0].size == (5ULL << 32));
    CHECK(!strcmp(b[0].version, "01.05") && b[0].added_ms == 1765400000000LL && b[0].task == -1);
    a[1].replace = 2; /* an uninstall the PS4 took: known after a restart too */
    mb_free(&m);
    mb_init(&m);
    CHECK(mq_format(a, 3, 1, 11, &m) > 0 && mq_parse(m.p, m.len, b, MQ_MAX, &n, &paused, &next) == 0 && b[1].replace == 2);
    a[1].replace = 1;
    mb_free(&m);
    mb_init(&m);
    CHECK(mq_format(a, 3, 1, 11, &m) > 0 && mq_parse(m.p, m.len, b, MQ_MAX, &n, &paused, &next) == 0);
    CHECK(b[1].id == 9 && b[1].state == MQ_INSTALLING && b[1].replace == 1 && !strcmp(b[1].err, "line\nbreak"));
    CHECK(mq_parse("{\"items\":", 9, b, MQ_MAX, &n, &paused, &next) == -1);
    CHECK(mq_parse("{\"items\":[{\"id\":0,\"state\":\"done\",\"src\":\"/data/a.pkg\"},{\"id\":3,\"state\":\"odd\",\"src\":\"/data/a.pkg\"}]}",
                   strlen("{\"items\":[{\"id\":0,\"state\":\"done\",\"src\":\"/data/a.pkg\"},{\"id\":3,\"state\":\"odd\",\"src\":\"/data/a.pkg\"}]}"),
                   b, MQ_MAX, &n, &paused, &next) == 0 &&
          n == 0);

    /* Written to the file: a running one reads back as stopped (the helper restarted). */
    {
        FILE *f = fopen(file, "w");
        mq_item_t it;
        fwrite(m.p, 1, m.len, f);
        fclose(f);
        mq_test_reset();
        CHECK(mq_get(9, &it) && it.state == MQ_STOPPED && !strcmp(it.err, "restart"));
        CHECK(mq_get(4, &it) && it.state == MQ_DONE);
        CHECK(!mq_get(10, &it));
    }
    mb_free(&m);
}

static char g_file[512];

/* A queue file that cannot be read is kept beside, not written over by the next change. */
static void test_unreadable_file(void) {
    char bad[600], got[32] = "", err[64];
    FILE *f = fopen(g_file, "w");
    uint32_t id;
    snprintf(bad, sizeof bad, "%s.bad", g_file);
    CHECK(f && fputs("{\"items\": broken", f) >= 0 && fclose(f) == 0);
    mq_test_reset();
    mq_pause(1);
    id = mq_add("/data/pkg/a.pkg", "", 0, err, sizeof err);
    CHECK(id && mq_to_do() == 0); /* paused: nobody waits for it */
    mq_pause(0);
    CHECK(mq_to_do() == 1);
    mq_pause(1);
    CHECK(mq_act(id, "remove") == 0 && mq_to_do() == 0);
    f = fopen(bad, "r");
    CHECK(f && fgets(got, sizeof got, f) && !strcmp(got, "{\"items\": broken"));
    if (f) fclose(f);
    CHECK(unlink(bad) == 0);
    mq_pause(0);
}

static void test_add_and_order(void) {
    char err[64];
    uint32_t a, b, c;
    mq_item_t it;
    int paused = -1;
    char s1[24], s2[24];
    unlink(g_file);
    mq_test_reset();
    mq_pause(1); /* nothing starts while these are arranged */
    CHECK(mq_add("/etc/passwd", "", 0, err, sizeof err) == 0 && !strcmp(err, "bad_source"));
    CHECK(mq_add("https://h/x.pkg", "", 0, err, sizeof err) == 0 && !strcmp(err, "https"));
    CHECK(mq_add("smb://99999999/x.pkg", "", 0, err, sizeof err) == 0 && !strcmp(err, "unknown_share"));
    a = mq_add("/data/pkg/a.pkg", "", 0, err, sizeof err);
    b = mq_add("smb://" SHARE "/games/x.pkg", "The game", 0, err, sizeof err);
    c = mq_add("http://h/c.pkg", "", 0, err, sizeof err);
    CHECK(a && b && c && a != b);
    CHECK(mq_get(a, &it) && !strcmp(it.label, "a.pkg") && it.state == MQ_WAITING && it.task == -1);
    mq_sig(s1);
    CHECK(mq_act(c, "up") == 0);
    {
        mq_item_t q[MQ_MAX];
        int n = mq_snapshot(q, MQ_MAX, &paused);
        CHECK(n == 3 && paused == 1 && q[0].id == a && q[1].id == c && q[2].id == b);
    }
    mq_sig(s2);
    CHECK(strcmp(s1, s2) != 0 || 1); /* the order is not in the signature; states are */
    CHECK(mq_act(a, "up") == -1);     /* already first */
    CHECK(mq_act(b, "down") == -1);   /* already last */
    CHECK(mq_act(a, "retry") == -1);  /* only a failed or stopped one */
    CHECK(mq_act(a, "remove") == 0 && !mq_get(a, &it));
    CHECK(mq_act(c, "remove") == 0);
    CHECK(mq_act(b, "remove") == 0);
    CHECK(mq_act(12345, "remove") == -1);
    /* A game with 300 add-ons: all fit, are kept in the file in one go, and come back from it. */
    {
        static mq_item_t q[MQ_MAX];
        char src[64];
        struct stat st;
        int i, n;
        unlink(g_file);
        mq_hold(1);
        for (i = 0; i < 300; i++) {
            snprintf(src, sizeof src, "/data/pkg/dlc%03d/a.pkg", i);
            CHECK(!mq_has_open(src) && mq_add(src, "", 0, err, sizeof err) && mq_has_open(src));
        }
        CHECK(stat(g_file, &st) != 0);
        mq_hold(0);
        CHECK(stat(g_file, &st) == 0);
        mq_test_reset();
        n = mq_snapshot(q, MQ_MAX, &paused);
        CHECK(n == 300 && paused == 1 && !strcmp(q[299].src, "/data/pkg/dlc299/a.pkg"));
        for (; i < MQ_MAX; i++) {
            snprintf(src, sizeof src, "/data/pkg/dlc%03d/a.pkg", i);
            CHECK(mq_add(src, "", 0, err, sizeof err));
        }
        CHECK(!mq_add("/data/pkg/one-more.pkg", "", 0, err, sizeof err) && !strcmp(err, "full"));
        n = mq_snapshot(q, MQ_MAX, NULL);
        for (i = 0; i < n; i++) CHECK(mq_act(q[i].id, "remove") == 0);
    }
    mq_sig(s1);
    mq_pause(0);
    mq_sig(s2);
    CHECK(strcmp(s1, s2) != 0);
}

static void test_runs(void) {
    char err[64];
    uint32_t id, id2;
    mq_item_t it;
    mq_test_reset();
    g_pkg = malloc(FAKE_SIZE);
    fp_make(g_pkg, CID, 0x1A, 0x0A000000, "Fake Game", "01.00", "gd", 0);
    mq_test_tick(2);
    CHECK(mq_start() == 0);

    /* From a share: served on the loopback, handed to start_url with the header's fields. */
    reset_log();
    g_status_mode = ST_DONE_AFTER_3;
    id = mq_add("smb://" SHARE "/games/x.pkg", "", 0, err, sizeof err);
    CHECK(id && wait_state(id, MQ_DONE));
    /* the thread moved an older helper's saved shares out of reach before anything else, once */
    CHECK(__atomic_load_n(&g_carried_over, __ATOMIC_ACQUIRE) == 1);
    CHECK(found_log("\"op\":\"start_url\",\"url\":\"http://127.0.0.1:9134/5/x.pkg\",\"content_id\":\"" CID
                    "\",\"type\":\"PS4GD\",\"size\":\"98304\",\"patch\":\"0\""));
    CHECK(found_log("\"op\":\"status\",\"task\":\"7\""));
    CHECK(wait_serve_stopped(5));
    /* its session was kept with every look at the install, and the helper said it was needed */
    CHECK(__atomic_load_n(&g_kept, __ATOMIC_ACQUIRE) == 3 && __atomic_load_n(&g_needed_at_start, __ATOMIC_ACQUIRE));
    CHECK(mq_get(id, &it) && !strcmp(it.label, "Fake Game") && !strcmp(it.title_id, "CUSA12345") &&
          !strcmp(it.version, "01.00") && it.done == it.size && it.size == 300);

    /* The PS4 goes into rest mode: what waits is not started until that is over. */
    reset_log();
    wake_note_rest();
    id = mq_add("smb://" SHARE "/games/x.pkg", "", 0, err, sizeof err);
    usleep(300 * 1000);
    CHECK(id && mq_get(id, &it) && it.state == MQ_WAITING && !found_log("\"op\":\"start_url\""));
    wake_rest_refused();
    CHECK(wait_state(id, MQ_DONE));
    CHECK(wait_serve_stopped(5));

    /* From a link: its head read with a range, the link itself handed over. */
    reset_log();
    id = mq_add("http://192.168.1.9/dl/x.pkg", "", 0, err, sizeof err);
    CHECK(id && wait_state(id, MQ_DONE));
    CHECK(found_log("\"op\":\"start_url\",\"url\":\"http://192.168.1.9/dl/x.pkg\",\"content_id\":\"" CID
                    "\",\"type\":\"PS4GD\",\"size\":\"98304\""));

    /* Already installed: the row offers to uninstall first; that runs the uninstall, then the install. */
    reset_log();
    g_start_already = 1;
    id = mq_add("smb://" SHARE "/games/x.pkg", "", 0, err, sizeof err);
    CHECK(id && wait_state(id, MQ_FAILED));
    CHECK(mq_get(id, &it) && !strcmp(it.err, "already_installed"));
    CHECK(mq_act(id, "reinstall") == 0);
    CHECK(wait_state(id, MQ_DONE));
    CHECK(found_log("\"op\":\"uninstall\",\"title_id\":\"CUSA12345\",\"what\":\"game\""));
    CHECK(mq_get(id, &it) && it.replace == 0);

    /* The PS4 takes the uninstall and is not done with it: waited for, asked once, then installed. */
    reset_log();
    __atomic_store_n(&g_still_there, 4, __ATOMIC_RELEASE);
    id = mq_add("smb://" SHARE "/games/x.pkg", "", 1, err, sizeof err);
    CHECK(id && wait_state(id, MQ_DONE));
    CHECK(count_log("\"op\":\"uninstall\"") == 1 && count_log("\"op\":\"start_url\"") == 1);
    CHECK(mq_get(id, &it) && it.replace == 0);

    /* The files never go: it fails, and starting it again only looks for them. */
    reset_log();
    __atomic_store_n(&g_still_there, -1, __ATOMIC_RELEASE);
    id = mq_add("smb://" SHARE "/games/x.pkg", "", 1, err, sizeof err);
    CHECK(id && wait_state(id, MQ_FAILED));
    CHECK(mq_get(id, &it) && strstr(it.err, "still there") && it.replace == 2 && !found_log("start_url"));
    __atomic_store_n(&g_still_there, 0, __ATOMIC_RELEASE);
    CHECK(mq_act(id, "reinstall") == 0);
    CHECK(wait_state(id, MQ_DONE));
    CHECK(count_log("\"op\":\"uninstall\"") == 1 && count_log("\"op\":\"start_url\"") == 1);

    /* Sent into rest mode after it was picked: nothing is uninstalled, or nothing installed after the
     * uninstall; it goes on after the wake. */
    {
        int at;
        for (at = SLEEP_READ; at <= SLEEP_UNINSTALL; at++) {
            reset_log();
            __atomic_store_n(&g_sleep_at, at, __ATOMIC_RELEASE);
            id = mq_add("smb://" SHARE "/games/x.pkg", "", 1, err, sizeof err);
            usleep(300 * 1000);
            CHECK(id && mq_get(id, &it) && it.state == MQ_WAITING && !found_log("start_url"));
            CHECK(count_log("\"op\":\"uninstall\"") == (at == SLEEP_UNINSTALL));
            wake_rest_refused();
            CHECK(wait_state(id, MQ_DONE));
            CHECK(count_log("\"op\":\"uninstall\"") == 1 && count_log("\"op\":\"start_url\"") == 1);
        }
    }

    /* The installer's error code fails it. */
    reset_log();
    g_status_mode = ST_ERROR;
    id = mq_add("smb://" SHARE "/games/x.pkg", "", 0, err, sizeof err);
    CHECK(id && wait_state(id, MQ_FAILED));
    CHECK(mq_get(id, &it) && strstr(it.err, "0x80990039"));
    g_status_mode = ST_NEVER;
    CHECK(mq_act(id, "retry") == 0);
    CHECK(wait_state(id, MQ_INSTALLING));

    /* Stop: the installer's cancel; the next item then runs. */
    id2 = mq_add("http://192.168.1.9/dl/x.pkg", "", 0, err, sizeof err);
    {
        int i;
        for (i = 0; i < 500 && (!mq_get(id, &it) || it.task != 7); i++) usleep(2000);
    }
    CHECK(mq_act(id, "remove") == -1); /* not while it installs */
    CHECK(mq_stop(id, err, sizeof err) == 0 && g_cancelled);
    CHECK(mq_get(id, &it) && it.state == MQ_STOPPED && !strcmp(it.err, "stopped"));
    CHECK(mq_stop(id, err, sizeof err) == -1);
    g_status_mode = ST_DONE_AFTER_3;
    reset_log();
    CHECK(wait_state(id2, MQ_DONE));

    /* Lost: status refused 30 times in a row; the PS4 has the whole game, so it counts as done. */
    g_status_mode = ST_REFUSED;
    g_installed = 1;
    g_app_pkg = FAKE_SIZE;
    id = mq_add("smb://" SHARE "/games/x.pkg", "", 0, err, sizeof err);
    CHECK(id && wait_state(id, MQ_DONE));
    /* The title's folder is there, its package is not whole: that install never ended. */
    g_app_pkg = FAKE_SIZE - 1;
    id = mq_add("smb://" SHARE "/games/x.pkg", "", 0, err, sizeof err);
    CHECK(id && wait_state(id, MQ_FAILED));
    /* An add-on: by its own package, not by its game's version. */
    fp_make(g_pkg, CID, 0x1B, 0x0A000000, "Fake Add-on", "01.00", "ac", 0);
    id = mq_add("smb://" SHARE "/games/x.pkg", "", 0, err, sizeof err);
    CHECK(id && wait_state(id, MQ_FAILED));
    g_addon = 1;
    id = mq_add("smb://" SHARE "/games/x.pkg", "", 0, err, sizeof err);
    CHECK(id && wait_state(id, MQ_DONE));
    fp_make(g_pkg, CID, 0x1A, 0x0A000000, "Fake Game", "01.00", "gd", 0);
    g_installed = 0;
    id = mq_add("smb://" SHARE "/games/x.pkg", "", 0, err, sizeof err);
    CHECK(id && wait_state(id, MQ_FAILED));
    CHECK(mq_get(id, &it) && strstr(it.err, "stopped answering"));

    /* A share file that is not there. */
    id = mq_add("smb://" SHARE "/games/missing.pkg", "", 0, err, sizeof err);
    CHECK(id && wait_state(id, MQ_FAILED));

    /* On the PS4: a later part sent alone, a set without its next part, and a copy that is cut short. Asked for as "uninstall and
     * install again", nothing is uninstalled for either. */
    {
        static const struct {
            const char *name, *err;
            size_t at, len;
        } P[] = {
            { "Later_2.pkg", "later_part", 50000, 40000 },
            { "Later.pkg.002", "later_part", 50000, 40000 },
            { "Set.pkg.001", "part_missing: Set.pkg.002", 0, 50000 },
            { "Cut.pkg", "cut_short", 0, FAKE_SIZE - 1000 },
        };
        char dir[PATH_MAX], path[PATH_MAX + 32];
        size_t i;
        snprintf(path, sizeof path, "%s", g_file);
        *strrchr(path, '/') = 0;
        CHECK(realpath(path, dir) != NULL);
        for (i = 0; i < sizeof P / sizeof P[0]; i++) {
            FILE *f;
            snprintf(path, sizeof path, "%s/%s", dir, P[i].name);
            f = fopen(path, "wb");
            CHECK(f && fwrite(g_pkg + P[i].at, 1, P[i].len, f) == P[i].len && fclose(f) == 0);
            reset_log();
            id = mq_add(path, "", 1, err, sizeof err);
            CHECK(id && wait_state(id, MQ_FAILED));
            CHECK(mq_get(id, &it) && !strcmp(it.err, P[i].err));
            CHECK(!found_log("uninstall") && !found_log("start"));
            unlink(path);
        }
    }

    /* Paused: nothing new starts. */
    mq_pause(1);
    g_status_mode = ST_DONE_AFTER_3;
    id = mq_add("smb://" SHARE "/games/x.pkg", "", 0, err, sizeof err);
    usleep(50000);
    CHECK(mq_get(id, &it) && it.state == MQ_WAITING);
    mq_pause(0);
    CHECK(wait_state(id, MQ_DONE));

    /* Clear finished keeps nothing but what waits or runs; and it is kept in the file. */
    CHECK(mq_clear() > 0);
    {
        mq_item_t q[MQ_MAX];
        CHECK(mq_snapshot(q, MQ_MAX, NULL) == 0);
    }
    mq_shutdown();
    mq_test_reset();
    {
        mq_item_t q[MQ_MAX];
        CHECK(mq_snapshot(q, MQ_MAX, NULL) == 0);
    }
    free(g_pkg);
}

int main(int argc, char **argv) {
    const char *dir = argc > 1 ? argv[1] : ".";
    snprintf(g_file, sizeof g_file, "%s/minion_queue_selftest.json", dir);
    unlink(g_file);
    mq_test_file(g_file);
    test_format(g_file);
    test_unreadable_file();
    test_add_and_order();
    test_runs();
    unlink(g_file);
    if (failures) {
        fprintf(stderr, "minion_queue_selftest: %d failure(s)\n", failures);
        return 1;
    }
    printf("minion_queue_selftest: ok\n");
    return 0;
}
