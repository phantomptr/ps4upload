/* See cheats_mem.h. Not tested on a PS4 yet.
 *
 * The bytes are read and written with the PS4 Payload SDK's own mdbg_copyout and mdbg_copyin: the
 * console's debugger call. The game is not stopped and no page's protection is changed. Where the
 * game's program is loaded comes from the SDK's kernel_dynlib_mapbase_addr. No kernel offset or
 * call of our own is used. */
#include "cheats_mem.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "apps.h"

typedef struct {
    uint64_t addr;
    int len;
    uint8_t on[CM_BYTES_MAX], off[CM_BYTES_MAX], cur[CM_BYTES_MAX];
} loc_t;

enum { LOC_OTHER = -1, LOC_OFF = 0, LOC_ON = 1 };

/* The address of a location (of length 0) whose module is not in the game. */
#define NO_MODULE UINT64_MAX

static int refuse(char *out, size_t cap, size_t *out_len, const char *err, int at) {
    int n = at > 0 ? snprintf(out, cap, "{\"ok\":false,\"err\":\"%s\",\"at\":%d}", err, at)
                   : snprintf(out, cap, "{\"ok\":false,\"err\":\"%s\"}", err);
    if (n < 0 || (size_t)n >= cap) return -1;
    *out_len = (size_t)n;
    return 0;
}

/* A user address, above the null page. */
static int addr_ok(uint64_t a, int len) {
    uint64_t end = a + (uint64_t)len;
    return len > 0 && a >= 0x10000ULL && end > a && end <= 0x800000000000ULL;
}

static int hex(char c) {
    if (c >= '0' && c <= '9') return c - '0';
    if (c >= 'a' && c <= 'f') return c - 'a' + 10;
    if (c >= 'A' && c <= 'F') return c - 'A' + 10;
    return -1;
}

/* Up to 16 hex digits and the `stop` after them. 0, or -1. */
static int hex_num(const char **p, const char *end, char stop, uint64_t *v) {
    int n = 0;
    *v = 0;
    while (*p < end && **p != stop) {
        int d = hex(**p);
        if (d < 0 || ++n > 16) return -1;
        *v = *v * 16 + (uint64_t)d;
        (*p)++;
    }
    if (n == 0 || *p >= end) return -1;
    (*p)++;
    return 0;
}

/* Bytes in hex up to `stop` (taken too) or the end of the text: how many, or -1. */
static int hex_bytes(const char **p, const char *end, char stop, uint8_t *out) {
    int n = 0;
    while (*p < end && **p != stop) {
        int h = hex(**p), l;
        if (h < 0 || *p + 1 >= end) return -1;
        l = hex((*p)[1]);
        if (l < 0 || n >= CM_BYTES_MAX) return -1;
        out[n++] = (uint8_t)(h * 16 + l);
        *p += 2;
    }
    if (*p < end) (*p)++;
    return n > 0 ? n : -1;
}

/* One location into l, its address worked out with ops. 0; -1 not one; -2 its module is not
 * loaded. */
static int parse_loc(const cm_ops_t *ops, int pid, const char **p, const char *end, loc_t *l) {
    int absolute = 0, n_on, n_off, n = 0;
    uint64_t off = 0, base = 0;
    uint32_t handle = 0;
    if (**p == 'a') {
        absolute = 1;
        (*p)++;
    } else {
        while (*p < end && **p >= '0' && **p <= '9') {
            if (++n > 5) return -1;
            handle = handle * 10 + (uint32_t)(**p - '0');
            (*p)++;
        }
        if (n == 0) return -1;
    }
    if (*p >= end || **p != ':') return -1;
    (*p)++;
    if (hex_num(p, end, ':', &off) != 0) return -1;
    n_on = hex_bytes(p, end, ':', l->on);
    n_off = n_on > 0 ? hex_bytes(p, end, ';', l->off) : -1;
    if (n_on <= 0 || n_off != n_on) return -1;
    l->len = n_on;
    if (!absolute) {
        base = ops->base(pid, handle);
        if (!addr_ok(base, 1)) return -2;
    }
    l->addr = base + off;
    return l->addr < base || !addr_ok(l->addr, l->len) ? -1 : 0;
}

