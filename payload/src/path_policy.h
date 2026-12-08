/* Which paths the helper reads and writes (phase 1: a small, conservative set).
 *
 * Writable roots: /data (and its real spelling /user/data), /mnt/usb0..7, /mnt/ext0..1. Not the
 * folders themselves: a write must name something inside one.
 * Readable: everything writable; with the peer's "unsafe read" flag, any absolute path.
 * Never: the trust store (/data/ps4upload/ava and below), for reads, lists or writes; and a tree
 * operation (delete, move, upload root) on the store or any folder above it. */
#ifndef PS4UPLOAD_PATH_POLICY_H
#define PS4UPLOAD_PATH_POLICY_H

/* 1 when `p` is absolute, has no "." or ".." component and no empty name beyond slashes. */
int path_is_clean(const char *p);
/* 1 when `p` lies inside the trust store (or is it). */
int path_in_protected(const char *p);
/* 1 when a tree operation on `p` would take the trust store with it (p is the store, inside it,
 * or one of its ancestors). */
int path_tree_op_refused(const char *p);
int path_may_write(const char *p);
int path_may_read(const char *p, int unsafe_read);

#endif
