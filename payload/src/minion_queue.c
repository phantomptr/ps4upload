/* Minion on the PS4: the helper's own install queue (minion_queue.h) and the Queue screen, after the
 * engine's queue (engine/.../queue.rs follow_install) and Minion's queue page (pages.rs queue_page,
 * queue_text, queue_actions).
 *
 * One thread installs one item at a time through install.c's pkg.install method:
 *   a file on the PS4:  {"op":"start","path":"/data/pkg/x.pkg"} (install.c reads its header)
 *   a share:            msmb_serve_start serves the file on 127.0.0.1 (minion_smb.h), then
 *                       {"op":"start_url","url":"http://127.0.0.1:9134/...","content_id","type",
 *                        "size","patch"} with the fields read from the package's header here
 *   an http link:       the header read with a byte range (net_fetch.h), then start_url with the link
 * then {"op":"status","task":"n"} every second: done when length > 0 and transferred >= length; an
 * error code other than 0 fails it (as the engine's queue). Stop: install.cancel (install_cancel_rpc).
 *
 * Kept in MINION_DATA_DIR/queue.json (written whole through a temporary file and renamed) on every
 * change of state; an install that was starting or running when the helper stopped is "stopped". */
#include "minion_queue.h"
#include "wake.h"

#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>

#include "apps.h"
#include "power_tick.h"
#ifndef MINION_QUEUE_HOST_TEST
#include "ava1_glue.h"
#endif
#include "install.h"
#include "minion_conf.h"
#include "minion_games.h"
#include "minion_pkg.h"
#include "minion_smb.h"
#include "pkg_parts.h"

#define QUEUE_FILE_MAX (2u << 20) /* MQ_MAX items with the longest names fit */
/* Rows the Queue page shows: from a few before the one that installs. */
#define SHOWN_MAX 100
#define SHOWN_BEFORE 10
/* Status answers that may fail in a row before the install counts as lost (about 30 s). */
#define LOST_AFTER 30

static pthread_mutex_t g_mu = PTHREAD_MUTEX_INITIALIZER;
static mq_item_t g_q[MQ_MAX];
static int g_n, g_paused, g_loaded, g_hold;
static uint32_t g_next = 1;
static uint32_t g_uninstalling; /* the item whose old copy is being removed now */
static int g_needs_helper;      /* __atomic: see mq_needs_helper */
static char g_file[512] = MINION_DATA_DIR "/queue.json";
static unsigned g_tick = 1000;
static int g_quit, g_running, g_started;
static pthread_t g_thread;

static const char *const STATE_NAME[] = { "waiting", "starting", "installing", "done", "failed", "stopped" };

#ifdef MINION_QUEUE_HOST_TEST
void mq_test_file(const char *path) { snprintf(g_file, sizeof g_file, "%s", path); }
void mq_test_tick(unsigned ms) { g_tick = ms; }
void mq_test_reset(void) {
    pthread_mutex_lock(&g_mu);
    g_n = 0;
    g_paused = 0;
    g_loaded = 0;
    g_next = 1;
    pthread_mutex_unlock(&g_mu);
}
#define QSTATIC
#else
#define QSTATIC static
#endif

static int64_t now_ms(void) {
    struct timespec ts;
    clock_gettime(CLOCK_REALTIME, &ts);
    return (int64_t)ts.tv_sec * 1000 + ts.tv_nsec / 1000000;
}

static int quit_now(void) { return __atomic_load_n(&g_quit, __ATOMIC_ACQUIRE); }
static int quit_cb(void *arg) {
    (void)arg;
    return quit_now();
}

int mq_needs_helper(void) { return __atomic_load_n(&g_needs_helper, __ATOMIC_ACQUIRE); }

int mq_to_do(void) {
    int i, n = 0;
    pthread_mutex_lock(&g_mu);
    for (i = 0; i < g_n; i++)
        n += g_q[i].state == MQ_STARTING || g_q[i].state == MQ_INSTALLING || (g_q[i].state == MQ_WAITING && !g_paused);
    pthread_mutex_unlock(&g_mu);
    return n;
}

/* ---- the file ---- */

QSTATIC int mq_format(const mq_item_t *items, int n, int paused, uint32_t next_id, mb_t *out) {
    int i;
    mb_printf(out, "{\"next\":%u,\"paused\":%s,\"items\":[", (unsigned)next_id, paused ? "true" : "false");
    for (i = 0; i < n; i++) {
        const mq_item_t *it = &items[i];
        int st = it->state >= MQ_WAITING && it->state <= MQ_STOPPED ? it->state : MQ_FAILED;
        mb_printf(out, "%s\n{\"id\":%u,\"state\":\"%s\",\"src\":", i ? "," : "", (unsigned)it->id, STATE_NAME[st]);
        mb_json(out, it->src);
        mb_put(out, ",\"label\":");
        mb_json(out, it->label);
        mb_put(out, ",\"title_id\":");
        mb_json(out, it->title_id);
        mb_put(out, ",\"content_id\":");
        mb_json(out, it->content_id);
        mb_put(out, ",\"version\":");
        mb_json(out, it->version);
        mb_printf(out, ",\"size\":%llu,\"done\":%llu,\"replace\":%s%s,\"err\":", (unsigned long long)it->size,
                  (unsigned long long)it->done, it->replace ? "true" : "false",
                  it->replace == 2 ? ",\"removing\":true" : "");
        mb_json(out, it->err);
        mb_printf(out, ",\"added\":%lld,\"finished\":%lld}", (long long)(it->added_ms > 0 ? it->added_ms : 0),
                  (long long)(it->finished_ms > 0 ? it->finished_ms : 0));
    }
    mb_put(out, "]}\n");
    return out->bad ? -1 : (int)out->len;
}

