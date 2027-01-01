/* Host self-test for np_signin.c with a fake registry and temporary folders: the backup (keys at
 * slot 1's and the user's offsets, the four files, kept and never replaced), the refusals, and a
 * restore after a pretend sign-in that puts every value and file back. */
#include "np_signin.h"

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

#define NK 256
static struct {
    uint32_t key;
    int type; /* 0 int, 1 str, 2 bin */
    int32_t i;
    char s[80];
    uint8_t b[8];
} reg[NK];
static int nreg, fail_set_key, writes;
static int32_t fg_user;

static int find(uint32_t key) {
    int i;
    for (i = 0; i < nreg; i++)
        if (reg[i].key == key) return i;
    return -1;
}
static int add(uint32_t key, int type) {
    int i = find(key);
    if (i >= 0) return i;
    reg[nreg].key = key;
    reg[nreg].type = type;
    return nreg++;
}
static int g_int(uint32_t k, int32_t *v) {
    int i = find(k);
    if (i < 0 || reg[i].type != 0) return (int)0x800d0203;
    *v = reg[i].i;
    return 0;
}
static int g_str(uint32_t k, char *b, uint32_t n) {
    int i = find(k);
    if (i < 0 || reg[i].type != 1) return (int)0x800d0203;
    memcpy(b, reg[i].s, n);
    return 0;
}
static int g_bin(uint32_t k, void *b, uint32_t n) {
    int i = find(k);
    if (i < 0 || reg[i].type != 2 || n != 8) return (int)0x800d0203;
    memcpy(b, reg[i].b, 8);
    return 0;
}
static int s_int(uint32_t k, int32_t v) {
    if (k == (uint32_t)fail_set_key) return (int)0x800d0201;
    reg[add(k, 0)].i = v;
    writes++;
    return 0;
}
static int s_str(uint32_t k, const char *s, uint32_t n) {
    int i;
    if (k == (uint32_t)fail_set_key) return (int)0x800d0201;
    i = add(k, 1);
    memset(reg[i].s, 0, sizeof reg[i].s);
    memcpy(reg[i].s, s, n);
    writes++;
    return 0;
}
/* A text as a fixed-width value: s_str reads all n bytes, as the console does. */
static void s_text(uint32_t k, const char *text, uint32_t n) {
    char b[80];
    memset(b, 0, sizeof b);
    snprintf(b, sizeof b, "%s", text);
    s_str(k, b, n);
}
static int s_bin(uint32_t k, const void *b, uint32_t n) {
    (void)k;
    (void)b;
    (void)n;
    return (int)0x800d0201; /* never written here */
}
static int foreground(int32_t *u) {
    *u = fg_user;
    return 0;
}
static const acc_ops_t OPS = {g_int, g_str, g_bin, s_int, s_str, s_bin};

static char root[256], sys_home[300], user_home[300], backup_dir[300];
static np_env_t ENV;

static void put_file(const char *path, const char *text) {
    FILE *f = fopen(path, "w");
    if (!f) {
        perror(path);
        exit(2);
    }
    fputs(text, f);
    fclose(f);
}
static int read_file(const char *path, char *buf, size_t cap) {
    FILE *f = fopen(path, "r");
    size_t n;
    if (!f) return -1;
    n = fread(buf, 1, cap - 1, f);
    buf[n] = 0;
    fclose(f);
    return (int)n;
}
static int exists(const char *path) {
    struct stat st;
    return stat(path, &st) == 0;
}

typedef int (*fn_t)(const np_env_t *, const char *, size_t, char *, size_t, size_t *);
static char out[1 << 20];
static int call(fn_t fn, const char *body) {
    size_t n = 0;
    int rc = fn(&ENV, body, strlen(body), out, sizeof out, &n);
    out[rc == 0 ? n : 0] = 0;
    return rc;
}

/* What the sign-in payload does, roughly: the keys at slot 1's and slot 2's offsets, the files. */
static void pretend_signin(uint32_t uid) {
    char p[400];
    unsigned off;
    for (off = 0; off <= 0x10000u; off += 0x10000u) {
        s_text(125874188u + off, "FakeUser", 17);
        s_text(125874193u + off, "1983-04-12", 11);
        s_int(125874185u + off, 2);
        s_int(125874186u + off, 0);
        s_int(125830144u + off, 1);
    }
    snprintf(p, sizeof p, "%s/%x/np/auth.dat", sys_home, uid);
    put_file(p, "new auth");
    snprintf(p, sizeof p, "%s/%x/config.dat", sys_home, uid);
    put_file(p, "new config");
    snprintf(p, sizeof p, "%s/%x/np/account.dat", user_home, uid);
    put_file(p, "new account");
    snprintf(p, sizeof p, "%s/%x/np/token.dat", user_home, uid);
    put_file(p, "new token");
}

