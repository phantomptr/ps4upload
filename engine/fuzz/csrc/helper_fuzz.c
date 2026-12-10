/* The PS4 helper's own C parsers (payload/src) on one input, for the helper_c fuzz target: what
 * the helper reads from the network or from files it did not write. Built by build.rs with the
 * sources' host-test switches (no Sony call, no console path). */
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "accounts.h"
#include "apps.h"
#include "inflate.h"
#include "notify_ring.h"
#include "path_policy.h"
#include "pkg_header.h"
#include "plog.h"
#include "proc_rules.h"
#include "reg_scan.h"
#include "sys_log.h"
#include "usb_eject.h"
#include "zip_index.h"

typedef struct {
    const uint8_t *p;
    size_t n;
    size_t at;
} mem_t;

static int mem_read(void *ctx, uint64_t off, void *buf, size_t n) {
    const mem_t *m = ctx;
    if (off > m->n || n > m->n - off) return -1;
    memcpy(buf, m->p + off, n);
    return 0;
}

static int mem_fill(void *ctx, uint8_t *buf, size_t cap, size_t *got) {
    mem_t *m = ctx;
    size_t k = m->n - m->at < cap ? m->n - m->at : cap;
    memcpy(buf, m->p + m->at, k);
    m->at += k;
    *got = k;
    return 0;
}

/* fill reads the input (the first member), flush counts what comes out. */
typedef struct {
    mem_t m;
    uint64_t total;
} stream_t;

static int sink(void *ctx, const uint8_t *p, size_t n) {
    stream_t *s = ctx;
    (void)p;
    s->total += n;
    return s->total > (64u << 20); /* a bomb: stop */
}

/* The registry, as the input's own bytes: key k answers when byte k%n is odd. */
static const uint8_t *g_reg;
static size_t g_reg_n;
static int f_int(uint32_t key, int *v, uint32_t *rc) {
    if (!g_reg_n || !(g_reg[key % g_reg_n] & 1)) {
        *rc = 0x800d0203u;
        return -1;
    }
    *v = (int)key;
    return 0;
}
static int f_str(uint32_t key, char *buf, size_t cap, uint32_t *rc) {
    if (!g_reg_n || !(g_reg[key % g_reg_n] & 2) || !cap) {
        *rc = 0x800d0203u;
        return -1;
    }
    snprintf(buf, cap, "s%u", (unsigned)key);
    return 0;
}
static int f_bin(uint32_t key, void *buf, size_t size, uint32_t *rc) {
    if (!g_reg_n || !(g_reg[key % g_reg_n] & 4)) {
        *rc = 0x800d0203u;
        return -1;
    }
    memset(buf, (int)(key & 0xff), size);
    return 0;
}
static void f_lock(void) {}
static long long f_now(void) {
    static long long t;
    return t += 5;
}
static const reg_scan_ops_t REG = {f_int, f_str, f_bin, f_lock, f_lock, f_now};

/* The registry for the accounts parser: every read fails, every write succeeds. */
static int a_gi(uint32_t k, int32_t *v) {
    (void)k;
    *v = 0x10000001;
    return 0;
}
static int a_gs(uint32_t k, char *b, uint32_t n) {
    (void)k;
    if (n) b[0] = 0;
    return 0;
}
static int a_gb(uint32_t k, void *b, uint32_t n) {
    (void)k;
    memset(b, 0, n);
    return 0;
}
static int a_si(uint32_t k, int32_t v) {
    (void)k;
    (void)v;
    return 0;
}
static int a_ss(uint32_t k, const char *s, uint32_t n) {
    (void)k;
    (void)s;
    (void)n;
    return 0;
}
static int a_sb(uint32_t k, const void *b, uint32_t n) {
    (void)k;
    (void)b;
    (void)n;
    return 0;
}
static const acc_ops_t ACC = {a_gi, a_gs, a_gb, a_si, a_ss, a_sb};

int ps4upload_fuzz_helper(const uint8_t *data, size_t n) {
    static char out[256 * 1024];
    char *text, small[600];
    size_t out_len = 0;
    long long ll;
    pkg_info_t pkg;
    mem_t m = {data, n, 0};
    zip_dir_t dir;
    uint64_t pos;

    /* A package header. */
    (void)pkg_header_parse(data, n, &pkg);

    /* A .zip's central directory, then its entries. */
    if (zip_find_dir(mem_read, &m, n, &dir) == 0) {
        zip_entry_t e;
        uint64_t off, end = dir.cd_offset + dir.cd_size, count = 0;
        pos = dir.cd_offset;
        while (pos < end && count++ < 4096 && zip_next_entry(mem_read, &m, &pos, end, &e) == 0) {
            char path[1024];
            (void)zip_entry_refusal(&e);
            (void)zip_name_ok(e.name);
            (void)zip_entry_path("/data/out", e.name, path, sizeof path);
            (void)zip_data_offset(mem_read, &m, &e, n, &off);
        }
    }

    /* Text bodies: JSON lookups, log levels, toasts, kernel log limits, account ids, paths. */
    text = malloc(n + 1);
    if (!text) return 0;
    memcpy(text, data, n);
    text[n] = 0;
    (void)apps_json_str(text, n, "path", small, sizeof small);
    (void)apps_json_str(text, n, "title_id", small, sizeof small);
    (void)apps_json_int(text, n, "task", &ll);
    (void)apps_title_id_ok(text);
    (void)plog_apply(text, n, 1000);
    (void)plog_describe(small, sizeof small, 1000);
    plog_reset();
    (void)notify_toast_text(text, n, small, sizeof small);
    (void)sys_log_max_bytes(text, n);
    if (n > 0) {
        char *copy = malloc(n);
        if (copy) {
            memcpy(copy, data, n);
            (void)sys_log_tail_start(copy, n, n / 2 + 1);
            (void)sys_log_clean(copy, n);
            free(copy);
        }
    }
    {
        uint8_t id[8];
        (void)acc_parse_id(text, id);
    }
    (void)acc_activate_json(&ACC, text, n, out, sizeof out, &out_len);
    (void)usb_mount_point_ok(text);
    (void)path_is_clean(text);
    (void)path_in_protected(text);
    (void)path_in_saves(text);
    (void)proc_rules_kind(text, n > 0 ? data[0] : 0, text);
    (void)proc_rules_escape(text, (unsigned)n, small, sizeof small);
    g_reg = data;
    g_reg_n = n;
    (void)reg_scan_json(&REG, text, n, out, sizeof out);
    free(text);
    return 0;
}

/* Inflating is its own entry: the input is a raw deflate stream. */
int ps4upload_fuzz_inflate(const uint8_t *data, size_t n) {
    static inflate_t inf;
    stream_t st;
    memset(&inf, 0, sizeof inf);
    st.m.p = data;
    st.m.n = n;
    st.m.at = 0;
    st.total = 0;
    inf.fill = mem_fill;
    inf.flush = sink;
    inf.ctx = &st;
    (void)inflate_crc32(0, data, n);
    return inflate_run(&inf);
}
