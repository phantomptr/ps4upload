#include "mounts.h"

#include <pthread.h>
#include <stdlib.h>
#include <string.h>
#include <sys/param.h>
#include <sys/mount.h>

int mounts_copy(struct statfs **out) {
    static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
    struct statfs *all = NULL;
    int n;
    *out = NULL;
    pthread_mutex_lock(&lock);
    n = getmntinfo(&all, MNT_NOWAIT);
    if (n > 0 && all && (*out = calloc((size_t)n, sizeof **out)) != NULL) memcpy(*out, all, (size_t)n * sizeof **out);
    pthread_mutex_unlock(&lock);
    return *out ? n : 0;
}
