/* pkg.install (PS4Upload method 400, MgmtText): package installs through the PS4's background
 * installer (BGFT), the route working PS4 homebrew installers use.
 *
 *   {"op":"probe"}                    -> {ok, available, why}
 *   {"op":"start","path":"/data/x.pkg"} -> {ok:true, task, content_id, title_id, type, size, patch}
 *                                       | {ok:false, err:"refused", code, already_installed}
 *     ("over":"1", here and for start_url: a game the PS4 refuses as already installed is asked
 *      for again as an install over it, see install_over)
 *     A path that is the first of a package in parts (pkg_parts.h) installs all of them as one: they
 *     are served to the installer on this PS4's own address (pkg_serve.h), and "parts" says how many
 *     they are. {ok:false, err: part_missing|part_size|part_foreign, part:"Game_1.pkg"} when they are
 *     not a whole package, parts_busy|parts_failed|parts_unavailable when they could not be served or
 *     the installer cannot be used. {ok:false, err:"later_part", part} for a later one sent alone.
 *   {"op":"check","path"}             -> {ok:true}, or what start would refuse the file with: nothing
 *     is started (asked before a game is uninstalled to be installed again)
 *   {"op":"start_url","url","content_id","type","size","patch"} -> the same as start (Stream & install)
 *   {"op":"uninstall","title_id","what":"game"|"patch"} -> {ok:true, title_id} | {ok:false, err}
 *     (still_there: the PS4 took it, and the game's, or the update's, package was there 15 s later)
 *     (err game_running while that title runs: its files are never taken from under it;
 *      "gone":"1": a game whose files are gone and whose home screen entry stayed, see uninstall)
 *   {"op":"uninstall_addon","title_id","label"} -> {ok:true, title_id, label, path}
 *     | {ok:false, err: bad_request|not_installed|game_running|unavailable|refused|still_there, code}
 *     (one installed add-on, see uninstall_addon; the probe says "addon":true where this helper has it)
 *   {"op":"status","task":n}          -> {ok:true, task, transferred, length, error, rest_sec, preparing}
 *
 * libSceBgft is not linked: it is loaded at run time (/system/common/lib, else /system/priv/lib)
 * and its calls looked up by name, as payload installers do. Init once with a 1 MiB heap. The
 * installer copies and installs on its own: the helper only registers and starts the task, then
 * reads its progress. Every Sony call is bracketed in startup.log. On a PS4 Pro (9.00, 2026-12-08):
 * a 5 GB game installed from /data/pkg in about 40 s; a package already installed answers 0x80990088. */
#include "install.h"

#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

#include "apps.h"
#include "path_policy.h"
#include "pkg_header.h"
#include "pkg_parts.h"
#include "pkg_serve.h"
#include "proc_list.h"
#include "start_trace.h"

int sceKernelLoadStartModule(const char *path, size_t argc, const void *argv, uint32_t flags, void *opt, int *res);
int sceKernelDlsym(int handle, const char *symbol, void **addr);
int sceAppInstUtilInitialize(void);
int sceAppInstUtilAppUnInstall(const char *title_id);
int sceAppInstUtilAppUnInstallPat(const char *title_id);
/* (title_id, addcont_name): one installed add-on, the folder /user/addcont/<title_id>/<addcont_name>.
 * In the SDK's libSceAppInstUtil stubs, linked like the two above. */
int sceAppInstUtilAppUnInstallAddcont(const char *title_id, const char *addcont_name);
int sceAppInstUtilAppExists(const char *title_id, int *exists);

typedef struct bgft_init_params {
    void *heap;
    size_t heap_size;
} bgft_init_params_t;

typedef struct bgft_download_param {
    int user_id;
    int entitlement_type;
    const char *id;
    const char *content_url;
    const char *content_ex_url;
    const char *content_name;
    const char *icon_path;
    const char *sku_id;
    int option;
    const char *playgo_scenario_id;
    const char *release_date;
    const char *package_type;
    const char *package_sub_type;
    unsigned long package_size;
} bgft_download_param_t;

typedef struct bgft_download_param_ex {
    bgft_download_param_t param;
    unsigned int slot;
} bgft_download_param_ex_t;

typedef struct bgft_progress {
    unsigned int bits;
    int error_result;
    unsigned long length;
    unsigned long transferred;
    unsigned long length_total;
    unsigned long transferred_total;
    unsigned int num_index;
    unsigned int num_total;
    unsigned int rest_sec;
    unsigned int rest_sec_total;
    int preparing_percent;
    int local_copy_percent;
} bgft_progress_t;

#define BGFT_OPT_FORCE_UPDATE 0x8
#define BGFT_OPT_DISABLE_CDN_QUERY_PARAM 0x10000
#define BGFT_HEAP (1u << 20)
#define BGFT_TRIES 3
/* sceBgftServiceIntInit's answer when the installer is already started in this process. */
#define BGFT_ALREADY_STARTED ((int)0x80990001u)