QSTATIC int mq_parse(const char *text, size_t len, mq_item_t *items, int max, int *n, int *paused, uint32_t *next_id) {
    const char *el[MQ_MAX];
    size_t ell[MQ_MAX];
    int k, i, b = 0;
    uint64_t v;
    *n = 0;
    *paused = 0;
    *next_id = 1;
    if (mpk_json_u64(text, len, "next", &v) == 1 && v > 0 && v < 0xffffffffu) *next_id = (uint32_t)v;
    if (mpk_json_bool(text, len, "paused", &b) == 1) *paused = b;
    k = mpk_json_array(text, len, "items", el, ell, MQ_MAX);
    if (k < 0) return -1;
    for (i = 0; i < k && *n < max; i++) {
        mq_item_t *it = &items[*n];
        char st[16];
        int s, r = 0;
        memset(it, 0, sizeof *it);
        it->task = -1;
        if (mpk_json_u64(el[i], ell[i], "id", &v) != 1 || !v || v > 0xffffffffu) continue;
        it->id = (uint32_t)v;
        if (mpk_json_str(el[i], ell[i], "state", st, sizeof st) != 1) continue;
        for (s = 0; s <= MQ_STOPPED && strcmp(st, STATE_NAME[s]); s++) {
        }
        if (s > MQ_STOPPED) continue;
        it->state = s;
        if (mpk_json_str(el[i], ell[i], "src", it->src, sizeof it->src) != 1 || mpk_src_kind(it->src) == MPK_SRC_BAD)
            continue;
        if (mpk_json_str(el[i], ell[i], "label", it->label, sizeof it->label) != 1) it->label[0] = 0;
        if (mpk_json_str(el[i], ell[i], "title_id", it->title_id, sizeof it->title_id) != 1) it->title_id[0] = 0;
        if (mpk_json_str(el[i], ell[i], "content_id", it->content_id, sizeof it->content_id) != 1) it->content_id[0] = 0;
        if (mpk_json_str(el[i], ell[i], "version", it->version, sizeof it->version) != 1) it->version[0] = 0;
        if (mpk_json_str(el[i], ell[i], "err", it->err, sizeof it->err) != 1) it->err[0] = 0;
        if (mpk_json_u64(el[i], ell[i], "size", &v) == 1) it->size = v;
        if (mpk_json_u64(el[i], ell[i], "done", &v) == 1) it->done = v;
        if (mpk_json_bool(el[i], ell[i], "replace", &r) == 1) it->replace = r;
        if (it->replace && mpk_json_bool(el[i], ell[i], "removing", &r) == 1 && r) it->replace = 2;
        if (mpk_json_u64(el[i], ell[i], "added", &v) == 1) it->added_ms = (int64_t)v;
        if (mpk_json_u64(el[i], ell[i], "finished", &v) == 1) it->finished_ms = (int64_t)v;
        if (it->id >= *next_id) *next_id = it->id + 1;
        (*n)++;
    }
    return 0;
}

static void save_locked(void) {
    mb_t b;
    char tmp[540];
    int fd, ok;
    if (g_hold) return; /* mq_hold(0) writes it */
#ifndef MINION_QUEUE_HOST_TEST
    (void)mkdir("/data/ps4upload", 0777);
    (void)mkdir(MINION_DATA_DIR, 0777);
#endif
    mb_init(&b);
    if (mq_format(g_q, g_n, g_paused, g_next, &b) < 0) {
        mb_free(&b);
        return;
    }
    snprintf(tmp, sizeof tmp, "%s.tmp", g_file);
    fd = open(tmp, O_WRONLY | O_CREAT | O_TRUNC, 0644);
    if (fd < 0) {
        mb_free(&b);
        return;
    }
    ok = write(fd, b.p, b.len) == (ssize_t)b.len;
    ok = fsync(fd) == 0 && ok;
    close(fd);
    if (!ok || rename(tmp, g_file) != 0) {
        unlink(tmp);
        fprintf(stderr, "[minion] the queue could not be kept (%s)\n", g_file);
    }
    mb_free(&b);
}

static void load_locked(void) {
    int fd, i, changed = 0;
    char *buf;
    ssize_t n = 0, r;
    if (g_loaded) return;
    g_loaded = 1;
    g_n = 0;
    fd = open(g_file, O_RDONLY);
    if (fd < 0) return;
    buf = malloc(QUEUE_FILE_MAX + 1);
    if (!buf) {
        close(fd);
        return;
    }
    while (n < (ssize_t)QUEUE_FILE_MAX && (r = read(fd, buf + n, QUEUE_FILE_MAX - (size_t)n)) > 0) n += r;
    close(fd);
    buf[n] = 0;
    if (n <= 0 || mq_parse(buf, (size_t)n, g_q, MQ_MAX, &g_n, &g_paused, &g_next) != 0) {
        if (n > 0) { /* kept beside: the next change writes a new one in its place */
            char bad[540];
            snprintf(bad, sizeof bad, "%s.bad", g_file);
            fprintf(stderr, "[minion] the install queue could not be read: %s %s\n",
                    rename(g_file, bad) == 0 ? "it is kept as" : "it could not be moved to", bad);
        }
        g_n = 0;
        g_paused = 0;
        g_next = 1;
    }
    free(buf);
    for (i = 0; i < g_n; i++) {
        if (g_q[i].state == MQ_STARTING || g_q[i].state == MQ_INSTALLING) {
            g_q[i].state = MQ_STOPPED;
            snprintf(g_q[i].err, sizeof g_q[i].err, "restart");
            g_q[i].finished_ms = now_ms();
            changed = 1;
        }
    }
    if (changed) save_locked();
}

static int find_locked(uint32_t id) {
    int i;
    for (i = 0; i < g_n; i++)
        if (g_q[i].id == id) return i;
    return -1;
}

static int finished(int st) { return st == MQ_DONE || st == MQ_FAILED || st == MQ_STOPPED; }

/* ---- the calls ---- */

uint32_t mq_add(const char *src, const char *label, int replace, char *err, size_t ecap) {
    int kind = mpk_src_kind(src), https = 0, i;
    mq_item_t *it;
    uint32_t id;
    if (kind == MPK_SRC_BAD) {
        snprintf(err, ecap, "bad_source");
        return 0;
    }
    if (kind == MPK_SRC_LINK && mpk_link_ok(src, &https) && https) {
        /* The PS4's installer downloads http only (install.c start_url). */
        snprintf(err, ecap, "https");
        return 0;
    }
    if (kind == MPK_SRC_SMB) {
        char sid[9], rel[MPK_SRC_CAP];
        msmb_share_t sh;
        if (!mpk_smb_ok(src, 0, sid, rel, sizeof rel) || !msrc_share(sid, &sh)) {
            snprintf(err, ecap, "unknown_share");
            return 0;
        }
    }
    pthread_mutex_lock(&g_mu);
    load_locked();
    if (g_n >= MQ_MAX) {
        /* The oldest finished one makes room. */
        for (i = 0; i < g_n && !finished(g_q[i].state); i++) {
        }
        if (i >= g_n) {
            pthread_mutex_unlock(&g_mu);
            snprintf(err, ecap, "full");
            return 0;
        }
        memmove(&g_q[i], &g_q[i + 1], (size_t)(g_n - i - 1) * sizeof g_q[0]);
        g_n--;
    }
    it = &g_q[g_n];
    memset(it, 0, sizeof *it);
    id = it->id = g_next++;
    if (!g_next) g_next = 1;
    it->state = MQ_WAITING;
    snprintf(it->src, sizeof it->src, "%s", src);
    if (label && label[0]) snprintf(it->label, sizeof it->label, "%s", label);
    else mpk_file_name(src, it->label, sizeof it->label);
    it->task = -1;
    it->replace = replace ? 1 : 0;
    it->added_ms = now_ms();
    g_n++;
    save_locked();
    pthread_mutex_unlock(&g_mu);
    return id;
}

