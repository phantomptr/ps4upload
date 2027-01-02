/* usb.eject (144): see usb_eject.h. */
#include "usb_eject.h"

#include <stdlib.h>
#include <string.h>

int usb_mount_point_ok(const char *mp) {
    return mp && strncmp(mp, "/mnt/usb", 8) == 0 && mp[8] >= '0' && mp[8] <= '7' && mp[9] == 0;
}

#ifndef USB_EJECT_HOST_TEST
#include <errno.h>
#include <stdarg.h>
#include <stdio.h>
#include <sys/mount.h>
#include <sys/param.h>
#include <sys/ucred.h>
#include <unistd.h>

#include "apps.h"
#include "mounts.h"
#include "notify.h"
#include "path_hold.h"
#include "start_trace.h"

static int reply(uint8_t *out, size_t cap, size_t *out_len, const char *fmt, ...) __attribute__((format(printf, 4, 5)));
static int reply(uint8_t *out, size_t cap, size_t *out_len, const char *fmt, ...) {
    va_list ap;
    int n;
    va_start(ap, fmt);
    n = vsnprintf((char *)out, cap, fmt, ap);
    va_end(ap);
    if (n < 0 || (size_t)n >= cap) return -1;
    *out_len = (size_t)n;
    return 0;
}

static int mounted(const char *mp) {
    struct statfs *m = NULL;
    int n = mounts_copy(&m), i, yes = 0;
    for (i = 0; i < n && !yes; i++) yes = strcmp(m[i].f_mntonname, mp) == 0;
    free(m);
    return yes;
}

int usb_eject_rpc(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len) {
    char mp[32];
    int rc, e, held;
    if (apps_json_str(body, len, "mount_point", mp, sizeof mp) != 0 || !usb_mount_point_ok(mp))
        return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"bad_request\"}");
    if (!mounted(mp)) return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"not_mounted\"}");
    /* Not under work of ours: between two files nothing on the drive is open, and the PS4 would let it go. */
    if ((held = path_hold(mp, HOLD_TAKE)) == 0) {
        start_tracef("USB eject %s refused: work here uses it", mp);
        return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"busy\"}");
    }
    sync();
    start_tracef("USB eject %s begin", mp);
    rc = unmount(mp, 0); /* never forced: a drive in use stays mounted (EBUSY) */
    e = rc ? errno : 0;
    path_let_go(held);
    start_tracef("USB eject %s end rc=%d errno=%d", mp, rc, e);
    fprintf(stderr, "[usb] eject %s: rc=%d errno=%d\n", mp, rc, e);
    if (rc != 0) {
        if (e == EBUSY) return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"busy\"}");
        return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"refused\",\"code\":\"errno %d\"}", e);
    }
    notifyf("%s can be removed now", mp);
    return reply(out, cap, out_len, "{\"ok\":true}");
}
#endif
