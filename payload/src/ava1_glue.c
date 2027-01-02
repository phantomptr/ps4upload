/* AVA1 on the PS4 (ava1_glue.h), after PS5Upload's ava1_glue.c.
 *
 * Trust: the identity and paired devices live in /data/ps4upload/ava. The engine that sent this
 * ELF stamps its key (and a launch token) into the ELF's AVA1TRUST slot; that key is added to the
 * peers file, so the launching computer needs no pairing code. Any other device is answered by
 * mesh.c: one on the home network is trusted on first contact, unless the owner turned on "Ask
 * before a new device connects", removed it or blocked it. While nothing is paired yet, pairing by
 * the code shown as a notification also opens by itself for 5 minutes.
 *
 * Methods: the AVA1 core (node.info, pairing.open, the data plane: uploads, downloads, job.copy,
 * job.status/cancel/list/parked/discard, job.run), node.status, node.shutdown, fs.list, fs.stat,
 * fs.mkdir, fs.rename, fs.read, fs.freespace, job.run DELETE, the text methods (apps.h, install.h,
 * proc_list.h, ...), the devices (mesh.h), and play.grant for PS4Upload Play (play_mesh.h, which
 * also reads mesh.hello). Everything
 * else answers ERR_UNKNOWN_METHOD with the cause "unsupported". */
#include "ava1_glue.h"
#include "accounts.h"
#include "np_signin.h"
#include "users_manage.h"
#include "apps.h"
#include "backup.h"
#include "cheats_mem.h"
#include "rp_pair.h"
#include "rp_probe.h"
#include "heap.h"
#include "install.h"
#include "mesh.h"
#include "plog.h"
#include "rpc_fail_log.h"
#include "proc_list.h"
#include "reg_scan.h"
#include "console_hw.h"
#include "shell.h"
#include "sys_log.h"
#include "usb_eject.h"
#include "vpad_ps4.h"
#include "rp_account.h"
#include "play_mesh.h"

#include <errno.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>

#include "ava1_app_gen.h"
#include "ava1_copy.h"
#include "ava1_data.h"
#include "ava1_events.h"
#include "ava1_job.h"
#include "ava1_server.h"
#include "ava1_store.h"
#include "ava1_trust.h"
#include "config.h"
#include "minion_conf.h"
#include "minion_queue.h"
#include "minion_saves.h"
#include "fan.h"
#include "fs_delete.h"
#include "wake.h"
#include "zip_extract.h"
#include "mgmt_fs.h"
#include "net_probe.h"
#include "monocypher.h"
#include "notify.h"
#include "path_hold.h"
#include "path_policy.h"
#include "pkg_serve.h"
#include "room.h"
#include "start_trace.h"
#include "tailnet_node.h"

static glue_cfg_t G;
static int g_data_on;
static uint64_t g_calls;

static uint64_t mono_ms_u(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (uint64_t)ts.tv_sec * 1000u + (uint64_t)ts.tv_nsec / 1000000u;
}

static int may_write(const char *p) {
    int ok = path_may_write(p) && !path_tree_op_refused(p);
    if (ok && path_hold_taken(p)) { /* a delete or an eject would take what is written along */
        fprintf(stderr, "[ava1] write refused, it is being deleted, moved or ejected: %s\n", p);
        return 0;
    }
    if (!ok) fprintf(stderr, "[ava1] write refused: %s\n", p);
    return ok;
}

static int may_read(const char *p, int unsafe_read) { return path_may_read(p, unsafe_read); }

/* 1 same device, 0 crosses, -1 unknown (never "same"): a rename across drives is refused. */
static int same_device(const char *from, const char *to_dir) {
    struct stat a, b;
    if (lstat(from, &a) != 0 || stat(to_dir, &b) != 0) return -1;
    return a.st_dev == b.st_dev ? 1 : 0;
}

/* The paths a listed job uses, copied: nothing is looked up on a drive under the table's lock. */
typedef struct {
    struct {
        char *path;
        int mode;
    } use[3 * AVA1_MAX_JOBS];
    unsigned n;
} used_t;

static void used_add(used_t *u, const char *path, int mode) {
    if (!path[0] || u->n >= sizeof u->use / sizeof u->use[0] || !(u->use[u->n].path = strdup(path))) return;
    u->use[u->n++].mode = mode;
}

static void used_each(ava1_job_t *j, void *ctx) {
    const int kind = j->kind, into = j->staged || (j->flags & AVA1_JF_SINGLE_FILE) ? HOLD_USE : HOLD_INTO;
    if (kind == AVA1_JOB_COPY) {
        if (j->finished && !ava1_copy_ending(j)) return;
        used_add(ctx, j->src, j->copy_move ? HOLD_TAKE : HOLD_USE);
        used_add(ctx, j->root, into);
    } else if (kind == AVA1_JOB_UPLOAD && j->attached && !j->finished && !j->stopping) {
        used_add(ctx, j->root, into); /* (one nobody sends any more may be deleted: that is how it is cleared) */
    } else {
        return;
    }
    if (j->staged) used_add(ctx, j->base, HOLD_USE); /* <root>.ava-part, where it is until it is whole */
}

static void each_use(path_hold_use_fn use, void *ctx) {
    used_t *u = calloc(1, sizeof *u);
    unsigned i;
    if (u) {
        ava1_job_foreach(used_each, u);
        for (i = 0; i < u->n; i++) {
            use(ctx, u->use[i].path, u->use[i].mode);
            free(u->use[i].path);
        }
        free(u);
    }
    pkg_serve_each(use, ctx);
}