static struct {
    pthread_mutex_t mu;
    int state; /* 0 not tried (or worth another try), 1 ready, -1 failed */
    int tries;
    void *heap; /* the installer's, kept over a start that failed */
    char why[96];
    int (*init)(bgft_init_params_t *);
    int (*register_local)(bgft_download_param_ex_t *, int *);
    int (*register_url)(bgft_download_param_t *, int *);     /* may be NULL: stream installs off */
    int (*register_patch)(bgft_download_param_ex_t *, int *); /* may be NULL: patches by URL off */
    int (*start)(int);
    int (*progress)(int, bgft_progress_t *);
    int (*stop)(int);       /* may be NULL: cancel unavailable */
    int (*unregister)(int); /* may be NULL: a stopped task stays listed on the PS4 */
} B = { PTHREAD_MUTEX_INITIALIZER, 0, 0, NULL, "", NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL };

static int reply(uint8_t *out, size_t cap, size_t *out_len, const char *fmt, ...) __attribute__((format(printf, 4, 5)));
static int reply(uint8_t *out, size_t cap, size_t *out_len, const char *fmt, ...) {
    va_list ap;
    int n;
    va_start(ap, fmt);
    n = vsnprintf((char *)out, cap, fmt, ap);
    va_end(ap);
    if (n < 0 || (size_t)n >= cap) return -1;
    *out_len = (size_t)n;
    return 0;
}

static void *sym(int h, const char *name) {
    void *p = NULL;
    if (sceKernelDlsym(h, name, &p) != 0) return NULL;
    return p;
}

int install_sony_busy(void) {
    if (pthread_mutex_trylock(&B.mu) != 0) return 1;
    pthread_mutex_unlock(&B.mu);
    return 0;
}

/* Under B.mu. */
static int bgft_ready(void) {
    static const char *const paths[] = { "/system/common/lib/libSceBgft.sprx", "/system/priv/lib/libSceBgft.sprx" };
    bgft_init_params_t ip;
    int h = -1, rc;
    size_t i;
    if (B.state) return B.state;
    B.state = -1;
    start_trace("SONY appinstutil init begin");
    rc = sceAppInstUtilInitialize();
    start_tracef("SONY appinstutil init end rc=0x%x", (unsigned)rc);
    for (i = 0; i < sizeof paths / sizeof paths[0] && h < 0; i++) {
        start_tracef("SONY load %s begin", paths[i]);
        h = sceKernelLoadStartModule(paths[i], 0, NULL, 0, NULL, NULL);
        start_tracef("SONY load %s end rc=0x%x", paths[i], (unsigned)h);
    }
    if (h < 0) {
        snprintf(B.why, sizeof B.why, "the installer library did not load (0x%x)", (unsigned)h);
        return -1;
    }
    B.init = (int (*)(bgft_init_params_t *))sym(h, "sceBgftServiceIntInit");
    B.register_local = (int (*)(bgft_download_param_ex_t *, int *))sym(h, "sceBgftServiceIntDownloadRegisterTaskByStorageEx");
    B.register_url = (int (*)(bgft_download_param_t *, int *))sym(h, "sceBgftServiceIntDownloadRegisterTask");
    B.register_patch = (int (*)(bgft_download_param_ex_t *, int *))sym(h, "sceBgftServiceIntDebugDownloadRegisterPkg");
    start_tracef("SONY bgft url register %s, patch register %s", B.register_url ? "found" : "MISSING",
                 B.register_patch ? "found" : "MISSING");
    B.start = (int (*)(int))sym(h, "sceBgftServiceDownloadStartTask");
    B.progress = (int (*)(int, bgft_progress_t *))sym(h, "sceBgftServiceDownloadGetProgress");
    B.stop = (int (*)(int))sym(h, "sceBgftServiceDownloadStopTask");
    B.unregister = (int (*)(int))sym(h, "sceBgftServiceIntDownloadUnregisterTask");
    start_tracef("SONY bgft stop %s, unregister %s", B.stop ? "found" : "MISSING", B.unregister ? "found" : "MISSING");
    if (!B.init || !B.register_local || !B.start || !B.progress) {
        snprintf(B.why, sizeof B.why, "the installer library lacks a call (%d%d%d%d)", !!B.init, !!B.register_local,
                 !!B.start, !!B.progress);
        start_tracef("SONY bgft symbols missing: %s", B.why);
        return -1;
    }
    memset(&ip, 0, sizeof ip);
    if (!B.heap) B.heap = malloc(BGFT_HEAP); /* the installer keeps it: never freed */
    ip.heap = B.heap;
    ip.heap_size = BGFT_HEAP;
    /* Either failure can pass: the next install tries again, a few times. */
    B.state = ++B.tries < BGFT_TRIES ? 0 : -1;
    if (!ip.heap) {
        snprintf(B.why, sizeof B.why, "no memory for the installer");
        return -1;
    }
    memset(ip.heap, 0, BGFT_HEAP);
    start_trace("SONY bgft init begin");
    rc = B.init(&ip);
    start_tracef("SONY bgft init end rc=0x%x", (unsigned)rc);
    if (rc == BGFT_ALREADY_STARTED) {
        /* Port 9090 (GoldHEN's loader) runs every payload in one process: a helper sent there after
         * another one finds the installer already started by that one, whose heap it keeps. */
        start_trace("SONY bgft already started in this process: using it");
        free(B.heap);
        B.heap = NULL;
        rc = 0;
    }
    if (rc != 0) {
        snprintf(B.why, sizeof B.why, "the installer did not start (0x%x)", (unsigned)rc);
        return -1;
    }
    B.state = 1;
    return 1;
}

