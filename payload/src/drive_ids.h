/* The ids of the mounted drives, for fs.volumes: what each is, worked out from the drive itself
 * (drive_id.h), so the app's names for drives follow them from port to port.
 *
 * Each mount is looked up once, on a thread of its own: a list waits for it at most
 * DRIVE_IDS_WAIT_MS (a disk spinning up costs that once), and a read that never comes back leaves
 * that drive without an id instead of holding the list. The result is kept while the same mount is
 * there; a drive without an id only has its marker file looked at again. Not tested on a PS4 yet. */
#ifndef PS4UPLOAD_DRIVE_IDS_H
#define PS4UPLOAD_DRIVE_IDS_H

#include <stdint.h>

#include "drive_id.h"

#define DRIVE_IDS_WAIT_MS 300

/* A mount, as statfs has it. */
typedef struct {
    const char *on, *fstype, *from;
    uint32_t fsid0, fsid1;
    uint64_t blocks;
} drive_mount_t;

/* Fills ids[i] ("internal" for the PS4's own storage, the drive's id, or "") and whys[i] (for a
 * drive slot: what each step of the look-up gave; "" otherwise) for every mount there is now. */
void drive_ids_for(const drive_mount_t *m, int n, char (*ids)[DRIVE_ID_MAX], char (*whys)[DRIVE_ID_WHY_MAX]);
/* The helper's stop: waits up to 3 s for the look-ups under way, and starts no more. */
void drive_ids_stop(void);

#endif
