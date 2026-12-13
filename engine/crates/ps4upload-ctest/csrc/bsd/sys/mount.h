/* The PS4 kernel's mount list (getmntinfo) and unmount, for this computer: answered by the fake
 * PS4 (fake_bsd.c) with the PS4's own mounts (/user, /data, /mnt/usb0), never this computer's. */
#ifndef PS4UPLOAD_CTEST_SYS_MOUNT_H
#define PS4UPLOAD_CTEST_SYS_MOUNT_H

#include <stdint.h>

#ifndef MNAMELEN
#define MNAMELEN 88
#endif
#define CTEST_MFSNAMELEN 16

#undef MNT_RDONLY
#undef MNT_NOWAIT
#define MNT_RDONLY 0x1
#define MNT_NOWAIT 2

struct ctest_statfs {
    uint64_t f_flags;
    uint64_t f_bsize;
    uint64_t f_blocks;
    uint64_t f_bfree;
    int64_t f_bavail;
    char f_fstypename[CTEST_MFSNAMELEN];
    struct { int32_t val[2]; } f_fsid;
    char f_mntfromname[MNAMELEN];
    char f_mntonname[MNAMELEN];
};
#define statfs ctest_statfs

int ctest_getmntinfo(struct ctest_statfs **mntbufp, int flags);
int ctest_unmount(const char *dir, int flags);
#define getmntinfo ctest_getmntinfo
#define unmount ctest_unmount

/* An eject saves everything to disk first: here that would be this computer's own disks, which
 * after a long build can take longer than a call may. */
#include <unistd.h>
#define sync() ((void)0)

#endif
