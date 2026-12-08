/* The offline PlayStation Network sign-in's backup and undo (np_signin.c), over AVA1 (MgmtText
 * JSON). The sign-in itself is a separate payload the engine sends to the ELF loader; the helper
 * only keeps what that payload overwrites, and puts it back.
 *
 *   profile.np.state (182)   {"slot":n} -> {ok, slot, user_id, activated, signed_in, online_id,
 *                              dob, sub_account, offline_adult, age, login_flag, files:{auth_dat,
 *                              config_dat, account_dat, token_dat}, backup, backup_slot}
 *   profile.np.backup (183)  {"slot":n} -> {ok, slot, user_id, created, text}
 *                              | {ok:false, err: bad_request|no_user|not_foreground|not_activated|
 *                                 io}
 *   profile.np.restore (184) {"slot":n} -> {ok, slot, user_id, written, failed}
 *                              | {ok:false, err: bad_request|no_user|no_backup|io, written, failed}
 *
 * What the PS4 build of the sign-in payload writes, read from its source (np-fake-signin.c, main
 * branch; the PS4 build is the one compiled without -DPS5):
 *   - write_registry_state(): 9 string and 13 int keys, at slot 1's offset and again at the
 *     foreground user's slot's offset (the list in NP_KEYS below; numbers are Sony's registry ids);
 *   - write_np_files(): <sys>/<uid>/np/auth.dat, <sys>/<uid>/config.dat, and on PS4 also
 *     <user>/<uid>/np/account.dat and <user>/<uid>/np/token.dat (sys = /system_data/priv/home,
 *     user = /user/home, uid in hex); it makes the two np folders when missing;
 *   - patch_signin_state() (PS4 only): changes SceShellCore's memory while it runs. Nothing of that
 *     is on disk: a restart drops it, so there is nothing to keep.
 * The backup keeps every one of those keys (both offsets) and the four files as they were (or that
 * they were absent). The first backup is never replaced; a later sign-in from another slot adds
 * that slot's rows once. Restore writes only listed keys, only values that were readable before,
 * removes files that were absent before, reads every key back, and renames the backup to
 * .restored when all of it went back. Not tested on a PS4 yet. */
#ifndef PS4UPLOAD_NP_SIGNIN_H
#define PS4UPLOAD_NP_SIGNIN_H

#include <stddef.h>
#include <stdint.h>

#include "accounts.h"

typedef struct {
    const acc_ops_t *reg;
    int (*foreground)(int32_t *uid); /* 0 ok */
    const char *sys_home;            /* /system_data/priv/home */
    const char *user_home;           /* /user/home */
    const char *backup_dir;          /* /data/ps4upload/np-backup */
} np_env_t;

#define NP_FILE_COUNT 4
#define NP_FILE_MAX (64 * 1024)

int np_state_json(const np_env_t *env, const char *body, size_t len, char *out, size_t cap, size_t *out_len);
int np_backup_json(const np_env_t *env, const char *body, size_t len, char *out, size_t cap, size_t *out_len);
int np_restore_json(const np_env_t *env, const char *body, size_t len, char *out, size_t cap, size_t *out_len);

/* On the console (one lock); 0, or -1 when the reply does not fit. */
int np_state_rpc(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len);
int np_backup_rpc(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len);
int np_restore_rpc(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len);

#endif
