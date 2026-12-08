/* AVA1 platform layer for the PS4 (FreeBSD 9 based kernel). Modeled on the submodule's
 * platform_ps5.c; the submodule itself is not edited.
 *
 * Differences from the PS5:
 *  - the PS4's libraries export neither posix_fallocate nor posix_fadvise (nor a syscall()
 *    wrapper): a new file is sized with ftruncate, and dropping cached pages uses
 *    msync(MS_INVALIDATE) alone. The engine checks free space (fs.freespace) before it sends, so
 *    the early ENOSPC that fallocate gave is not the only guard.
 *  - no utimensat (FreeBSD 10.3+): utimes, then futimes.
 *  - no exFAT reopen quirk is known here (not measured): reopen_after_prealloc answers 0.
 * Not tested on a PS4 yet. */
#include "ava1_platform.h"
#include "ava1_events.h"

#include <sys/types.h>
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/mount.h>
#include <sys/stat.h>
#include <sys/sysctl.h>
#include <sys/time.h>
#include <time.h>
#include <unistd.h>

#ifndef KERN_ARND
#define KERN_ARND 37
#endif

/* kern.arandom: the kernel CSPRNG (what FreeBSD 9's own arc4random reads). */
int ava1_platform_random(uint8_t *buf, size_t n) {
    int mib[2] = { CTL_KERN, KERN_ARND };
    while (n > 0) {
        size_t want = n > 256 ? 256 : n, got = want;
        if (sysctl(mib, 2, buf, &got, NULL, 0) != 0 || got == 0) return -1;
        buf += got;
        n -= got;
    }
    return 0;
}

void ava1_platform_sleep_ms(unsigned ms) { usleep((useconds_t)ms * 1000u); }

int ava1_platform_preallocate(int fd, uint64_t len, const char **how) {
    *how = "ftruncate";
    return ftruncate(fd, (off_t)len) == 0 ? 0 : errno;
}

void ava1_platform_fs_type(int fd, char *out, size_t cap) {
    struct statfs sf;
    if (fstatfs(fd, &sf) == 0) snprintf(out, cap, "%.*s", (int)sizeof sf.f_fstypename, sf.f_fstypename);
    else if (cap) out[0] = 0;
}

int ava1_platform_reopen_after_prealloc(int fd) {
    (void)fd;
    return 0;
}

static int g_mtime_logged;

void ava1_platform_set_mtime(int fd, const char *path, uint64_t mtime) {
    struct timeval tv[2];
    int err = EINVAL;
    tv[0].tv_sec = (time_t)mtime;
    tv[0].tv_usec = 0;
    tv[1] = tv[0];
    if (path) {
        if (utimes(path, tv) == 0) return;
        err = errno;
    }
    if (fd >= 0) {
        if (futimes(fd, tv) == 0) return;
        err = errno;
    }
    if (!__atomic_exchange_n(&g_mtime_logged, 1, __ATOMIC_RELAXED)) {
        char line[128];
        (void)snprintf(line, sizeof line, "set_mtime: utimes and futimes failed (errno %d)", err);
        ava1_log_event(line);
    }
}

/* JF_READBACK: msync(MS_INVALIDATE) on a mapping removes the clean, unwired pages of the range from
 * the file's object, so the next read comes from the drive. */
int ava1_platform_drop_cache(int fd, uint64_t off, uint64_t len, const char **how) {
    void *m;
    int rc;
    *how = "msync(MS_INVALIDATE)";
    m = mmap(NULL, (size_t)len, PROT_READ, MAP_SHARED, fd, (off_t)off);
    if (m == MAP_FAILED) return errno;
    rc = msync(m, (size_t)len, MS_INVALIDATE) == 0 ? 0 : errno;
    (void)munmap(m, (size_t)len);
    return rc;
}

int ava1_platform_open_direct(const char *path) { return open(path, O_RDONLY | O_DIRECT | O_NOFOLLOW); }