static int read_header(const char *path, pkg_info_t *info) {
    uint8_t buf[PKG_HEADER_NEED];
    ssize_t n;
    int fd = open(path, O_RDONLY | O_NONBLOCK); /* a FIFO there must not hold the call */
    if (fd < 0) return -errno;
    n = pread(fd, buf, sizeof buf, 0);
    close(fd);
    if (n != (ssize_t)sizeof buf) return -EIO;
    return pkg_header_parse(buf, sizeof buf, info) == 0 ? 0 : -EINVAL;
}

/* A task that was registered but refused to start: off the PS4's list, where nothing else here
 * could name it again. B.mu is held. */
static void drop_unstarted(int task, int rc) {
    if (rc == 0 || task < 0 || !B.unregister) return;
    start_tracef("SONY bgft unregister unstarted task %d begin", task);
    rc = B.unregister(task);
    start_tracef("SONY bgft unregister unstarted task %d end rc=0x%x", task, (unsigned)rc);
}

/* Not 0x80990015: that is a download of this package on the PS4's list already, whether the game
 * is there or not. */
static int already_installed(int rc) {
    return (unsigned)rc == 0x80990088u;
}

static int wants_over(const char *body, size_t len) {
    char over[4];
    return apps_json_str(body, len, "over", over, sizeof over) == 0 && over[0] == '1';
}

/* The PS4 refused `p` as already installed (`refused`) and the person asked to install it over the
 * game that is there (a backport that is a whole game): registered again through the call that
 * takes packages over an installed game (updates go that way), with "force update". Nothing is
 * uninstalled. The call missing: the first refusal stands. B.mu is held. */
static int install_over(bgft_download_param_ex_t *p, int refused, int *task) {
    int rc;
    if (!B.register_patch) return refused;
    p->param.option |= BGFT_OPT_FORCE_UPDATE;
    *task = -1;
    start_tracef("SONY bgft register over %s begin", p->param.id);
    rc = B.register_patch(p, task);
    start_tracef("SONY bgft register over end rc=0x%x task=%d", (unsigned)rc, *task);
    if (rc != 0) return rc;
    start_tracef("SONY bgft start task %d begin", *task);
    rc = B.start(*task);
    start_tracef("SONY bgft start task %d end rc=0x%x", *task, (unsigned)rc);
    drop_unstarted(*task, rc);
    return rc;
}

static int start_parts(const char *path, const char *body, size_t len, int check, uint8_t *out, size_t cap, size_t *out_len);

static int task_state(int task);

