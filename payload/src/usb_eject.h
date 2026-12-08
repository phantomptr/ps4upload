/* usb.eject (144, MgmtText): unmount a USB drive so it can be pulled out safely.
 *
 *   {"mount_point":"/mnt/usb0"} -> {ok:true} | {ok:false, err: bad_request | not_mounted | busy | refused, code}
 *
 * Only /mnt/usb0../mnt/usb7 (never the internal drive or extended storage), only when mounted,
 * after sync(); unmount(2) without MNT_FORCE, so a drive something still uses stays mounted and
 * answers busy. The PS4 shows "<drive> can be removed now". */
#ifndef PS4UPLOAD_USB_EJECT_H
#define PS4UPLOAD_USB_EJECT_H

#include <stddef.h>
#include <stdint.h>

/* 1 for /mnt/usb0 .. /mnt/usb7 exactly (host-tested). */
int usb_mount_point_ok(const char *mp);
int usb_eject_rpc(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len);

#endif