static int state_of(const loc_t *l) {
    if (memcmp(l->cur, l->on, (size_t)l->len) == 0) return LOC_ON;
    if (memcmp(l->cur, l->off, (size_t)l->len) == 0) return LOC_OFF;
    return LOC_OTHER;
}

static int all_is(const uint8_t *b, int len, uint8_t v) {
    int i;
    for (i = 0; i < len; i++)
        if (b[i] != v) return 0;
    return 1;
}

/* A code cave: filler (int3 or zero) where nothing of the game runs. */
static int is_cave(const loc_t *l) { return all_is(l->off, l->len, 0xCC) || all_is(l->off, l->len, 0); }

/* Caves first, then the rest, each in the file's order; turning off, the reverse. */
static void write_order(const loc_t *l, int n, int on, int *order) {
    int k = 0, i;
    for (i = 0; i < n; i++)
        if (is_cave(&l[i])) order[k++] = i;
    for (i = 0; i < n; i++)
        if (!is_cave(&l[i])) order[k++] = i;
    for (i = 0; !on && i < n / 2; i++) {
        int t = order[i];
        order[i] = order[n - 1 - i];
        order[n - 1 - i] = t;
    }
}

/* Two locations over the same bytes could not both be put back as they were: the second's number
 * (from 1), or 0 when there are none. */
static int overlap(const loc_t *l, int n) {
    int i, j;
    for (i = 0; i < n; i++)
        for (j = i + 1; j < n; j++)
            if (l[i].addr < l[j].addr + (uint64_t)l[j].len && l[j].addr < l[i].addr + (uint64_t)l[i].len) return j + 1;
    return 0;
}

/* Written, and read back the same: 0, or -1. */
static int put(const cm_ops_t *ops, int pid, const loc_t *l, const uint8_t *b) {
    uint8_t back[CM_BYTES_MAX];
    if (ops->write(pid, l->addr, b, (size_t)l->len) != 0) return -1;
    if (ops->read(pid, l->addr, back, (size_t)l->len) != 0) return -1;
    return memcmp(back, b, (size_t)l->len) == 0 ? 0 : -1;
}

static int same_game(const cm_ops_t *ops, const cm_game_t *want) {
    cm_game_t g;
    memset(&g, 0, sizeof g);
    return ops->game(&g) == 1 && g.pid == want->pid && strcmp(g.title, want->title) == 0;
}

int cheats_mem_status(const cm_ops_t *ops, char *out, size_t cap, size_t *out_len) {
    const char *why = "";
    cm_game_t g;
    int sup = ops->supported(&why), run, n;
    memset(&g, 0, sizeof g);
    run = ops->game(&g) == 1;
    n = snprintf(out, cap,
                 "{\"ok\":true,\"supported\":%s,\"why\":\"%s\",\"game_running\":%s,\"game_title_id\":\"%s\",\"game_pid\":%d}",
                 sup ? "true" : "false", sup ? "" : why, run ? "true" : "false", run ? g.title : "", run ? g.pid : 0);
    if (n < 0 || (size_t)n >= cap) return -1;
    *out_len = (size_t)n;
    return 0;
}

