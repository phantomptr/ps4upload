/* Host self-test for users_manage.c: rename (read back, put back on a mismatch), delete (refused
 * for a signed-in user or an unknown state), the calls missing on a PS4 (not_available, nothing
 * done), and the avatar list, read and apply with only avatar file names touched. */
#include "users_manage.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

static int failures;
#define CHECK(c)                                                         \
    do {                                                                 \
        if (!(c)) {                                                      \
            fprintf(stderr, "FAIL %s:%d: %s\n", __FILE__, __LINE__, #c); \
            failures++;                                                  \
        }                                                                \
    } while (0)

/* Slot 1: user 0x10000001 "Alice"; slot 2: 0x10000002 "Bob". */
static int32_t slot_uid[3] = {0, 0x10000001, 0x10000002};
static char names[3][32] = {"", "Alice", "Bob"};
static int fg = 0x10000001, list_rc, lie, destroyed, set_calls;
static int32_t logged[4] = {0x10000001, -1, -1, -1};

static int slot_of(int32_t uid) {
    int s;
    for (s = 1; s <= 2; s++)
        if (slot_uid[s] == uid) return s;
    return 0;
}
static int g_int(uint32_t k, int32_t *v) {
    if (k == acc_key(ACC_USER_ID, 1)) *v = slot_uid[1];
    else if (k == acc_key(ACC_USER_ID, 2)) *v = slot_uid[2];
    else return (int)0x800d0203;
    return 0;
}
static int g_str(uint32_t k, char *b, uint32_t n) {
    int s = k == acc_key(ACC_USER_NAME, 1) ? 1 : k == acc_key(ACC_USER_NAME, 2) ? 2 : 0;
    if (!s) return (int)0x800d0203;
    snprintf(b, n, "%s", names[s]);
    return 0;
}
static int g_bin(uint32_t k, void *b, uint32_t n) {
    (void)k, (void)b, (void)n;
    return (int)0x800d0203;
}
static int s_int(uint32_t k, int32_t v) {
    (void)k, (void)v;
    return (int)0x800d0201;
}
static int s_str(uint32_t k, const char *s, uint32_t n) {
    (void)k, (void)s, (void)n;
    return (int)0x800d0201;
}
static int s_bin(uint32_t k, const void *b, uint32_t n) {
    (void)k, (void)b, (void)n;
    return (int)0x800d0201;
}
static const acc_ops_t OPS = {g_int, g_str, g_bin, s_int, s_str, s_bin};

static int get_name(int32_t uid, char *b, size_t n) {
    int s = slot_of(uid);
    if (!s) return (int)0x80960009;
    snprintf(b, n, "%s", names[s]);
    return 0;
}
static int set_name(int32_t uid, const char *name) {
    int s = slot_of(uid);
    set_calls++;
    if (!s) return (int)0x80960009;
    snprintf(names[s], sizeof names[s], "%s", name);
    if (lie) { /* a change that did not stick as asked (once) */
        lie = 0;
        names[s][0] = 'X';
    }
    return 0;
}
static int destroy(int32_t uid) {
    int s = slot_of(uid);
    if (!s) return (int)0x80960009;
    slot_uid[s] = -1;
    destroyed++;
    return 0;
}
static int foreground(int32_t *u) {
    *u = fg;
    return 0;
}
static int login_list(int32_t ids[4]) {
    memcpy(ids, logged, sizeof logged);
    return list_rc;
}

static um_env_t ENV;
static char out[1 << 18];
typedef int (*fn_t)(const um_env_t *, const char *, size_t, char *, size_t, size_t *);
static int call(fn_t fn, const char *body) {
    size_t n = 0;
    int rc = fn(&ENV, body, strlen(body), out, sizeof out, &n);
    out[rc == 0 ? n : 0] = 0;
    return rc;
}
static void put_file(const char *path, const char *text) {
    FILE *f = fopen(path, "w");
    if (!f) {
        perror(path);
        exit(2);
    }
    fputs(text, f);
    fclose(f);
}
static int exists(const char *p) {
    struct stat st;
    return stat(p, &st) == 0;
}

int main(void) {
    char root[200], prof[260], stage[260], p[400];
    const char *tmp = getenv("TMPDIR"); /* /tmp can be a small RAM disk */
    snprintf(root, sizeof root, "%s/ps4upload-um-selftest-%d", tmp && *tmp && strlen(tmp) < 64 ? tmp : "/tmp", (int)getpid());
    snprintf(prof, sizeof prof, "%s/profile", root);
    snprintf(stage, sizeof stage, "%s/stage", root);
    mkdir(root, 0700);
    mkdir(prof, 0700);
    mkdir(stage, 0700);
    ENV = (um_env_t){&OPS, get_name, set_name, destroy, foreground, login_list, prof, stage};

    CHECK(um_user_name_ok("Alice_2") && um_user_name_ok("A b") && !um_user_name_ok("") && !um_user_name_ok(" lead"));
    CHECK(!um_user_name_ok("12345678901234567") && um_user_name_ok("1234567890123456") && !um_user_name_ok("a\"b"));
    CHECK(um_avatar_name_ok("avatar64.dds") && um_avatar_name_ok("picture.png") && um_avatar_name_ok("online.json"));
    CHECK(!um_avatar_name_ok("../avatar.png") && !um_avatar_name_ok("avatar.png.bak") && !um_avatar_name_ok("profile.dat"));

    /* Rename: read back. */
    CHECK(call(um_rename_json, "{\"slot\":2,\"user_id\":268435458,\"name\":\"Robert\"}") == 0);
    CHECK(strstr(out, "\"ok\":true") && strstr(out, "\"before\":\"Bob\",\"after\":\"Robert\""));
    /* A stale list (the slot holds someone else), a bad name, an empty slot. */
    CHECK(call(um_rename_json, "{\"slot\":2,\"user_id\":268435457,\"name\":\"X\"}") == 0 && strstr(out, "\"changed\""));
    CHECK(call(um_rename_json, "{\"slot\":2,\"user_id\":268435458,\"name\":\"\"}") == 0 && strstr(out, "bad_request"));
    CHECK(call(um_rename_json, "{\"slot\":3,\"user_id\":268435459,\"name\":\"X\"}") == 0 && strstr(out, "no_user"));
    /* It did not stick: the old name goes back. */
    lie = 1;
    CHECK(call(um_rename_json, "{\"slot\":2,\"user_id\":268435458,\"name\":\"Bobby\"}") == 0 && strstr(out, "readback_mismatch"));
    lie = 0;
    CHECK(strcmp(names[2], "Robert") == 0);
    /* The PS4 lacks the call: nothing done. */
    set_calls = 0;
    ENV.set_name = NULL;
    CHECK(call(um_rename_json, "{\"slot\":2,\"user_id\":268435458,\"name\":\"Z\"}") == 0 && strstr(out, "not_available"));
    CHECK(set_calls == 0);
    ENV.set_name = set_name;

    /* Delete: never the user in front, nor one signed in, nor when the list is unreadable. */
    CHECK(call(um_delete_json, "{\"slot\":1,\"user_id\":268435457}") == 0 && strstr(out, "user_signed_in"));
    logged[1] = 0x10000002;
    fg = 0;
    CHECK(call(um_delete_json, "{\"slot\":2,\"user_id\":268435458}") == 0 && strstr(out, "user_signed_in"));
    logged[1] = -1;
    list_rc = -1;
    CHECK(call(um_delete_json, "{\"slot\":2,\"user_id\":268435458}") == 0 && strstr(out, "user_state_unknown"));
    list_rc = 0;
    ENV.destroy = NULL;
    CHECK(call(um_delete_json, "{\"slot\":2,\"user_id\":268435458}") == 0 && strstr(out, "not_available"));
    ENV.destroy = destroy;
    CHECK(destroyed == 0);
    CHECK(call(um_delete_json, "{\"slot\":2,\"user_id\":268435458}") == 0 && strstr(out, "\"ok\":true") && strstr(out, "\"slot_now_empty\":true"));
    CHECK(destroyed == 1);

    /* Avatar: user 1's folder with two avatar files and one other file, never touched. */
    snprintf(p, sizeof p, "%s/0x10000001", prof);
    mkdir(p, 0700);
    snprintf(p, sizeof p, "%s/0x10000001/avatar64.dds", prof);
    put_file(p, "old64");
    snprintf(p, sizeof p, "%s/0x10000001/picture.png", prof);
    put_file(p, "oldpng");
    snprintf(p, sizeof p, "%s/0x10000001/other.bin", prof);
    put_file(p, "keep");
    CHECK(call(um_avatar_json, "{\"op\":\"list\",\"user_id\":268435457}") == 0);
    CHECK(strstr(out, "\"dir_exists\":true") && strstr(out, "{\"name\":\"avatar64.dds\",\"size\":5}") && !strstr(out, "other.bin"));
    CHECK(call(um_avatar_json, "{\"op\":\"read\",\"user_id\":268435457,\"name\":\"avatar64.dds\",\"offset\":1}") == 0);
    CHECK(strstr(out, "\"size\":5,\"offset\":1,\"hex\":\"6c643634\""));
    CHECK(call(um_avatar_json, "{\"op\":\"read\",\"user_id\":268435457,\"name\":\"other.bin\"}") == 0 && strstr(out, "bad_request"));
    CHECK(call(um_avatar_json, "{\"op\":\"list\",\"user_id\":12345}") == 0 && strstr(out, "no_user"));
    CHECK(call(um_avatar_json, "{\"op\":\"apply\",\"user_id\":268435457}") == 0 && strstr(out, "no_stage"));

    /* Apply: the staged files replace, a staged odd name is left alone. */
    snprintf(p, sizeof p, "%s/0x10000001", stage);
    mkdir(p, 0700);
    snprintf(p, sizeof p, "%s/0x10000001/avatar64.dds", stage);
    put_file(p, "new64");
    snprintf(p, sizeof p, "%s/0x10000001/avatar128.dds", stage);
    put_file(p, "new128");
    snprintf(p, sizeof p, "%s/0x10000001/evil.sh", stage);
    put_file(p, "x");
    /* A link and a folder with avatar names: left alone, not copied, not a failure. */
    {
        char l[400];
        snprintf(l, sizeof l, "%s/0x10000001/picture.png", stage);
        CHECK(symlink("/etc/hosts", l) == 0);
        snprintf(l, sizeof l, "%s/0x10000001/online.json", stage);
        CHECK(mkdir(l, 0700) == 0);
    }
    CHECK(call(um_avatar_json, "{\"op\":\"apply\",\"user_id\":268435457}") == 0 && strstr(out, "\"copied\":2,\"removed\":0"));
    {
        char got[64] = {0};
        FILE *f;
        snprintf(p, sizeof p, "%s/0x10000001/picture.png", prof);
        f = fopen(p, "r");
        CHECK(f && fread(got, 1, sizeof got - 1, f) == 6 && strcmp(got, "oldpng") == 0);
        if (f) fclose(f);
    }
    /* A staged file bigger than any picture is not copied onto the system drive: the apply fails,
     * what was there stays. */
    {
        FILE *f;
        struct stat st;
        snprintf(p, sizeof p, "%s/0x10000001/avatar260.dds", stage);
        f = fopen(p, "w");
        CHECK(f != NULL);
        if (f) {
            CHECK(fseek(f, (long)UM_AVATAR_MAX, SEEK_SET) == 0 && fputc('x', f) != EOF);
            fclose(f);
        }
        CHECK(call(um_avatar_json, "{\"op\":\"apply\",\"user_id\":268435457}") == 0 && strstr(out, "\"err\":\"io\""));
        unlink(p);
        snprintf(p, sizeof p, "%s/0x10000001/avatar260.dds", prof);
        CHECK(stat(p, &st) != 0);
        snprintf(p, sizeof p, "%s/0x10000001/avatar260.dds.ps4upload-tmp", prof);
        CHECK(stat(p, &st) != 0);
    }
    snprintf(p, sizeof p, "%s/0x10000001/online.json", stage);
    rmdir(p);
    snprintf(p, sizeof p, "%s/0x10000001/picture.png", stage);
    unlink(p);
    CHECK(call(um_avatar_json, "{\"op\":\"list\",\"user_id\":268435457}") == 0 && strstr(out, "avatar128.dds"));
    snprintf(p, sizeof p, "%s/0x10000001/evil.sh", prof);
    CHECK(!exists(p));
    /* Undo: the old file back, the new name removed, other.bin kept. */
    snprintf(p, sizeof p, "%s/0x10000001/evil.sh", stage);
    unlink(p);
    snprintf(p, sizeof p, "%s/0x10000001/avatar64.dds", stage);
    put_file(p, "old64");
    CHECK(call(um_avatar_json, "{\"op\":\"apply\",\"user_id\":268435457,\"remove\":\"avatar128.dds/other.bin/../x\"}") == 0);
    CHECK(strstr(out, "\"copied\":1,\"removed\":1"));
    snprintf(p, sizeof p, "%s/0x10000001/other.bin", prof);
    CHECK(exists(p));
    snprintf(p, sizeof p, "%s/0x10000001/avatar128.dds", prof);
    CHECK(!exists(p));

    /* A file staged by an apply that did not finish is not part of the next one: with "files", only
     * the names given are copied, and the stale one is removed from the stage. */
    snprintf(p, sizeof p, "%s/0x10000001", stage);
    mkdir(p, 0700);
    snprintf(p, sizeof p, "%s/0x10000001/avatar64.dds", stage);
    put_file(p, "again64");
    snprintf(p, sizeof p, "%s/0x10000001/avatar128.dds", stage);
    put_file(p, "stale128");
    CHECK(call(um_avatar_json, "{\"op\":\"apply\",\"user_id\":268435457,\"files\":\"avatar64.dds/picture.png\"}") == 0);
    CHECK(strstr(out, "\"copied\":1,\"removed\":0"));
    snprintf(p, sizeof p, "%s/0x10000001/avatar128.dds", prof);
    CHECK(!exists(p));
    snprintf(p, sizeof p, "%s/0x10000001/avatar128.dds", stage);
    CHECK(!exists(p));

    {
        char cmd[300];
        snprintf(cmd, sizeof cmd, "rm -rf '%s'", root);
        if (system(cmd) != 0) fprintf(stderr, "cleanup failed: %s\n", root);
    }
    if (failures) {
        fprintf(stderr, "%d failure(s)\n", failures);
        return 1;
    }
    puts("users_manage selftest: ok");
    return 0;
}
