/* A system notification (the toast in the PS4's top-left corner), and the helper's own list of
 * the ones it showed (notify_ring.h).
 *
 *   notif.list  (122) {"since_seq"?:n}  -> {ok, notifications:[{seq, time, text}], next_seq}
 *   notif.clear (124) {}                -> {ok, removed}
 *   toast.send  (125) {"text":"..."}    -> {ok:true} | {ok:false, err:"bad_request"|"refused", code}
 *                                          (text: 1..240 bytes) */
#ifndef PS4UPLOAD_NOTIFY_H
#define PS4UPLOAD_NOTIFY_H

#include <stddef.h>
#include <stdint.h>

/* 0 when the PS4 took it (sceKernelSendNotificationRequest's answer otherwise). One at a time. */
int notify(const char *msg);
void notifyf(const char *fmt, ...) __attribute__((format(printf, 1, 2)));
/* The pairing toast: "PS4Upload pairing: enter 123456 in the app (<device>)". Shown on the screen
 * and NOT kept in the list: the code proves that someone is at the TV, and notif.list is read by
 * every connected device (and by the engine's API), which could then pair a device with nobody
 * there. Same answer as notify. */
int notify_pair_code(const char *peer_name, uint32_t code);

/* The text methods; each 0 with the reply in out, or -1 when it does not fit. */
int notify_toast_rpc(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len);
int notify_list_rpc(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len);
int notify_clear_rpc(uint8_t *out, size_t cap, size_t *out_len);

#endif