static int start_local(const char *body, size_t len, int check, uint8_t *out, size_t cap, size_t *out_len) {
    char path[1024], url[1040], name[PKG_PARTS_NAME_MAX];
    pkg_info_t info;
    bgft_download_param_ex_t p;
    struct stat st;
    int32_t user = -1;
    int task = -1, rc;
    if (apps_json_str(body, len, "path", path, sizeof path) != 0 || !path_may_read(path, 0))
        return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"bad_request\"}");
    if ((rc = read_header(path, &info)) != 0 && pkg_parts_bare_later(path)) {
        pkg_parts_safe_name(path, name, sizeof name);
        return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"later_part\",\"part\":\"%s\"}", name);
    }
    if (rc != 0)
        return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"not_a_package\",\"errno\":%d}", -rc);
    if (!info.bgft_type)
        return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"unsupported_type\",\"type\":%u}", (unsigned)info.content_type);
    /* Shorter than its header says: the first of its parts, or a copy that broke off (-2: as before). A
     * whole one named Game.pkg.001 goes the same way, so that the installer gets a name in .pkg. */
    if (stat(path, &st) == 0 && ((uint64_t)st.st_size < info.size || pkg_parts_counted_first(path)) &&
        (rc = start_parts(path, body, len, check, out, cap, out_len)) != -2)
        return rc;
    /* No parts, and it ends before its header says: a download that still runs, or a copy that broke
     * off. The PS4's installer would take it, and fail at the end of the file. */
    if (stat(path, &st) == 0 && (uint64_t)st.st_size < info.size) {
        fprintf(stderr, "[install] cut short: %llu of %llu bytes\n", (unsigned long long)st.st_size,
                (unsigned long long)info.size);
        return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"not_a_package\",\"errno\":%d,\"cut_short\":true}", EIO);
    }
    if (check) return reply(out, cap, out_len, "{\"ok\":true}");
    /* The installer reads /data under its real name. */
    if (strncmp(path, "/data/", 6) == 0) snprintf(url, sizeof url, "/user%s", path);
    else snprintf(url, sizeof url, "%s", path);

    pthread_mutex_lock(&B.mu);
    if (bgft_ready() != 1) {
        pthread_mutex_unlock(&B.mu);
        return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"unavailable\",\"why\":\"%s\"}", B.why);
    }
    if (apps_foreground_user(&user) != 0) user = -1;
    memset(&p, 0, sizeof p);
    p.param.user_id = user > 0 ? user : 0;
    p.param.entitlement_type = 5;
    p.param.id = info.content_id;
    p.param.content_url = url;
    p.param.content_name = info.content_id;
    p.param.icon_path = "";
    p.param.playgo_scenario_id = "0";
    p.param.option = BGFT_OPT_FORCE_UPDATE;
    p.param.package_type = info.bgft_type;
    p.param.package_sub_type = "";
    p.param.package_size = (unsigned long)info.size;
    p.slot = 0;
    start_tracef("SONY bgft register %s (%s, %llu bytes) begin", url, info.bgft_type, (unsigned long long)info.size);
    rc = B.register_local(&p, &task);
    start_tracef("SONY bgft register end rc=0x%x task=%d", (unsigned)rc, task);
    if (rc == 0) {
        start_tracef("SONY bgft start task %d begin", task);
        rc = B.start(task);
        start_tracef("SONY bgft start task %d end rc=0x%x", task, (unsigned)rc);
        drop_unstarted(task, rc);
    }
    if (already_installed(rc) && wants_over(body, len)) rc = install_over(&p, rc, &task);
    pthread_mutex_unlock(&B.mu);
    fprintf(stderr, "[install] %s (%s): rc=0x%x task=%d\n", info.content_id, info.bgft_type, (unsigned)rc, task);
    if (rc != 0)
        return reply(out, cap, out_len,
                     "{\"ok\":false,\"err\":\"refused\",\"code\":\"0x%08x\",\"already_installed\":%s,\"content_id\":\"%s\"}",
                     (unsigned)rc, already_installed(rc) ? "true" : "false",
                     info.content_id);
    /* The PS4 reads the file on its own from here on: Clean Up asks. */
    pkg_serve_set_state(task_state);
    pkg_serve_whole(path, task);
    return reply(out, cap, out_len,
                 "{\"ok\":true,\"task\":%d,\"content_id\":\"%s\",\"title_id\":\"%s\",\"type\":\"%s\",\"size\":%llu,\"patch\":%s}",
                 task, info.content_id, info.title_id, info.bgft_type, (unsigned long long)info.size,
                 info.is_patch ? "true" : "false");
}

/* The installer is given the link `url` to a package (checked by the caller). Its answer, or 0 with
 * its number in *task; -1: it is not available (B.why, or `cannot`). `over`: see install_over. */
static int from_url(const char *url, const char *cid, const char *type, uint64_t size, int patch, int over, int *task,
                    const char **cannot) {
    bgft_download_param_ex_t p;
    int32_t user = -1;
    int rc;
    *cannot = NULL;
    *task = -1;
    pthread_mutex_lock(&B.mu);
    if (bgft_ready() != 1 || !(patch ? (void *)B.register_patch : (void *)B.register_url)) {
        *cannot = B.state == 1 ? "the installer cannot take this from the network" : B.why;
        pthread_mutex_unlock(&B.mu);
        return -1;
    }
    if (apps_foreground_user(&user) != 0) user = -1;
    memset(&p, 0, sizeof p);
    p.param.user_id = user > 0 ? user : 0;
    p.param.entitlement_type = 5;
    p.param.id = cid;
    p.param.content_url = url;
    p.param.content_name = cid;
    p.param.icon_path = "";
    p.param.playgo_scenario_id = "0";
    p.param.option = BGFT_OPT_DISABLE_CDN_QUERY_PARAM;
    p.param.package_type = type;
    p.param.package_sub_type = "";
    p.param.package_size = (unsigned long)size;
    start_tracef("SONY bgft register url %s (%s, %llu bytes, patch %d) begin", url, type, (unsigned long long)size, patch);
    rc = patch ? B.register_patch(&p, task) : B.register_url(&p.param, task);
    start_tracef("SONY bgft register url end rc=0x%x task=%d", (unsigned)rc, *task);
    if (rc == 0) {
        start_tracef("SONY bgft start task %d begin", *task);
        rc = B.start(*task);
        start_tracef("SONY bgft start task %d end rc=0x%x", *task, (unsigned)rc);
        drop_unstarted(*task, rc);
    }
    if (already_installed(rc) && over) rc = install_over(&p, rc, task);
    pthread_mutex_unlock(&B.mu);
    fprintf(stderr, "[install] stream %s (%s): rc=0x%x task=%d\n", cid, type, (unsigned)rc, *task);
    return rc;
}

