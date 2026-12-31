/* The start/stop trace: one fsynced line per step in /data/ps4upload/startup.log, so a helper
 * that dies early still says how far it got. Rolled to startup.log.old past START_TRACE_MAX. */
#ifndef PS4UPLOAD_START_TRACE_H
#define PS4UPLOAD_START_TRACE_H

#include <stddef.h>

#ifndef START_TRACE_MAX
#define START_TRACE_MAX (256 * 1024)
#endif

void start_trace(const char *stage);
/* The helper stops: from here on lines go into the log that is there, and no new one is made. The
 * app deletes it right before it stops a helper it takes off the PS4 (remove_helper.rs). */
void start_trace_stopping(void);
/* While set, each finished line is offered to `hold` first; 1 = kept there, not written (rest_quiet.c). */
void start_trace_hold(int (*hold)(const char *line, size_t len));
/* Finished lines, written as they are. */
void start_trace_raw(const char *lines, size_t len);
void start_tracef(const char *fmt, ...) __attribute__((format(printf, 1, 2)));

#endif
