/* Games and the console over AVA1 (MgmtText JSON in and out; apps.c):
 *   app.launch     {"title_id":"CUSA12345"}     -> {"ok":true,"app_id":n} | {"ok":false,"err","code"}
 *   app.lifecycle  {"op":"running"|"stop"}      -> {"ok":true,"running","app_id"} | {"ok":true,"stopped"}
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
/* The app id of the game or app in front, 0 when none is (the read app.lifecycle "running" makes). */
uint32_t apps_big_app(void);
int apps_launch(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len);
int apps_lifecycle(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len);
int apps_volumes(uint8_t *out, size_t cap, size_t *out_len);
int apps_power(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len);
/* hw.temps {} -> {ok, cpu, soc, cpu_usage_pct} (Celsius and percent, null when unknown). */
int apps_temps(uint8_t *out, size_t cap, size_t *out_len);
/* hw.info {} -> {ok, model, cpus, memory, sdk_version, uptime_s, load:[1m, 5m, 15m]} from sysctl (null when the PS4
 * does not say). Read-only; no Sony call. */
int apps_hw_info(uint8_t *out, size_t cap, size_t *out_len);

/* Helpers, host-tested. */
int apps_json_str(const char *body, size_t len, const char *key, char *out, size_t cap);
int apps_title_id_ok(const char *t);
/* An add-on's label: the 16 letters and digits at the end of its content id, its folder's name
 * under /user/addcont/<title_id>. */
int apps_addon_label_ok(const char *l);
int apps_json_int(const char *body, size_t len, const char *key, long long *out);

#endif
