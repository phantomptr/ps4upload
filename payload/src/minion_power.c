/* Minion on the PS4: Power (rest, restart, turn off), the fan, USB drives and Cleanup, after the
 * engine's Minion power, power_ask, power_do, fan_ask, fan_set, eject_ask, eject, cleanup,
 * cleanup_scan, cleanup_ask and cleanup_delete (engine/crates/ps4upload-engine/src/minion/
 * pages.rs), done with the helper's own calls: apps_power, fan_threshold_rpc, usb_eject_rpc, and
 * the cleanup of minion_power.h (its own look through /data and its own checked delete; the
 * helper's job.run DELETE runs only from the app). Everything that changes something asks first
 * on a page of its own. */
#include "minion_power.h"

#include <dirent.h>
#include <errno.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <strings.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>

#include "dir_next.h"
#include "path_hold.h"
#include "path_policy.h"
#include "pkg_serve.h"
#include "settle.h"

#ifndef MC_HOST_TEST
#include "apps.h"
#include "fan.h"
#include "minion_page.h"
#include "minion_queue.h"
#include "minion_server.h"
#include "pkg_parts.h"
#include "usb_eject.h"
#endif

#define DEL_MAX_DEPTH 32

/* ---- the cleanup's rules (pure, host-tested) ---- */

int mc_ends_ci(const char *name, const char *suffix) {
    size_t n = strlen(name), s = strlen(suffix);
    return n >= s && strcasecmp(name + n - s, suffix) == 0;
}

/* p is root or below it, on whole names. */
static int under(const char *p, const char *root, int strictly) {
    size_t n = strlen(root);
    if (strncmp(p, root, n) != 0) return 0;
    if (p[n] == 0) return !strictly;
    return p[n] == '/' && (p[n + 1] != 0 || !strictly);
}

int mc_keep_empty(const char *path) { return !strcmp(path, MC_ROOT "/pkg") || under(path, MC_ROOT "/GoldHEN", 0); }

static int own_folder(const char *p) {
    return under(p, MC_ROOT "/ps4upload", 0) || under(p, "/data/ps4upload", 0) || under(p, "/user/data/ps4upload", 0);
}

int mc_may_delete(const char *p) {
    if (!p || !path_is_clean(p) || strlen(p) >= sizeof(((mc_item_t *)0)->path)) return 0;
    if (!(under(p, MC_ROOT, 1) || under(p, "/user/data", 1))) return 0;
    if (own_folder(p) || path_in_protected(p) || path_in_saves(p)) return 0;
    return path_may_write(p) && !path_tree_op_refused(p);
}

static uint64_t mono_ms(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (uint64_t)ts.tv_sec * 1000u + (uint64_t)ts.tv_nsec / 1000000u;
}

static int recent_time(time_t t) { return t > time(NULL) - MC_RECENT_S; }
static int recent(const struct stat *st) { return recent_time(st->st_mtime); }

#ifndef MC_HOST_TEST
/* "/user/data/x" and "/data/x" are the same file. */
static const char *plain(const char *p) { return strncmp(p, "/user/data/", 11) == 0 ? p + 5 : p; }

static int same_folder(const char *a, const char *b) {
    const char *x = strrchr(a, '/'), *y = strrchr(b, '/');
    return x && y && x - a == y - b && !strncmp(a, b, (size_t)(x - a));
}
#endif

/* Whether the package at path is being installed, or the install queue still has to install it or one it
 * is a later part of. */
static int queued_package(const char *path) {
    if (pkg_serve_reads(path)) return 1; /* an install that was not Minion's: the app's */
#ifdef MC_HOST_TEST
    return 0;
#else
    mq_item_t *q = calloc(MQ_MAX, sizeof *q);
    int n, i, hit = 0, later = pkg_parts_is_later(path);
    if (!q) return 1; /* cannot tell: not offered */
    n = mq_snapshot(q, MQ_MAX, NULL);
    for (i = 0; i < n && !hit; i++)
        if ((q[i].state == MQ_WAITING || q[i].state == MQ_STARTING || q[i].state == MQ_INSTALLING) &&
            (!strcmp(plain(q[i].src), plain(path)) || (later && same_folder(plain(q[i].src), plain(path)))))
            hit = 1;
    free(q);
    return hit;
#endif
}

static int stop_now(void) {
#ifdef MC_HOST_TEST
    return 0;
#else
    return minion_server_stopping();
#endif
}

typedef struct {
    mc_item_t *items;
    int max, n;
    mc_stats_t *st;
    dev_t dev;
    uint64_t until;
} scan_t;

static void add(scan_t *s, const char *path, int kind, uint64_t size) {
    if (s->n >= s->max) {
        s->st->stopped_early = 1;
        return;
    }
    if (!mc_may_delete(path)) return;
    snprintf(s->items[s->n].path, sizeof s->items[s->n].path, "%s", path);
    s->items[s->n].kind = kind;
    s->items[s->n].size = size;
    s->n++;
}

/* The bytes of the files under path (no links, this drive only), bounded; *newest (when not NULL)
 * raised to the latest change time of what is inside, and to now when something there can't be read:
 * then nobody knows that no upload runs there. */
