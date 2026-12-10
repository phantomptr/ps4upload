/* Host self-test for accounts.c with a fake registry: the user list, activation (the three
 * keys, read back), restore, refusals, and the earlier values put back when a write fails. */
#include "accounts.h"

#include <stdio.h>
#include <string.h>

static int failures;
#define CHECK(c)                                                         \
    do {                                                                 \
        if (!(c)) {                                                      \
            fprintf(stderr, "FAIL %s:%d: %s\n", __FILE__, __LINE__, #c); \
            failures++;                                                  \
        }                                                                \
    } while (0)

#define NK 64
static struct {
    uint32_t key;
    int type; /* 0 int, 1 str, 2 bin */
    int32_t i;
    char s[32];
    uint8_t b[8];
} reg[NK];
static int nreg, fail_set_key, lie_key, lie_armed, writes;
static int once_key;     /* the first write of this key sticks, every later one is refused */
static int once_done;
static int int_lie_key;  /* reads of this int key always come back one higher */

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
    if (k == (uint32_t)int_lie_key) (*v)++;
    return 0;
}
static int g_str(uint32_t k, char *b, uint32_t n) {
    int i = find(k);
    if (i < 0 || reg[i].type != 1) return (int)0x800d0203;
    snprintf(b, n, "%s", reg[i].s);
    return 0;
}
static int g_bin(uint32_t k, void *b, uint32_t n) {
    int i = find(k);
    if (i < 0 || reg[i].type != 2 || n != 8) return (int)0x800d0203;
    memcpy(b, reg[i].b, 8);
    if (lie_armed && k == (uint32_t)lie_key) ((uint8_t *)b)[0] ^= 1; /* a write that did not stick */
    return 0;
}
static int s_int(uint32_t k, int32_t v) {
    if (k == (uint32_t)fail_set_key) return (int)0x800d0201;
    reg[add(k, 0)].i = v;
    writes++;
    return 0;
}
static int s_str(uint32_t k, const char *s, uint32_t n) {
    if (k == (uint32_t)fail_set_key) return (int)0x800d0201;
    if (k == (uint32_t)once_key && once_done++) return (int)0x800d0201;
    CHECK(n == strlen(s) + 1);
    snprintf(reg[add(k, 1)].s, sizeof reg[0].s, "%s", s);
    writes++;
    return 0;
}
static int s_bin(uint32_t k, const void *b, uint32_t n) {
    if (k == (uint32_t)fail_set_key) return (int)0x800d0201;
    if (k == (uint32_t)once_key && once_done++) return (int)0x800d0201;
    CHECK(n == 8);
    if (k == (uint32_t)lie_key) lie_armed = 1;
    memcpy(reg[add(k, 2)].b, b, 8);
    writes++;
    return 0;
}
static const acc_ops_t OPS = { g_int, g_str, g_bin, s_int, s_str, s_bin };

static int call(const char *body, char *out) {
    size_t n = 0;
    int rc = acc_activate_json(&OPS, body, strlen(body), out, 4096, &n);
    out[n] = 0;
    return rc;
}