int mq_has_open(const char *src) {
    int i, hit = 0;
    pthread_mutex_lock(&g_mu);
    load_locked();
    for (i = 0; i < g_n && !hit; i++) hit = !finished(g_q[i].state) && !strcmp(g_q[i].src, src);
    pthread_mutex_unlock(&g_mu);
    return hit;
}

void mq_hold(int on) {
    pthread_mutex_lock(&g_mu);
    load_locked();
    g_hold = on ? 1 : 0;
    if (!on) save_locked();
    pthread_mutex_unlock(&g_mu);
}

int mq_snapshot(mq_item_t *out, int max, int *paused) {
    int n;
    pthread_mutex_lock(&g_mu);
    load_locked();
    n = g_n < max ? g_n : max;
    if (n > 0) memcpy(out, g_q, (size_t)n * sizeof *out);
    if (paused) *paused = g_paused;
    pthread_mutex_unlock(&g_mu);
    return n;
}

int mq_get(uint32_t id, mq_item_t *out) {
    int i;
    pthread_mutex_lock(&g_mu);
    load_locked();
    i = find_locked(id);
    if (i >= 0) *out = g_q[i];
    pthread_mutex_unlock(&g_mu);
    return i >= 0;
}

int mq_act(uint32_t id, const char *act) {
    int i, j, rc = -1;
    pthread_mutex_lock(&g_mu);
    load_locked();
    i = find_locked(id);
    if (i < 0) goto out;
    if (!strcmp(act, "up") || !strcmp(act, "down")) {
        int step = act[0] == 'u' ? -1 : 1;
        mq_item_t t;
        if (g_q[i].state != MQ_WAITING) goto out;
        for (j = i + step; j >= 0 && j < g_n && g_q[j].state != MQ_WAITING; j += step) {
        }
        if (j < 0 || j >= g_n) goto out;
        t = g_q[i];
        g_q[i] = g_q[j];
        g_q[j] = t;
        rc = 0;
    } else if (!strcmp(act, "remove")) {
        if (g_q[i].state == MQ_STARTING || g_q[i].state == MQ_INSTALLING) goto out;
        memmove(&g_q[i], &g_q[i + 1], (size_t)(g_n - i - 1) * sizeof g_q[0]);
        g_n--;
        rc = 0;
    } else if (!strcmp(act, "retry") || !strcmp(act, "reinstall")) {
        mq_item_t *it = &g_q[i];
        if (it->state != MQ_FAILED && it->state != MQ_STOPPED) goto out;
        it->state = MQ_WAITING;
        it->err[0] = 0;
        it->done = 0;
        it->task = -1;
        it->finished_ms = 0;
        if (act[1] == 'e' && act[2] == 'i' && !it->replace) it->replace = 1; /* "reinstall" */
        rc = 0;
    }
    if (rc == 0) save_locked();
out:
    pthread_mutex_unlock(&g_mu);
    return rc;
}

int mq_stop(uint32_t id, char *err, size_t ecap) {
    char body[48], code[24];
    uint8_t out[512];
    size_t n = 0;
    int i, task, unregistered;
    pthread_mutex_lock(&g_mu);
    load_locked();
    i = find_locked(id);
    if (i < 0 || g_q[i].state != MQ_INSTALLING || g_q[i].task < 0) {
        pthread_mutex_unlock(&g_mu);
        snprintf(err, ecap, "not_running");
        return -1;
    }
    task = g_q[i].task;
    pthread_mutex_unlock(&g_mu);
    snprintf(body, sizeof body, "{\"task\":%d}", task);
    if (install_cancel_rpc(body, strlen(body), out, sizeof out - 1, &n) != 0) {
        snprintf(err, ecap, "failed");
        return -1;
    }
    out[n] = 0;
    if (!strstr((const char *)out, "\"ok\":true")) {
        if (apps_json_str((const char *)out, n, "err", err, ecap) != 0) snprintf(err, ecap, "failed");
        if (!strcmp(err, "refused") && apps_json_str((const char *)out, n, "code", code, sizeof code) == 0)
            snprintf(err, ecap, "refused %s", code);
        return -1;
    }
    unregistered = strstr((const char *)out, "\"unregistered\":true") != NULL;
    pthread_mutex_lock(&g_mu);
    i = find_locked(id);
    if (i >= 0 && g_q[i].state == MQ_INSTALLING && g_q[i].task == task) {
        g_q[i].state = MQ_STOPPED;
        snprintf(g_q[i].err, sizeof g_q[i].err, "stopped");
        g_q[i].finished_ms = now_ms();
        save_locked();
    }
    pthread_mutex_unlock(&g_mu);
    return unregistered ? 0 : 1;
}

void mq_pause(int on) {
    pthread_mutex_lock(&g_mu);
    load_locked();
    g_paused = on ? 1 : 0;
    save_locked();
    pthread_mutex_unlock(&g_mu);
}

int mq_clear(void) {
    int i, k = 0, gone;
    pthread_mutex_lock(&g_mu);
    load_locked();
    for (i = 0; i < g_n; i++)
        if (!finished(g_q[i].state)) g_q[k++] = g_q[i];
    gone = g_n - k;
    g_n = k;
    if (gone) save_locked();
    pthread_mutex_unlock(&g_mu);
    return gone;
}

void mq_sig(char out[24]) {
    uint64_t h = 1469598103934665603ULL;
    int i;
    pthread_mutex_lock(&g_mu);
    load_locked();
    for (i = 0; i < g_n; i++) {
        uint32_t v[3];
        size_t k;
        v[0] = g_q[i].id;
        v[1] = (uint32_t)g_q[i].state;
        v[2] = (uint32_t)(g_q[i].id == g_uninstalling);
        for (k = 0; k < sizeof v; k++) h = (h ^ ((const uint8_t *)v)[k]) * 1099511628211ULL;
    }
    h = (h ^ (uint64_t)g_paused) * 1099511628211ULL;
    h = (h ^ (uint64_t)g_n) * 1099511628211ULL;
    pthread_mutex_unlock(&g_mu);
    snprintf(out, 24, "%016llx", (unsigned long long)h);
}

/* ---- the thread ---- */

#ifndef MINION_QUEUE_HOST_TEST
static int g_installing_now; /* the thread's own: it is in run() */
static int64_t g_moved_ms;   /* and when that install last got further */
static void keep_awake(void) {
    static int64_t last; /* the thread's own */
    if (now_ms() - last < 1000) return;
    last = now_ms();
    /* One that is paused on the PS4, or stuck, is no reason to stay on all night. */
    apps_tick_carry((g_installing_now && now_ms() - g_moved_ms < TICK_STUCK_S * 1000) || ava1_payload_working());
}
#else
static int g_installing_now;
static int64_t g_moved_ms;
static void keep_awake(void) { (void)g_installing_now, (void)g_moved_ms; }
#endif

