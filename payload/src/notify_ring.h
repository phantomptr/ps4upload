/* The helper's own notifications, kept in memory so the app can list them (notif.list) and clear
 * them (notif.clear). Only what this helper showed is kept: the PS4's own notifications are never
 * read. No Sony call here: host-tested (tests/notify_ring_selftest.c).
 *
 *   notif.list  {"since_seq"?:n} -> {"ok":true,"notifications":[{"seq","time","text"}],"next_seq"}
 *                                   oldest first; only those with seq > since_seq
 *   notif.clear {}               -> {"ok":true,"removed":n}
 *   toast.send  {"text":"..."}   -> see notify.h (notify_toast_rpc) */
#ifndef PS4UPLOAD_NOTIFY_RING_H
#define PS4UPLOAD_NOTIFY_RING_H

#include <stddef.h>
#include <stdint.h>

#define NOTIFY_RING_SLOTS 32
#define NOTIFY_RING_TEXT 240

/* Keeps `text` (cut to NOTIFY_RING_TEXT bytes) with the time; the oldest goes when full. */
void notify_ring_add(const char *text, uint64_t unix_s);
/* The list as JSON into out: 0, or -1 when it does not fit. */
int notify_ring_list(uint64_t since_seq, char *out, size_t cap, size_t *out_len);
/* Forgets every entry (the numbering goes on); how many there were. */
int notify_ring_clear(void);
/* A toast's text from a toast.send body: 1..NOTIFY_RING_TEXT bytes once trimmed, control
 * characters as spaces, \" \\ \/ \n (as a space) and \t unescaped. 0, or -1 when absent, empty,
 * too long or with an escape it does not take. */
int notify_toast_text(const char *body, size_t len, char *out, size_t cap);

#endif
