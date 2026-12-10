/* Play Together on a PS4: guests as Players 2-4 through the console's own virtual controllers.
 * Tested on a 9.00 PS4 Pro as far as: the pad is added, gets Player 2's light bar, and its PS press
 * opens "Who's using this controller?". Not tested yet: a second user picked, and playing with it
 * (payload/padtest/README.md has the research and the test plan).
 *
 * libScePad on the PS4 exports a virtual-device API (scePadVirtualDeviceAddDevice, InsertData,
 * DeleteDevice, GetRemoteSetting) that adds a DualShock 4 the console treats as a real one: on the
 * first PS press the console asks "Who's using this controller?" and the user picked plays with it,
 * in every game, as with a pad that was plugged in. It is the PS4 counterpart of what PS5Upload's
 * helper does with /dev/hid on the PS5 (the PS4's AddDevice sends the same 0xC018482A request).
 * The call order and values are from public PS4 payloads that use it (cited in payload/padtest/README.md;
 * this file is written anew from their descriptions):
 *   - libSceMbus is loaded before libScePad is used (libScePad needs it; a payload that skips it
 *     can die on the first call);
 *   - sceUserServiceInitialize from a linked libSceUserService (in a copy loaded by hand it crashed
 *     on 9.00, and the console stops a crashing process with SIGSTOP, so it looked like a hang), then
 *     scePadInit, then the process's authid is raised to 0x3800000000010003 with all Sce
 *     capabilities, then scePadSetProcessPrivilege(1) (before scePadInit it answers 0x80920005);
 *   - AddDevice({size 32, userId, 6 x 0}, type) answers 0x803B0006 even when the pad was added;
 *     the pad's handle is the low 32 bits of the DeviceId the console logs on the kernel log:
 *     "SCE_MBUS_EVENT_DEVICE_ADDED [DeviceId:0x7030d][type:..][subType:..]";
 *   - InsertData(handle, 120-byte ScePadData) sets the pad's whole state;
 *   - GetRemoteSetting(handle, buf) gives what the game asked of the pad: rumble at bytes 3-4,
 *     light bar at 5-7 (one project's reading; not confirmed);
 *   - DeleteDevice(handle) removes it.
 * The device type that works differs by firmware (3 reported on 11.00, 1 on 13.52): 3 works on
 * 9.00. vpad.open takes "type" (default VPAD_DEFAULT_TYPE) for the others.
 *
 * The AVA1 methods keep PS5Upload's names, numbers (app.toml 188-194) and answer shapes, so the
 * engine's Play Together driver can talk to both helpers:
 *
 *   vpad.open   {"slot":2..4,"token":"<32 hex>"[,"type":1..3][,"bind_user":U[,"bind_owner":true]]}
 *               -> {"ok":true,"slot":S,"handle":H,"user":0,"resumed":B[,"bound":B,"bind_code":C]}
 *               adds the pad (the console asks who uses it on the first PS press). bind_user seats it
 *               in U at once with sceMbusBindDeviceWithUserId (reported to fault on some PS4s: it
 *               is only tried when asked); the user in front only with "bind_owner":true.
 *               err bad_request, vpad_busy, vpad_unsupported (the calls are not there),
 *               vpad_failed (+code), vpad_no_device_id (the console added nothing we could see),
 *               vpad_bind_owner, vpad_bind_signed_out.
 *   vpad.state  {"slot":S,"token":T,"seq":N[,"buttons":B,"lx":..,"ly":..,"rx":..,"ry":..,"l2":..,"r2":..]}
 *               -> {"ok":true,"applied":B}   (touch, gyro and accel are not carried yet)
 *               err vpad_not_open, vpad_not_owner, vpad_failed (+code), bad_request.
 *   vpad.states {"items":[<vpad.state bodies>, at most VPAD_MAX_BATCH]}
 *               -> {"ok":true,"applied":N,"stale":M,"failed":[{"slot":S,"err":"<token>"}..]}
 *   vpad.hb     {"slot":S,"token":T[,"live":true]}
 *               -> {"ok":true,"neutral":B,"has_user":null,"user":0,"made_for":0,"seen_ms":-1}
 *               (who sits on the pad is not read on the PS4 yet: has_user is null)
 *   vpad.close  {"slot":S,"token":T} -> {"ok":true}   at rest, then removed. Free slot ok.
 *   vpad.output {"slot":S} -> {"ok":true,"slot":S,"motors":[l,r],"color":[r,g,b],"raw":"<hex>"}
 *   vpad.status {} -> {"ok":true,"slots":[{"slot":S,"player":S,"open":B[,"owner":"<hash>","handle":H,
 *                   "device_id":"0x..","type":T,"since_ms":N,"last_state_ms":N|-1,"neutral":B,
 *                   "bound":U,"inserts":N,"insert_fails":N,"last_code":"0x.."]}..]}
 *
 * Watchdog (vpad_tick, from a thread that runs while any pad is open, every VPAD_TICK_MS): every
 * open pad gets its state again each VPAD_REFRESH_MS (as the public payloads feed theirs
 * continuously); a pad with no state (and no "live" hb) for VPAD_NEUTRAL_MS goes to rest; with no
 * state or hb for VPAD_IDLE_DELETE_MS it is removed. Pads are added at least VPAD_ADD_GAP_MS apart
 * (adding faster left a stray pad on one project's console).
 *
 * The console calls are behind vpad_env_t so payload/tests/vpad_ps4_selftest.c can fake them. */
