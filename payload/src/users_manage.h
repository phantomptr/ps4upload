/* Managing the PS4's local users (users_manage.c), over AVA1 (MgmtText JSON):
 *
 *   profile.set_local_username (93) {"slot":n,"user_id":u,"name":".."}
 *       -> {ok, slot, user_id, before, after}
 *        | {ok:false, err: bad_request|no_user|changed|not_available|refused|readback_mismatch, code}
 *   user.delete (96) {"slot":n,"user_id":u}
 *       -> {ok, slot, user_id, slot_now_empty}
 *        | {ok:false, err: bad_request|no_user|changed|not_available|user_signed_in|user_state_unknown|
 *                          refused, code}
 *   profile.apply_avatar (91)
 *       {"op":"list","user_id":u}  -> {ok, user_id, dir, dir_exists, files:[{name, size}]}
 *       {"op":"read","user_id":u,"name":"..","offset":n} -> {ok, name, size, offset, hex}
 *                                     (at most UM_READ_MAX bytes per call)
 *       {"op":"apply","user_id":u,"remove":"a.png/b.dds","files"?:"c.png/d.dds"}
 *         (files: the staged names to copy; another staged picture file is removed, not copied)
 *           -> {ok, copied, removed}: every file staged in <stage>/0x<UID>/ copied into the user's
 *              profile cache folder (each written to a temporary name, then renamed), the staged
 *              copy removed; then the listed names removed from the profile folder.
 *       | {ok:false, err: bad_request|no_user|no_stage|io}
 *
 * The user-service calls (sceUserServiceSetUserName, sceUserServiceGetUserName,
 * sceUserServiceDestroyUser, sceUserServiceGetLoginUserIdList) are looked up when first needed,
 * from the loaded libSceUserService module; one that is not there answers not_available and nothing
 * is changed. The PS4 has no call to create a user: that is done on the PS4 (the engine says so).
 *
 * File names in the profile folder are only ever ones that match (avatar|picture)<digits>.(png|dds)
 * or (online|version).json: anything else there is neither listed, read, written nor removed.
 * Not tested on a PS4 yet. */
#ifndef PS4UPLOAD_USERS_MANAGE_H
#define PS4UPLOAD_USERS_MANAGE_H

#include <stddef.h>
#include <stdint.h>

#include "accounts.h"

#define UM_NAME_MAX 16u   /* bytes; the registry's user_name holds 16 and the NUL */
#define UM_READ_MAX 65536u
#define UM_FILES_MAX 64u
/* The largest file an apply copies into the profile folder (the engine stages at most this): the
 * folder is on the PS4's small system drive, which must never fill. */
#define UM_AVATAR_MAX (4u << 20)

typedef struct {
    const acc_ops_t *reg;
    /* NULL when the PS4 does not have the call. 0 ok, else Sony's code. */
    int (*get_name)(int32_t uid, char *buf, size_t size);
    int (*set_name)(int32_t uid, const char *name);
    int (*destroy)(int32_t uid);
    int (*foreground)(int32_t *uid);
    int (*login_list)(int32_t ids[4]);
    const char *profile_root; /* /system_data/priv/cache/profile */
    const char *stage_root;   /* /data/ps4upload/avatar-stage */
} um_env_t;

/* 1 when `name` is one the profile folder may hold (see above). */
int um_avatar_name_ok(const char *name);
/* 1 when a new user name is acceptable: 1..16 printable ASCII bytes, no '"' or '\'. */
int um_user_name_ok(const char *name);

int um_rename_json(const um_env_t *env, const char *body, size_t len, char *out, size_t cap, size_t *out_len);
int um_delete_json(const um_env_t *env, const char *body, size_t len, char *out, size_t cap, size_t *out_len);
int um_avatar_json(const um_env_t *env, const char *body, size_t len, char *out, size_t cap, size_t *out_len);

/* On the console (one lock); 0, or -1 when the reply does not fit. */
int um_rename_rpc(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len);
int um_delete_rpc(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len);
int um_avatar_rpc(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len);

/* The users signed in now (-1 for an unused place): 0, or -1 when the PS4 does not say. Takes the
 * registry's and the user service's locks itself. */
int um_login_ids(int32_t ids[4]);

#endif