static uint64_t tree_bytes(const char *path, dev_t dev, int depth, time_t *newest) {
    DIR *d;
    struct dirent *e;
    uint64_t sum = 0;
    int err;
    if (depth > DEL_MAX_DEPTH || !(d = opendir(path))) {
        if (newest) *newest = time(NULL);
        return 0;
    }
    while ((e = dir_next(d, &err)) != NULL) {
        char p[1024];
        struct stat st;
        if (e->d_name[0] == '.' && (e->d_name[1] == 0 || (e->d_name[1] == '.' && e->d_name[2] == 0))) continue;
        if ((size_t)snprintf(p, sizeof p, "%s/%s", path, e->d_name) >= sizeof p || lstat(p, &st) != 0) {
            if (newest) *newest = time(NULL);
            continue;
        }
        if (newest && st.st_mtime > *newest) *newest = st.st_mtime;
        if (S_ISREG(st.st_mode)) sum += (uint64_t)st.st_size;
        else if (S_ISDIR(st.st_mode) && st.st_dev == dev) sum += tree_bytes(p, dev, depth + 1, newest);
    }
    closedir(d);
    if (err && newest) *newest = time(NULL);
    return sum;
}

/* Walks the folder `path`; 1 when it has nothing in it. */
static int walk(scan_t *s, const char *path, int depth) {
    DIR *d;
    struct dirent *e;
    int entries = 0, err;
    if (stop_now() || mono_ms() > s->until || s->st->dirs >= MC_MAX_DIRS) {
        s->st->stopped_early = 1;
        return 0;
    }
    if (!(d = opendir(path))) return 0;
    s->st->dirs++;
#ifndef MC_HOST_TEST
    if ((s->st->dirs & 63) == 0) minion_extend_deadline(30000);
#endif
    while ((e = dir_next(d, &err)) != NULL) {
        char p[1024];
        struct stat st;
        if (e->d_name[0] == '.' && (e->d_name[1] == 0 || (e->d_name[1] == '.' && e->d_name[2] == 0))) continue;
        entries++;
        if ((size_t)snprintf(p, sizeof p, "%s/%s", path, e->d_name) >= sizeof p || lstat(p, &st) != 0) continue;
        if (S_ISDIR(st.st_mode)) {
            if (st.st_dev != s->dev || own_folder(p) || path_in_protected(p)) continue; /* never entered */
            if (mc_ends_ci(e->d_name, ".ava-part")) {
                /* an unfinished upload's folder: one leftover, nothing inside listed */
                time_t newest = st.st_mtime;
                uint64_t bytes = tree_bytes(p, s->dev, 0, &newest);
                if (!recent_time(newest)) add(s, p, MC_PARTIAL, bytes);
                continue;
            }
            if (depth + 1 > MC_MAX_DEPTH) {
                s->st->stopped_early = 1;
                continue;
            }
            if (walk(s, p, depth + 1) && !mc_keep_empty(p)) add(s, p, MC_EMPTY, 0);
        } else if (S_ISREG(st.st_mode)) {
            s->st->files++;
            if (mc_ends_ci(e->d_name, ".ava-part")) {
                if (!recent(&st)) add(s, p, MC_PARTIAL, (uint64_t)st.st_size);
            } else if (mc_ends_ci(e->d_name, ".pkg")) {
                if (!queued_package(p)) add(s, p, MC_PACKAGE, (uint64_t)st.st_size);
            }
        }
    }
    closedir(d);
    return entries == 0 && !err; /* one that can't be read only looks empty */
}

static int item_order(const void *a, const void *b) {
    const mc_item_t *x = a, *y = b;
    if (x->kind != y->kind) return x->kind < y->kind ? -1 : 1;
    if (x->size != y->size) return x->size > y->size ? -1 : 1;
    return strcmp(x->path, y->path);
}

int mc_scan(mc_item_t *items, int max, mc_stats_t *st) {
    scan_t s;
    struct stat rs;
    memset(st, 0, sizeof *st);
    if (!items || max <= 0 || stat(MC_ROOT, &rs) != 0 || !S_ISDIR(rs.st_mode)) return -1;
    s.items = items;
    s.max = max;
    s.n = 0;
    s.st = st;
    s.dev = rs.st_dev;
    s.until = mono_ms() + MC_MAX_MS;
    (void)walk(&s, MC_ROOT, 0);
    qsort(items, (size_t)s.n, sizeof *items, item_order);
    return s.n;
}

typedef struct {
    dev_t dev;
    int failed, err;
    char first[160];
} del_t;

static void del_fail(del_t *d, const char *p, int err) {
    if (d->failed++ == 0) {
        snprintf(d->first, sizeof d->first, "%s", p);
        d->err = err;
    }
}

/* Removes path (lstat'd as st): files and links are unlinked (a link is never followed), folders
 * emptied first; another drive mounted inside is never entered. */
static void remove_tree(del_t *d, const char *path, const struct stat *st, int depth) {
    DIR *dir;
    struct dirent *e;
    int err;
    if (!S_ISDIR(st->st_mode)) {
        if (unlink(path) != 0) del_fail(d, path, errno);
        return;
    }
    if (st->st_dev != d->dev) {
        del_fail(d, path, EXDEV);
        return;
    }
    if (depth >= DEL_MAX_DEPTH || !(dir = opendir(path))) {
        del_fail(d, path, depth >= DEL_MAX_DEPTH ? ELOOP : errno);
        return;
    }
    while ((e = dir_next(dir, &err)) != NULL) {
        char p[1024];
        struct stat cst;
        if (e->d_name[0] == '.' && (e->d_name[1] == 0 || (e->d_name[1] == '.' && e->d_name[2] == 0))) continue;
        if ((size_t)snprintf(p, sizeof p, "%s/%s", path, e->d_name) >= sizeof p) {
            del_fail(d, path, ENAMETOOLONG);
            continue;
        }
        if (lstat(p, &cst) != 0) del_fail(d, p, errno);
        else remove_tree(d, p, &cst, depth + 1);
    }
    closedir(dir);
    if (err) del_fail(d, path, err);
    else if (rmdir(path) != 0) del_fail(d, path, errno);
}