static int refused(uint8_t *out, size_t cap, size_t *out_len, int rc, const char *cid) {
    return reply(out, cap, out_len,
                 "{\"ok\":false,\"err\":\"refused\",\"code\":\"0x%08x\",\"already_installed\":%s,\"content_id\":\"%s\"}",
                 (unsigned)rc, already_installed(rc) ? "true" : "false", cid);
}

/* {"op":"start_url","url":"http://<computer>:19311/pkg-host/<token>/<content id>.pkg",
 *  "content_id","type":"PS4GD","size":"<bytes>","patch":"0"|"1"}: the engine read the header
 * on the computer and serves the file; the PS4's installer downloads and installs it. */
static int start_url(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len) {
    char url[512], cid[40], type[8], size_s[24], patch_s[4];
    const char *cannot;
    int task, rc, patch;
    if (apps_json_str(body, len, "url", url, sizeof url) != 0 || strncmp(url, "http://", 7) != 0 ||
        apps_json_str(body, len, "content_id", cid, sizeof cid) != 0 || strlen(cid) != 36 ||
        apps_json_str(body, len, "type", type, sizeof type) != 0 ||
        apps_json_str(body, len, "size", size_s, sizeof size_s) != 0)
        return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"bad_request\"}");
    if (strcmp(type, "PS4GD") && strcmp(type, "PS4AC") && strcmp(type, "PS4AL") && strcmp(type, "PS4DP"))
        return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"unsupported_type\"}");
    patch = apps_json_str(body, len, "patch", patch_s, sizeof patch_s) == 0 && patch_s[0] == '1';
    rc = from_url(url, cid, type, strtoul(size_s, NULL, 10), patch, wants_over(body, len), &task, &cannot);
    if (cannot) return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"unavailable\",\"why\":\"%s\"}", cannot);
    if (rc != 0) return refused(out, cap, out_len, rc, cid);
    return reply(out, cap, out_len, "{\"ok\":true,\"task\":%d,\"content_id\":\"%s\"}", task, cid);
}

/* pkg_serve_set_state: how a task of the installer stands, without waiting for its lock. */
static int task_state(int task) {
    bgft_progress_t pr;
    int rc;
    if (pthread_mutex_trylock(&B.mu) != 0) return -1;
    if (B.state != 1) {
        pthread_mutex_unlock(&B.mu);
        return -1;
    }
    memset(&pr, 0, sizeof pr);
    rc = B.progress(task, &pr);
    pthread_mutex_unlock(&B.mu);
    if (rc != 0) return -1; /* it does not know the task (any more): served until nobody reads it */
    return pr.error_result != 0 || (pr.length > 0 && pr.transferred >= pr.length) ? 0 : 1;
}

/* The package whose first part is `path`: found, checked and served without the installer's lock, so
 * no other install waits for a drive. The parts are only read. -2: it has no parts. */
static int start_parts(const char *path, const char *body, size_t len, int check, uint8_t *out, size_t cap, size_t *out_len) {
    uint8_t head[PKG_HEADER_NEED];
    char name[PKG_PARTS_NAME_MAX], url[128], *part;
    const char *why = NULL, *cannot;
    pkg_parts_t *set = pkg_parts_find(path, &why);
    pkg_info_t info;
    uint64_t total;
    uint32_t session;
    unsigned i, n;
    int task, rc, ok = 1;
    if (!set) return -2;
    name[0] = 0;
    why = pkg_parts_check(set, name, sizeof name);
    n = pkg_parts_count(set);
    if (!why && n == 1 && !pkg_parts_counted_first(path)) {
        pkg_parts_free(set);
        return -2;
    }
    if (why) {
        pkg_parts_free(set);
        fprintf(stderr, "[install] parts: %s %s\n", why, name);
        if (!strcmp(why, "read_failed")) return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"not_a_package\",\"errno\":%d}", EIO);
        return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"%s\",\"part\":\"%s\"}", why, name);
    }
    /* Every part under the same rule as the first (none leads into a folder nobody reads). */
    part = malloc(PKG_PARTS_PATH_MAX);
    for (i = 1; i < n && ok; i++)
        ok = part && pkg_parts_path(set, i, part, PKG_PARTS_PATH_MAX) == 0 && path_may_read(part, 0);
    free(part);
    total = pkg_parts_total(set);
    if (!ok || pkg_parts_read(set, 0, head, sizeof head) != 0 || pkg_header_parse(head, sizeof head, &info) != 0 ||
        info.size != total || !info.bgft_type) {
        pkg_parts_free(set);
        return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"%s\"}", ok ? "not_a_package" : "bad_request");
    }
    if (check) {
        pkg_parts_free(set);
        return reply(out, cap, out_len, "{\"ok\":true}");
    }
    pkg_serve_set_state(task_state);
    session = pkg_serve_start(set, info.content_id, url, sizeof url, &why);
    if (!session) return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"parts_%s\"}", why);
    rc = from_url(url, info.content_id, info.bgft_type, total, info.is_patch, wants_over(body, len), &task, &cannot);
    if (rc != 0) {
        pkg_serve_stop(session);
        /* (Not "unavailable": the engine then has another installer take the path, which is one part.) */
        if (cannot) return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"parts_unavailable\",\"why\":\"%s\"}", cannot);
        return refused(out, cap, out_len, rc, info.content_id);
    }
    pkg_serve_task(session, task);
    return reply(out, cap, out_len,
                 "{\"ok\":true,\"task\":%d,\"content_id\":\"%s\",\"title_id\":\"%s\",\"type\":\"%s\",\"size\":%llu,\"patch\":%s,"
                 "\"parts\":%u}",
                 task, info.content_id, info.title_id, info.bgft_type, (unsigned long long)total,
                 info.is_patch ? "true" : "false", n);
}

