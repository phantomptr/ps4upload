/* Before the helper itself moves or deletes what was uploaded: small files of an upload can be safe
 * in its log alone for a while, and AVA1 makes one that is gone again. So their folder would come
 * back, or miss files after a power cut. Takes as long as the drive does.
 * 0, or -1 when some are not settled: then a move does not go on (at the new place nothing would
 * put them right any more), and a delete does (at worst a file comes back). */
#ifndef SETTLE_H
#define SETTLE_H

#if defined(SHELL_HOST_TEST) || defined(MC_HOST_TEST) || defined(FS_HOST_TEST)
static inline int settle_uploads(const char *path) {
    (void)path;
    return 0;
}
#else
#include <stdio.h>

#include "ava1_recv.h"

static inline int settle_uploads(const char *path) {
    if (ava1_recv_settle(path, 1) == 0) return 0;
    fprintf(stderr, "[files] %.300s: not every uploaded file there is settled\n", path);
    return -1;
}
#endif

#endif
