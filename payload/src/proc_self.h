/* Which process this payload runs in: a loader may start each payload in its own process or run
 * several in one. Logged at start, so a log shows whether stopping the helper could stop others. */
#ifndef PS4UPLOAD_PROC_SELF_H
#define PS4UPLOAD_PROC_SELF_H

#include <stddef.h>

/* The process name (kern.proc.pid ki_comm), "?" when the kernel does not give it. */
void proc_self_name(char *out, size_t cap);

#endif