/* How long a copy's size may be measured before it begins without (the same folders are listed again for
 * the copy right after, and the app waits). */
#define COPY_MEASURE_MS 3000u

/* job.copy: what it copies and where stay there until it is listed, when used_each tells of it; and the
 * drive keeps its reserve. */
static int job_copy(const uint8_t *body, uint32_t len, uint8_t *out, size_t cap, size_t *out_len) {
    ava1_job_copy_t c;
    ava1_job_t *j;
    struct stat st;
    char *src, *dest, dir[512];
    uint64_t need, total, avail;
    int rc, from = 0, to = 0;
    if (ava1_job_copy_decode(body, len, &c) != 0 || !c.src_len || !c.dest_len || c.src_len > AVA1_MAX_PATH ||
        c.dest_len > AVA1_MAX_PATH)
        return ava1_data_rpc(AVA1_METHOD_JOB_COPY, body, len, out, cap, out_len);
    /* One that is there already, or that goes on after a restart: it has its place. */
    ava1_job_dir(PS4UPLOAD_JOBS_DIR, c.job_id, dir, sizeof dir);
    if ((j = ava1_job_find(c.job_id)) != NULL || stat(dir, &st) == 0) {
        if (j) ava1_job_put(j);
        return ava1_data_rpc(AVA1_METHOD_JOB_COPY, body, len, out, cap, out_len);
    }
    src = calloc(1, (size_t)c.src_len + 1);
    dest = calloc(1, (size_t)c.dest_len + 1);
    if (!src || !dest) {
        rc = mgmt_error(out, cap, out_len, AVA1_ERR_INTERNAL, "out of memory");
        goto done;
    }
    memcpy(src, c.src, c.src_len);
    memcpy(dest, c.dest, c.dest_len);
    if ((to = path_hold(dest, HOLD_USE)) == 0 ||
        (from = path_hold_quiet(src, c.flags & AVA1_JF_MOVE ? HOLD_TAKE : HOLD_USE)) == 0) {
        rc = mgmt_error(out, cap, out_len, AVA1_ERR_BUSY, "fs_copy_in_use");
        goto done;
    }
    /* Only for a new place: what stands there already is replaced file by file, or is what an earlier try left,
     * which AVA1 takes away first; or it is refused for being there. */
    if (lstat(dest, &st) != 0 && may_read(src, 0) && room_of(src, COPY_MEASURE_MS, 0, &need) == 0 && room_on(dest, &total, &avail) == 0 &&
        !room_fits(need, total, avail)) {
        rc = mgmt_error(out, cap, out_len, AVA1_ERR_NO_SPACE, "fs_copy_no_space");
        goto done;
    }
    rc = ava1_data_rpc(AVA1_METHOD_JOB_COPY, body, len, out, cap, out_len);
done:
    path_let_go(from);
    path_let_go(to);
    free(src);
    free(dest);
    return rc;
}

static void on_pair_request(const char *peer_name, uint32_t code) {
    /* The code exists only on this screen: the user types it into the app. Never in the helper's
     * notification list, which other devices can read (notify.h). */
    (void)notify_pair_code(peer_name, code);
}

static void on_log(const char *msg) { PLOG(PLOG_INFO, PLOG_TRANSFER, "%s", msg); }

/* A failed request, on its worker's thread: rpc_fail_log.h says which are worth a line. The words are the
 * library's own (the app knows them: helper_send.rs). */
static void on_rpc_fail(uint16_t method, int status, const char *cause) {
    static rpc_fail_log_t seen = RPC_FAIL_LOG_INIT;
    struct timespec now;
    unsigned skipped;
    if (clock_gettime(CLOCK_MONOTONIC, &now) != 0) now.tv_sec = 0;
    if (!rpc_fail_wants_line(&seen, method, status, cause, (int64_t)now.tv_sec, &skipped)) return;
    if (skipped) fprintf(stderr, "[ava1] the last failure happened %u more times\n", skipped);
    fprintf(stderr, "[ava1] rpc method %u -> status %d, %zu byte cause: %s\n", (unsigned)method, status, strlen(cause), cause);
}

static void on_end(const ava1_end_t *e) {
    char line[320];
    (void)ava1_end_format(e, line, sizeof line);
    fprintf(stderr, "[ava1] connection ended: %s\n", line);
}

static int node_info(uint8_t *out, size_t cap, size_t *out_len) {
    static const char version[] = PS4UPLOAD_VERSION;
    ava1_node_info_t ni;
    ava1_w_t w;
    memset(&ni, 0, sizeof ni);
    ni.version = (const uint8_t *)version;
    ni.version_len = (uint16_t)(sizeof version - 1);
    ni.platform = (const uint8_t *)"ps4";
    ni.platform_len = 3;
    ni.name = (const uint8_t *)"PS4";
    ni.name_len = 3;
    if (G.firmware[0]) {
        ni.has_firmware = 1;
        ni.firmware = (const uint8_t *)G.firmware;
        ni.firmware_len = (uint16_t)strlen(G.firmware);
    }
    ava1_w_init(&w, out, cap);
    if (ava1_node_info_encode(&ni, &w) != 0) return mgmt_error(out, cap, out_len, AVA1_ERR_INTERNAL, "reply truncated");
    *out_len = w.len;
    return AVA1_STATUS_OK;
}