static int status(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len) {
    char num[16];
    bgft_progress_t pr;
    int task, rc;
    /* {"task":"12"} or {"task":12}: the engine sends a string. */
    if (apps_json_str(body, len, "task", num, sizeof num) != 0)
        return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"bad_request\"}");
    task = atoi(num);
    pthread_mutex_lock(&B.mu);
    if (B.state != 1) {
        pthread_mutex_unlock(&B.mu);
        return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"no_task\"}");
    }
    memset(&pr, 0, sizeof pr);
    rc = B.progress(task, &pr);
    pthread_mutex_unlock(&B.mu);
    if (rc != 0) return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"refused\",\"code\":\"0x%08x\"}", (unsigned)rc);
    /* Over: its parts are served no longer. */
    if (pr.error_result != 0 || (pr.length > 0 && pr.transferred >= pr.length)) pkg_serve_task_over(task);
    return reply(out, cap, out_len,
                 "{\"ok\":true,\"task\":%d,\"transferred\":%lu,\"length\":%lu,\"error\":\"0x%08x\",\"rest_sec\":%u,"
                 "\"preparing\":%d,\"local_copy\":%d}",
                 task, pr.transferred, pr.length, (unsigned)pr.error_result, pr.rest_sec, pr.preparing_percent,
                 pr.local_copy_percent);
}

/* The PS4 answers before a big game's package is off the drive: "uninstalled", with the space still
 * taken. Its package is waited for to go; 0 when one is still there after `wait_ms`. */
#define UNINSTALL_GONE_WAIT_MS 15000
#define UNINSTALL_GONE_STEP_MS 250

int install_pkg_there(const char *tid, int patch) {
    static const char *const roots[] = { "", "/mnt/ext0", "/mnt/ext1" };
    char path[96];
    struct stat st;
    size_t i;
    for (i = 0; i < sizeof roots / sizeof *roots; i++) {
        snprintf(path, sizeof path, patch ? "%s/user/patch/%s/patch.pkg" : "%s/user/app/%s/app.pkg", roots[i], tid);
        if (stat(path, &st) == 0) return 1;
    }
    return 0;
}

static int pkg_goes(const char *tid, int patch, int wait_ms) {
    int waited;
    for (waited = 0; install_pkg_there(tid, patch) && waited < wait_ms; waited += UNINSTALL_GONE_STEP_MS)
        usleep(UNINSTALL_GONE_STEP_MS * 1000);
    if (!install_pkg_there(tid, patch)) return 1;
    fprintf(stderr, "[install] uninstall %s: its %s is still there %d ms after the PS4 took it\n", tid,
            patch ? "update" : "package", waited);
    return 0;
}

/* The wait for the installer's lock can be as long as another install's start: a game opened in that
 * time is seen here, right before it is asked for. B.mu is held; 1: it was let go, and `out` answers. */
static int runs_now(const char *tid, uint8_t *out, size_t cap, size_t *out_len, int *rc) {
    if (proc_title_running(tid) != 1) return 0;
    pthread_mutex_unlock(&B.mu);
    fprintf(stderr, "[install] uninstall %s refused: it is running now\n", tid);
    *rc = reply(out, cap, out_len, "{\"ok\":false,\"err\":\"game_running\"}");
    return 1;
}

/* {"op":"uninstall","title_id":"CUSA12345","what":"game"|"patch"}: the game (with its patch and
 * add-ons, as the home screen's Delete does) or only its patch. "gone":"1" (Health): the caller
 * looked and its files are on no drive, only its entry is left; the installer says that there is no
 * such game, which is no reason to keep the entry. */
