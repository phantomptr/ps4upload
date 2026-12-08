/* See fs_commit.h. */
#include "fs_commit.h"

#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <sys/stat.h>
#include <unistd.h>

int fs_commit_tmp(const char *tmp, const char *path, int create_only) {
    int e;
    if (create_only) {
        /* The O_EXCL create is the existence check: atomic, and it never follows a link. */
        int fd = open(path, O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW, 0600);
        if (fd < 0) {
            e = errno;
            unlink(tmp);
            errno = e;
            return -1;
        }
        close(fd);
    }
    if (rename(tmp, path) != 0) {
        e = errno;
        unlink(tmp);
        if (create_only) unlink(path); /* the empty placeholder made above */
        /* A folder at path: rename refuses it (EISDIR; some systems say ENOTEMPTY or EEXIST). */
        if (e == ENOTEMPTY || e == EEXIST) {
            struct stat st;
            if (lstat(path, &st) == 0 && S_ISDIR(st.st_mode)) e = EISDIR;
        }
        errno = e;
        return -1;
    }
    return 0;
}