/* This thread is the one that looks whether the PS4 is to be kept awake: it waits for console calls
 * anyway, and it runs also with Minion turned off. */
static void nap(unsigned ms) {
    keep_awake();
    while (ms && !quit_now()) {
        unsigned s = ms > 50 ? 50 : ms;
        usleep(s * 1000);
        ms -= s;
    }
}

/* The item's end, unless the user stopped or removed it meanwhile. */
static void finish(uint32_t id, int state, const char *err) {
    int i;
    pthread_mutex_lock(&g_mu);
    i = find_locked(id);
    if (i >= 0 && (g_q[i].state == MQ_STARTING || g_q[i].state == MQ_INSTALLING)) {
        g_q[i].state = state;
        snprintf(g_q[i].err, sizeof g_q[i].err, "%s", err ? err : "");
        g_q[i].finished_ms = now_ms();
        if (state == MQ_DONE && g_q[i].size) g_q[i].done = g_q[i].size;
        save_locked();
    }
    if (g_uninstalling == id) g_uninstalling = 0;
    pthread_mutex_unlock(&g_mu);
}

static void failf(uint32_t id, const char *fmt, ...) __attribute__((format(printf, 2, 3)));
static void failf(uint32_t id, const char *fmt, ...) {
    char e[200];
    va_list ap;
    va_start(ap, fmt);
    vsnprintf(e, sizeof e, fmt, ap);
    va_end(ap);
    finish(id, MQ_FAILED, e);
}

static int still(uint32_t id, int state) {
    int i, r;
    pthread_mutex_lock(&g_mu);
    i = find_locked(id);
    r = i >= 0 && g_q[i].state == state;
    pthread_mutex_unlock(&g_mu);
    return r;
}

static void set_info(uint32_t id, const mpk_info_t *info, uint64_t size) {
    int i;
    pthread_mutex_lock(&g_mu);
    i = find_locked(id);
    if (i >= 0) {
        mq_item_t *it = &g_q[i];
        char file[256];
        memcpy(it->title_id, info->h.title_id, sizeof it->title_id);
        snprintf(it->content_id, sizeof it->content_id, "%s", info->h.content_id);
        snprintf(it->version, sizeof it->version, "%s", info->version);
        it->size = size;
        /* A file name says less than the package's own title. */
        mpk_file_name(it->src, file, sizeof file);
        if (info->title[0] && (!it->label[0] || !strcmp(it->label, file)))
            snprintf(it->label, sizeof it->label, "%s", info->title);
        save_locked();
    }
    pthread_mutex_unlock(&g_mu);
}

static int call_install(const char *body, char *out, size_t cap) {
    size_t n = 0;
    if (install_rpc(body, strlen(body), (uint8_t *)out, cap - 1, &n) != 0) return -1;
    out[n] = 0;
    return 0;
}

static int reply_ok(const char *r) { return strstr(r, "\"ok\":true") != NULL; }

/* A status error code that means nothing went wrong ("0x00000000"). */
static int ok_code(const char *c) {
    if (c[0] == '0' && (c[1] == 'x' || c[1] == 'X')) c += 2;
    for (; *c; c++)
        if (*c != '0') return 0;
    return 1;
}

/* The installer's refusal in words for the item (its err). */
static void refusal(uint32_t id, const char *r) {
    char e[24] = "", code[24] = "", why[96] = "", part[170] = "";
    size_t n = strlen(r);
    (void)apps_json_str(r, n, "err", e, sizeof e);
    (void)apps_json_str(r, n, "code", code, sizeof code);
    if (strstr(r, "\"already_installed\":true")) {
        finish(id, MQ_FAILED, "already_installed");
    } else if (!strcmp(e, "unavailable")) {
        (void)apps_json_str(r, n, "why", why, sizeof why);
        failf(id, "the PS4's installer is not available (%s)", why);
    } else if (!strcmp(e, "not_a_package")) {
        failf(id, "not a PS4 package");
    } else if (!strncmp(e, "part_", 5) && apps_json_str(r, n, "part", part, sizeof part) == 0) {
        failf(id, "%s: %s", e, part); /* in words: mq_part_text */
    } else if (!strcmp(e, "later_part")) {
        failf(id, "%s", e); /* in words: mq_part_text */
    } else if (!strcmp(e, "unsupported_type")) {
        failf(id, "this kind of package cannot be installed");
    } else if (code[0]) {
        failf(id, "the PS4 refused this install (code %s)", code);
    } else {
        failf(id, "the installer refused the request (%s)", e[0] ? e : "no answer");
    }
}

/* The PS4 went on its way into rest mode, or off, since this one was picked: nothing more is asked of
 * it. It waits again, for the wake: 1. */
static int put_off(uint32_t id) {
    int i;
    if (!wake_falling_asleep()) return 0;
    pthread_mutex_lock(&g_mu);
    if ((i = find_locked(id)) >= 0 && g_q[i].state == MQ_STARTING) {
        g_q[i].state = MQ_WAITING;
        save_locked();
    }
    pthread_mutex_unlock(&g_mu);
    return 1;
}

static void set_replace(uint32_t id, int replace) {
    int i;
    pthread_mutex_lock(&g_mu);
    if ((i = find_locked(id)) >= 0) {
        g_q[i].replace = replace;
        save_locked();
    }
    pthread_mutex_unlock(&g_mu);
}

/* The files of the copy the PS4 is uninstalling: 1 when they are gone. Only looked at, for some ten
 * minutes at most. */
#define REMOVED_LOOKS 600
static int removed(const char *tid, int patch) {
    int n;
    for (n = 0; install_pkg_there(tid, patch); n++) {
        if (n >= REMOVED_LOOKS || quit_now()) return 0;
        nap(g_tick);
    }
    return 1;
}

/* The PS4 no longer answers about the task of `info`: whether that is because it finished. By the
 * package itself: a title's folder is there from the moment an install starts. */
static int installed_now(const mpk_info_t *info) {
    mg_game_t g;
    int c;
    if (info->kind == MPK_ADDON) return mg_addon_installed(info->h.title_id, info->h.content_id);
    if (info->kind == MPK_GAME) return info->h.size > 0 && mg_app_pkg_size(info->h.title_id) >= info->h.size;
    if (!info->version[0] || mg_find(info->h.title_id, &g) != 1) return 0;
    c = mpk_ver_cmp(g.version, info->version);
    return c >= 0 && c != MPK_VER_UNKNOWN;
}

