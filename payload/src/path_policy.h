/* Which paths the helper reads and writes (phase 1: a small, conservative set).
 *
 * Writable roots: /data (and its real spelling /user/data), /mnt/usb0..7, /mnt/ext0..1. Not the
 * folders themselves: a write must name something inside one.
 * Readable: everything writable; with the peer's "unsafe read" flag, any absolute path.
 * Never: the key folders, for reads, lists or writes: the trust store (/data/ps4upload/ava and
 * below), the PlayStation Network sign-in backup (/data/ps4upload/np-backup), PS4Upload Play's
 * folder (/data/ps4upload-play, with its room key) and the saved network shares
 * (/data/ps4upload/smb, with their passwords' key); and a tree operation (delete, move, upload
 * root) on one of them or any folder above it. One exception: a delete of the sign-in backup, of
 * PS4Upload Play's folder or of the saved shares as a whole (path_whole_delete_ok), never of a
 * name inside.
 * Links: a write is judged where it really leads too (the realpath of the target, or of its
 * deepest existing folder joined with the rest for a new name), which must also be inside a
 * writable root and not the store; a name that is a link to nothing is refused. */
#ifndef PS4UPLOAD_PATH_POLICY_H
#define PS4UPLOAD_PATH_POLICY_H

#include <stddef.h>

/* 1 when `p` is absolute, has no "." or ".." component and no empty name beyond slashes. */
int path_is_clean(const char *p);
/* 1 when `p` lies inside a key folder (or is one). */
int path_in_protected(const char *p);
/* 1 when a tree operation on `p` would take the trust store with it (p is the store, inside it,
 * or one of its ancestors). */
int path_tree_op_refused(const char *p);
/* 1 when `p` is the sign-in backup folder, PS4Upload Play's folder or the saved shares' folder
 * itself (no trailing slash, not a link): the only delete that may take a key folder. */
int path_whole_delete_ok(const char *p);
int path_may_write(const char *p);
/* A save title folder that exists (1) or a name directly inside one (2), else 0: the only place
 * under /user/home a restore may write. */
int path_save_target(const char *p);
/* Anything under a user's savedata: the Files operations (delete, rename, mkdir) refuse it. */
int path_in_saves(const char *p);
int path_may_read(const char *p, int unsafe_read);
/* 1 when `p` may be deleted as a screenshot or video clip in the PS4's own storage: a clean path
 * strictly inside /user/av_contents/photo, /user/av_contents/video or /user/av_contents/thumbnails
 * that really leads there too (no link out). Only the name is judged here: the delete itself takes
 * a regular file only (fs_delete.c), never a folder. */
int path_capture_delete_ok(const char *p);

/* Where `p` really leads, links resolved (for a name that is not there yet: its deepest existing folder's
 * real path, and the rest): 0, or -1 when that can't be told. */
int path_really(const char *p, char *out, size_t cap);

#ifdef PATH_POLICY_HOST_TEST
/* The host test's own writable root (a temporary folder), besides the console's; `<root>/cap`
 * stands for the capture folders. */
void path_policy_test_root(const char *root);
#endif

#endif
