/* The start/stop trace: one fsynced line per step in /data/ps4upload/startup.log, so a helper
 * that dies early still says how far it got. Rolled to startup.log.old past START_TRACE_MAX. */
#ifndef PS4UPLOAD_START_TRACE_H
#define PS4UPLOAD_START_TRACE_H

#ifndef START_TRACE_MAX
#define START_TRACE_MAX (256 * 1024)
#endif

void start_trace(const char *stage);
/* The helper stops: from here on lines go into the log that is there, and no new one is made. The
 * app deletes it right before it stops a helper it takes off the PS4 (remove_helper.rs). */
void start_trace_stopping(void);
void start_tracef(const char *fmt, ...) __attribute__((format(printf, 1, 2)));

#endif