/* node.status: PS5Upload's NodeStatus. `ps5_kernel` (the schema's name) carries the PS4 firmware
 * ("9.00"); the `caps` extension says which console this is, what this helper serves, and in `busy`
 * what runs here that a newer helper in its place would cut off (Minion's work, an extract: no
 * device's own job shows it; a package in parts, which the helper serves to the installer). Only
 * atomics and a lock never held over a drive are read for it: a status never waits for one. */
int sceKernelIsAuthenticNeo(void);

static int node_status(uint8_t *out, size_t cap, size_t *out_len) {
    static const char version[] = PS4UPLOAD_VERSION;
    ava1_node_status_t st;
    ava1_w_t w;
    char caps[256];
    memset(&st, 0, sizeof st);
    st.version = (const uint8_t *)version;
    st.version_len = (uint16_t)(sizeof version - 1);
    st.ps5_kernel = (const uint8_t *)G.firmware;
    st.ps5_kernel_len = (uint16_t)strlen(G.firmware);
    st.instance_id = G.instance_id;
    st.started_at_unix = G.started_at_unix;
    st.command_count = __atomic_load_n(&g_calls, __ATOMIC_RELAXED);
    st.startup_reason = G.startup_reason;
    st.ucred_elevated = (uint8_t)(G.elevated ? 1 : 0);
    st.max_transfer_streams = 4;
    /* model: "pro" on PS4 Pro hardware (sceKernelIsAuthenticNeo), else "ps4" (base or slim). */
    snprintf(caps, sizeof caps, "{\"platform\":\"ps4\",\"fw\":\"%s\",\"data\":%d,\"model\":\"%s\",\"mesh\":1,\"cheats\":1,\"shell\":1,\"minion\":1,"
             "\"busy\":{\"uploads\":0,\"install\":%d,\"extract\":%d,\"saves\":%d,\"queue\":%d}}", G.firmware,
             g_data_on, sceKernelIsAuthenticNeo() ? "pro" : "ps4", mq_needs_helper() || pkg_serve_open() > 0, zip_extract_busy(), ms_busy(), mq_to_do());
    st.has_caps = 1;
    st.caps = (const uint8_t *)caps;
    st.caps_len = (uint16_t)strlen(caps);
    ava1_w_init(&w, out, cap);
    if (ava1_node_status_encode(&st, &w) != 0) return mgmt_error(out, cap, out_len, AVA1_ERR_INTERNAL, "reply truncated");
    *out_len = w.len;
    return AVA1_STATUS_OK;
}

static void *shutdown_main(void *arg) {
    (void)arg;
    usleep(300 * 1000); /* the reply goes out first */
    if (G.request_stop) G.request_stop();
    return NULL;
}

static int node_shutdown(uint8_t *out, size_t cap, size_t *out_len) {
    pthread_t t;
    pthread_attr_t a;
    (void)out;
    (void)cap;
    *out_len = 0;
    pthread_attr_init(&a);
    pthread_attr_setdetachstate(&a, PTHREAD_CREATE_DETACHED);
    if (pthread_create(&t, &a, shutdown_main, NULL) != 0) {
        pthread_attr_destroy(&a);
        return mgmt_error(out, cap, out_len, AVA1_ERR_INTERNAL, "no thread for the shutdown");
    }
    pthread_attr_destroy(&a);
    start_trace_stopping();
    start_trace("SHUTDOWN requested over AVA1");
    return AVA1_STATUS_OK;
}

/* log.level (197, MgmtText): {level, cats, until_s} sets, an empty body reads; the answer is the
 * setting now, {ok, level, cats, until_s} (plog.h). A bad body answers {ok:false} and changes nothing. */
static int log_level(const uint8_t *body, uint32_t body_len, uint8_t *out, size_t cap, size_t *out_len) {
    char now_s[512], before[512];
    uint64_t now = plog_now_s();
    int n, had;
    if (body_len > 2048u) return mgmt_error(out, cap, out_len, AVA1_ERR_PROTOCOL, "bad_request");
    if (body_len > 0) {
        had = plog_describe(before, sizeof before, now);
        if (plog_apply((const char *)body, body_len, now) != 0) {
            static const char bad[] = "{\"ok\":false,\"err\":\"bad_request\"}";
            if (cap < sizeof bad - 1) return mgmt_error(out, cap, out_len, AVA1_ERR_INTERNAL, "internal");
            memcpy(out, bad, sizeof bad - 1);
            *out_len = sizeof bad - 1;
            return AVA1_STATUS_OK;
        }
        n = plog_describe(now_s, sizeof now_s, now);
        if (n > 0 && (had <= 0 || strcmp(before, now_s) != 0)) fprintf(stderr, "[log] levels now %s\n", now_s);
    }
    n = plog_describe(now_s, sizeof now_s, now);
    if (n < 0 || (size_t)n > cap) return mgmt_error(out, cap, out_len, AVA1_ERR_INTERNAL, "internal");
    memcpy(out, now_s, (size_t)n);
    *out_len = (size_t)n;
    return AVA1_STATUS_OK;
}

/* reg.read (208): read-only registry reads (reg_scan.h); the answer is always JSON. */
static int reg_read(const uint8_t *body, uint32_t body_len, uint8_t *out, size_t cap, size_t *out_len) {
    int n;
    if (body_len > REG_SCAN_REQ_MAX) return mgmt_error(out, cap, out_len, AVA1_ERR_PROTOCOL, "bad_request");
    n = reg_scan_json(reg_scan_console_ops(), (const char *)body, body_len, (char *)out,
                      cap < REG_SCAN_OUT_MAX ? cap : REG_SCAN_OUT_MAX);
    if (n <= 0) return mgmt_error(out, cap, out_len, AVA1_ERR_INTERNAL, "internal");
    *out_len = (size_t)n;
    return AVA1_STATUS_OK;
}

