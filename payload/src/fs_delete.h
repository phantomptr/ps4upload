/* job.run op DELETE ({"path":"..."}): a file, link or folder tree removed on a worker thread,
 * with progress and cancel (MGMT_METHODS.md, the PS5 helper's op_delete in small). */
#ifndef PS4UPLOAD_FS_DELETE_H
#define PS4UPLOAD_FS_DELETE_H

void fs_delete_register(void);

#endif
