/* The next name of a folder, or NULL at its end, or when the rest of it can't be read: then *err has
 * the errno (0 at the end). A drive that is pulled out, or a damaged folder, ends the list just as its
 * end does: a copy made by such a list misses files, a folder looks empty. */
#ifndef PS4UPLOAD_DIR_NEXT_H
#define PS4UPLOAD_DIR_NEXT_H

#include <dirent.h>
#include <errno.h>
#include <stddef.h>

#ifdef DIR_NEXT_HOST_TEST
extern int dir_next_test_after; /* >= 0: so many more names are read, then none can be; -1: off */
#endif

static inline struct dirent *dir_next(DIR *d, int *err) {
    struct dirent *e;
#ifdef DIR_NEXT_HOST_TEST
    if (dir_next_test_after == 0) {
        *err = EIO;
        return NULL;
    }
    if (dir_next_test_after > 0) dir_next_test_after--;
#endif
    errno = 0;
    e = readdir(d);
    *err = e ? 0 : errno;
    return e;
}

#endif