static int delete_held(const mc_item_t *it, uint64_t *freed, char *why, size_t cap) {
    struct stat st, ps;
    char parent[512], *slash;
    *freed = 0;
    if (cap) why[0] = 0;
    if (!mc_may_delete(it->path)) {
        snprintf(why, cap, "not_allowed");
        return -1;
    }
    if (lstat(it->path, &st) != 0) {
        if (errno == ENOENT) return 0; /* already gone */
        snprintf(why, cap, "%s", strerror(errno));
        return -1;
    }
    /* never a drive's own folder */
    snprintf(parent, sizeof parent, "%s", it->path);
    slash = strrchr(parent, '/');
    if (!slash || slash == parent) {
        snprintf(why, cap, "not_allowed");
        return -1;
    }
    *slash = 0;
    if (stat(parent, &ps) != 0 || ps.st_dev != st.st_dev) {
        snprintf(why, cap, "not_allowed");
        return -1;
    }
    (void)settle_uploads(it->path);
    switch (it->kind) {
    case MC_EMPTY:
        if (!S_ISDIR(st.st_mode)) {
            snprintf(why, cap, "changed");
            return -1;
        }
        if (rmdir(it->path) != 0) {
            snprintf(why, cap, "%s", errno == ENOTEMPTY || errno == EEXIST ? "changed" : strerror(errno));
            return -1;
        }
        return 0;
    case MC_PACKAGE:
        if (!S_ISREG(st.st_mode) || !mc_ends_ci(it->path, ".pkg")) {
            snprintf(why, cap, "changed");
            return -1;
        }
        if (queued_package(it->path)) {
            snprintf(why, cap, "busy");
            return -1;
        }
        if (unlink(it->path) != 0) {
            snprintf(why, cap, "%s", strerror(errno));
            return -1;
        }
        *freed = (uint64_t)st.st_size;
        return 0;
    case MC_PARTIAL: {
        del_t d;
        uint64_t bytes;
        if (!mc_ends_ci(it->path, ".ava-part") || !(S_ISREG(st.st_mode) || S_ISDIR(st.st_mode))) {
            snprintf(why, cap, "changed");
            return -1;
        }
        {
            time_t newest = st.st_mtime;
            bytes = S_ISREG(st.st_mode) ? (uint64_t)st.st_size : tree_bytes(it->path, st.st_dev, 0, &newest);
            if (recent_time(newest)) { /* written to lately: an upload may run */
                snprintf(why, cap, "busy");
                return -1;
            }
        }
        memset(&d, 0, sizeof d);
        d.dev = st.st_dev;
        remove_tree(&d, it->path, &st, 0);
        if (d.failed) {
            snprintf(why, cap, "%s: %s", d.first, strerror(d.err));
            return -1;
        }
        *freed = bytes;
        return 0;
    }
    default:
        snprintf(why, cap, "not_allowed");
        return -1;
    }
}

int mc_delete(const mc_item_t *it, uint64_t *freed, char *why, size_t cap) {
    int held = path_hold(it->path, HOLD_TAKE), rc;
    if (held == 0) { /* something here reads or writes it */
        *freed = 0;
        snprintf(why, cap, "busy");
        return -1;
    }
    rc = delete_held(it, freed, why, cap);
    path_let_go(held);
    return rc;
}

/* ---- pages ---- */
#ifndef MC_HOST_TEST

/* The last look's leftovers: pages name them by this look's id, and only these are deleted. */
static pthread_mutex_t g_mu = PTHREAD_MUTEX_INITIALIZER;
static pthread_mutex_t g_scan_mu = PTHREAD_MUTEX_INITIALIZER;
static mc_item_t *g_items;
static int g_n;
static uint32_t g_id;
static mc_stats_t g_stats;

/* `tmpl` with each "{name}" replaced by its value (raw, not escaped: for a label the page escapes). */
static void subst(char *out, size_t cap, const char *tmpl, const char *const *vars) {
    size_t o = 0;
    const char *s = tmpl;
    if (!cap) return;
    out[0] = 0;
    while (*s && o + 1 < cap) {
        size_t i;
        int matched = 0;
        for (i = 0; vars[i] && vars[i + 1]; i += 2) {
            size_t kl = strlen(vars[i]);
            if (s[0] == '{' && !strncmp(s + 1, vars[i], kl) && s[kl + 1] == '}') {
                int w = snprintf(out + o, cap - o, "%s", vars[i + 1]);
                if (w < 0 || (size_t)w >= cap - o) return;
                o += (size_t)w;
                s += kl + 2;
                matched = 1;
                break;
            }
        }
        if (!matched) {
            out[o++] = *s++;
            out[o] = 0;
        }
    }
}

static void say(mpg_t *pg, const char *kind, const char *key, const char *en, const char *back) {
    mb_t t;
    mb_init(&t);
    mp_t(&t, pg, key, en);
    mp_result(pg, NAV_POWER, kind, mb_str(&t), back);
    mb_free(&t);
}

static int is_mounted(const char *path) {
    struct stat a, parent;
    char up[64];
    snprintf(up, sizeof up, "%s/..", path);
    if (stat(path, &a) != 0 || stat(up, &parent) != 0) return 0;
    return a.st_dev != parent.st_dev;
}

/* The fan's threshold the PS4 has now, or -1. */
static int fan_now(void) {
    uint8_t out[256];
    size_t n = 0;
    long long c;
    static const char body[] = "{\"op\":\"get\"}";
    if (fan_threshold_rpc(body, sizeof body - 1, out, sizeof out - 1, &n) != 0 || n >= sizeof out) return -1;
    out[n] = 0;
    if (!strstr((const char *)out, "\"ok\":true") || apps_json_int((const char *)out, n, "celsius", &c) != 0) return -1;
    return c >= 0 && c <= 120 ? (int)c : -1;
}