#ifndef PS4UPLOAD_VPAD_PS4_H
#define PS4UPLOAD_VPAD_PS4_H

#include <stddef.h>
#include <stdint.h>
#include <stdio.h>

#define VPAD_FIRST_SLOT 2
#define VPAD_LAST_SLOT 4
#define VPAD_SLOTS (VPAD_LAST_SLOT - VPAD_FIRST_SLOT + 1)
#define VPAD_TOKEN_HEX 32
#define VPAD_MAX_BATCH 16
#define VPAD_NEUTRAL_MS 400LL
#define VPAD_IDLE_DELETE_MS 90000LL
#define VPAD_REFRESH_MS 16LL
#define VPAD_TICK_MS 8
#define VPAD_ADD_GAP_MS 2500LL
#define VPAD_REQ_MAX 8192u
#define VPAD_DEFAULT_TYPE 3
#define VPAD_SETTING_SIZE 256
#define VPAD_SETTING_USED 17
/* AddDevice's answer even when the pad was added (public payloads, 11.00-13.52). */
#define VPAD_ADD_SOFT_FAIL 0x803B0006

/* Buttons: libScePad's bits, the same as PS5Upload's vpad.state "buttons". */
#define VPAD_BTN_L3 0x00000002u
#define VPAD_BTN_R3 0x00000004u
#define VPAD_BTN_OPTIONS 0x00000008u
#define VPAD_BTN_UP 0x00000010u
#define VPAD_BTN_RIGHT 0x00000020u
#define VPAD_BTN_DOWN 0x00000040u
#define VPAD_BTN_LEFT 0x00000080u
#define VPAD_BTN_L2 0x00000100u
#define VPAD_BTN_R2 0x00000200u
#define VPAD_BTN_L1 0x00000400u
#define VPAD_BTN_R1 0x00000800u
#define VPAD_BTN_TRIANGLE 0x00001000u
#define VPAD_BTN_CIRCLE 0x00002000u
#define VPAD_BTN_CROSS 0x00004000u
#define VPAD_BTN_SQUARE 0x00008000u
#define VPAD_BTN_PS 0x00010000u
#define VPAD_BTN_TOUCHPAD 0x00100000u

/* libScePad's ScePadData, 120 bytes (OpenOrbis include/orbis/_types/pad.h; the same layout the
 * public virtual-pad payloads hand to InsertData). */
typedef struct {
    uint16_t x, y;
    uint8_t id;
    uint8_t reserve[3];
} vpad_touch_t;

typedef struct {
    uint32_t buttons;
    uint8_t lx, ly, rx, ry;
    uint8_t l2, r2;
    uint16_t padding;
    float orientation[4]; /* x, y, z, w */
    float accel[3];
    float gyro[3];
    uint8_t touch_n;
    uint8_t touch_reserve[3];
    uint32_t touch_reserve2;
    vpad_touch_t touch[2];
    uint8_t connected;
    uint8_t align[3];
    uint64_t timestamp; /* microseconds */
    uint8_t ext[16];
    uint8_t count;
    uint8_t unknown[15];
} vpad_pad_data_t;