int main(void) {
    char out[4096];
    size_t n = 0;
    uint8_t id[8];
    /* Slot 1: a user, never activated; slot 3: an activated one; slot 2: empty (-1). */
    reg[add(0x07800100u, 0)].i = 0x10000001;
    snprintf(reg[add(0x07800200u, 1)].s, 32, "Player\"1");
    reg[add(0x07810100u, 0)].i = -1;
    reg[add(0x07820100u, 0)].i = 0x10000003;
    snprintf(reg[add(0x07820200u, 1)].s, 32, "Three");
    memset(reg[add(0x07820500u, 2)].b, 0x11, 8);
    snprintf(reg[add(0x0782B007u, 1)].s, 32, "np");
    reg[add(0x07820800u, 0)].i = 6;

    CHECK(acc_key(ACC_ACCOUNT_ID, 1) == 125830400u); /* rp_account.c's base, read on a PS4 Pro */
    CHECK(acc_key(ACC_USER_ID, 1) == 125829376u);
    CHECK(acc_key(ACC_NP_ENV, 2) == 0x0781B007u);
    CHECK(acc_parse_id("0123456789abcdef", id) == 0 && id[0] == 0xef && id[7] == 0x01);
    CHECK(acc_parse_id("0000000000000000", id) == -1 && acc_parse_id("123", id) == -1 && acc_parse_id("012345678zabcdef", id) == -1);

    CHECK(acc_users_json(&OPS, out, sizeof out, &n) == 0);
    out[n] = 0;
    CHECK(strstr(out, "{\"slot\":1,\"user_id\":268435457,\"name\":\"Player?1\",\"state\":{\"account_id\":null,\"np_env\":null,\"login_flag\":null},\"activated\":false}"));
    CHECK(strstr(out, "\"slot\":2") == NULL);
    CHECK(strstr(out, "{\"slot\":3,\"user_id\":268435459,\"name\":\"Three\",\"state\":{\"account_id\":\"1111111111111111\",\"np_env\":\"np\",\"login_flag\":6},\"activated\":true}"));

    /* Activate slot 1: three writes, read back. */
    CHECK(call("{\"op\":\"activate\",\"slot\":1,\"account_id\":\"0123456789abcdef\"}", out) == 0);
    CHECK(strstr(out, "\"ok\":true") && strstr(out, "\"before\":{\"account_id\":null,\"np_env\":null,\"login_flag\":null}"));
    CHECK(strstr(out, "\"after\":{\"account_id\":\"0123456789abcdef\",\"np_env\":\"np\",\"login_flag\":6}"));
    CHECK(writes == 3);

    /* Refused: an empty slot, a bad id, a bad op. */
    CHECK(call("{\"op\":\"activate\",\"slot\":2,\"account_id\":\"0123456789abcdef\"}", out) == 0 && strstr(out, "\"err\":\"no_user\""));
    CHECK(call("{\"op\":\"activate\",\"slot\":1,\"account_id\":\"xyz\"}", out) == 0 && strstr(out, "\"err\":\"bad_request\""));
    CHECK(call("{\"op\":\"delete\",\"slot\":1,\"account_id\":\"0123456789abcdef\"}", out) == 0 && strstr(out, "bad_request"));
    CHECK(call("{\"op\":\"activate\",\"slot\":17,\"account_id\":\"0123456789abcdef\"}", out) == 0 && strstr(out, "bad_request"));
    CHECK(writes == 3);

    /* Slot 3: the env write fails: the account id written first is put back. */
    fail_set_key = 0x0782B007;
    CHECK(call("{\"op\":\"activate\",\"slot\":3,\"account_id\":\"00000000000000aa\"}", out) == 0);
    CHECK(strstr(out, "\"err\":\"refused\"") && strstr(out, "\"key\":\"0x0782b007\""));
    CHECK(strstr(out, "\"before\":{\"account_id\":\"1111111111111111\",\"np_env\":\"np\",\"login_flag\":6}"));
    CHECK(strstr(out, "\"rolled_back\":true"));
    CHECK(reg[find(0x07820500u)].b[0] == 0x11 && reg[find(0x07820500u)].b[7] == 0x11);
    fail_set_key = 0;

    /* The flag write fails and the account id cannot be put back: the answer says so, with the
     * values from before for the engine's undo. */
    once_key = 0x07820500;
    once_done = 0;
    fail_set_key = 0x07820800;
    CHECK(call("{\"op\":\"activate\",\"slot\":3,\"account_id\":\"00000000000000aa\"}", out) == 0);
    CHECK(strstr(out, "\"ok\":false,\"err\":\"refused\",\"key\":\"0x07820800\""));
    CHECK(strstr(out, "\"slot\":3,\"user_id\":268435459,\"before\":{\"account_id\":\"1111111111111111\",\"np_env\":\"np\",\"login_flag\":6}"));
    CHECK(strstr(out, "\"rolled_back\":false"));
    CHECK(reg[find(0x07820500u)].b[0] == 0xaa);   /* the new id stayed */
    CHECK(strcmp(reg[find(0x0782B007u)].s, "np") == 0);
    once_key = 0;
    fail_set_key = 0;
    memset(reg[find(0x07820500u)].b, 0x11, 8);

    /* The env put back is the registry's own bytes, not the answer's JSON-safe copy. */
    snprintf(reg[find(0x0782B007u)].s, 32, "n\"p");
    fail_set_key = 0x07820800;
    CHECK(call("{\"op\":\"activate\",\"slot\":3,\"account_id\":\"00000000000000aa\"}", out) == 0);
    CHECK(strstr(out, "\"np_env\":\"n?p\"") && strstr(out, "\"rolled_back\":true"));
    CHECK(strcmp(reg[find(0x0782B007u)].s, "n\"p") == 0);
    fail_set_key = 0;
    snprintf(reg[find(0x0782B007u)].s, 32, "np");

    /* A restore without np_env: the env is never written, so never put back either. */
    int_lie_key = 0x07820800;
    writes = 0;
    CHECK(call("{\"op\":\"restore\",\"slot\":3,\"account_id\":\"00000000000000bb\",\"login_flag\":5}", out) == 0);
    CHECK(strstr(out, "readback_mismatch") && strstr(out, "\"key\":\"0x07820800\""));
    CHECK(writes == 4); /* id, flag, then the flag and the id put back: not the env */
    CHECK(reg[find(0x07820500u)].b[0] == 0x11);
    int_lie_key = 0;
    reg[find(0x07820800u)].i = 6;

    /* Another user in the slot than the one listed: refused, nothing written. */
    writes = 0;
    CHECK(call("{\"op\":\"activate\",\"slot\":3,\"user_id\":268435457,\"account_id\":\"00000000000000aa\"}", out) == 0);
    CHECK(strstr(out, "\"err\":\"changed\"") && writes == 0);
    CHECK(call("{\"op\":\"activate\",\"slot\":3,\"user_id\":268435459,\"account_id\":\"1111111111111111\"}", out) == 0);
    CHECK(strstr(out, "\"ok\":true") && writes == 3);
    /* A read-back that does not match: put back too. */
    lie_key = 0x07820500;
    CHECK(call("{\"op\":\"activate\",\"slot\":3,\"account_id\":\"00000000000000aa\"}", out) == 0 && strstr(out, "readback_mismatch"));
    CHECK(reg[find(0x07820500u)].b[0] == 0x11);
    lie_key = 0;
    lie_armed = 0;

    /* Restore slot 1 to an earlier id, leaving the env alone when it is not given. */
    CHECK(call("{\"op\":\"restore\",\"slot\":1,\"account_id\":\"1111111111111111\",\"login_flag\":0}", out) == 0);
    CHECK(strstr(out, "\"after\":{\"account_id\":\"1111111111111111\",\"np_env\":\"np\",\"login_flag\":0}"));
    /* Restore with only the flag (the PS4 had no account id before): the id stays. */
    CHECK(call("{\"op\":\"restore\",\"slot\":1,\"login_flag\":3}", out) == 0);
    CHECK(strstr(out, "\"after\":{\"account_id\":\"1111111111111111\",\"np_env\":\"np\",\"login_flag\":3}"));
    /* An undo of a first activation: the user had no account id (zeros), and has none again. Only a
     * restore takes zeros, and only all sixteen. */
    CHECK(call("{\"op\":\"restore\",\"slot\":1,\"account_id\":\"0000000000000000\",\"login_flag\":0}", out) == 0);
    CHECK(strstr(out, "\"after\":{\"account_id\":\"0000000000000000\",\"np_env\":\"np\",\"login_flag\":0}"));
    CHECK(call("{\"op\":\"activate\",\"slot\":1,\"account_id\":\"0000000000000000\"}", out) == 0 && strstr(out, "bad_request"));
    CHECK(call("{\"op\":\"restore\",\"slot\":1,\"account_id\":\"000000000000000\"}", out) == 0 && strstr(out, "bad_request"));
    /* The user the backup was taken of is gone from the slot: nothing is written. */
    writes = 0;
    CHECK(call("{\"op\":\"restore\",\"slot\":1,\"user_id\":268435999,\"account_id\":\"1111111111111111\"}", out) == 0);
    CHECK(strstr(out, "\"err\":\"changed\"") && writes == 0);
    CHECK(call("{\"op\":\"restore\",\"slot\":1}", out) == 0 && strstr(out, "bad_request"));
    CHECK(call("{\"op\":\"activate\",\"slot\":1}", out) == 0 && strstr(out, "bad_request"));
    if (failures) {
        fprintf(stderr, "%d failure(s)\n", failures);
        return 1;
    }
    puts("accounts selftest: ok");
    return 0;
}