static void power(mpg_t *pg) {
    mb_t b;
    int i, now, usb = 0;
    mb_init(&b);
    mb_put(&b, "<p>");
    mp_t(&b, pg, "minion_power_intro_off", "Put the PS4 in rest mode, restart it, or turn it off.");
    mb_put(&b, "</p>");
    mp_link_button(&b, "/power/confirm?op=rest", mp_tr(pg, "minion_power_rest", "Rest mode"), "");
    mp_link_button(&b, "/power/confirm?op=reboot", mp_tr(pg, "minion_power_restart", "Restart"), "bad");
    mp_link_button(&b, "/power/confirm?op=off", mp_tr(pg, "minion_power_off", "Turn off"), "bad");

    /* The fan: the temperature at which it speeds up, 60 to 79 °C. */
    now = fan_now();
    mb_put(&b, "<h2>");
    mp_t(&b, pg, "fan_title", "Fan");
    mb_put(&b, "</h2><div class=\"card\"><p>");
    mp_t(&b, pg, "fan_warning",
         "Choose the temperature at which the PS4's fan speeds up. A lower number makes the fan louder and the PS4 "
         "cooler; the PS4 still protects itself from overheating.");
    mb_put(&b, "</p>");
    if (now > 0) {
        char c[8];
        const char *vars[] = { "c", c, NULL };
        snprintf(c, sizeof c, "%d", now);
        mb_put(&b, "<p class=\"muted\">");
        mp_tf(&b, pg, "fan_ps4_says", "The PS4 says {c} \xc2\xb0" "C now.", vars);
        mb_put(&b, "</p>");
    }
    mb_put(&b, "<form class=\"block\" method=\"get\" action=\"/power/fan\"><select name=\"c\">");
    for (i = FAN_MIN_C; i <= FAN_MAX_C; i++) {
        char c[8];
        const char *vars[] = { "c", c, NULL };
        snprintf(c, sizeof c, "%d", i);
        mb_printf(&b, "<option value=\"%d\"%s>", i, i == (now >= FAN_MIN_C && now <= FAN_MAX_C ? now : FAN_DEFAULT_C) ? " selected" : "");
        mp_tf(&b, pg, "fan_slider", "Speed up the fan at {c} \xc2\xb0" "C", vars);
        mb_put(&b, "</option>");
    }
    mb_put(&b, "</select><button type=\"submit\">");
    mp_t(&b, pg, "fan_apply", "Apply");
    mb_put(&b, "</button></form>");
    if (now > 0 && now != FAN_DEFAULT_C) {
        char c[8];
        const char *vars[] = { "c", c, NULL };
        const char *f[] = { "reset", "1", NULL };
        char raw[160];
        snprintf(c, sizeof c, "%d", FAN_DEFAULT_C);
        /* mp_post_button escapes its label: the raw text */
        subst(raw, sizeof raw, mp_tr(pg, "fan_reset", "Back to {c} \xc2\xb0" "C"), vars);
        mp_post_button(&b, pg, "/power/fan", f, raw, "alt");
    }
    mb_put(&b, "<p class=\"muted\">");
    mp_t(&b, pg, "minion_fan_forgets", "The PS4 forgets this when it is turned off or restarts.");
    mb_put(&b, "</p></div>");

    /* USB drives, to pull out safely. */
    for (i = 0; i < 8; i++) {
        char p[16], href[40], label[200];
        const char *vars[] = { "name", p, NULL };
        snprintf(p, sizeof p, "/mnt/usb%d", i);
        if (!is_mounted(p)) continue;
        if (!usb++) mb_put(&b, "<h2>USB</h2><div class=\"card\">");
        snprintf(href, sizeof href, "/power/eject?mount=%%2Fmnt%%2Fusb%d", i);
        subst(label, sizeof label, mp_tr(pg, "usb_eject_name", "Eject {name}"), vars);
        mp_link_button(&b, href, label, "alt");
    }
    if (usb) mb_put(&b, "</div>");

    /* Leftovers that take up the PS4's space. */
    mb_put(&b, "<h2>");
    mp_t(&b, pg, "nav_cleanup", "Clean Up");
    mb_put(&b, "</h2><div class=\"card\"><p>");
    mp_t(&b, pg, "cleanup_intro",
         "Leftovers in the PS4's data folder you can remove: package files, unfinished uploads and empty folders.");
    mb_put(&b, "</p>");
    mp_link_button(&b, "/cleanup", mp_tr(pg, "nav_cleanup", "Clean Up"), "");
    mb_put(&b, "</div>");
    mp_page(pg, NAV_POWER, mp_tr(pg, "minion_nav_power", "Power"), &b, NULL);
    mb_free(&b);
}

/* "rest", "reboot" or "off" as the form or link says; NULL for anything else. */
static const char *power_op(const char *raw) {
    if (!strcmp(raw, "rest")) return "rest";
    if (!strcmp(raw, "reboot")) return "reboot";
    if (!strcmp(raw, "off")) return "off";
    return NULL;
}