static void run(const mq_item_t *it) {
    msrc_t s;
    mpk_info_t info;
    const char *why = "";
    char err[96], body[1400], url[512];
    char *r = malloc(1024);
    uint32_t session = 0;
    uint64_t size = 0;
    long long task = -1;
    int fails = 0, i;
    if (!r) {
        failf(it->id, "no memory");
        return;
    }
    /* The package's facts: what start_url needs, and the title for the list. */
    if (msrc_open(&s, it->src, err, sizeof err) != 0) {
        failf(it->id, "the package could not be read (%s)", err);
        goto out;
    }
    s.cancelled = quit_cb;
    i = mpk_read_info(msrc_read, &s, s.size, &info, &why);
    size = s.size ? s.size : info.h.size;
    if (i == 0) msrc_note_cut(&s, &info);
    msrc_close(&s);
    if (i != 0) {
        failf(it->id, "%s", mpk_src_kind(it->src) == MPK_SRC_LOCAL && pkg_parts_bare_later(it->src) ? "later_part" : why);
        goto out;
    }
    if (s.part_err[0]) { /* before anything is uninstalled for it */
        failf(it->id, "%s", s.part_err);
        goto out;
    }
    if (!info.h.bgft_type) {
        failf(it->id, "this kind of package cannot be installed");
        goto out;
    }
    set_info(it->id, &info, size);

    /* "Uninstall and install again": what is there goes first (asked first on its page). */
    if (it->replace) {
        if (info.kind == MPK_ADDON) {
            failf(it->id, "Minion cannot remove an add-on first: remove it on the PS4, then try again");
            goto out;
        }
        if (put_off(it->id)) goto out;
        pthread_mutex_lock(&g_mu);
        g_uninstalling = it->id;
        pthread_mutex_unlock(&g_mu);
        __atomic_store_n(&g_needs_helper, 1, __ATOMIC_RELEASE);
        snprintf(body, sizeof body, "{\"op\":\"uninstall\",\"title_id\":\"%s\",\"what\":\"%s\"}", info.h.title_id,
                 info.kind == MPK_UPDATE ? "patch" : "game");
        if (it->replace != 2 && call_install(body, r, 1024) != 0) {
            failf(it->id, "the uninstall before installing again failed");
            goto out;
        }
        if (it->replace == 2 || strstr(r, "\"err\":\"still_there\"")) {
            /* The PS4 took it and is not done with it: asked again it would be a second uninstall. */
            set_replace(it->id, 2);
            if (!removed(info.h.title_id, info.kind == MPK_UPDATE)) {
                if (!quit_now())
                    failf(it->id, "the PS4 took the uninstall, but the old files are still there: uninstall it on "
                                  "the PS4, then start this again");
                goto out;
            }
        } else if (!reply_ok(r)) {
            char e[24] = "", code[24] = "";
            (void)apps_json_str(r, strlen(r), "err", e, sizeof e);
            (void)apps_json_str(r, strlen(r), "code", code, sizeof code);
            if (!strcmp(e, "game_running")) {
                failf(it->id, "the game is running: close it, then try again");
                goto out;
            }
            if (strcmp(e, "not_installed") != 0) { /* already gone is what was wanted */
                failf(it->id, "the uninstall before installing again failed (%s)", code[0] ? code : e);
                goto out;
            }
        }
        __atomic_store_n(&g_needs_helper, 0, __ATOMIC_RELEASE);
        pthread_mutex_lock(&g_mu);
        g_uninstalling = 0;
        pthread_mutex_unlock(&g_mu);
        set_replace(it->id, 0); /* done: a retry does not remove the new copy */
    }
    if (quit_now() || !still(it->id, MQ_STARTING) || put_off(it->id)) goto out;

    /* Handed to the installer. */
    switch (s.kind) {
    case MPK_SRC_LOCAL:
        snprintf(body, sizeof body, "{\"op\":\"start\",\"path\":\"%s\"}", it->src);
        break;
    case MPK_SRC_SMB: {
        uint64_t ssize = 0;
        __atomic_store_n(&g_needs_helper, 1, __ATOMIC_RELEASE);
        session = msmb_serve_start(s.id, s.rel, url, sizeof url, &ssize, err, sizeof err);
        if (!session) {
            failf(it->id, "the share could not be read (%s)", err);
            goto out;
        }
        snprintf(body, sizeof body,
                 "{\"op\":\"start_url\",\"url\":\"%s\",\"content_id\":\"%s\",\"type\":\"%s\",\"size\":\"%llu\","
                 "\"patch\":\"%d\"}",
                 url, info.h.content_id, info.h.bgft_type, (unsigned long long)(ssize ? ssize : size),
                 info.h.is_patch ? 1 : 0);
        break;
    }
    case MPK_SRC_LINK:
        snprintf(body, sizeof body,
                 "{\"op\":\"start_url\",\"url\":\"%s\",\"content_id\":\"%s\",\"type\":\"%s\",\"size\":\"%llu\","
                 "\"patch\":\"%d\"}",
                 it->src, info.h.content_id, info.h.bgft_type, (unsigned long long)info.h.size, info.h.is_patch ? 1 : 0);
        break;
    default:
        failf(it->id, "Minion cannot install this file");
        goto out;
    }
    if (put_off(it->id)) goto out; /* (a share takes its time to open) */
    if (call_install(body, r, 1024) != 0) {
        failf(it->id, "the installer did not answer");
        goto out;
    }
    if (!reply_ok(r) || apps_json_int(r, strlen(r), "task", &task) != 0 || task < 0) {
        refusal(it->id, r);
        goto out;
    }
    pthread_mutex_lock(&g_mu);
    if ((i = find_locked(it->id)) >= 0 && g_q[i].state == MQ_STARTING) {
        g_q[i].state = MQ_INSTALLING;
        g_q[i].task = (int)task;
        g_q[i].done = 0;
        save_locked();
    }
    pthread_mutex_unlock(&g_mu);

    /* Followed to its end. */
    snprintf(body, sizeof body, "{\"op\":\"status\",\"task\":\"%lld\"}", task);
    for (;;) {
        long long tr = 0, len = 0;
        char code[24] = "";
        nap(g_tick);
        if (quit_now() || !still(it->id, MQ_INSTALLING)) break; /* the helper stops, or the user stopped it */
        if (session) msmb_serve_keep(session); /* also while the PS4 has it paused or waiting */
        if (call_install(body, r, 1024) != 0 || !reply_ok(r)) {
            if (++fails < LOST_AFTER) continue;
            /* The task may be gone because it finished: the package on the drive says. */
            if (installed_now(&info))
                finish(it->id, MQ_DONE, "");
            else
                failf(it->id, "the PS4 stopped answering about this install: look at Notifications on the PS4");
            break;
        }
        fails = 0;
        (void)apps_json_int(r, strlen(r), "transferred", &tr);
        (void)apps_json_int(r, strlen(r), "length", &len);
        (void)apps_json_str(r, strlen(r), "error", code, sizeof code);
        pthread_mutex_lock(&g_mu);
        if ((i = find_locked(it->id)) >= 0 && g_q[i].state == MQ_INSTALLING) {
            if (tr > 0 && (uint64_t)tr != g_q[i].done) g_moved_ms = now_ms();
            g_q[i].done = tr > 0 ? (uint64_t)tr : 0;
            if (len > 0) g_q[i].size = (uint64_t)len;
        }
        pthread_mutex_unlock(&g_mu);
        if (code[0] && !ok_code(code)) {
            failf(it->id, "the PS4 stopped the install (code %s)", code);
            break;
        }
        if (len > 0 && tr >= len) {
            finish(it->id, MQ_DONE, "");
            break;
        }
    }
out:
    if (session) msmb_serve_stop(session);
    __atomic_store_n(&g_needs_helper, 0, __ATOMIC_RELEASE);
    pthread_mutex_lock(&g_mu);
    if (g_uninstalling == it->id) g_uninstalling = 0;
    pthread_mutex_unlock(&g_mu);
    free(r);
}