/* The sessions the AVA1 server holds now, for play_mesh.h. */
static int online_hook(play_mesh_online_t *out, int max) {
    ava1_online_t on[16];
    int n, i;
    if (max > 16) max = 16;
    n = ava1_server_online(on, max);
    for (i = 0; i < n; i++) {
        memcpy(out[i].key, on[i].key, 32);
        out[i].ip = on[i].ip;
        memcpy(out[i].name, on[i].name, sizeof out[i].name);
        out[i].name[sizeof out[i].name - 1] = 0;
    }
    return n;
}

/* The same for mesh.h. */
static int mesh_online_hook(mesh_online_t *out, int max) {
    ava1_online_t on[16];
    int n, i;
    if (max > 16) max = 16;
    n = ava1_server_online(on, max);
    for (i = 0; i < n; i++) {
        memcpy(out[i].key, on[i].key, 32);
        out[i].ip = on[i].ip;
        memcpy(out[i].name, on[i].name, sizeof out[i].name);
        out[i].name[sizeof out[i].name - 1] = 0;
    }
    return n;
}

/* A device asks to connect: said on the TV too (while pairing is open the TV shows its code). */
static void mesh_asked_hook(const char *name) {
    if (ava1_server_pairing_open()) return;
    notifyf("PS4Upload: %s wants to connect. Allow it in PS4Upload on a device already connected.", name);
}

static const mesh_hooks_t MESH_HOOKS = { mesh_online_hook, ava1_server_forget, mesh_wall_ms, NULL, mesh_asked_hook };

/* Where the calling device's session comes from (network order), 0 when not found. */
static uint32_t caller_ip(const uint8_t key[32]) {
    ava1_online_t on[16];
    int n = ava1_server_online(on, 16), i;
    for (i = 0; i < n; i++)
        if (memcmp(on[i].key, key, 32) == 0) return on[i].ip;
    return 0;
}

/* play.grant (204), MgmtText: a JSON body in, a JSON answer out. */
static int play_rpc(const uint8_t *body, uint32_t body_len, uint8_t *out, size_t cap, size_t *out_len) {
    const uint8_t *peer = ava1_server_rpc_peer();
    int n;
    if (!peer) return mgmt_error(out, cap, out_len, AVA1_ERR_INTERNAL, "no caller");
    if (body_len > PLAY_MESH_REQ_MAX) return mgmt_error(out, cap, out_len, AVA1_ERR_PROTOCOL, "bad_request");
    n = play_mesh_grant_json(peer, caller_ip(peer), (const char *)body, body_len, mono_ms_u(), (char *)out, cap);
    if (n < 0) return mgmt_error(out, cap, out_len, AVA1_ERR_INTERNAL, "internal");
    *out_len = (size_t)n;
    return AVA1_STATUS_OK;
}

/* mesh.hello .. mesh.announce (173..181), MgmtText (mesh.h). */
static int mesh_rpc(uint16_t method, const uint8_t *body, uint32_t body_len, uint8_t *out, size_t cap, size_t *out_len) {
    const uint8_t *peer = ava1_server_rpc_peer();
    int which, n;
    if (!peer) return mgmt_error(out, cap, out_len, AVA1_ERR_INTERNAL, "no caller");
    switch (method) {
    case AVA1_METHOD_MESH_HELLO: which = MESH_HELLO; break;
    case AVA1_METHOD_MESH_STATE: which = MESH_STATE; break;
    case AVA1_METHOD_MESH_ACTIVITY: which = MESH_ACTIVITY; break;
    case AVA1_METHOD_MESH_LOCK: which = MESH_LOCK; break;
    case AVA1_METHOD_MESH_DEVICE: which = MESH_DEVICE; break;
    case AVA1_METHOD_MESH_SETTINGS: which = MESH_SETTINGS; break;
    case AVA1_METHOD_MESH_DOC_GET: which = MESH_DOC_GET; break;
    case AVA1_METHOD_MESH_DOC_PUT: which = MESH_DOC_PUT; break;
    default: which = MESH_ANNOUNCE; break;
    }
    /* PS4Upload Play's part of the hello (where the app reaches this engine); the answer is mesh.c's. */
    if (which == MESH_HELLO && body_len <= PLAY_MESH_REQ_MAX)
        (void)play_mesh_hello_json(peer, (const char *)body, body_len, mono_ms_u(), PS4UPLOAD_VERSION, (char *)out, cap);
    n = mesh_call(which, peer, (const char *)body, body_len, (char *)out, cap);
    if (n < 0) return mgmt_error(out, cap, out_len, AVA1_ERR_INTERNAL, "internal");
    *out_len = (size_t)n;
    return AVA1_STATUS_OK;
}

/* An apps.c handler's -1 (the reply did not fit) as an AVA1 error. */
static int text_rc(int rc, uint8_t *out, size_t cap, size_t *out_len) {
    if (rc != 0) return mgmt_error(out, cap, out_len, AVA1_ERR_INTERNAL, "internal");
    return AVA1_STATUS_OK;
}

/* What is still answered while the PS4 goes into rest mode (wake.h): who this is, how it is, its own
 * stop, what devices keep each other told with, and what carries on, ends or finishes something that
 * runs: a folder being restored file by file, or a copy whose connection was lost and that is sent
 * again under its id, must not be cut in half by this. Nothing that starts or looks for something. */
