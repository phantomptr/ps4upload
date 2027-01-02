/* Room on a drive for what the helper itself writes there. A drive keeps a little free (fs.freespace says
 * it too): 1/64th of it, at most 1 GiB. A PS4 whose own storage is full to the last byte can no longer
 * save a game, and not always start. */
#ifndef PS4UPLOAD_ROOM_H
#define PS4UPLOAD_ROOM_H

#include <stdint.h>

uint64_t room_reserve(uint64_t total);
/* Whether `need` more bytes fit on a drive of `total` bytes with `avail` free, with its reserve kept. What
 * is small (ROOM_SMALL) goes into the reserve: a drive that is nearly full still takes a config file. */
#define ROOM_SMALL (16ull << 20)
int room_fits(uint64_t need, uint64_t total, uint64_t avail);
/* The drive `path` is on, or will be (its nearest folder that is there): 0, or -1 when it does not say. */
int room_on(const char *path, uint64_t *total, uint64_t *avail);
/* The bytes of the files in `path` (or of the file it is), links to files included as a copy takes them;
 * with `own` only what is in it itself: no links, and no other drive mounted inside.
 * -1 when that took longer than `ms`. What can't be read counts as nothing: the copy will say it. */
int room_of(const char *path, unsigned ms, int own, uint64_t *bytes);

#endif
