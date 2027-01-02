/* Host self-test for mgmt_fs.c's listing and fs_delete.c: a folder that can't be read to its end is
 * an error, never a short list. */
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
#include "mgmt_fs.h"
#include "path_policy.h"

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
static ava1_op_fn g_delete;
static char g_message[200];
int ava1_op_register(uint8_t op, ava1_op_fn fn, void *arg) {
    (void)arg;
    if (op == AVA1_JOB_OP_DELETE) g_delete = fn;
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

int main(void) {
    char tmpl[1000], cmd[1100];
    const char *tmp = getenv("TMPDIR");
    snprintf(tmpl, sizeof tmpl, "%s/ps4u-fsops-XXXXXX", tmp && tmp[0] ? tmp : "/tmp");
    if (!mkdtemp(tmpl) || !realpath(tmpl, g_root)) return 2;
    path_policy_test_root(g_root);
    fs_delete_register();
    lists();
    deletes();
    snprintf(cmd, sizeof cmd, "rm -rf '%s'", g_root);
    if (system(cmd) != 0) failures++;
    if (failures) return 1;
    puts("fs ops selftest: ok");
    return 0;
}
