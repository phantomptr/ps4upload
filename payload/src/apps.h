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
int apps_launch(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len);
int apps_lifecycle(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len);
int apps_volumes(uint8_t *out, size_t cap, size_t *out_len);
int apps_power(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len);
/* hw.temps {"usage"?:1} -> {ok, cpu, soc} (Celsius, null when unknown); with usage also cpu_usage
 * (percent or null; takes a third of a second) and cpu_usage_src ("idle", "none", "unsupported"). */
int apps_temps(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len);
/* hw.info {} -> {ok, model, cpus, memory, sdk_version, uptime_s} from sysctl (null when the PS4
 * does not say). Read-only; no Sony call. */
int apps_hw_info(uint8_t *out, size_t cap, size_t *out_len);

/* Helpers, host-tested. */
int apps_json_str(const char *body, size_t len, const char *key, char *out, size_t cap);
int apps_title_id_ok(const char *t);
int apps_json_int(const char *body, size_t len, const char *key, long long *out);

#endif
