/* Which paths the helper reads and writes (phase 1: a small, conservative set).
 *
 * Writable roots: /data (and its real spelling /user/data), /mnt/usb0..7, /mnt/ext0..1. Not the
 * folders themselves: a write must name something inside one.
 * Readable: everything writable; with the peer's "unsafe read" flag, any absolute path.
 * Never: the trust store (/data/ps4upload/ava and below), for reads, lists or writes; and a tree
 * operation (delete, move, upload root) on the store or any folder above it.
 * Links: a write is judged where it really leads too (the realpath of the target, or of its
 * deepest existing folder joined with the rest for a new name), which must also be inside a
 * writable root and not the store; a name that is a link to nothing is refused. */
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
/* A save title folder that exists (1) or a name directly inside one (2), else 0: the only place
 * under /user/home a restore may write. */
int path_save_target(const char *p);
/* Anything under a user's savedata: the Files operations (delete, rename, mkdir) refuse it. */
int path_in_saves(const char *p);
int path_may_read(const char *p, int unsafe_read);

#ifdef PATH_POLICY_HOST_TEST
/* The host test's own writable root (a temporary folder), besides the console's. */
void path_policy_test_root(const char *root);
#endif

#endif
