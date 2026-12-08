/* Privileges and firmware, through the PS4 Payload SDK's kernel API (<ps4/kernel.h>). */
#ifndef PS4UPLOAD_ELEVATE_H
#define PS4UPLOAD_ELEVATE_H

#include <stddef.h>

/* Root ids, every Sce capability, out of the jail (prison0, the real root folder). 0 when every
 * step took, else a bitmask of the steps that failed (each is also in the startup log). The authid
 * is left as the loader gave it (see elevate.c). */
int elevate_self(void);
/* 1 once elevate_self returned 0. */
int elevate_done(void);
/* "9.00" from the kernel (kernel_get_fw_version), or "" when it gives nothing. */
void firmware_string(char *out, size_t cap);

#endif
