/* Host self-test for vpad_ps4.c: the guest-pad methods over a fake console. */
#include "vpad_ps4.h"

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

static long long now_ms = 100000;
static int add_rc, add_calls, removes, inserts, bind_calls, insert_rc;
static uint64_t next_dev = 0x7030d;
static int32_t last_type;
static vpad_pad_data_t last_data;
static int32_t last_insert_handle, last_removed;
static int32_t fg_user = 0x10000000;
static int32_t logged[4] = {0x10000000, 0x20000000, -1, -1};

static long long f_now(void) { return now_ms; }
static int f_fg(int32_t *u) {
    *u = fg_user;
    return 0;
}
static int f_login_list(int32_t ids[4]) {
    memcpy(ids, logged, sizeof logged);
    return 0;
}
static int f_add(int32_t type, uint64_t *dev) {
    add_calls++;
    last_type = type;
    if (add_rc == -1) return -1;
    if (add_rc) {
        *dev = 0;
        return add_rc;
    }
    *dev = next_dev++;
    return 0;
}
static int f_insert(int32_t h, const vpad_pad_data_t *d) {
    inserts++;
    last_insert_handle = h;
    last_data = *d;
    return insert_rc;
}
static int f_remove(int32_t h) {
    removes++;
    last_removed = h;
    return 0;
}
static int f_setting(int32_t h, uint8_t buf[VPAD_SETTING_SIZE]) {
    (void)h;
    buf[3] = 200;
    buf[4] = 10;
    buf[5] = 1;
    buf[6] = 2;
    buf[7] = 3;
    return 0;
}
static int f_bind(uint64_t dev, int32_t uid) {
    (void)dev;
    (void)uid;
    bind_calls++;
    return 0;
}

static const vpad_env_t env = {f_now, f_fg, f_login_list, f_add, f_insert, f_remove, f_setting, f_bind};

#define TOK "0123456789abcdef0123456789ABCDEF"
#define TOK2 "ffffffffffffffffffffffffffffffff"

static char out[4096];
static size_t out_len;

static const char *call(int (*fn)(const vpad_env_t *, const char *, size_t, char *, size_t, size_t *), const char *b) {
    memset(out, 0, sizeof out);
    out_len = 0;
    if (fn(&env, b, strlen(b), out, sizeof out, &out_len) != 0) return "<did not fit>";
    out[out_len] = 0;
    return out;
}

static int has(const char *s, const char *needle) { return strstr(s, needle) != NULL; }