static int answers_falling_asleep(uint16_t method, const uint8_t *body, uint32_t body_len) {
    const uint8_t *id = NULL;
    ava1_job_copy_t copy;
    ava1_job_run_t run;
    ava1_job_t *j;
    switch (method) {
    case AVA1_METHOD_JOB_STATUS:
    case AVA1_METHOD_JOB_CANCEL:
    case AVA1_METHOD_JOB_LIST:
    case AVA1_METHOD_JOB_PARKED:
    case AVA1_METHOD_JOB_DISCARD:
    case AVA1_METHOD_FS_WRITE:
    case AVA1_METHOD_FS_MKDIR:
    case AVA1_METHOD_FS_RENAME:
    case AVA1_METHOD_INSTALL_CANCEL:
    case AVA1_METHOD_RP_CANCEL:
    case AVA1_METHOD_MESH_LOCK:
    case AVA1_METHOD_NODE_INFO:
    case AVA1_METHOD_NODE_STATUS:
    case AVA1_METHOD_NODE_SHUTDOWN:
    case AVA1_METHOD_TIME_GET:
    case AVA1_METHOD_MESH_HELLO:
    case AVA1_METHOD_MESH_STATE: return 1;
    case AVA1_METHOD_JOB_COPY:
        if (g_data_on && ava1_job_copy_decode(body, body_len, &copy) == 0) id = copy.job_id;
        break;
    case AVA1_METHOD_JOB_RUN:
        if (g_data_on && ava1_job_run_decode(body, body_len, &run) == 0) id = run.job_id;
        break;
    default: return 0;
    }
    j = id ? ava1_job_find(id) : NULL;
    if (!j) return 0;
    ava1_job_put(j);
    return 1;
}

