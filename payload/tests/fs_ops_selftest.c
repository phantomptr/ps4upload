/* Host self-test for mgmt_fs.c, fs_delete.c and zip_extract.c: a folder that can't be read to its end
 * is an error, never a short list; and what a job uses is not deleted or moved under it. */
#include <dirent.h>
#include <errno.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

#include "ava1_app_gen.h"
#include "ava1_op.h"
#include "ava1_wire.h"
#include "dir_next.h"
#include "fs_delete.h"
#include "inflate.h"
#include "mgmt_fs.h"
#include "path_hold.h"
#include "path_policy.h"
#include "zip_extract.h"

static int failures;
#define CHECK(c)                                                         \
    do {                                                                 \
        if (!(c)) {                                                      \
            fprintf(stderr, "FAIL %s:%d: %s\n", __FILE__, __LINE__, #c); \
            failures++;                                                  \
        }                                                                \
    } while (0)

int dir_next_test_after = -1;

/* ---- AVA1's side of an operation ---- */
static ava1_op_fn g_delete, g_unzip;
static void (*g_during)(void); /* asked while an operation writes */
static char g_message[200];
int ava1_op_register(uint8_t op, ava1_op_fn fn, void *arg) {
    (void)arg;
    if (op == AVA1_JOB_OP_DELETE) g_delete = fn;
    if (op == AVA1_JOB_OP_ARCHIVE_EXTRACT) g_unzip = fn;
    return 0;
}
int ava1_op_cancelled(const ava1_op_ctx_t *c) {
    (void)c;
    return 0;
}
void ava1_op_add(ava1_op_ctx_t *c, uint64_t files, uint64_t bytes) {
    (void)c;
    (void)files;
    (void)bytes;
    if (g_during) g_during();
}
void ava1_op_set_total(ava1_op_ctx_t *c, uint64_t files, uint64_t bytes) {
    (void)c;
    (void)files;
    (void)bytes;
}
void ava1_op_message(ava1_op_ctx_t *c, const char *fmt, ...) {
    va_list ap;
    (void)c;
    va_start(ap, fmt);
    vsnprintf(g_message, sizeof g_message, fmt, ap);
    va_end(ap);
}

static char g_root[1024];
static const char *at(const char *rel) {
    static char p[4][1400];
    static int i;
    i = (i + 1) % 4;
    snprintf(p[i], sizeof p[i], "%s/%s", g_root, rel);
    return p[i];
}
static void put(const char *rel) {
    FILE *f = fopen(at(rel), "w");
    CHECK(f != NULL);
    if (f) {
        fputs("x", f);
        fclose(f);
    }
}
static int there(const char *rel) { return access(at(rel), F_OK) == 0; }

/* fs.list of `path`: its status; *n the entries. */
static int list(const char *path, int *n, char *why, size_t cap) {
    static uint8_t req[2048], out[256 * 1024];
    ava1_fs_list_t q;
    ava1_fs_list_result_t r;
    ava1_w_t w;
    size_t len = 0;
    int rc;
    memset(&q, 0, sizeof q);
    q.path = (const uint8_t *)path;
    q.path_len = (uint16_t)strlen(path);
    ava1_w_init(&w, req, sizeof req);
    CHECK(ava1_fs_list_encode(&q, &w) == 0);
    rc = mgmt_fs_list(req, (uint32_t)w.len, out, sizeof out, &len);
    *n = -1;
    why[0] = 0;
    if (rc == AVA1_STATUS_OK && ava1_fs_list_result_decode(out, len, &r) == 0) *n = (int)r.total_scanned;
    else snprintf(why, cap, "%.*s", (int)len, (const char *)out);
    return rc;
}

static int delete_path(const char *path) {
    char args[1500];
    snprintf(args, sizeof args, "{\"path\":\"%s\"}", path);
    g_message[0] = 0;
    return g_delete(NULL, NULL, (const uint8_t *)args, strlen(args));
}

static void lists(void) {
    char why[200];
    int n, i;
    mkdir(at("l"), 0777);
    put("l/a");
    put("l/b");
    CHECK(list(at("l"), &n, why, sizeof why) == AVA1_STATUS_OK && n == 2);
    for (i = 0; i < 4; i++) { /* two names, "." and "..", in any order */
        dir_next_test_after = i;
        CHECK(list(at("l"), &n, why, sizeof why) == AVA1_ERR_IO && strstr(why, "fs_list_dir_read_errno_5"));
    }
    dir_next_test_after = -1;
}

static void deletes(void) {
    mkdir(at("d"), 0777);
    mkdir(at("d/in"), 0777);
    put("d/in/f");
    dir_next_test_after = 0;
    CHECK(delete_path(at("d")) == AVA1_ERR_IO && strstr(g_message, strerror(EIO)) && there("d/in/f"));
    dir_next_test_after = -1;
    CHECK(delete_path(at("d")) == AVA1_STATUS_OK && !there("d"));
}

static int move_path(const char *from, const char *to, char *why, size_t cap) {
    uint8_t req[4096], out[512];
    ava1_fs_rename_t q;
    ava1_w_t w;
    size_t n = 0;
    int rc;
    memset(&q, 0, sizeof q);
    q.from = (const uint8_t *)from;
    q.from_len = (uint16_t)strlen(from);
    q.to = (const uint8_t *)to;
    q.to_len = (uint16_t)strlen(to);
    ava1_w_init(&w, req, sizeof req);
    CHECK(ava1_fs_rename_encode(&q, &w) == 0);
    rc = mgmt_fs_rename(req, (uint32_t)w.len, out, sizeof out, &n);
    snprintf(why, cap, "%.*s", (int)n, (const char *)out);
    return rc;
}

static void in_use(void) {
    char why[200];
    int id;
    mkdir(at("u"), 0777);
    put("u/f");
    id = path_hold(at("u/f"), HOLD_USE);
    CHECK(delete_path(at("u")) == AVA1_ERR_BUSY && strstr(g_message, "in_use_errno_16") && there("u/f"));
    CHECK(move_path(at("u"), at("v"), why, sizeof why) == AVA1_ERR_BUSY && !strcmp(why, "fs_move_in_use") && there("u/f"));
    path_let_go(id);
    id = path_hold(at("gone"), HOLD_TAKE); /* into a folder that is being deleted */
    CHECK(move_path(at("u"), at("gone/u"), why, sizeof why) != AVA1_STATUS_OK && there("u/f"));
    path_let_go(id);
    CHECK(move_path(at("u"), at("v"), why, sizeof why) == AVA1_STATUS_OK && there("v/f"));
    CHECK(delete_path(at("v")) == AVA1_STATUS_OK && !there("v"));
}

static void le(uint8_t **p, uint32_t v, int n) {
    while (n--) {
        *(*p)++ = (uint8_t)v;
        v >>= 8;
    }
}

/* A zip of one stored file, "a.txt". */
static void put_zip(const char *rel) {
    static const char text[] = "hello", name[] = "a.txt";
    uint8_t b[256], *p = b, *cd;
    uint32_t crc = inflate_crc32(0, (const uint8_t *)text, 5);
    FILE *f;
    int i;
    for (i = 0; i < 2; i++) {
        if (i) cd = p;
        le(&p, i ? 0x02014b50 : 0x04034b50, 4);
        if (i) le(&p, 20, 2);
        le(&p, 20, 2);
        le(&p, 0, 2); /* flags */
        le(&p, 0, 2); /* stored */
        le(&p, 0x21 << 16, 4);
        le(&p, crc, 4);
        le(&p, 5, 4);
        le(&p, 5, 4);
        le(&p, 5, 2);
        le(&p, 0, 2);
        if (i) {
            le(&p, 0, 2);
            le(&p, 0, 2);
            le(&p, 0, 2);
            le(&p, 0100644u << 16, 4);
            le(&p, 0, 4);
        }
        memcpy(p, name, 5);
        p += 5;
        if (!i) {
            memcpy(p, text, 5);
            p += 5;
        }
    }
    i = (int)(p - cd);
    le(&p, 0x06054b50, 4);
    le(&p, 0, 4);
    le(&p, 1, 2);
    le(&p, 1, 2);
    le(&p, (uint32_t)i, 4);
    le(&p, (uint32_t)(cd - b), 4);
    le(&p, 0, 2);
    f = fopen(at(rel), "wb");
    CHECK(f && fwrite(b, 1, (size_t)(p - b), f) == (size_t)(p - b));
    if (f) fclose(f);
}

static int g_asked;
static void while_unzipping(void) {
    void (*me)(void) = g_during;
    char why[200];
    g_during = NULL;
    g_asked++;
    CHECK(delete_path(at("z.zip")) == AVA1_ERR_BUSY && delete_path(at("out")) == AVA1_ERR_BUSY);
    CHECK(move_path(at("out"), at("out2"), why, sizeof why) == AVA1_ERR_BUSY);
    CHECK(path_hold(g_root, HOLD_TAKE) == 0); /* an eject of its drive */
    g_during = me;
}

static void unzips(void) {
    char args[3000];
    int id, rc;
    put_zip("z.zip");
    snprintf(args, sizeof args, "{\"path\":\"%s\",\"dest\":\"%s\"}", at("z.zip"), at("out"));
    id = path_hold(at("z.zip"), HOLD_TAKE);
    CHECK(g_unzip(NULL, NULL, (const uint8_t *)args, strlen(args)) == AVA1_ERR_BUSY && !there("out"));
    path_let_go(id);
    g_during = while_unzipping;
    rc = g_unzip(NULL, NULL, (const uint8_t *)args, strlen(args));
    g_during = NULL;
    CHECK(rc == AVA1_STATUS_OK && there("out/a.txt") && g_asked > 0);
    CHECK(delete_path(at("z.zip")) == AVA1_STATUS_OK && delete_path(at("out")) == AVA1_STATUS_OK && !there("out"));
}

int main(void) {
    char tmpl[1000], cmd[1100];
    const char *tmp = getenv("TMPDIR");
    snprintf(tmpl, sizeof tmpl, "%s/ps4u-fsops-XXXXXX", tmp && tmp[0] ? tmp : "/tmp");
    if (!mkdtemp(tmpl) || !realpath(tmpl, g_root)) return 2;
    path_policy_test_root(g_root);
    fs_delete_register();
    zip_extract_register();
    lists();
    deletes();
    in_use();
    unzips();
    snprintf(cmd, sizeof cmd, "rm -rf '%s'", g_root);
    if (system(cmd) != 0) failures++;
    if (failures) return 1;
    puts("fs ops selftest: ok");
    return 0;
}