static void *worker(void *arg) {
    mq_item_t *it = malloc(sizeof *it);
    (void)arg;
    /* Saved shares an older helper left where the file methods read them move to their key folder
     * now, on this thread (never on the helper's start), not when Sources is next opened. */
    msmb_carry_over();
    while (it && !quit_now()) {
        int i, found = 0;
        pthread_mutex_lock(&g_mu);
        load_locked();
        /* Nothing starts on a PS4 that is going into rest mode: it waits for the wake (wake.h). */
        for (i = 0; !g_paused && !wake_falling_asleep() && i < g_n; i++) {
            if (g_q[i].state != MQ_WAITING) continue;
            g_q[i].state = MQ_STARTING;
            g_q[i].err[0] = 0;
            g_q[i].done = 0;
            g_q[i].task = -1;
            *it = g_q[i];
            save_locked();
            found = 1;
            break;
        }
        pthread_mutex_unlock(&g_mu);
        if (!found) {
            nap(g_tick < 500 ? g_tick : 500);
            continue;
        }
        g_moved_ms = now_ms();
        g_installing_now = 1;
        run(it);
        g_installing_now = 0;
    }
    free(it);
    __atomic_store_n(&g_running, 0, __ATOMIC_RELEASE);
    return NULL;
}

int mq_start(void) {
    pthread_attr_t a;
    int rc;
    if (g_started) return 0;
    pthread_mutex_lock(&g_mu);
    load_locked();
    pthread_mutex_unlock(&g_mu);
    __atomic_store_n(&g_quit, 0, __ATOMIC_RELEASE);
    __atomic_store_n(&g_running, 1, __ATOMIC_RELEASE);
    pthread_attr_init(&a);
    pthread_attr_setstacksize(&a, 256 * 1024);
    rc = pthread_create(&g_thread, &a, worker, NULL);
    pthread_attr_destroy(&a);
    if (rc != 0) {
        __atomic_store_n(&g_running, 0, __ATOMIC_RELEASE);
        return -1;
    }
    g_started = 1;
    return 0;
}

void mq_shutdown(void) {
    int waited = 0;
    if (!g_started) return;
    __atomic_store_n(&g_quit, 1, __ATOMIC_RELEASE);
    /* At most 5 s: a call to the installer or a share in flight ends on its own time limit. */
    while (__atomic_load_n(&g_running, __ATOMIC_ACQUIRE) && waited < 5000) {
        usleep(50 * 1000);
        waited += 50;
    }
    if (__atomic_load_n(&g_running, __ATOMIC_ACQUIRE)) return; /* mq_shutdown_wait */
    pthread_join(g_thread, NULL);
    g_started = 0;
}

void mq_shutdown_wait(int ms) {
    int waited = 0;
    if (!g_started) return;
    while (__atomic_load_n(&g_running, __ATOMIC_ACQUIRE) && waited < ms) {
        usleep(50 * 1000);
        waited += 50;
    }
    if (__atomic_load_n(&g_running, __ATOMIC_ACQUIRE)) pthread_detach(g_thread);
    else pthread_join(g_thread, NULL);
    g_started = 0;
}

/* ---- words and rows ---- */
#ifndef MINION_QUEUE_HOST_TEST

/* tmpl with "{name}" replaced by value, raw (not escaped). */
static void fill_raw(const char *tmpl, const char *name, const char *value, char *out, size_t cap) {
    char pat[24];
    const char *at;
    size_t pl;
    snprintf(pat, sizeof pat, "{%s}", name);
    pl = strlen(pat);
    at = strstr(tmpl, pat);
    if (!at) {
        snprintf(out, cap, "%s", tmpl);
        return;
    }
    snprintf(out, cap, "%.*s%s%s", (int)(at - tmpl), tmpl, value, at + pl);
}

int mq_part_text(const mpg_t *pg, const char *err, char *out, size_t cap) {
    static const struct {
        const char *tok, *key, *en;
    } W[] = {
        { "part_missing: ", "pkg_part_missing",
          "A part of this package is missing: {file}. Put all its parts in this folder, then try again." },
        { "part_size: ", "pkg_part_size", "This part doesn't have the size it should: {file}. Copy it again, then try again." },
        { "part_foreign: ", "pkg_part_foreign",
          "{file} is a package of its own, not a part of this one. The part that belongs there is missing." },
        { "cut_short", "install_err_not_a_package", "This isn't a PS4 package, or the copy isn't complete." },
        { "later_part", "pkg_later_part_alone",
          "This file is a later part of a package and can't be installed on its own. Put all the parts in one folder and "
          "install the first one." },
    };
    size_t i;
    for (i = 0; i < sizeof W / sizeof W[0]; i++) {
        if (strncmp(err, W[i].tok, strlen(W[i].tok)) != 0) continue;
        fill_raw(mp_tr(pg, W[i].key, W[i].en), "file", err + strlen(W[i].tok), out, cap);
        return 1;
    }
    return 0;
}

void mq_state_text(const mpg_t *pg, const mq_item_t *it, char *out, size_t cap) {
    char pc[8];
    int paused, unin;
    pthread_mutex_lock(&g_mu);
    paused = g_paused;
    unin = g_uninstalling == it->id;
    pthread_mutex_unlock(&g_mu);
    snprintf(pc, sizeof pc, "%u", mh_percent(it->done, it->size));
    switch (it->state) {
    case MQ_WAITING:
        snprintf(out, cap, "%s", paused ? mp_tr(pg, "minion_queue_paused", "Paused") : mp_tr(pg, "minion_queue_waiting", "Waiting"));
        break;
    case MQ_STARTING:
        snprintf(out, cap, "%s",
                 unin ? mp_tr(pg, "minion_queue_uninstalling", "Removing the copy on the PS4 first")
                      : mp_tr(pg, "minion_queue_starting", "Starting"));
        break;
    case MQ_INSTALLING:
        fill_raw(mp_tr(pg, "minion_queue_installing", "Installing: {percent}%"), "percent", pc, out, cap);
        break;
    case MQ_DONE: snprintf(out, cap, "%s", mp_tr(pg, "minion_queue_done", "Installed")); break;
    case MQ_STOPPED:
        snprintf(out, cap, "%s",
                 !strcmp(it->err, "restart") ? mp_tr(pg, "minion_queue_stopped_restart", "Stopped when the helper stopped")
                                             : mp_tr(pg, "minion_queue_stopped", "Stopped"));
        break;
    default:
        if (!strcmp(it->err, "already_installed"))
            snprintf(out, cap, "%s", mp_tr(pg, "minion_queue_already", "Already installed"));
        else if (!mq_part_text(pg, it->err, out, cap))
            fill_raw(mp_tr(pg, "minion_queue_failed", "Failed: {error}"), "error", it->err, out, cap);
        break;
    }
}