static void power_ask(mpg_t *pg) {
    char raw[16];
    const char *op;
    mb_t b, t;
    if (mp_query(pg, "op", raw, sizeof raw) != 1 || !(op = power_op(raw))) {
        mp_redirect(pg, "/power");
        return;
    }
    mb_init(&b);
    mb_init(&t);
    if (!strcmp(op, "rest")) {
        mp_t(&t, pg, "minion_power_rest_confirm", "Put the PS4 in rest mode? This page stops answering until the PS4 is on again.");
    } else if (!strcmp(op, "reboot")) {
        mp_t(&t, pg, "minion_power_restart_confirm",
             "Restart the PS4? A restart ends the jailbreak: run it again, then start the helper again.");
    } else {
        mp_t(&t, pg, "minion_power_off_confirm",
             "Turn the PS4 off? This page stops answering. Turn the PS4 on with its power button, then run the "
             "jailbreak and start the helper again.");
    }
    mp_note(&b, "warn", mb_str(&t));
    t.len = 0;
    if (t.p) t.p[0] = 0;
    if (!strcmp(op, "reboot")) {
        mp_t(&t, pg, "minion_power_restart_untested", "Restart has not been tried on a PS4 yet.");
        mp_note(&b, "", mb_str(&t));
    } else if (!strcmp(op, "off")) {
        mp_t(&t, pg, "minion_power_off_untested", "Turning off from here has not been tried on a PS4 yet.");
        mp_note(&b, "", mb_str(&t));
    }
    {
        const char *f[] = { "op", op, NULL };
        mp_post_button(&b, pg, "/power/do", f, mp_tr(pg, "minion_yes", "Yes, do it"), "bad");
    }
    mp_link_button(&b, "/power", mp_tr(pg, "minion_no", "No, go back"), "alt");
    mp_page(pg, NAV_POWER,
            !strcmp(op, "rest")     ? mp_tr(pg, "minion_power_rest", "Rest mode")
            : !strcmp(op, "reboot") ? mp_tr(pg, "minion_power_restart", "Restart")
                                    : mp_tr(pg, "minion_power_off", "Turn off"),
            &b, NULL);
    mb_free(&t);
    mb_free(&b);
}

static void power_do(mpg_t *pg) {
    char raw[16], body[40], err[32] = "";
    const char *op;
    uint8_t out[256];
    size_t n = 0;
    if (!mp_check(pg)) return;
    if (mp_form(pg, "op", raw, sizeof raw) != 1 || !(op = power_op(raw))) {
        mp_redirect(pg, "/power");
        return;
    }
    snprintf(body, sizeof body, "{\"op\":\"%s\"}", op);
    if (apps_power(body, strlen(body), out, sizeof out - 1, &n) != 0 || n >= sizeof out) {
        mp_fail(pg, NAV_POWER, "no answer", "/power");
        return;
    }
    out[n] = 0;
    if (strstr((const char *)out, "\"ok\":true")) {
        say(pg, "ok", "minion_power_sent", "Sent. The PS4 does it in a moment.", "/power");
        return;
    }
    if (apps_json_str((const char *)out, n, "err", err, sizeof err) != 0) snprintf(err, sizeof err, "refused");
    mp_fail(pg, NAV_POWER, err, "/power");
}

/* The fan setting asked for: 60 to 79 °C, else -1. */
static int fan_c(const char *raw) {
    char *end;
    long v = strtol(raw, &end, 10);
    if (end == raw || *end != 0 || !fan_celsius_ok(v)) return -1;
    return (int)v;
}

static void fan_ask(mpg_t *pg) {
    char raw[8], cs[8], title[160];
    int c;
    mb_t b, t;
    if (mp_query(pg, "c", raw, sizeof raw) != 1 || (c = fan_c(raw)) < 0) {
        mp_redirect(pg, "/power");
        return;
    }
    snprintf(cs, sizeof cs, "%d", c);
    mb_init(&b);
    mb_init(&t);
    mp_t(&t, pg, "fan_warning",
         "Choose the temperature at which the PS4's fan speeds up. A lower number makes the fan louder and the PS4 "
         "cooler; the PS4 still protects itself from overheating.");
    mp_note(&b, "warn", mb_str(&t));
    {
        const char *f[] = { "c", cs, NULL };
        mp_post_button(&b, pg, "/power/fan", f, mp_tr(pg, "minion_yes", "Yes, do it"), "bad");
    }
    mp_link_button(&b, "/power", mp_tr(pg, "minion_no", "No, go back"), "alt");
    {
        const char *vars[] = { "c", cs, NULL };
        subst(title, sizeof title, mp_tr(pg, "fan_confirm_title", "Speed up the fan at {c} \xc2\xb0" "C?"), vars);
    }
    mp_page(pg, NAV_POWER, title, &b, NULL);
    mb_free(&t);
    mb_free(&b);
}

static void fan_set(mpg_t *pg) {
    char raw[8], body[48], err[32] = "", cs[8];
    int c, reset;
    uint8_t out[256];
    size_t n = 0;
    if (!mp_check(pg)) return;
    reset = mp_form(pg, "reset", raw, sizeof raw) == 1 && !strcmp(raw, "1");
    if (reset) c = FAN_DEFAULT_C;
    else if (mp_form(pg, "c", raw, sizeof raw) != 1 || (c = fan_c(raw)) < 0) {
        mp_redirect(pg, "/power");
        return;
    }
    snprintf(body, sizeof body, "{\"op\":\"set\",\"celsius\":%d}", c);
    if (fan_threshold_rpc(body, strlen(body), out, sizeof out - 1, &n) != 0 || n >= sizeof out) {
        mp_fail(pg, NAV_POWER, "no answer", "/power");
        return;
    }
    out[n] = 0;
    if (strstr((const char *)out, "\"ok\":true")) {
        mb_t t;
        const char *vars[] = { "c", cs, NULL };
        snprintf(cs, sizeof cs, "%d", c);
        mb_init(&t);
        /* (Also after a reset: a value the app saved for this PS4 is the app's, and may come back.) */
        mp_tf(&t, pg, "minion_fan_applied",
              "The fan now speeds up at {c} \xc2\xb0" "C, until the PS4 is turned off or restarts.", vars);
        mp_result(pg, NAV_POWER, "ok", mb_str(&t), "/power");
        mb_free(&t);
        return;
    }
    if (apps_json_str((const char *)out, n, "err", err, sizeof err) != 0) snprintf(err, sizeof err, "refused");
    mp_fail(pg, NAV_POWER, err, "/power");
}