static int rpc(uint16_t method, const uint8_t *body, uint32_t body_len, uint8_t *out, size_t cap, size_t *out_len) {
    __atomic_add_fetch(&g_calls, 1, __ATOMIC_RELAXED);
    PLOG(PLOG_TRACE, PLOG_API, "method %u, %u-byte body", (unsigned)method, (unsigned)body_len);
    if (wake_falling_asleep() && !answers_falling_asleep(method, body, body_len)) {
        PLOG(PLOG_DEBUG, PLOG_API, "method %u refused: the PS4 is going into rest mode or turning off", (unsigned)method);
        return mgmt_error(out, cap, out_len, AVA1_ERR_BUSY, "falling_asleep");
    }
    /* The data plane first: its methods (job.*, disk.calibrate, c2c.*) win. -1: not one of them. */
    if (g_data_on) {
        int rc = method == AVA1_METHOD_JOB_COPY ? job_copy(body, body_len, out, cap, out_len)
                                                : ava1_data_rpc(method, body, body_len, out, cap, out_len);
        if (rc != -1) return rc;
    }
    switch (method) {
    case AVA1_METHOD_NODE_INFO: return node_info(out, cap, out_len);
    case AVA1_METHOD_NODE_STATUS: return node_status(out, cap, out_len);
    case AVA1_METHOD_NODE_SHUTDOWN: return node_shutdown(out, cap, out_len);
    case AVA1_METHOD_FS_LIST: return mgmt_fs_list(body, body_len, out, cap, out_len);
    case AVA1_METHOD_FS_STAT: return mgmt_fs_stat(body, body_len, out, cap, out_len);
    case AVA1_METHOD_FS_MKDIR: return mgmt_fs_mkdir(body, body_len, out, cap, out_len);
    case AVA1_METHOD_FS_RENAME: return mgmt_fs_rename(body, body_len, out, cap, out_len);
    case AVA1_METHOD_FS_READ: return mgmt_fs_read(body, body_len, out, cap, out_len);
    case AVA1_METHOD_FS_FREESPACE: return mgmt_fs_freespace(body, body_len, out, cap, out_len);
    case AVA1_METHOD_FS_CHMOD: return mgmt_fs_chmod(body, body_len, out, cap, out_len);
    case AVA1_METHOD_FS_WRITE: return mgmt_fs_write(body, body_len, out, cap, out_len);
    case AVA1_METHOD_LOG_LEVEL: return log_level(body, body_len, out, cap, out_len);
    case AVA1_METHOD_APP_LAUNCH: return text_rc(apps_launch((const char *)body, body_len, out, cap, out_len), out, cap, out_len);
    case AVA1_METHOD_APP_LIFECYCLE:
        return text_rc(apps_lifecycle((const char *)body, body_len, out, cap, out_len), out, cap, out_len);
    case AVA1_METHOD_NET_REACH: {
        size_t n = net_probe_reach((const char *)body, body_len, (char *)out, cap);
        if (n == 0) return mgmt_error(out, cap, out_len, AVA1_ERR_INTERNAL, "internal");
        *out_len = n;
        return AVA1_STATUS_OK;
    }
    case AVA1_METHOD_PKG_INSTALL: return text_rc(install_rpc((const char *)body, body_len, out, cap, out_len), out, cap, out_len);
    case AVA1_METHOD_HW_TEMPS: return text_rc(apps_temps(out, cap, out_len), out, cap, out_len);
    case AVA1_METHOD_HW_INFO: return text_rc(apps_hw_info(out, cap, out_len), out, cap, out_len);
    case AVA1_METHOD_RP_READINESS: return text_rc(rp_readiness(out, cap, out_len), out, cap, out_len);
    case AVA1_METHOD_RP_REQUEST:
        return text_rc(rp_request_rpc((const char *)body, body_len, out, cap, out_len), out, cap, out_len);
    case AVA1_METHOD_RP_CANCEL:
        return text_rc(rp_cancel_rpc((const char *)body, body_len, out, cap, out_len), out, cap, out_len);
    case AVA1_METHOD_RP_STATUS:
        return text_rc(rp_status_rpc((const char *)body, body_len, out, cap, out_len), out, cap, out_len);
    case AVA1_METHOD_CHEATS_STATUS: return text_rc(cheats_status_rpc(out, cap, out_len), out, cap, out_len);
    case AVA1_METHOD_CHEATS_TOGGLE:
        return text_rc(cheats_toggle_rpc((const char *)body, body_len, out, cap, out_len), out, cap, out_len);
    case AVA1_METHOD_FS_VOLUMES: return text_rc(apps_volumes(out, cap, out_len), out, cap, out_len);
    case AVA1_METHOD_POWER_CONTROL: return text_rc(apps_power((const char *)body, body_len, out, cap, out_len), out, cap, out_len);
    case AVA1_METHOD_PROC_LIST: return text_rc(proc_list_rpc(out, cap, out_len), out, cap, out_len);
    case AVA1_METHOD_PROC_KILL: return text_rc(proc_kill_rpc((const char *)body, body_len, out, cap, out_len), out, cap, out_len);
    case AVA1_METHOD_NET_PORTS: return text_rc(net_ports_rpc((const char *)body, body_len, out, cap, out_len), out, cap, out_len);
    case AVA1_METHOD_TOAST_SEND: return text_rc(notify_toast_rpc((const char *)body, body_len, out, cap, out_len), out, cap, out_len);
    case AVA1_METHOD_NOTIF_LIST: return text_rc(notify_list_rpc((const char *)body, body_len, out, cap, out_len), out, cap, out_len);
    case AVA1_METHOD_NOTIF_CLEAR: return text_rc(notify_clear_rpc(out, cap, out_len), out, cap, out_len);
    case AVA1_METHOD_INSTALL_CANCEL:
        return text_rc(install_cancel_rpc((const char *)body, body_len, out, cap, out_len), out, cap, out_len);
    case AVA1_METHOD_REG_READ: return reg_read(body, body_len, out, cap, out_len);
    case AVA1_METHOD_USER_LIST: return text_rc(acc_users_rpc(out, cap, out_len), out, cap, out_len);
    case AVA1_METHOD_PROFILE_ACTIVATE:
        return text_rc(acc_activate_rpc((const char *)body, body_len, out, cap, out_len), out, cap, out_len);
    case AVA1_METHOD_PROFILE_NP_STATE:
        return text_rc(np_state_rpc((const char *)body, body_len, out, cap, out_len), out, cap, out_len);
    case AVA1_METHOD_PROFILE_NP_BACKUP:
        return text_rc(np_backup_rpc((const char *)body, body_len, out, cap, out_len), out, cap, out_len);
    case AVA1_METHOD_PROFILE_NP_RESTORE:
        return text_rc(np_restore_rpc((const char *)body, body_len, out, cap, out_len), out, cap, out_len);
    case AVA1_METHOD_PROFILE_SET_LOCAL_USERNAME:
        return text_rc(um_rename_rpc((const char *)body, body_len, out, cap, out_len), out, cap, out_len);
    case AVA1_METHOD_USER_DELETE:
        return text_rc(um_delete_rpc((const char *)body, body_len, out, cap, out_len), out, cap, out_len);
    case AVA1_METHOD_PROFILE_APPLY_AVATAR:
        return text_rc(um_avatar_rpc((const char *)body, body_len, out, cap, out_len), out, cap, out_len);
    case AVA1_METHOD_LOG_SYSLOG: return sys_log_syslog_rpc((const char *)body, body_len, out, cap, out_len);
    case AVA1_METHOD_LOG_KLOG: return sys_log_klog_rpc((const char *)body, body_len, out, cap, out_len);
    case AVA1_METHOD_TIME_GET: return sys_time_get_rpc(out, cap, out_len);
    case AVA1_METHOD_HW_FAN_THRESHOLD:
        return text_rc(fan_threshold_rpc((const char *)body, body_len, out, cap, out_len), out, cap, out_len);
    case AVA1_METHOD_NET_INTERFACES: return text_rc(net_interfaces_rpc(out, cap, out_len), out, cap, out_len);
    case AVA1_METHOD_POWER_TELEMETRY: return text_rc(power_telemetry_rpc(out, cap, out_len), out, cap, out_len);
    case AVA1_METHOD_TIME_SET: return text_rc(time_set_rpc((const char *)body, body_len, out, cap, out_len), out, cap, out_len);
    case AVA1_METHOD_PERIPH_CONTROL: return text_rc(periph_rpc((const char *)body, body_len, out, cap, out_len), out, cap, out_len);
    case AVA1_METHOD_SHELL_EXEC: return text_rc(shell_rpc((const char *)body, body_len, out, cap, out_len), out, cap, out_len);
    case AVA1_METHOD_MESH_HELLO:
    case AVA1_METHOD_MESH_STATE:
    case AVA1_METHOD_MESH_ACTIVITY:
    case AVA1_METHOD_MESH_LOCK:
    case AVA1_METHOD_MESH_DEVICE:
    case AVA1_METHOD_MESH_SETTINGS:
    case AVA1_METHOD_MESH_DOC_GET:
    case AVA1_METHOD_MESH_DOC_PUT:
    case AVA1_METHOD_MESH_ANNOUNCE: return mesh_rpc(method, body, body_len, out, cap, out_len);
    case AVA1_METHOD_TAILNET: {
        int n;
        if (body_len > TAILNET_REQ_MAX) return mgmt_error(out, cap, out_len, AVA1_ERR_PROTOCOL, "bad_request");
        n = tailnet_node_call((const char *)body, body_len, (char *)out, cap);
        if (n <= 0) return mgmt_error(out, cap, out_len, AVA1_ERR_INTERNAL, "internal");
        *out_len = (size_t)n;
        return AVA1_STATUS_OK;
    }
    case AVA1_METHOD_PLAY_GRANT: return play_rpc(body, body_len, out, cap, out_len);
    case AVA1_METHOD_BACKUP_LIST:
        return text_rc(backup_list_rpc((const char *)body, body_len, out, cap, out_len), out, cap, out_len);
    case AVA1_METHOD_BACKUP_DELETE:
        return text_rc(backup_delete_rpc((const char *)body, body_len, out, cap, out_len), out, cap, out_len);
    case AVA1_METHOD_MINION_TILE: return text_rc(minion_tile_rpc((const char *)body, body_len, out, cap, out_len), out, cap, out_len);
    case AVA1_METHOD_USB_EJECT: return text_rc(usb_eject_rpc((const char *)body, body_len, out, cap, out_len), out, cap, out_len);
    case AVA1_METHOD_VPAD_OPEN:
    case AVA1_METHOD_VPAD_STATE:
    case AVA1_METHOD_VPAD_STATES:
    case AVA1_METHOD_VPAD_HB:
    case AVA1_METHOD_VPAD_CLOSE:
    case AVA1_METHOD_VPAD_OUTPUT:
    case AVA1_METHOD_VPAD_STATUS:
        return text_rc(vpad_rpc(method, (const char *)body, body_len, out, cap, out_len), out, cap, out_len);
    default: return mgmt_error(out, cap, out_len, AVA1_ERR_UNKNOWN_METHOD, "unsupported");
    }
}