static void act_button(mb_t *b, const mpg_t *pg, uint32_t id, const char *op, const char *key, const char *en,
                       const char *cls) {
    char ids[16];
    const char *f[] = { "id", ids, "op", op, NULL };
    snprintf(ids, sizeof ids, "%u", (unsigned)id);
    mp_post_button(b, pg, "/queue/act", f, mp_tr(pg, key, en), cls);
}

void mq_row_html(mb_t *b, const mpg_t *pg, const mq_item_t *it, int buttons) {
    char text[400], rid[20], href[48];
    mq_state_text(pg, it, text, sizeof text);
    snprintf(rid, sizeof rid, "q-%u", (unsigned)it->id);
    mb_put(b, "<div class=\"row\"><div class=\"grow\"><div class=\"name\">");
    mb_esc(b, it->label[0] ? it->label : it->src);
    mb_put(b, "</div><div class=\"muted\" id=\"s-");
    mb_esc(b, rid);
    mb_put(b, "\">");
    mb_esc(b, text);
    mb_put(b, "</div>");
    if (it->state == MQ_INSTALLING) mp_bar(b, rid, mh_percent(it->done, it->size));
    mb_put(b, "</div>");
    if (buttons) {
        switch (it->state) {
        case MQ_WAITING:
            act_button(b, pg, it->id, "up", "minion_queue_up", "Move up", "alt");
            act_button(b, pg, it->id, "down", "minion_queue_down", "Move down", "alt");
            act_button(b, pg, it->id, "remove", "minion_queue_remove", "Remove", "alt");
            break;
        case MQ_INSTALLING:
            if (it->task >= 0) {
                snprintf(href, sizeof href, "/queue/stop?id=%u", (unsigned)it->id);
                mp_link_button(b, href, mp_tr(pg, "install_cancel", "Stop install"), "bad");
            }
            break;
        case MQ_DONE: act_button(b, pg, it->id, "remove", "minion_queue_remove", "Remove", "alt"); break;
        case MQ_FAILED:
        case MQ_STOPPED:
            if (!strcmp(it->err, "already_installed")) {
                snprintf(href, sizeof href, "/queue/reinstall?id=%u", (unsigned)it->id);
                mp_link_button(b, href, mp_tr(pg, "minion_queue_reinstall", "Uninstall and install again"), "bad");
            } else {
                act_button(b, pg, it->id, "retry", "minion_queue_resume", "Start again", "");
            }
            act_button(b, pg, it->id, "remove", "minion_queue_remove", "Remove", "alt");
            break;
        default: break;
        }
    }
    mb_put(b, "</div>");
}

/* ---- the Queue screen ---- */

static uint32_t id_of(const char *s) {
    unsigned long v = 0;
    int d = 0;
    for (; *s; s++) {
        if (*s < '0' || *s > '9' || ++d > 10) return 0;
        v = v * 10 + (unsigned long)(*s - '0');
    }
    return v <= 0xffffffffUL ? (uint32_t)v : 0;
}

static uint32_t field_id(mpg_t *pg, int form) {
    char s[24];
    if ((form ? mp_form(pg, "id", s, sizeof s) : mp_query(pg, "id", s, sizeof s)) != 1) return 0;
    return id_of(s);
}

static void queue_page(mpg_t *pg) {
    mb_t b;
    char sig[24];
    int n, i, paused = 0, ended = 0, from;
    mq_item_t *q = calloc(MQ_MAX, sizeof *q);
    mb_init(&b);
    n = q ? mq_snapshot(q, MQ_MAX, &paused) : 0;
    mq_sig(sig);
    mb_put(&b, "<p class=\"muted\">");
    mp_t(&b, pg, "minion_queue_intro", "Packages install one after another, also when this page is closed.");
    mb_put(&b, " ");
    mp_t(&b, pg, "minion_queue_helper", "The helper on this PS4 installs them: no computer is needed.");
    mb_put(&b, "</p>");
    if (paused) {
        const char *f[] = { "on", "0", NULL };
        mb_t t;
        mb_init(&t);
        mp_t(&t, pg, "minion_queue_paused_note", "The queue is paused: nothing new starts until you start it again.");
        mp_note(&b, "warn", mb_str(&t));
        mb_free(&t);
        mp_post_button(&b, pg, "/queue/pause", f, mp_tr(pg, "minion_queue_resume", "Start again"), "");
    }
    if (!n) {
        mb_put(&b, "<p class=\"muted\">");
        mp_t(&b, pg, "minion_queue_empty", "Nothing in the queue.");
        mb_put(&b, "</p>");
    }
    for (i = 0; i < n; i++)
        if (finished(q[i].state)) ended++;
    for (from = 0; from < n && finished(q[from].state); from++) {
    }
    from = from > SHOWN_BEFORE ? from - SHOWN_BEFORE : 0;
    if (from > n - SHOWN_MAX) from = n > SHOWN_MAX ? n - SHOWN_MAX : 0;
    for (i = from; i < n && i < from + SHOWN_MAX; i++) mq_row_html(&b, pg, &q[i], 1);
    if (n > SHOWN_MAX) {
        char cnt[40];
        const char *vars[] = { "count", cnt, NULL };
        mb_t t;
        snprintf(cnt, sizeof cnt, "%d", n);
        mb_init(&t);
        mp_tf(&t, pg, "minion_queue_total", "{count} packages in all.", vars);
        mb_put(&b, "<p class=\"muted\">");
        mb_put(&b, mb_str(&t));
        mb_put(&b, "</p>");
        mb_free(&t);
    }
    if (n > ended && !paused) {
        const char *f[] = { "on", "1", NULL };
        mp_post_button(&b, pg, "/queue/pause", f, mp_tr(pg, "minion_queue_pause", "Pause"), "alt");
    }
    if (ended) mp_post_button(&b, pg, "/queue/clear", NULL, mp_tr(pg, "minion_queue_clear", "Clear finished"), "alt");
    free(q);
    mp_page(pg, NAV_QUEUE, mp_tr(pg, "minion_queue_title", "Install queue"), &b, sig);
    mb_free(&b);
}