static int mount_field(mpg_t *pg, int form, char *m, size_t cap) {
    int r = form ? mp_form(pg, "mount", m, cap) : mp_query(pg, "mount", m, cap);
    return r == 1 && usb_mount_point_ok(m);
}

static void eject_ask(mpg_t *pg) {
    char m[32], title[160];
    mb_t b, t;
    if (!mount_field(pg, 0, m, sizeof m)) {
        mp_redirect(pg, "/power");
        return;
    }
    mb_init(&b);
    mb_init(&t);
    mp_t(&t, pg, "usb_eject_confirm",
         "The PS4 stops using this drive so you can pull it out safely. Uploads, games or captures on it can't be used "
         "until you plug it in again. Nothing on it is deleted.");
    mp_note(&b, "warn", mb_str(&t));
    {
        const char *f[] = { "mount", m, NULL };
        mp_post_button(&b, pg, "/power/eject", f, mp_tr(pg, "minion_yes", "Yes, do it"), "bad");
    }
    mp_link_button(&b, "/power", mp_tr(pg, "minion_no", "No, go back"), "alt");
    {
        const char *vars[] = { "name", m, NULL };
        subst(title, sizeof title, mp_tr(pg, "usb_eject_title", "Eject {name}?"), vars);
    }
    mp_page(pg, NAV_POWER, title, &b, NULL);
    mb_free(&t);
    mb_free(&b);
}

static void eject(mpg_t *pg) {
    char m[32], body[64], err[32] = "";
    uint8_t out[256];
    size_t n = 0;
    if (!mp_check(pg)) return;
    if (!mount_field(pg, 1, m, sizeof m)) {
        mp_redirect(pg, "/power");
        return;
    }
    snprintf(body, sizeof body, "{\"mount_point\":\"%s\"}", m);
    minion_extend_deadline(30000);
    if (usb_eject_rpc(body, strlen(body), out, sizeof out - 1, &n) != 0 || n >= sizeof out) {
        mp_fail(pg, NAV_POWER, "no answer", "/power");
        return;
    }
    out[n] = 0;
    if (strstr((const char *)out, "\"ok\":true")) {
        mb_t t;
        const char *vars[] = { "name", m, NULL };
        mb_init(&t);
        mp_tf(&t, pg, "usb_ejected", "{name} can be pulled out now.", vars);
        mp_result(pg, NAV_POWER, "ok", mb_str(&t), "/power");
        mb_free(&t);
        return;
    }
    if (apps_json_str((const char *)out, n, "err", err, sizeof err) != 0) snprintf(err, sizeof err, "refused");
    if (!strcmp(err, "busy")) {
        say(pg, "warn", "minion_usb_busy", "Something still uses this drive. Close what uses it, then try again.", "/power");
        return;
    }
    if (!strcmp(err, "not_mounted")) {
        mp_redirect(pg, "/power");
        return;
    }
    mp_fail(pg, NAV_POWER, err, "/power");
}

/* ---- Cleanup pages ---- */

static const struct {
    int kind;
    const char *key, *en, *hint, *hint_en, *word;
} KINDS[3] = {
    { MC_PACKAGE, "cleanup_kind_package", "Package files", "cleanup_kind_package_hint",
      "Installing a package copies the game onto the PS4, so the .pkg file is not needed afterwards. Keep the ones you "
      "have not installed yet.",
      "package" },
    { MC_PARTIAL, "cleanup_kind_partial", "Unfinished uploads", "cleanup_kind_partial_hint",
      "Uploads that stopped before the end. Retry in Activity & Logs picks up where one stopped, so keep the ones you "
      "still want to finish.",
      "partial" },
    { MC_EMPTY, "cleanup_kind_empty_folder", "Empty folders", "cleanup_kind_empty_folder_hint",
      "Folders with nothing in them.", "empty_folder" },
};

static int kind_of_word(const char *w) {
    int i;
    for (i = 0; i < 3; i++)
        if (!strcmp(KINDS[i].word, w)) return KINDS[i].kind;
    return -1;
}

/* The look's id from a field: 1 when it is the last look's. */
static int id_now(const char *raw) {
    char *end;
    unsigned long v = strtoul(raw, &end, 10);
    int ok;
    if (end == raw || *end) return 0;
    pthread_mutex_lock(&g_mu);
    ok = g_items && g_id && v == g_id;
    pthread_mutex_unlock(&g_mu);
    return ok;
}

/* The leftovers a form or link names, from the last look: one by its path, or every one of a
 * kind. A copy (free it): how many. */
static int picked(const char *path, int kind, mc_item_t **out) {
    int i, n = 0;
    *out = NULL;
    pthread_mutex_lock(&g_mu);
    if (g_items && g_n > 0 && (*out = calloc((size_t)g_n, sizeof **out)) != NULL) {
        for (i = 0; i < g_n; i++)
            if ((path[0] && !strcmp(g_items[i].path, path)) || (kind >= 0 && g_items[i].kind == kind))
                (*out)[n++] = g_items[i];
    }
    pthread_mutex_unlock(&g_mu);
    return n;
}

static void look_button(mb_t *b, mpg_t *pg, const char *key, const char *en) {
    mp_post_button(b, pg, "/cleanup/scan", NULL, mp_tr(pg, key, en), "");
}