/* The engine that sent this ELF: trusted, and proven to in each Welcome by its launch token. */
static void trust_launcher(ava1_server_cfg_t *cfg) {
    uint8_t launcher[32], token[16];
    ava1_peers_t *peers;
    if (ava1_trust_slot_key(launcher) != 0) {
        start_trace("TRUST no launcher key stamped: pairing by code only");
        return;
    }
    if (!(peers = malloc(sizeof *peers))) { /* a few KB: not on this stack */
        on_log("ava1: launcher not trusted: out of memory");
        return;
    }
    if (ava1_peers_load(peers, cfg->peers_path) != 0)
        on_log("ava1: launcher not trusted: the peers file could not be read");
    else if (!ava1_peers_contains(peers, launcher) &&
             ava1_peers_add(peers, launcher, "launcher", (uint64_t)time(NULL), cfg->peers_path) != 0)
        on_log("ava1: launcher not trusted: cannot write " PS4UPLOAD_AVA1_DIR "/peers");
    else
        start_trace("TRUST launcher key trusted");
    free(peers);
    if (ava1_trust_slot_token(token) == 0) {
        cfg->has_launch = 1;
        memcpy(cfg->launch_key, launcher, 32);
        memcpy(cfg->launch_token, token, 16);
        crypto_wipe(token, sizeof token);
    }
}

/* Credit (bytes in flight across all jobs): a quarter of the helper's pool (heap.h), between 4 and
 * 32 MiB. Each in-flight lane frame is a pool buffer of up to a few MiB. */
static uint64_t credit_for_heap(unsigned heap_mib) {
    uint64_t c = (uint64_t)heap_mib / 4;
    if (c < 4) c = 4;
    if (c > 32) c = 32;
    return c << 20;
}

static void start_data_layer(ava1_server_cfg_t *cfg) {
    ava1_data_cfg_t dc;
    int rc;
    memset(&dc, 0, sizeof dc);
    /* The app sends a file's first 4 MiB in one piece, once it has all of it: from a file server
     * with 0.1 MB/s that takes 40 s, and so does an app that signs in to a server again and again.
     * AVA1's own 36 s ended such uploads. A connection that is gone is noticed in 12 s as before. */
    dc.progress_ms = 180000;
    snprintf(dc.jobs_dir, sizeof dc.jobs_dir, "%s", PS4UPLOAD_JOBS_DIR);
    dc.may_write = may_write;
    dc.may_read = may_read;
    dc.refuse_link = path_tree_op_refused;
    dc.same_device = same_device;
    {
        unsigned pool = heap_init(); /* main made it already: this is its size */
        dc.budget = credit_for_heap(pool);
        dc.workers_max = 4; /* the PS4 has few cores to give a payload */
        start_tracef("MEM pool %u MiB: credit %llu MiB, workers <= %u", pool,
                     (unsigned long long)(dc.budget >> 20), (unsigned)dc.workers_max);
    }
    if (mkdir(PS4UPLOAD_JOBS_DIR, 0777) != 0 && errno != EEXIST) {
        start_tracef("DATA no jobs folder (errno %d): transfers are unavailable", errno);
        return;
    }
    ava1_events_set_path(PS4UPLOAD_EVENTS_LOG);
    ava1_log_event("payload start: data layer up");
    rc = ava1_jobs_gc(PS4UPLOAD_JOBS_DIR, (int64_t)time(NULL), 7 * 86400);
    if (rc < 0) start_tracef("DATA idle-job GC failed (%d); starting anyway", rc);
    if ((rc = ava1_data_start(&dc)) != 0) {
        start_tracef("DATA did not start (%d): transfers are unavailable", rc);
        return;
    }
    cfg->data = ava1_data_hooks();
    cfg->caps = AVA1_CAP_DATA_PLANE | AVA1_CAP_SHARED_JOBS | AVA1_CAP_READBACK | AVA1_CAP_JOB_RECOVERY;
    g_data_on = 1;
    path_hold_set_jobs(each_use);
    fs_delete_register(); /* job.run DELETE */
    backup_register();      /* job.run BACKUP_SNAPSHOT, BACKUP_RESTORE (backup.h) */
    zip_extract_register(); /* job.run ARCHIVE_EXTRACT (a .zip on the PS4) */
    start_trace("DATA layer up");
}

