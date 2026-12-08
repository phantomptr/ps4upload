/* notif.list, notif.clear and toast.send (notify.h): the helper's own notifications. */
#include "notify.h"

#include <stdio.h>
#include <string.h>

#include "apps.h"
#include "notify_ring.h"

static int reply(uint8_t *out, size_t cap, size_t *out_len, const char *text) {
    size_t n = strlen(text);
    if (n >= cap) return -1;
    memcpy(out, text, n);
    *out_len = n;
    return 0;
}

int notify_toast_rpc(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len) {
    char text[NOTIFY_RING_TEXT + 1];
    char line[80];
    int rc;
    if (len > 4096 || notify_toast_text(body, len, text, sizeof text) != 0)
        return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"bad_request\"}");
    rc = notify(text);
    if (rc == 0) return reply(out, cap, out_len, "{\"ok\":true}");
    snprintf(line, sizeof line, "{\"ok\":false,\"err\":\"refused\",\"code\":\"0x%08x\"}", (unsigned)rc);
    return reply(out, cap, out_len, line);
}

int notify_list_rpc(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len) {
    long long since = 0;
    if (body && apps_json_int(body, len, "since_seq", &since) != 0) since = 0;
    return notify_ring_list(since > 0 ? (uint64_t)since : 0, (char *)out, cap, out_len);
}

int notify_clear_rpc(uint8_t *out, size_t cap, size_t *out_len) {
    char line[48];
    snprintf(line, sizeof line, "{\"ok\":true,\"removed\":%d}", notify_ring_clear());
    return reply(out, cap, out_len, line);
}