_Static_assert(sizeof(vpad_touch_t) == 8, "touch layout");
_Static_assert(sizeof(vpad_pad_data_t) == 120, "ScePadData is 120 bytes");
_Static_assert(__builtin_offsetof(vpad_pad_data_t, touch_n) == 52, "touch at 52");
_Static_assert(__builtin_offsetof(vpad_pad_data_t, connected) == 76, "connected at 76");
_Static_assert(__builtin_offsetof(vpad_pad_data_t, timestamp) == 80, "timestamp at 80");
_Static_assert(__builtin_offsetof(vpad_pad_data_t, count) == 104, "count at 104");

typedef struct {
    long long (*now_ms)(void);
    /* The user in front: 0, or a code. NULL: unknown. */
    int (*foreground)(int32_t *uid);
    /* The signed-in users (up to 4, -1 for none): 0, or a code. NULL: unknown. */
    int (*login_list)(int32_t ids[4]);
    /* Adds a pad: 0 with *device_id, or the console's code (or -1: the calls are not there). */
    int (*add)(int32_t type, uint64_t *device_id);
    int (*insert)(int32_t handle, const vpad_pad_data_t *d);
    int (*remove)(int32_t handle);
    /* NULL when not there. 0, or a code. */
    int (*setting)(int32_t handle, uint8_t buf[VPAD_SETTING_SIZE]);
    int (*bind)(uint64_t device_id, int32_t uid);
} vpad_env_t;

/* The console's env (console build only). */
const vpad_env_t *vpad_console_env(void);

/* The methods over an env (host-testable): 0 with JSON in out (*out_len), -1 when it did not fit. */
int vpad_open_json(const vpad_env_t *env, const char *body, size_t len, char *out, size_t cap, size_t *out_len);
int vpad_state_json(const vpad_env_t *env, const char *body, size_t len, char *out, size_t cap, size_t *out_len);
int vpad_states_json(const vpad_env_t *env, const char *body, size_t len, char *out, size_t cap, size_t *out_len);
int vpad_hb_json(const vpad_env_t *env, const char *body, size_t len, char *out, size_t cap, size_t *out_len);
int vpad_close_json(const vpad_env_t *env, const char *body, size_t len, char *out, size_t cap, size_t *out_len);
int vpad_output_json(const vpad_env_t *env, const char *body, size_t len, char *out, size_t cap, size_t *out_len);
int vpad_status_json(const vpad_env_t *env, char *out, size_t cap, size_t *out_len);

/* One watchdog step at now_ms; returns how many pads are open. */
int vpad_tick(const vpad_env_t *env, long long now_ms);
/* Removes every pad (the helper stopping). */
void vpad_stop(const vpad_env_t *env);
/* Host tests: forget everything (no device calls). */
void vpad_reset(void);
/* The DeviceId in a kernel-log line "...DEVICE_ADDED [DeviceId:0x7030d]...": 1 with *id, else 0. */
int vpad_parse_device_added(const char *line, uint64_t *id);

/* The console's AVA1 entry point for methods 188-194 (env = vpad_console_env()). */
int vpad_rpc(uint16_t method, const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len);
/* The helper stopping: every pad removed, the authid put back. */
void vpad_console_stop(void);

/* Where the [vpad] lines go: this FILE when set, else stderr (dup2 onto stderr does not reach a
 * file on the PS4's libc, so a test sets this to its own log). Every line is flushed. */
extern FILE *vpad_log_fp;
extern int vpad_log_echo; /* nonzero: each line also goes to stdout (a test's loader connection) */
void vpad_log(const char *fmt, ...) __attribute__((format(printf, 1, 2)));

/* The order of the one-time set-up before the first pad (console build). The 9.00 test saw
 * scePadInit never return with the old order ('0'), in a process of its own from the ELF loader.
 *   '0' raise the authid, scePadInit, SetProcessPrivilege            (the old order)
 *   'A' raise, sceUserServiceInitialize, scePadInit, SetProcessPrivilege   (its log ends in the second)
 *   'B' scePadInit with the process's own authid, then raise, SetProcessPrivilege
 *   'C' sceUserServiceInitialize, scePadInit with the own authid, raise, SetProcessPrivilege
 *       (default: the one that worked on 9.00; '0', 'A' and 'B' were not retried with the linked
 *       library) */
#define VPAD_INIT_DEFAULT 'C'
void vpad_set_init_variant(char v); /* an unknown letter keeps the default */
char vpad_init_variant(void);

/* The console call running now (NULL: none) and since when (c_now ms), for a test's watchdog. */
const char *vpad_current_step(long long *since_ms);

#endif
