/* Before the helper itself moves or deletes what was uploaded: small files of an upload can be safe
 * in its log alone for a while, and AVA1 makes one that is gone again. So their folder would come
 * back, or miss files after a power cut. Takes as long as the drive does. */
#ifndef SETTLE_H
#define SETTLE_H

#if defined(SHELL_HOST_TEST) || defined(MC_HOST_TEST)
static inline void settle_uploads(const char *path) { (void)path; }
#else
#include <stdio.h>

#include "ava1_recv.h"

static inline void settle_uploads(const char *path) {
    /* It is moved or deleted all the same: that is what was asked for. */
    if (ava1_recv_settle(path, 1) != 0) fprintf(stderr, "[files] %.300s: not every uploaded file there is settled\n", path);
}
#endif

#endif