static void cleanup(mpg_t *pg) {
    char id[16];
    mb_t b;
    const char *title = mp_tr(pg, "nav_cleanup", "Clean Up");
    int k, i, total;
    mc_item_t *items = NULL;
    mb_init(&b);
    if (mp_query(pg, "id", id, sizeof id) != 1 || !id_now(id)) {
        mb_put(&b, "<p>");
        mp_t(&b, pg, "cleanup_hint",
             "Only the data folder (/data) is looked through. Installed games, updates, add-ons, save data, system files "
             "and the helper's own folder are never offered or deleted. Not tried on a PS4 yet.");
        mb_put(&b, "</p>");
        look_button(&b, pg, "cleanup_look", "Look for leftovers");
        mp_page(pg, NAV_POWER, title, &b, NULL);
        mb_free(&b);
        return;
    }
    pthread_mutex_lock(&g_mu);
    total = g_n;
    if (total > 0 && (items = calloc((size_t)total, sizeof *items)) != NULL) memcpy(items, g_items, (size_t)total * sizeof *items);
    else total = 0;
    if (g_stats.stopped_early) {
        char dirs[16];
        const char *vars[] = { "dirs", dirs, NULL };
        mb_t t;
        snprintf(dirs, sizeof dirs, "%u", g_stats.dirs);
        mb_init(&t);
        mp_tf(&t, pg, "minion_cleanup_stopped_early",
              "The look stopped early ({dirs} folders read): some leftovers may not be listed.", vars);
        mp_note(&b, "warn", mb_str(&t));
        mb_free(&t);
    }
    pthread_mutex_unlock(&g_mu);
    if (total == 0) {
        mb_t t;
        mb_init(&t);
        mp_t(&t, pg, "cleanup_nothing", "Nothing to clean up: no leftovers in the data folder.");
        mp_note(&b, "ok", mb_str(&t));
        mb_free(&t);
    }
    for (k = 0; k < 3; k++) {
        int of = 0, shown = 0;
        uint64_t sum = 0;
        for (i = 0; i < total; i++)
            if (items[i].kind == KINDS[k].kind) {
                of++;
                sum += items[i].size;
            }
        if (!of) continue;
        mb_put(&b, "<h2>");
        mp_t(&b, pg, KINDS[k].key, KINDS[k].en);
        mb_put(&b, "</h2><p class=\"muted\">");
        mp_t(&b, pg, KINDS[k].hint, KINDS[k].hint_en);
        mb_put(&b, "</p>");
        /* packages one at a time: the ones not installed yet are for the person to know */
        if (KINDS[k].kind != MC_PACKAGE && of > 1) {
            char n[16], size[32], href[80], label[200];
            const char *vars[] = { "n", n, "size", size, NULL };
            snprintf(n, sizeof n, "%d", of);
            mh_size_text(sum, size);
            subst(label, sizeof label, mp_tr(pg, "cleanup_delete_picked", "Delete {n} ({size})"), vars);
            snprintf(href, sizeof href, "/cleanup/delete?id=%s&kind=%s", id, KINDS[k].word);
            mp_link_button(&b, href, label, "bad");
        }
        for (i = 0; i < total && shown < 300; i++) {
            mb_t href;
            if (items[i].kind != KINDS[k].kind) continue;
            shown++;
            mb_put(&b, "<div class=\"card\"><p><bdi>");
            mb_esc(&b, items[i].path);
            mb_put(&b, "</bdi>");
            if (items[i].size) {
                char s[32];
                mh_size_text(items[i].size, s);
                mb_put(&b, " <span class=\"muted\">");
                mb_esc(&b, s);
                mb_put(&b, "</span>");
            }
            mb_put(&b, "</p>");
            mb_init(&href);
            mb_put(&href, "/cleanup/delete?id=");
            mb_enc(&href, id);
            mb_put(&href, "&p=");
            mb_enc(&href, items[i].path);
            mp_link_button(&b, mb_str(&href), mp_tr(pg, "delete", "Delete"), "bad");
            mb_free(&href);
            mb_put(&b, "</div>");
        }
    }
    free(items);
    look_button(&b, pg, "cleanup_look_again", "Look again");
    mp_page(pg, NAV_POWER, title, &b, NULL);
    mb_free(&b);
}

static void cleanup_scan(mpg_t *pg) {
    mc_item_t *items;
    mc_stats_t st;
    int n;
    char where[40];
    if (!mp_check(pg)) return;
    if (pthread_mutex_trylock(&g_scan_mu) != 0) {
        say(pg, "warn", "minion_cleanup_busy", "Already looking for leftovers. Try again in a moment.", "/cleanup");
        return;
    }
    items = calloc(MC_ITEMS_MAX, sizeof *items);
    if (!items) {
        pthread_mutex_unlock(&g_scan_mu);
        mp_fail(pg, NAV_POWER, "out of memory", "/cleanup");
        return;
    }
    minion_extend_deadline(MC_MAX_MS + 15000u);
    n = mc_scan(items, MC_ITEMS_MAX, &st);
    if (n < 0) {
        free(items);
        pthread_mutex_unlock(&g_scan_mu);
        mp_fail(pg, NAV_POWER, "the data folder can't be read", "/cleanup");
        return;
    }
    pthread_mutex_lock(&g_mu);
    free(g_items);
    g_items = items;
    g_n = n;
    g_stats = st;
    if (++g_id == 0) g_id = 1;
    snprintf(where, sizeof where, "/cleanup?id=%u", (unsigned)g_id);
    pthread_mutex_unlock(&g_mu);
    pthread_mutex_unlock(&g_scan_mu);
    mp_redirect(pg, where);
}