static int uninstall(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len) {
    char tid[16], what[8], gone_s[4];
    int rc, exists = 0, patch, gone;
    if (apps_json_str(body, len, "title_id", tid, sizeof tid) != 0 || !apps_title_id_ok(tid))
        return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"bad_request\"}");
    patch = apps_json_str(body, len, "what", what, sizeof what) == 0 && strcmp(what, "patch") == 0;
    gone = apps_json_str(body, len, "gone", gone_s, sizeof gone_s) == 0 && gone_s[0] == '1';
    /* Never from under the running game (the home screen's Delete closes it first; this call
     * does not). A process table that cannot be read: as before. */
    if (proc_title_running(tid) == 1) {
        fprintf(stderr, "[install] uninstall %s refused: it is running\n", tid);
        return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"game_running\"}");
    }
    pthread_mutex_lock(&B.mu);
    if (bgft_ready() != 1) { /* AppInstUtil is initialized there */
        pthread_mutex_unlock(&B.mu);
        return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"unavailable\",\"why\":\"%s\"}", B.why);
    }
    /* An update can be left behind by a game that is gone: the installer then has no such game, and
     * asking about it here refused the only way to remove that update. */
    if (!patch && !gone && sceAppInstUtilAppExists(tid, &exists) == 0 && !exists) {
        pthread_mutex_unlock(&B.mu);
        return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"not_installed\"}");
    }
    if (runs_now(tid, out, cap, out_len, &rc)) return rc;
    start_tracef("SONY uninstall %s %s begin", patch ? "patch of" : "game", tid);
    rc = patch ? sceAppInstUtilAppUnInstallPat(tid) : sceAppInstUtilAppUnInstall(tid);
    start_tracef("SONY uninstall %s end rc=0x%x", tid, (unsigned)rc);
    pthread_mutex_unlock(&B.mu);
    fprintf(stderr, "[install] uninstall %s %s: rc=0x%x\n", patch ? "patch" : "game", tid, (unsigned)rc);
    if (rc != 0) return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"refused\",\"code\":\"0x%08x\"}", (unsigned)rc);
    if (!pkg_goes(tid, patch, UNINSTALL_GONE_WAIT_MS))
        return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"still_there\"}");
    return reply(out, cap, out_len, "{\"ok\":true,\"title_id\":\"%s\"}", tid);
}

/* Where an installed add-on's files are: the internal drive, then the extended ones. */
static const char *const addcont_roots[] = { "/user/addcont", "/mnt/ext0/user/addcont", "/mnt/ext1/user/addcont" };

static int addcont_dir(const char *path) {
    struct stat st;
    return stat(path, &st) == 0 && S_ISDIR(st.st_mode);
}

/* 1 with its folder in `path` when the add-on `label` of `tid` is installed. */
static int addcont_find(const char *tid, const char *label, char *path, size_t cap) {
    size_t i;
    for (i = 0; i < sizeof addcont_roots / sizeof *addcont_roots; i++) {
        int n = snprintf(path, cap, "%s/%s/%s", addcont_roots[i], tid, label);
        if (n > 0 && (size_t)n < cap && addcont_dir(path)) return 1;
    }
    return 0;
}

/* How long the folder of a removed add-on is waited for to go (the PS4 removes it on its own). */
#define ADDCONT_GONE_WAIT_MS 15000
#define ADDCONT_GONE_STEP_MS 250

/* {"op":"uninstall_addon","title_id":"CUSA07211","label":"DLCONE0000000000"}: one installed
 * add-on, as Settings > Storage deletes it, through sceAppInstUtilAppUnInstallAddcont(title_id,
 * label) (`label`: the end of its content id, its folder under /user/addcont/<title_id>). Only an
 * add-on whose folder is there is asked for (not_installed otherwise), never while its game runs,
 * and the call is made the way the game and update ones are (under the installer's lock, with
 * AppInstUtil initialized). Then the folder is waited for to go: still_there after 15 s. Its
 * package files are not touched. Not tested on a PS4 yet. */
