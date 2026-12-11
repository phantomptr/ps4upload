/* One lock around every change of this process's own privileges (its authid and caps). They are the
 * whole process's: a save and restore running at the same time as another would put back the
 * other's. Taken by vpad_ps4.c (a guest pad) and cheats_mem.c (the SDK's mdbg calls change them
 * for the length of a call). Not recursive; nothing else is locked while it is held. */
#ifndef PS4UPLOAD_CRED_LOCK_H
#define PS4UPLOAD_CRED_LOCK_H

void cred_lock(void);
void cred_unlock(void);

#endif
