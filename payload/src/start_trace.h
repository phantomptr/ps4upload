/* The start/stop trace: one fsynced line per step in /data/ps4upload/startup.log, so a helper
 * that dies early still says how far it got. Rolled to startup.log.old past START_TRACE_MAX. */
#ifndef PS4UPLOAD_START_TRACE_H
#define PS4UPLOAD_START_TRACE_H

#define START_TRACE_MAX (256 * 1024)

void start_trace(const char *stage);
void start_tracef(const char *fmt, ...) __attribute__((format(printf, 1, 2)));

#endif
