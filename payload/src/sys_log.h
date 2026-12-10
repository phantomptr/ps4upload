/* The kernel's log and the clock, read-only (sys_log.c):
 *
 *   log.syslog (8) {"max_bytes"?:n} -> the newest text of the kernel's message buffer
 *                  (sysctl kern.msgbuf, what dmesg shows): plain text, not JSON, at most
 *                  max_bytes (default 64 KiB, at most 192 KiB), starting at a whole line.
 *                  Reading it takes nothing away from anyone else.
 *   log.klog   (7) {"max_bytes"?:n} -> what /dev/klog has queued, read without waiting: plain
 *                  text. A read takes those lines from /dev/klog (another reader, such as a log
 *                  server, then misses them). When another reader holds it, or it has nothing, a
 *                  kernel log server on this PS4 (port 3232) is read instead (klog_relay.h);
 *                  without one, a held /dev/klog is an error "klog_busy".
 *   time.get  (82) {} -> {"ok":true,"unix":s,"usec":us,"uptime_s":s} (the kernel's clock,
 *                  gettimeofday; nothing is set)
 * A failure answers ERR_IO with the cause. */
#ifndef PS4UPLOAD_SYS_LOG_H
#define PS4UPLOAD_SYS_LOG_H

#include <stddef.h>
#include <stdint.h>

#define SYS_LOG_DEFAULT (64u * 1024u)
#define SYS_LOG_MAX (192u * 1024u)

/* Host-tested: where the newest `max` bytes of buf[0..n) start, moved on to the next whole line
 * when that is not too far (else kept as is). */
size_t sys_log_tail_start(const char *buf, size_t n, size_t max);
/* Host-tested: max_bytes from a request body, clamped (0 or absent: the default). */
size_t sys_log_max_bytes(const char *body, size_t len);
/* Host-tested: NUL bytes and other controls but \n and \t become '?'; returns n. */
size_t sys_log_clean(char *buf, size_t n);

int sys_log_syslog_rpc(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len);
int sys_log_klog_rpc(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len);
int sys_time_get_rpc(uint8_t *out, size_t cap, size_t *out_len);

#endif
