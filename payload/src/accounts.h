/* The PS4's local users and offline account activation (accounts.c), over AVA1 (MgmtText JSON):
 *
 *   user.list (94)        {} -> {ok, users:[{slot, user_id, name, account_id, login_flag, np_env,
 *                               activated}]}   (slots 1..16 with a user; read only)
 *   profile.activate (90) {"op":"activate","slot":n,"account_id":"<16 hex>","user_id"?:n}
 *                         {"op":"restore","slot":n,"user_id"?:n,"account_id"?:"<16 hex>","np_env"?:"..","login_flag"?:n}
 *                           (a restore's account_id may be sixteen zeros: the user had none before)
 *                           -> {ok, slot, before:{account_id, np_env, login_flag}, after:{...}}
 *                            | {ok:false, err: bad_request|no_user|changed, key, code}
 *                            | {ok:false, err: refused|readback_mismatch, key, code, slot, user_id, before,
 *                               rolled_back}
 *   user_id, when given, must be the slot's user now (else `changed`, nothing written).
 *
 * The keys, as every public PS4 offline activator writes them (PS4OfflineAccountActivator by
 * charlyzard, for 9.00; apollo-ps4's offline_act.c; ps4-web-activator; p5-manager's offact-ps4;
 * and on the PS5 ps5-payload-dev/offact, GPL-3.0: user name read from 125829632 = 0x07800200,
 * account id 125830400, type 125874183 "np", flags 125831168, OffAct_GetEntityNumber(account, 16,
 * 65536, base) for the slot: the same keys and stride),
 * per user slot s (1..16), key = base + (s - 1) * 0x10000:
 *   0x07800100 user_id     int   (read only here)
 *   0x07800200 user_name   str 17 (read only here)
 *   0x07800500 account_id  bin 8  <- the account id
 *   0x0780B007 NP/env      str    <- "np"
 *   0x07800800 login_flag  int    <- 6
 * Before writing, the three are read (the answer's `before`, which the engine keeps as the undo,
 * in a failure's answer too); each write is read back, and a mismatch puts back what was read
 * before (raw, as the registry had it) for the keys written, each put-back checked: rolled_back
 * false when one could not be. A slot without a user is refused. Nothing else in the registry is
 * written. */
#ifndef PS4UPLOAD_ACCOUNTS_H
#define PS4UPLOAD_ACCOUNTS_H

#include <stddef.h>
#include <stdint.h>

#define ACC_SLOTS 16u
#define ACC_STRIDE 0x10000u
#define ACC_USER_ID 0x07800100u
#define ACC_USER_NAME 0x07800200u
#define ACC_ACCOUNT_ID 0x07800500u
#define ACC_LOGIN_FLAG 0x07800800u
#define ACC_NP_ENV 0x0780B007u
#define ACC_NAME_SIZE 17u
#define ACC_ENV_SIZE 17u

/* The registry calls, behind a table so a host test can fake them (0 ok, else Sony's code). */
typedef struct {
    int (*get_int)(uint32_t key, int32_t *v);
    int (*get_str)(uint32_t key, char *buf, uint32_t size);
    int (*get_bin)(uint32_t key, void *buf, uint32_t size);
    int (*set_int)(uint32_t key, int32_t v);
    int (*set_str)(uint32_t key, const char *s, uint32_t size);
    int (*set_bin)(uint32_t key, const void *buf, uint32_t size);
} acc_ops_t;

const acc_ops_t *acc_console_ops(void);

uint32_t acc_key(uint32_t base, unsigned slot);
/* 16 hex digits (an 8-byte id, little-endian as the registry stores it: the first byte is the
 * lowest) into out: 0, or -1. An all-zero id is refused. */
int acc_parse_id(const char *hex, uint8_t out[8]);

int acc_users_json(const acc_ops_t *ops, char *out, size_t cap, size_t *out_len);
int acc_activate_json(const acc_ops_t *ops, const char *body, size_t len, char *out, size_t cap, size_t *out_len);
/* The two methods on the console (one lock); 0, or -1 when the reply does not fit. */
int acc_users_rpc(uint8_t *out, size_t cap, size_t *out_len);
int acc_activate_rpc(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len);

/* The helper's one registry lock (console only): taken by every registry writer and reader
 * (accounts.c, np_signin.c, reg_scan.c, rp_account.c). Not recursive. */
void acc_reg_lock(void);
void acc_reg_unlock(void);

#endif