/* {"sig","items":[{"id":"q-<id>","text","percent"}]}: what minion.js polls. */
static void queue_json(mpg_t *pg) {
    mb_t b;
    char sig[24], text[400];
    int n, i;
    mq_item_t *q = calloc(MQ_MAX, sizeof *q);
    mb_init(&b);
    n = q ? mq_snapshot(q, MQ_MAX, NULL) : 0;
    mq_sig(sig);
    mb_put(&b, "{\"sig\":");
    mb_json(&b, sig);
    mb_put(&b, ",\"items\":[");
    for (i = 0; i < n; i++) {
        mq_state_text(pg, &q[i], text, sizeof text);
        mb_printf(&b, "%s{\"id\":\"q-%u\",\"text\":", i ? "," : "", (unsigned)q[i].id);
        mb_json(&b, text);
        mb_printf(&b, ",\"percent\":%u}", q[i].state == MQ_INSTALLING ? mh_percent(q[i].done, q[i].size) : 0u);
    }
    mb_put(&b, "]}");
    free(q);
    mp_send_json(pg, 200, &b);
    mb_free(&b);
}

static void queue_act(mpg_t *pg) {
    char op[16];
    uint32_t id;
    if (!mp_check(pg)) return;
    id = field_id(pg, 1);
    if (id && mp_form(pg, "op", op, sizeof op) == 1 &&
        (!strcmp(op, "up") || !strcmp(op, "down") || !strcmp(op, "remove") || !strcmp(op, "retry")))
        (void)mq_act(id, op);
    mp_redirect(pg, "/queue");
}

static void queue_pause(mpg_t *pg) {
    char on[4];
    if (!mp_check(pg)) return;
    if (mp_form(pg, "on", on, sizeof on) == 1) mq_pause(on[0] == '1');
    mp_redirect(pg, "/queue");
}

static void queue_clear(mpg_t *pg) {
    if (!mp_check(pg)) return;
    (void)mq_clear();
    mp_redirect(pg, "/queue");
}

static void yes_no(mb_t *b, mpg_t *pg, const char *action, uint32_t id) {
    char ids[16];
    const char *f[] = { "id", ids, NULL };
    snprintf(ids, sizeof ids, "%u", (unsigned)id);
    mp_post_button(b, pg, action, f, mp_tr(pg, "minion_yes", "Yes, do it"), "bad");
    mp_link_button(b, "/queue", mp_tr(pg, "minion_no", "No, go back"), "alt");
}

static void reinstall_ask(mpg_t *pg) {
    mq_item_t it;
    mb_t b, t;
    uint32_t id = field_id(pg, 0);
    if (!id || !mq_get(id, &it) || (it.state != MQ_FAILED && it.state != MQ_STOPPED)) {
        mp_redirect(pg, "/queue");
        return;
    }
    mb_init(&b);
    mb_init(&t);
    {
        const char *vars[] = { "name", it.label, NULL };
        mp_tf(&t, pg, "minion_reinstall_confirm",
              "Uninstall {name} from the PS4 and install this package again? Its save data stays.", vars);
    }
    mp_note(&b, "warn", mb_str(&t));
    yes_no(&b, pg, "/queue/reinstall", id);
    mp_page(pg, NAV_QUEUE, it.label, &b, NULL);
    mb_free(&t);
    mb_free(&b);
}

static void reinstall(mpg_t *pg) {
    uint32_t id;
    if (!mp_check(pg)) return;
    id = field_id(pg, 1);
    if (id) (void)mq_act(id, "reinstall");
    mp_redirect(pg, "/queue");
}

static void stop_ask(mpg_t *pg) {
    mq_item_t it;
    mb_t b, t, title;
    uint32_t id = field_id(pg, 0);
    if (!id || !mq_get(id, &it) || it.state != MQ_INSTALLING || it.task < 0) {
        mp_redirect(pg, "/queue");
        return;
    }
    mb_init(&b);
    mb_init(&t);
    mb_init(&title);
    mp_t(&t, pg, "install_cancel_confirm",
         "The PS4 stops this install and takes it off its download list. What it has installed so far is not kept: "
         "to have the game, install it again.");
    mp_note(&b, "warn", mb_str(&t));
    yes_no(&b, pg, "/queue/stop", id);
    {
        /* The title is raw text (mp_page escapes it). */
        char raw[400];
        const char *tmpl = mp_tr(pg, "install_cancel_title", "Stop installing {name}?");
        const char *at = strstr(tmpl, "{name}");
        if (at) snprintf(raw, sizeof raw, "%.*s%s%s", (int)(at - tmpl), tmpl, it.label, at + 6);
        else snprintf(raw, sizeof raw, "%s", tmpl);
        mb_put(&title, raw);
    }
    mp_page(pg, NAV_QUEUE, mb_str(&title), &b, NULL);
    mb_free(&title);
    mb_free(&t);
    mb_free(&b);
}

static void stop_install(mpg_t *pg) {
    char err[64];
    uint32_t id;
    int rc;
    mb_t t;
    if (!mp_check(pg)) return;
    id = field_id(pg, 1);
    if (!id) {
        mp_redirect(pg, "/queue");
        return;
    }
    rc = mq_stop(id, err, sizeof err);
    if (rc < 0 && !strcmp(err, "not_running")) {
        mp_redirect(pg, "/queue");
        return;
    }
    mb_init(&t);
    if (rc == 0) {
        mp_t(&t, pg, "install_cancelled", "Stopped: this install was cancelled.");
        mp_result(pg, NAV_QUEUE, "ok", mb_str(&t), "/queue");
    } else if (rc == 1) {
        mp_t(&t, pg, "install_cancel_still_listed",
             "Stopped. The PS4 may still list it under Notifications \xe2\x80\xba Downloads: remove it there.");
        mp_result(pg, NAV_QUEUE, "ok", mb_str(&t), "/queue");
    } else if (!strcmp(err, "no_task")) {
        mp_t(&t, pg, "install_cancel_unknown",
             "The helper doesn't know this install any more (it was restarted). Cancel it on the PS4 under "
             "Notifications \xe2\x80\xba Downloads.");
        mp_result(pg, NAV_QUEUE, "warn", mb_str(&t), "/queue");
    } else {
        mp_fail(pg, NAV_QUEUE, err, "/queue");
    }
    mb_free(&t);
}

const mroute_t minion_routes_queue[] = {
    { MR_GET, "/queue", queue_page },
    { MR_GET, "/queue.json", queue_json },
    { MR_POST, "/queue/act", queue_act },
    { MR_POST, "/queue/pause", queue_pause },
    { MR_POST, "/queue/clear", queue_clear },
    { MR_GET, "/queue/reinstall", reinstall_ask },
    { MR_POST, "/queue/reinstall", reinstall },
    { MR_GET, "/queue/stop", stop_ask },
    { MR_POST, "/queue/stop", stop_install },
    { 0, "", NULL },
};

#endif