/* The leftovers the form or link names, or 0 (and the page answered). */
static int cleanup_fields(mpg_t *pg, int form, char *id, size_t icap, char *p, size_t pcap, char *kind, size_t kcap,
                          mc_item_t **out) {
    int (*get)(const mpg_t *, const char *, char *, size_t) = form ? mp_form : mp_query;
    int n;
    if (get(pg, "id", id, icap) != 1 || !id_now(id)) {
        mp_redirect(pg, "/cleanup");
        return 0;
    }
    if (get(pg, "p", p, pcap) != 1) p[0] = 0;
    if (get(pg, "kind", kind, kcap) != 1) kind[0] = 0;
    n = picked(p, kind[0] ? kind_of_word(kind) : -1, out);
    if (n == 0) {
        free(*out);
        *out = NULL;
        mp_redirect(pg, "/cleanup");
    }
    return n;
}

static void cleanup_ask(mpg_t *pg) {
    char id[16], p[600], kind[16], count[16], size[32], title[160];
    mc_item_t *items;
    uint64_t sum = 0;
    int n, i;
    mb_t b, t;
    if (!(n = cleanup_fields(pg, 0, id, sizeof id, p, sizeof p, kind, sizeof kind, &items))) return;
    for (i = 0; i < n; i++) sum += items[i].size;
    snprintf(count, sizeof count, "%d", n);
    mh_size_text(sum, size);
    mb_init(&b);
    mb_init(&t);
    {
        const char *vars[] = { "n", count, "size", size, NULL };
        mp_tf(&t, pg, "cleanup_confirm", "Delete {n} items ({size}) from the PS4? This can't be undone.", vars);
    }
    mp_note(&b, "warn", mb_str(&t));
    mb_put(&b, "<div class=\"card\">");
    for (i = 0; i < n && i < 300; i++) {
        mb_put(&b, "<p><bdi>");
        mb_esc(&b, items[i].path);
        mb_put(&b, "</bdi></p>");
    }
    mb_put(&b, "</div>");
    {
        const char *f[] = { "id", id, "p", p, "kind", kind, NULL };
        mp_post_button(&b, pg, "/cleanup/delete", f, mp_tr(pg, "minion_yes", "Yes, do it"), "bad");
    }
    {
        char back[40];
        snprintf(back, sizeof back, "/cleanup?id=%s", id);
        mp_link_button(&b, back, mp_tr(pg, "minion_no", "No, go back"), "alt");
    }
    {
        const char *vars[] = { "n", count, NULL };
        subst(title, sizeof title, mp_tr(pg, "cleanup_confirm_title", "Delete {n} items?"), vars);
    }
    mp_page(pg, NAV_POWER, title, &b, NULL);
    free(items);
    mb_free(&t);
    mb_free(&b);
}

static void cleanup_delete(mpg_t *pg) {
    char id[16], p[600], kind[16];
    mc_item_t *items;
    uint64_t freed = 0;
    int n, i, gone = 0;
    mb_t b, t;
    if (!mp_check(pg)) return;
    if (!(n = cleanup_fields(pg, 1, id, sizeof id, p, sizeof p, kind, sizeof kind, &items))) return;
    mb_init(&b);
    mb_init(&t);
    for (i = 0; i < n; i++) {
        uint64_t f = 0;
        char why[200];
        minion_extend_deadline(30000);
        if (mc_delete(&items[i], &f, why, sizeof why) == 0) {
            gone++;
            freed += f;
        } else {
            const char *vars[] = { "name", items[i].path, NULL };
            t.len = 0;
            if (t.p) t.p[0] = 0;
            mp_tf(&t, pg, "cleanup_delete_failed_name", "Couldn't delete {name}.", vars);
            mb_put(&t, " (");
            mb_esc(&t, why);
            mb_put(&t, ")");
            mp_note(&b, "bad", mb_str(&t));
        }
    }
    /* what is gone is no longer offered */
    pthread_mutex_lock(&g_mu);
    if (g_items) {
        int j, k = 0;
        for (j = 0; j < g_n; j++) {
            struct stat st;
            if (lstat(g_items[j].path, &st) == 0) g_items[k++] = g_items[j];
        }
        g_n = k;
    }
    pthread_mutex_unlock(&g_mu);
    if (gone) {
        char cn[16], fs[32];
        const char *vars[] = { "n", cn, "size", fs, NULL };
        mb_t ok;
        snprintf(cn, sizeof cn, "%d", gone);
        mh_size_text(freed, fs);
        mb_init(&ok);
        mp_tf(&ok, pg, "cleanup_removed", "Deleted {n}: {size} freed", vars);
        {
            /* the result first, then what could not go */
            mb_t all;
            mb_init(&all);
            mp_note(&all, "ok", mb_str(&ok));
            mb_putn(&all, mb_str(&b), b.bad ? 0 : b.len);
            mb_free(&b);
            b = all;
        }
        mb_free(&ok);
    }
    look_button(&b, pg, "cleanup_look_again", "Look again");
    mp_link_button(&b, "/power", mp_tr(pg, "minion_back", "Back"), "alt");
    mp_page(pg, NAV_POWER, mp_tr(pg, "nav_cleanup", "Clean Up"), &b, NULL);
    free(items);
    mb_free(&t);
    mb_free(&b);
}

const mroute_t minion_routes_power[] = {
    { MR_GET, "/power", power },
    { MR_GET, "/power/confirm", power_ask },
    { MR_POST, "/power/do", power_do },
    { MR_GET, "/power/fan", fan_ask },
    { MR_POST, "/power/fan", fan_set },
    { MR_GET, "/power/eject", eject_ask },
    { MR_POST, "/power/eject", eject },
    { MR_GET, "/cleanup", cleanup },
    { MR_POST, "/cleanup/scan", cleanup_scan },
    { MR_GET, "/cleanup/delete", cleanup_ask },
    { MR_POST, "/cleanup/delete", cleanup_delete },
    { 0, "", NULL },
};

#endif
