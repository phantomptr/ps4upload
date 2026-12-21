/* The mounted file systems, as a copy of one's own. getmntinfo keeps one list for the whole
 * process and may move it on the next call: two threads reading it at once could read freed
 * memory, so nothing else here calls it. */
#ifndef PS4UPLOAD_MOUNTS_H
#define PS4UPLOAD_MOUNTS_H

#include <sys/param.h>
#include <sys/mount.h>

struct statfs;

/* How many, and *out (free it); 0 and NULL when there are none or no memory (errno says). */
int mounts_copy(struct statfs **out);

#endif
