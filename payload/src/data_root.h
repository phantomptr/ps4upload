/* The helper's own folders on /data: PS4UPLOAD_ROOT and the ones the start needs in it.
 *
 * One that is there already counts only when it is a folder: a file named like it used to pass as
 * "already there", and the start then failed on the first folder inside.
 *
 * A folder the disk lost can stop every start too (seen on a PS5): stat() on it works, but listing it
 * or looking up a name in it fails with EINVAL. When making the folders fails that way, the one in the
 * way is renamed to <name>.broken-<unix time> beside it, once, and they are made again. Nothing is
 * deleted. A folder counts as damaged only when two looks, a moment apart, both say so: a read error
 * that passes moves nothing. Never moved: a symbolic link (somebody's choice), a folder that is a
 * mount point or whose drive cannot be told (a rename across drives can panic the kernel), and
 * anything for a failure that renaming cannot cure (no permission, a full or read-only disk).
 *
 * Every failure and every rename is a line in startup.log. After PS5Upload's data_root.c. */
#ifndef PS4UPLOAD_DATA_ROOT_H
#define PS4UPLOAD_DATA_ROOT_H

#include <stddef.h>
#include <sys/types.h>

typedef struct {
    const char *path; /* full, inside the root (and after the folder it is in) */
    mode_t mode;
} data_dir_t;

/* The wait before anything is looked at a second time (the host test swaps it). */
extern void (*data_root_pause)(void);

/* Makes `root` (0777), then each of `dirs`. 0 when all are folders, else -1 with the errno of the
 * first that is not, after the one retry above. */
int data_root_ensure(const char *root, const data_dir_t *dirs, size_t count);

/* Whether this errno says that the folder itself is damaged or that something else is in its place. */
int data_root_damage_errno(int e);

#endif