static int uninstall_addon(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len) {
    char tid[16], label[24], path[96];
    int rc, waited;
    if (apps_json_str(body, len, "title_id", tid, sizeof tid) != 0 || !apps_title_id_ok(tid) ||
        apps_json_str(body, len, "label", label, sizeof label) != 0 || !apps_addon_label_ok(label))
        return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"bad_request\"}");
    if (!addcont_find(tid, label, path, sizeof path))
        return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"not_installed\"}");
    if (proc_title_running(tid) == 1) {
        fprintf(stderr, "[install] add-on %s/%s refused: its game is running\n", tid, label);
        return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"game_running\"}");
    }
    pthread_mutex_lock(&B.mu);
    if (bgft_ready() != 1) { /* AppInstUtil is initialized there */
        pthread_mutex_unlock(&B.mu);
        return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"unavailable\",\"why\":\"%s\"}", B.why);
    }
    if (runs_now(tid, out, cap, out_len, &rc)) return rc;
    start_tracef("SONY uninstall add-on %s %s begin", tid, label);
    rc = sceAppInstUtilAppUnInstallAddcont(tid, label);
    start_tracef("SONY uninstall add-on %s %s end rc=0x%x", tid, label, (unsigned)rc);
    pthread_mutex_unlock(&B.mu);
    fprintf(stderr, "[install] uninstall add-on %s: rc=0x%x\n", path, (unsigned)rc);
    if (rc != 0) return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"refused\",\"code\":\"0x%08x\"}", (unsigned)rc);
    for (waited = 0; addcont_dir(path) && waited < ADDCONT_GONE_WAIT_MS; waited += ADDCONT_GONE_STEP_MS)
        usleep(ADDCONT_GONE_STEP_MS * 1000);
    if (addcont_dir(path)) {
        fprintf(stderr, "[install] add-on %s: still there %d ms after the PS4 took it\n", path, waited);
        return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"still_there\",\"path\":\"%s\"}", path);
    }
    return reply(out, cap, out_len, "{\"ok\":true,\"title_id\":\"%s\",\"label\":\"%s\",\"path\":\"%s\"}", tid, label, path);
}

/* install.cancel (213) {"task":n}: stops an install the PS4 accepted (one this helper started:
 * the installer has the task only after a start) and takes it off the PS4's download list, as
 * the PS4's own Cancel does. Stop through sceBgftServiceDownloadStopTask, then
 * sceBgftServiceIntDownloadUnregisterTask (only when the stop answered 0); both looked up at run
 * time like the other installer calls, so a firmware without them answers unavailable and nothing
 * is called. Both take the 32-bit task id and return an int, as the OpenOrbis toolchain declares
 * them (include/orbis/Bgft.h: int32_t sceBgftServiceDownloadStopTask(OrbisBgftTaskId),
 * int32_t sceBgftServiceIntDownloadUnregisterTask(OrbisBgftTaskId)), and PS4 package installers
 * call them stop first, then unregister.
 *   -> {ok:true, task, unregistered} | {ok:false, err: bad_request|no_task|unavailable|refused, code} */
int install_cancel_rpc(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len) {
    long long task;
    int rc, rc_un = -1;
    if (apps_json_int(body, len, "task", &task) != 0 || task < 0 || task > 0x7fffffff)
        return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"bad_request\"}");
    pthread_mutex_lock(&B.mu);
    if (B.state != 1) { /* nothing was started through the installer since the helper started */
        pthread_mutex_unlock(&B.mu);
        return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"no_task\"}");
    }
    if (!B.stop) {
        pthread_mutex_unlock(&B.mu);
        return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"unavailable\",\"why\":\"the installer cannot stop a task\"}");
    }
    start_tracef("SONY bgft stop task %lld begin", task);
    rc = B.stop((int)task);
    start_tracef("SONY bgft stop task %lld end rc=0x%x", task, (unsigned)rc);
    if (rc == 0 && B.unregister) {
        start_tracef("SONY bgft unregister task %lld begin", task);
        rc_un = B.unregister((int)task);
        start_tracef("SONY bgft unregister task %lld end rc=0x%x", task, (unsigned)rc_un);
    }
    pthread_mutex_unlock(&B.mu);
    if (rc == 0) pkg_serve_task_over((int)task);
    fprintf(stderr, "[install] cancel task %lld: stop rc=0x%x unregister rc=0x%x\n", task, (unsigned)rc, (unsigned)rc_un);
    if (rc != 0) return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"refused\",\"code\":\"0x%08x\"}", (unsigned)rc);
    return reply(out, cap, out_len, "{\"ok\":true,\"task\":%lld,\"unregistered\":%s}", task, rc_un == 0 ? "true" : "false");
}

int install_rpc(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len) {
    char op[16];
    if (apps_json_str(body, len, "op", op, sizeof op) != 0)
        return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"bad_request\"}");
    if (strcmp(op, "probe") == 0) {
        int ok;
        pthread_mutex_lock(&B.mu);
        ok = bgft_ready() == 1;
        pthread_mutex_unlock(&B.mu);
        /* "addon": this helper has uninstall_addon (an older one leaves it out). */
        return reply(out, cap, out_len, "{\"ok\":true,\"available\":%s,\"why\":\"%s\",\"addon\":true}",
                     ok ? "true" : "false", ok ? "" : B.why);
    }
    if (strcmp(op, "start") == 0) return start_local(body, len, 0, out, cap, out_len);
    if (strcmp(op, "check") == 0) return start_local(body, len, 1, out, cap, out_len);
    if (strcmp(op, "start_url") == 0) return start_url(body, len, out, cap, out_len);
    if (strcmp(op, "uninstall") == 0) return uninstall(body, len, out, cap, out_len);
    if (strcmp(op, "uninstall_addon") == 0) return uninstall_addon(body, len, out, cap, out_len);
    if (strcmp(op, "status") == 0) return status(body, len, out, cap, out_len);
    return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"bad_request\"}");
}