/* A new device: from the home network, or through this console's own Tailscale. */
static int admit_new(const uint8_t key[32], const char *name, uint32_t ip) {
    return tailnet_node_let_in(ip) ? mesh_admit_tailnet(key, name, ip) : mesh_admit(key, name, ip);
}

int ava1_payload_start(const glue_cfg_t *gc) {
    ava1_server_cfg_t cfg;
    int rc;
    G = *gc;
    memset(&cfg, 0, sizeof cfg);
    if (mkdir(PS4UPLOAD_AVA1_DIR, 0700) != 0 && errno != EEXIST) return -errno;
    if (ava1_identity_load_or_create(PS4UPLOAD_AVA1_DIR "/identity", &cfg.identity) != 0) return -EIO;
    snprintf(cfg.peers_path, sizeof cfg.peers_path, "%s", PS4UPLOAD_AVA1_DIR "/peers");
    snprintf(cfg.name, sizeof cfg.name, "%s", "PS4");
    cfg.port = PS4UPLOAD_AVA1_PORT;
    cfg.ping_every_ms = 2000;
    cfg.dead_after_ms = 12000;
    cfg.handshake_ms = 10000;
    cfg.pairing_window_s = 300; /* only while nothing is paired (the library's rule) */
    cfg.on_pair_request = on_pair_request;
    /* Who may connect (mesh.h). The launcher stays trusted through its slot below. */
    if (mesh_start(PS4UPLOAD_MESH_DIR, &MESH_HOOKS, PS4UPLOAD_VERSION) != 0)
        start_trace("MESH no folder: the device list is kept in memory only");
    cfg.admit_new = admit_new;
    cfg.refused = mesh_refused;
    cfg.rpc = rpc;
    cfg.on_rpc_fail = on_rpc_fail;
    cfg.log = on_log;
    cfg.on_end = on_end;
    start_data_layer(&cfg);
    cfg.caps |= AVA1_CAP_MGMT;
    trust_launcher(&cfg);
    play_mesh_set_online(online_hook);
    rc = ava1_server_start(&cfg);
    /* The server keeps its own copy: no private key left on this stack. */
    crypto_wipe(&cfg.identity, sizeof cfg.identity);
    crypto_wipe(cfg.launch_token, sizeof cfg.launch_token);
    return rc;
}

static long long mono_ms(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (long long)ts.tv_sec * 1000 + ts.tv_nsec / 1000000;
}

static void working_each(ava1_job_t *j, void *ctx) {
    const int kind = j->kind;
    if (kind == AVA1_JOB_COPY ? j->finished && !ava1_copy_ending(j) : j->finished || j->stopping) return;
    /* an upload or download nobody sends any more waits to be taken up again: no work */
    if ((kind == AVA1_JOB_UPLOAD || kind == AVA1_JOB_DOWNLOAD) && !j->attached) return;
    *(int *)ctx = 1;
}

int ava1_payload_working(void) {
    int yes = pkg_serve_moving() || ms_busy(); /* (Minion's queue knows itself whether its install goes on) */
    if (!yes && g_data_on) ava1_job_foreach(working_each, &yes);
    return yes;
}

int ava1_payload_sony_busy(void) { return apps_sony_busy() || install_sony_busy(); }

void ava1_payload_stop(int wait_ms) {
    long long end;
    ava1_server_stop();
    end = mono_ms() + wait_ms;
    while ((ava1_server_conns() > 0 || ava1_server_rpc_inflight() > 0) && mono_ms() < end) usleep(10000);
    /* A console call in flight (a game launch, an installer call) is waited out: leaving in the
     * middle of one can take the PS4 down. */
    if (ava1_payload_sony_busy()) {
        /* whoever makes it: an RPC worker, or Minion's queue (an uninstall of a big game) */
        start_trace("STOP waits for a console call to finish");
        end = mono_ms() + STOP_SONY_WAIT_MS;
        while (ava1_payload_sony_busy() && mono_ms() < end) usleep(10000);
        /* its answer, then the worker is done */
        end = mono_ms() + 500;
        while (ava1_server_rpc_inflight() > 0 && mono_ms() < end) usleep(10000);
    }
    vpad_console_stop(); /* every guest pad off the console before the helper goes */
    if (!g_data_on) return;
    if (ava1_server_rpc_inflight() > 0) {
        /* a worker may still be in the data layer: tearing it down under it is a use-after-free */
        start_tracef("STOP %d RPC worker(s) still running; data layer left to the exit", ava1_server_rpc_inflight());
        ava1_data_flush_for_exit();
        return;
    }
    ava1_data_stop();
}
