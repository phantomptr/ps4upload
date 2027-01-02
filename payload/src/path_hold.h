/* What the helper's own work uses on the drives, so that nothing takes it away meanwhile.
 *
 * A job that reads or writes a file or folder holds it (HOLD_USE); one that puts things into a folder that
 * was there before (HOLD_INTO) holds the folder, not what else is in it; what deletes, moves or ejects one
 * takes it (HOLD_TAKE). Two that only use never stand in each other's way, as ever: an unzip into a
 * folder an upload also writes to. A take does not begin while the same path, a folder above it or
 * anything below it is used or taken, and no use begins below (or above) one that is being taken.
 *
 * AVA1's transfers are not held here: path_hold_set_jobs names where to ask for them.
 *
 * Paths are compared as they really lead (links above the last name resolved; the last name too, for a
 * use: a link that is taken is the link), /user/data as /data, and on USB drives capitals do not count.
 * In memory only. Any thread. */
#ifndef PS4UPLOAD_PATH_HOLD_H
#define PS4UPLOAD_PATH_HOLD_H

enum { HOLD_USE = 0, HOLD_TAKE = 1, HOLD_INTO = 2 };

/* Holds `path` until path_let_go: its number (> 0), or 0 when something is in the way. A path that can't
 * be held (too long, no memory) is not refused for that: HOLD_NONE. */
#define HOLD_NONE (-1)
int path_hold(const char *path, int mode);
/* [path_hold] that [path_hold_taken] does not see: for a job that asks that about its own path. */
int path_hold_quiet(const char *path, int mode);
void path_let_go(int id); /* 0 and HOLD_NONE: nothing */

/* 1 when `path` is, or is in, something being deleted, moved or ejected here. Something in it may be: a
 * folder takes new files while an old one in it goes. Asks no transfers, so it may be called from within
 * them. */
int path_hold_taken(const char *path);

/* `each` tells `use` about every path running transfers use, with its mode. Called with no lock held. */
typedef void (*path_hold_use_fn)(void *ctx, const char *path, int mode);
void path_hold_set_jobs(void (*each)(path_hold_use_fn use, void *ctx));

#endif