int cheats_mem_toggle(const cm_ops_t *ops, const char *body, size_t len, char *out, size_t cap, size_t *out_len) {
    cm_game_t want, now;
    long long pid, on;
    const char *why = "", *err = NULL, *p, *end;
    char *w = NULL;
    loc_t *l = NULL;
    int *order = NULL, n = 0, i, rc, at = 0, changed = 0, any_on = 0;
    memset(&want, 0, sizeof want);
    memset(&now, 0, sizeof now);
    if (apps_json_str(body, len, "title_id", want.title, sizeof want.title) != 0 || !apps_title_id_ok(want.title) ||
        apps_json_int(body, len, "pid", &pid) != 0 || pid <= 1 || pid > 0x7fffffff ||
        apps_json_int(body, len, "on", &on) != 0 || (on != 0 && on != 1))
        return refuse(out, cap, out_len, "bad_request", 0);
    want.pid = (int)pid;
    if (!ops->supported(&why)) return refuse(out, cap, out_len, "not_supported", 0);
    if (ops->game(&now) != 1) return refuse(out, cap, out_len, "no_game", 0);
    if (now.pid != want.pid || strcmp(now.title, want.title) != 0) return refuse(out, cap, out_len, "other_game", 0);

    w = malloc(len + 1);
    l = malloc(CM_LOCS_MAX * sizeof *l);
    order = malloc(CM_LOCS_MAX * sizeof *order);
    if (!w || !l || !order) {
        err = "not_ready"; /* out of memory: worth trying again */
        goto done;
    }
    if (apps_json_str(body, len, "w", w, len + 1) != 0) {
        err = "bad_request";
        goto done;
    }
    for (p = w, end = w + strlen(w); p < end;) {
        if (n >= CM_LOCS_MAX) {
            err = "bad_request";
            at = n;
            goto done;
        }
        rc = parse_loc(ops, want.pid, &p, end, &l[n]);
        n++;
        if (rc == -2 && !on) { /* off: nothing of it can be in a module that is not there */
            l[n - 1].addr = NO_MODULE;
            l[n - 1].len = 0;
            continue;
        }
        if (rc != 0) {
            err = rc == -2 ? "not_ready" : "bad_request";
            at = n;
            goto done;
        }
    }
    if (n == 0 || (i = overlap(l, n)) != 0) {
        at = n == 0 ? 0 : i;
        err = "bad_request";
        goto done;
    }

    /* All of them are read before anything is written. Turning off looks at every one, also after
     * one that does not fit. */
    for (i = 0; i < n; i++) {
        const char *why_not = NULL;
        if (l[i].addr == NO_MODULE) {
            why_not = "not_ready";
        } else if (ops->read(want.pid, l[i].addr, l[i].cur, (size_t)l[i].len) != 0) {
            if (!same_game(ops, &want)) {
                err = "no_game";
                at = i + 1;
                goto done;
            }
            why_not = "unreadable";
        } else {
            int st = state_of(&l[i]);
            if (st == LOC_ON) any_on = 1;
            /* All zero where the game has code: the page is not loaded yet. */
            if (st == LOC_OTHER) why_not = all_is(l[i].cur, l[i].len, 0) ? "not_ready" : "mismatch";
        }
        if (why_not && !err) {
            err = why_not;
            at = i + 1;
        }
        if (err && on) goto done;
    }
    if (err) {
        /* Off, and nothing of the cheat is in the game (it is for another build of it, say): there
         * is nothing to put back. Refused, its switch could never be turned off. */
        if (!any_on) err = NULL;
        goto done;
    }
    write_order(l, n, (int)on, order);
    for (i = 0; i < n; i++) {
        loc_t *t = &l[order[i]];
        const uint8_t *b = on ? t->on : t->off;
        int k, lost = 0;
        if (memcmp(t->cur, b, (size_t)t->len) == 0) continue;
        if (changed == 0) {
            /* Asked once more right before the first write: is it still that game? */
            if (!same_game(ops, &want)) {
                err = "no_game";
                goto done;
            }
            ops->writing(&want, n, (int)on);
        }
        if (put(ops, want.pid, t, b) == 0) {
            changed++;
            continue;
        }
        at = order[i] + 1;
        if (!same_game(ops, &want)) { /* it closed: nothing to put back, and nowhere to */
            err = "no_game";
            goto done;
        }
        /* This one may be half written: it goes back too, then the earlier ones, newest first. */
        if (put(ops, want.pid, t, t->cur) != 0) lost = 1;
        for (k = i - 1; k >= 0; k--) {
            loc_t *u = &l[order[k]];
            if (memcmp(u->cur, on ? u->on : u->off, (size_t)u->len) == 0) continue;
            if (put(ops, want.pid, u, u->cur) != 0) lost = 1;
        }
        err = lost ? "write_lost" : "write_failed";
        goto done;
    }
done:
    free(w);
    free(l);
    free(order);
    if (err) return refuse(out, cap, out_len, err, at);
    n = snprintf(out, cap, "{\"ok\":true,\"changed\":%d}", changed);
    if (n < 0 || (size_t)n >= cap) return -1;
    *out_len = (size_t)n;
    return 0;
}

#ifndef CHEATS_MEM_HOST_TEST
/* ── The console ─────────────────────────────────────────────────────────────────────────────── */
#include <pthread.h>

