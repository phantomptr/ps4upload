/* Games and the console over AVA1 (MgmtText JSON in and out; apps.c):
 *   app.launch     {"title_id":"CUSA12345"}     -> {"ok":true,"app_id":n} | {"ok":false,"err","code"}
 *   app.lifecycle  {"op":"running"|"stop"}      -> {"ok":true,"running","app_id"} | {"ok":true,"stopped"}
 *                  (both null when the PS4 did not say what is in front: never taken for "no game")
 *   fs.volumes     {}                           -> {"ok":true,"volumes":[{path,fs,total,free,writable,device,
 *                                                  drive,drive_id,drive_id_why}]} (drive_ids.h)
 *   power.control  {"op":"reboot"|"rest"|"off"} -> {"ok":true} | {"ok":false,"err","code"}
 * Each returns 0 with the reply in out, or -1 when it does not fit. */
#ifndef PS4UPLOAD_APPS_H
#define PS4UPLOAD_APPS_H

#include <stddef.h>
#include <stdint.h>

/* The user using the PS4 now (sceUserService, under the helper's one lock for it, apps.c's): 0 with
 * *user, or -1 (*user -1) when nobody is signed in or the service did not say. Every
 * sceUserService call in the helper goes through here. */
int apps_foreground_user(int32_t *user);
/* That lock, for a user-service call made elsewhere (users_manage.c's looked-up calls). Not
 * recursive: never call apps_foreground_user while holding it. */
void apps_sony_lock(void);
void apps_sony_unlock(void);
/* Whether one of those calls (a launch, a close, ...) runs right now. */
int apps_sony_busy(void);
/* The game or app in front (the read app.lifecycle "running" makes): 1 with its app id, 0 when none
 * is, -1 when the PS4 did not say. */
int apps_front_app(uint32_t *app);
int apps_launch(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len);
int apps_lifecycle(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len);
int apps_volumes(uint8_t *out, size_t cap, size_t *out_len);
int apps_power(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len);
/* Every second or so, from a thread that may wait for a Sony call: while `busy` (work runs here) the
 * helper keeps the PS4 awake itself, once an app has asked for that (power_tick.h). */
void apps_tick_carry(int busy);
/* hw.temps {} -> {ok, cpu, soc, cpu_usage_pct} (Celsius and percent, null when unknown). */
int apps_temps(uint8_t *out, size_t cap, size_t *out_len);
/* hw.info {} -> {ok, model, cpus, memory, sdk_version, uptime_s, load:[1m, 5m, 15m]} from sysctl (null when the PS4
 * does not say). Read-only; no Sony call. */
int apps_hw_info(uint8_t *out, size_t cap, size_t *out_len);

/* Helpers, host-tested. */
/* A game's or app's id: 0x60xxxxxx. */
int apps_is_app_id(int id);
/* What the PS4's answer to "which app is in front" means: 1 an app, 0 none, -1 not known. An answer
 * that is no app id may be "none" or the call failing, and which codes it uses for that was never
 * measured: anything but 0 and -1 is settled by game_runs (1 a game's process is there, 0 none is,
 * -1 cannot be read). */
int apps_front_state(int code, int (*game_runs)(void));
int apps_json_str(const char *body, size_t len, const char *key, char *out, size_t cap);
int apps_title_id_ok(const char *t);
/* An add-on's label: the 16 letters and digits at the end of its content id, its folder's name
 * under /user/addcont/<title_id>. */
int apps_addon_label_ok(const char *l);
int apps_json_int(const char *body, size_t len, const char *key, long long *out);

#endif