int main(void) {
    char p[400], buf[416]; /* p + ".restored" fits */
    const uint32_t uid2 = 0x10000002u;
    const char *tmp = getenv("TMPDIR"); /* /tmp can be a small RAM disk */
    snprintf(root, sizeof root, "%s/ps4upload-np-selftest-%d", tmp && *tmp && strlen(tmp) < 64 ? tmp : "/tmp", (int)getpid());
    snprintf(sys_home, sizeof sys_home, "%s/sys", root);
    snprintf(user_home, sizeof user_home, "%s/user", root);
    snprintf(backup_dir, sizeof backup_dir, "%s/np-backup", root);
    mkdir(root, 0700);
    mkdir(sys_home, 0700);
    mkdir(user_home, 0700);
    snprintf(p, sizeof p, "%s/%x", sys_home, uid2);
    mkdir(p, 0700);
    snprintf(p, sizeof p, "%s/%x/np", sys_home, uid2);
    mkdir(p, 0700);
    snprintf(p, sizeof p, "%s/%x", user_home, uid2);
    mkdir(p, 0700);
    snprintf(p, sizeof p, "%s/%x/np", user_home, uid2);
    mkdir(p, 0700);
    ENV.reg = &OPS;
    ENV.foreground = foreground;
    ENV.sys_home = sys_home;
    ENV.user_home = user_home;
    ENV.backup_dir = backup_dir;

    /* Slot 1: someone else (never activated); slot 2: the foreground user, activated offline;
     * slot 3: a user without an account id. */
    reg[add(0x07800100u, 0)].i = 0x10000001;
    reg[add(0x07810100u, 0)].i = (int32_t)uid2;
    memset(reg[add(0x07810500u, 2)].b, 0x22, 8);
    reg[add(0x07820100u, 0)].i = 0x10000003;
    snprintf(reg[add(125874188u, 1)].s, 80, "SlotOne");      /* slot 1's online id */
    /* slot 1's sign-in id: its backup row is longer than a short line buffer, and a piece of it
     * starts with 'f' (the 25th byte, 'o' = 0x6f): the backup's slot must still be found. */
    snprintf(reg[add(125830656u, 1)].s, 80, "abcdefghijklmnopqrstuvwxoz@example.com");
    add(125874188u + 0x10000u, 1);                           /* slot 2's: readable, empty */
    reg[add(125874185u + 0x10000u, 0)].i = 0;                /* slot 2's sub account */
    reg[add(125830144u + 0x10000u, 0)].i = 7;                /* slot 2's auto login */
    reg[add(ACC_LOGIN_FLAG + 0x10000u, 0)].i = 6;
    fg_user = (int32_t)uid2;
    /* config.dat and token.dat were there; auth.dat and account.dat were not. */
    snprintf(p, sizeof p, "%s/%x/config.dat", sys_home, uid2);
    put_file(p, "old config");
    snprintf(p, sizeof p, "%s/%x/np/token.dat", user_home, uid2);
    put_file(p, "old token");

    /* State before: activated, not signed in, no backup. */
    CHECK(call(np_state_json, "{\"slot\":2}") == 0);
    CHECK(strstr(out, "\"ok\":true,\"slot\":2,\"user_id\":268435458,\"activated\":true,\"signed_in\":false,\"online_id\":\"\""));
    CHECK(strstr(out, "\"sub_account\":0") && strstr(out, "\"age\":null") && strstr(out, "\"login_flag\":6"));
    CHECK(strstr(out, "\"files\":{\"auth_dat\":false,\"config_dat\":true,\"account_dat\":false,\"token_dat\":true}"));
    CHECK(strstr(out, "\"backup\":false"));

    /* Refusals: a bad slot, an empty one, not the foreground user, not activated. */
    CHECK(call(np_backup_json, "{\"slot\":0}") == 0 && strstr(out, "bad_request"));
    CHECK(call(np_backup_json, "{\"slot\":5}") == 0 && strstr(out, "\"err\":\"no_user\""));
    CHECK(call(np_backup_json, "{\"slot\":1}") == 0 && strstr(out, "\"err\":\"not_foreground\""));
    fg_user = 0x10000003;
    CHECK(call(np_backup_json, "{\"slot\":3}") == 0 && strstr(out, "\"err\":\"not_activated\""));
    fg_user = (int32_t)uid2;
    CHECK(call(np_restore_json, "{\"slot\":2}") == 0 && strstr(out, "\"err\":\"no_backup\""));
    CHECK(writes == 0);

    /* The backup: slot 1's rows and slot 2's, and the four file rows. A link left where its
     * temporary copy goes is not followed. */
    {
        char decoy[400], link_at[420];
        snprintf(decoy, sizeof decoy, "%s/decoy", root);
        put_file(decoy, "keep");
        mkdir(backup_dir, 0700);
        snprintf(link_at, sizeof link_at, "%s/0x%08X.txt.tmp", backup_dir, uid2);
        CHECK(symlink(decoy, link_at) == 0);
        CHECK(call(np_backup_json, "{\"slot\":2}") == 0);
        CHECK(read_file(decoy, p, sizeof p) == 4 && memcmp(p, "keep", 4) == 0);
    }
    CHECK(strstr(out, "\"ok\":true,\"slot\":2,\"user_id\":268435458,\"created\":true,\"text\":\"ps4upload-np-backup 1\\nuid 268435458\\nslot 1\\n"));
    CHECK(strstr(out, "\\nslot 2\\n") && strstr(out, "\\nf 3 1 6f6c6420746f6b656e\\n") && strstr(out, "\\nf 0 0 \\n"));
    CHECK(writes == 0);
    snprintf(p, sizeof p, "%s/0x%08X.txt", backup_dir, uid2);
    CHECK(exists(p));
    {
        struct stat st; /* sign-in data: only the helper reads it */
        CHECK(stat(p, &st) == 0 && (st.st_mode & 0777) == 0600);
    }
    CHECK(call(np_state_json, "{\"slot\":2}") == 0 && strstr(out, "\"backup\":true,\"backup_slot\":2"));

    /* The sign-in runs; a second backup keeps the first. */
    pretend_signin(uid2);
    CHECK(call(np_backup_json, "{\"slot\":2}") == 0 && strstr(out, "\"created\":false") && !strstr(out, "FakeUser"));
    CHECK(call(np_state_json, "{\"slot\":2}") == 0);
    CHECK(strstr(out, "\"signed_in\":true,\"online_id\":\"FakeUser\",\"dob\":\"1983-04-12\",\"sub_account\":2,\"offline_adult\":0"));

    /* A key the PS4 never lets anyone write, which still holds what it held: not a failure
     * (#138: a sign-in that never ran could not be undone). */
    fail_set_key = 125830144 + 0x10000;
    reg[find(125830144u + 0x10000u)].i = 7;
    {
        int before = reg[find(125874185u + 0x10000u)].i;
        CHECK(call(np_restore_json, "{\"slot\":2}") == 0 && strstr(out, "\"ok\":true") && strstr(out, "\"failed\":0"));
        CHECK(before != 0 && reg[find(125874185u + 0x10000u)].i == 0);
        snprintf(buf, sizeof buf, "%s.restored", p);
        CHECK(rename(buf, p) == 0);
        fail_set_key = 0;
        pretend_signin(uid2);
    }

    /* A write that fails: the restore says so and keeps the backup. */
    writes = 0;
    fail_set_key = 125874185 + 0x10000;
    CHECK(call(np_restore_json, "{\"slot\":2}") == 0 && strstr(out, "\"ok\":false,\"err\":\"io\"") && strstr(out, "\"failed\":1"));
    CHECK(exists(p));
    fail_set_key = 0;

    /* Undo: values back, files back or gone, the backup renamed. */
    CHECK(call(np_restore_json, "{\"slot\":2}") == 0 && strstr(out, "\"ok\":true") && strstr(out, "\"failed\":0") && strstr(out, "\"skipped\":"));
    CHECK(!exists(p));
    snprintf(buf, sizeof buf, "%s.restored", p);
    CHECK(exists(buf));
    CHECK(memcmp(reg[find(125874188u)].s, "SlotOne", 8) == 0);
    CHECK(reg[find(125874188u + 0x10000u)].s[0] == 0);
    CHECK(reg[find(125874185u + 0x10000u)].i == 0);
    CHECK(reg[find(125830144u + 0x10000u)].i == 7);
    snprintf(p, sizeof p, "%s/%x/config.dat", sys_home, uid2);
    CHECK(read_file(p, buf, sizeof buf) > 0 && strcmp(buf, "old config") == 0);
    snprintf(p, sizeof p, "%s/%x/np/token.dat", user_home, uid2);
    CHECK(read_file(p, buf, sizeof buf) > 0 && strcmp(buf, "old token") == 0);
    snprintf(p, sizeof p, "%s/%x/np/auth.dat", sys_home, uid2);
    CHECK(!exists(p));
    snprintf(p, sizeof p, "%s/%x/np/account.dat", user_home, uid2);
    CHECK(!exists(p));
    /* A key that was unreadable before is not invented: the sign-in's value stays. */
    CHECK(reg[find(125830144u)].i == 1);
    CHECK(call(np_state_json, "{\"slot\":2}") == 0 && strstr(out, "\"signed_in\":false") && strstr(out, "\"backup\":false"));
    /* Nothing to undo now. */
    CHECK(call(np_restore_json, "{\"slot\":2}") == 0 && strstr(out, "no_backup"));

    /* Slot 1 changed hands since the sign-in (its own user undid theirs): undoing slot 2's leaves
     * slot 1 alone, and a half-done undo is still finished by the next one. */
    s_text(125874188u, "SlotOneFake", 17); /* slot 1's user is signed in when slot 2's backup is taken */
    CHECK(call(np_backup_json, "{\"slot\":2}") == 0 && strstr(out, "\"created\":true"));
    pretend_signin(uid2);
    s_text(125874188u, "SlotOneReal", 17); /* slot 1's user undoes theirs */
    s_int(125874185u, 5);
    CHECK(call(np_restore_json, "{\"slot\":2}") == 0 && strstr(out, "\"ok\":true"));
    CHECK(strcmp(reg[find(125874188u)].s, "SlotOneReal") == 0 && reg[find(125874185u)].i == 5);
    CHECK(reg[find(125874188u + 0x10000u)].s[0] == 0); /* slot 2's own are undone */
    s_text(125874188u, "SlotOneFake", 17);
    CHECK(call(np_backup_json, "{\"slot\":2}") == 0);
    pretend_signin(uid2);
    reg[find(125874193u)].s[0] = 'X'; /* changed since the backup: it must be written */
    fail_set_key = 125874193; /* a slot 1 row fails */
    CHECK(call(np_restore_json, "{\"slot\":2}") == 0 && strstr(out, "\"ok\":false"));
    fail_set_key = 0;
    CHECK(call(np_restore_json, "{\"slot\":2}") == 0 && strstr(out, "\"ok\":true"));
    CHECK(strcmp(reg[find(125874188u)].s, "SlotOneFake") == 0 && reg[find(125874193u)].s[0] != 'X');

    /* A backup that holds a section for another user's slot (slot 3 here), and one whose slot 2
     * section names a slot 1 key: neither is written to. Only slot 1's rows and the user's own
     * slot's are this restore's. */
    {
        FILE *f;
        reg[add(125874185u + 0x20000u, 0)].i = 9; /* slot 3's sub account: somebody else's */
        reg[add(125874185u, 0)].i = 5;
        snprintf(p, sizeof p, "%s/0x%08X.txt", backup_dir, (unsigned)uid2);
        f = fopen(p, "w");
        CHECK(f != NULL);
        if (f) {
            fprintf(f, "ps4upload-np-backup 1\nuid %u\nslot 2\ni %u 1 0\nslot 3\ni %u 1 0\n", (unsigned)uid2,
                    125874185u + 0x10000u, 125874185u + 0x20000u);
            fprintf(f, "f 0 0 \nf 1 0 \nf 2 0 \nf 3 0 \n");
            fclose(f);
        }
        reg[find(125874185u + 0x10000u)].i = 2;
        CHECK(call(np_restore_json, "{\"slot\":2}") == 0 && strstr(out, "\"ok\":true") && strstr(out, "\"written\":5"));
        CHECK(reg[find(125874185u + 0x10000u)].i == 0);
        CHECK(reg[find(125874185u + 0x20000u)].i == 9);
        f = fopen(p, "w");
        CHECK(f != NULL);
        if (f) {
            fprintf(f, "ps4upload-np-backup 1\nuid %u\nslot 2\ni %u 1 0\n", (unsigned)uid2, 125874185u);
            fprintf(f, "f 0 0 \nf 1 0 \nf 2 0 \nf 3 0 \n");
            fclose(f);
        }
        CHECK(call(np_restore_json, "{\"slot\":2}") == 0 && strstr(out, "\"ok\":false"));
        CHECK(reg[find(125874185u)].i == 5);
        unlink(p);
    }

    {
        char cmd[400];
        snprintf(cmd, sizeof cmd, "rm -rf '%s'", root);
        if (system(cmd) != 0) fprintf(stderr, "cleanup failed: %s\n", root);
    }
    if (failures) {
        fprintf(stderr, "%d failure(s)\n", failures);
        return 1;
    }
    puts("np_signin selftest: ok");
    return 0;
}