int main(void) {
    const char *r;
    vpad_reset();

    /* parse */
    {
        uint64_t id = 0;
        CHECK(vpad_parse_device_added("[x] #LOGIN MGR# Receive Event : SCE_MBUS_EVENT_DEVICE_ADDED [DeviceId:0x7030d][type:1][subType:2]", &id));
        CHECK(id == 0x7030d);
        CHECK(!vpad_parse_device_added("SCE_MBUS_EVENT_DEVICE_REMOVED [DeviceId:0x7030d]", &id));
        CHECK(!vpad_parse_device_added("DEVICE_ADDED [DeviceId:0x]", &id));
        /* the console's own devices (type 2) come and go at wake: not a pad */
        CHECK(!vpad_parse_device_added("DEVICE_ADDED [DeviceId:0x9000000000400][type:2][subType:10]", &id));
        CHECK(vpad_parse_device_added("DEVICE_ADDED [DeviceId:0x8030d]", &id) && id == 0x8030d);
    }

    /* bad requests */
    r = call(vpad_open_json, "{\"slot\":1,\"token\":\"" TOK "\"}");
    CHECK(has(r, "bad_request"));
    r = call(vpad_open_json, "{\"slot\":2,\"token\":\"abc\"}");
    CHECK(has(r, "bad_request"));
    CHECK(add_calls == 0);

    /* open slot 2: added, at rest, handle = low 32 bits of the DeviceId */
    r = call(vpad_open_json, "{\"slot\":2,\"token\":\"" TOK "\"}");
    CHECK(has(r, "\"ok\":true") && has(r, "\"handle\":459533") && has(r, "\"resumed\":false"));
    CHECK(last_type == VPAD_DEFAULT_TYPE);
    CHECK(inserts == 1 && last_data.lx == 128 && last_data.connected == 1 && last_data.buttons == 0);

    /* same token resumes; another token is busy */
    r = call(vpad_open_json, "{\"slot\":2,\"token\":\"" TOK "\"}");
    CHECK(has(r, "\"resumed\":true"));
    r = call(vpad_open_json, "{\"slot\":2,\"token\":\"" TOK2 "\"}");
    CHECK(has(r, "vpad_busy"));
    CHECK(add_calls == 1);

    /* a second pad too soon after the first is refused; later it goes */
    r = call(vpad_open_json, "{\"slot\":3,\"token\":\"" TOK2 "\",\"type\":1}");
    CHECK(has(r, "vpad_busy_adding"));
    now_ms += VPAD_ADD_GAP_MS;
    r = call(vpad_open_json, "{\"slot\":3,\"token\":\"" TOK2 "\",\"type\":1,\"bind_user\":536870912}");
    CHECK(has(r, "\"ok\":true") && has(r, "\"bound\":true"));
    CHECK(last_type == 1 && bind_calls == 1);

    /* binding the user in front needs bind_owner; a signed-out user is refused */
    now_ms += VPAD_ADD_GAP_MS;
    r = call(vpad_open_json, "{\"slot\":4,\"token\":\"" TOK2 "\",\"bind_user\":268435456}");
    CHECK(has(r, "vpad_bind_owner"));
    r = call(vpad_open_json, "{\"slot\":4,\"token\":\"" TOK2 "\",\"bind_user\":805306368}");
    CHECK(has(r, "vpad_bind_signed_out"));

    /* state */
    inserts = 0;
    r = call(vpad_state_json, "{\"slot\":2,\"token\":\"" TOK "\",\"seq\":1,\"buttons\":16384,\"lx\":255,\"r2\":200}");
    CHECK(has(r, "\"applied\":true"));
    CHECK(inserts == 1 && last_data.buttons == VPAD_BTN_CROSS && last_data.lx == 255 && last_data.ly == 128 &&
          last_data.r2 == 200 && last_insert_handle == 0x7030d);
    r = call(vpad_state_json, "{\"slot\":2,\"token\":\"" TOK "\",\"seq\":1,\"buttons\":0}");
    CHECK(has(r, "\"applied\":false"));
    r = call(vpad_state_json, "{\"slot\":2,\"token\":\"" TOK2 "\",\"seq\":5}");
    CHECK(has(r, "vpad_not_owner"));
    r = call(vpad_state_json, "{\"slot\":4,\"token\":\"" TOK "\",\"seq\":5}");
    CHECK(has(r, "vpad_not_open"));
    r = call(vpad_state_json, "{\"slot\":2,\"token\":\"" TOK "\",\"seq\":2,\"lx\":300}");
    CHECK(has(r, "bad_request"));
    insert_rc = (int)0x80920003;
    r = call(vpad_state_json, "{\"slot\":2,\"token\":\"" TOK "\",\"seq\":3}");
    CHECK(has(r, "vpad_failed") && has(r, "0x80920003"));
    insert_rc = 0;

    /* batch */
    r = call(vpad_states_json, "{\"items\":[{\"slot\":2,\"token\":\"" TOK "\",\"seq\":10,\"buttons\":8192},"
                               "{\"slot\":3,\"token\":\"" TOK2 "\",\"seq\":1},{\"slot\":4,\"token\":\"" TOK "\",\"seq\":1},"
                               "{\"slot\":2,\"token\":\"" TOK "\",\"seq\":9}]}");
    CHECK(has(r, "\"applied\":2") && has(r, "\"stale\":1") && has(r, "{\"slot\":4,\"err\":\"vpad_not_open\"}"));
    r = call(vpad_states_json, "{\"items\":[{\"slot\":2,\"token\":\"" TOK "\",\"seq\":11},{\"slot\":9}]}");
    CHECK(has(r, "bad_request"));

    /* watchdog: refresh, rest after 400 ms, removal after 90 s */
    r = call(vpad_state_json, "{\"slot\":2,\"token\":\"" TOK "\",\"seq\":20,\"buttons\":16384}");
    inserts = 0;
    now_ms += VPAD_REFRESH_MS;
    CHECK(vpad_tick(&env, now_ms) == 2);
    CHECK(inserts == 2); /* both pads refreshed */
    now_ms += VPAD_NEUTRAL_MS;
    vpad_tick(&env, now_ms);
    CHECK(last_data.buttons == 0 || last_insert_handle != 0x7030d);
    r = call(vpad_hb_json, "{\"slot\":2,\"token\":\"" TOK "\"}");
    CHECK(has(r, "\"neutral\":true") && has(r, "\"has_user\":null"));
    r = call(vpad_hb_json, "{\"slot\":3,\"token\":\"" TOK2 "\"}");
    CHECK(has(r, "\"has_user\":true") && has(r, "\"user\":536870912"));

    /* output */
    r = call(vpad_output_json, "{\"slot\":2}");
    CHECK(has(r, "\"motors\":[200,10]") && has(r, "\"color\":[1,2,3]") && has(r, "\"raw\":\"000000c80a010203"));
    r = call(vpad_output_json, "{\"slot\":4}");
    CHECK(has(r, "vpad_not_open"));

    /* status */
    memset(out, 0, sizeof out);
    CHECK(vpad_status_json(&env, out, sizeof out, &out_len) == 0);
    CHECK(has(out, "\"slot\":2,\"player\":2,\"open\":true") && has(out, "\"device_id\":\"0x7030d\"") &&
          has(out, "{\"slot\":4,\"player\":4,\"open\":false}"));
    CHECK(!has(out, TOK));

    /* close: wrong owner refused; right owner removes; free slot ok */
    r = call(vpad_close_json, "{\"slot\":2,\"token\":\"" TOK2 "\"}");
    CHECK(has(r, "vpad_not_owner"));
    removes = 0;
    r = call(vpad_close_json, "{\"slot\":2,\"token\":\"" TOK "\"}");
    CHECK(has(r, "\"ok\":true") && removes == 1 && last_removed == 0x7030d);
    r = call(vpad_close_json, "{\"slot\":2,\"token\":\"" TOK "\"}");
    CHECK(has(r, "\"ok\":true") && removes == 1);

    /* idle removal */
    now_ms += VPAD_IDLE_DELETE_MS;
    CHECK(vpad_tick(&env, now_ms) == 0);
    CHECK(removes == 2);

    /* the console refusing */
    now_ms += VPAD_ADD_GAP_MS;
    add_rc = -1;
    r = call(vpad_open_json, "{\"slot\":2,\"token\":\"" TOK "\"}");
    CHECK(has(r, "vpad_unsupported"));
    now_ms += VPAD_ADD_GAP_MS;
    add_rc = (int)0x803b0006;
    r = call(vpad_open_json, "{\"slot\":2,\"token\":\"" TOK "\"}");
    CHECK(has(r, "vpad_no_device_id") && has(r, "0x803b0006"));
    add_rc = 0;

    /* stop removes all */
    now_ms += VPAD_ADD_GAP_MS;
    call(vpad_open_json, "{\"slot\":4,\"token\":\"" TOK "\"}");
    removes = 0;
    vpad_stop(&env);
    CHECK(removes == 1);

    if (failures) {
        fprintf(stderr, "%d failure(s)\n", failures);
        return 1;
    }
    puts("vpad_ps4 selftest: ok");
    return 0;
}