#include <ps4/kernel.h>
#include <ps4/mdbg.h>

#include "cred_lock.h"
#include "proc_list.h"
#include "start_trace.h"

/* One request at a time: two over the same bytes must not mix their reads and writes. */
static pthread_mutex_t g_mu = PTHREAD_MUTEX_INITIALIZER;

static int c_supported(const char **why) {
    /* What the SDK's start code found out about this PS4's kernel: 0 on a system it does not know. */
    if (kernel_get_fw_version() == 0) {
        *why = "firmware";
        return 0;
    }
    if (!KERNEL_ADDRESS_ALLPROC || !KERNEL_ADDRESS_IMAGE_BASE) {
        *why = "kernel";
        return 0;
    }
    return 1;
}

static int c_game(cm_game_t *g) { return proc_game_in_front(&g->pid, g->title, sizeof g->title); }

/* The look-up walks kernel lists: kept for the last game, module 0 (what nearly every cheat uses). */
static int g_looks; /* under g_mu: looked up since this toggle began (up to 1,024 locations) */
static uint64_t c_base(int pid, uint32_t handle) {
    static int known_pid;
    static uint64_t known;
    uint64_t b;
    int first;
    if (handle == 0 && pid == known_pid) return known;
    first = g_looks++ == 0;
    if (first) start_tracef("CHEATS look for module %u of pid %d", (unsigned)handle, pid);
    cred_lock();
    b = (uint64_t)kernel_dynlib_mapbase_addr(pid, handle);
    cred_unlock();
    if (first) start_tracef("CHEATS module %u at 0x%llx", (unsigned)handle, (unsigned long long)b);
    if (handle != 0) return b;
    /* A location must still hold the cheat's original bytes there. */
    if (!addr_ok(b, 1)) return CM_PS4_EXE_BASE;
    known_pid = pid;
    known = b;
    return b;
}

static int c_copyout(int pid, uint64_t addr, uint8_t *out, size_t len) {
    int rc;
    cred_lock();
    rc = mdbg_copyout(pid, (intptr_t)addr, out, len);
    cred_unlock();
    return rc;
}

/* mdbg_copyout can answer 0 with only part of it read: it is read over two fillers, and bytes that
 * came out the same both times were read. One the game changed in between is read again. */
static int c_read(int pid, uint64_t addr, uint8_t *out, size_t len) {
    static int said;
    uint8_t twice[CM_BYTES_MAX];
    int go, first = said != pid;
    if (len > sizeof twice) return -1;
    if (first) start_tracef("CHEATS first read, pid %d", pid);
    said = pid;
    for (go = 0; go < 3; go++) {
        memset(out, 0xA5, len);
        memset(twice, 0x5A, len);
        if (c_copyout(pid, addr, out, len) != 0 || c_copyout(pid, addr, twice, len) != 0) break;
        if (memcmp(out, twice, len) == 0) {
            if (first) start_trace("CHEATS first read ok");
            return 0;
        }
    }
    if (first) start_trace("CHEATS first read failed");
    return -1;
}

static int c_write(int pid, uint64_t addr, const uint8_t *b, size_t len) {
    int rc;
    cred_lock();
    rc = mdbg_copyin(pid, b, (intptr_t)addr, len);
    cred_unlock();
    return rc == 0 ? 0 : -1;
}

static void c_writing(const cm_game_t *g, int locs, int on) {
    start_tracef("CHEATS write %s pid %d: %d location(s), %s", g->title, g->pid, locs, on ? "on" : "off");
}

static const cm_ops_t OPS = { c_supported, c_game, c_base, c_read, c_write, c_writing };

int cheats_status_rpc(uint8_t *out, size_t cap, size_t *out_len) {
    return cheats_mem_status(&OPS, (char *)out, cap, out_len);
}

int cheats_toggle_rpc(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len) {
    int rc;
    if (len > CM_BODY_MAX) return refuse((char *)out, cap, out_len, "bad_request", 0);
    pthread_mutex_lock(&g_mu);
    g_looks = 0;
    rc = cheats_mem_toggle(&OPS, body, len, (char *)out, cap, out_len);
    pthread_mutex_unlock(&g_mu);
    return rc;
}
#endif
