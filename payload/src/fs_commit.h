/* Putting a finished fs.write temp file in place, without checking <path> by name first. */
#ifndef PS4UPLOAD_FS_COMMIT_H
#define PS4UPLOAD_FS_COMMIT_H

/* Renames tmp over path. With create_only, path is first reserved with
 * open(O_CREAT|O_EXCL|O_NOFOLLOW), so an entry that exists (or appears) at path, a link or a
 * folder included, is never replaced. 0 on success; -1 with errno otherwise (EEXIST: create_only
 * and path exists; EISDIR: a folder is at path). tmp is removed on every failure. Host-tested. */
int fs_commit_tmp(const char *tmp, const char *path, int create_only);

#endif
