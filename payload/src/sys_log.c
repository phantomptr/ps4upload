/* log.syslog, log.klog and time.get: see sys_log.h. */
#include "sys_log.h"

#include <string.h>

#include "apps.h"

size_t sys_log_tail_start(const char *buf, size_t n, size_t max) {
    size_t start, i;
    if (n <= max) return 0;
    start = n - max;
    /* a whole first line, unless the cut is inside a very long one */
    for (i = start; i < n && i < start + 4096; i++)
        if (buf[i] == '\n') return i + 1 < n ? i + 1 : start;
    return start;
}

size_t sys_log_max_bytes(const char *body, size_t len) {
    long long v = 0;
    if (!body || apps_json_int(body, len, "max_bytes", &v) != 0 || v <= 0) return SYS_LOG_DEFAULT;
    return v > (long long)SYS_LOG_MAX ? SYS_LOG_MAX : (size_t)v;
}

size_t sys_log_clean(char *buf, size_t n) {
    size_t i;
    for (i = 0; i < n; i++) {
        unsigned char c = (unsigned char)buf[i];
        if ((c < 0x20 && c != '\n' && c != '\t') || c == 0x7f) buf[i] = '?';
    }
    return n;
}

#ifndef SYS_LOG_HOST_TEST
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/sysctl.h>
#include <sys/time.h>
#include <time.h>
#include <unistd.h>

#include "mgmt_fs.h"
#include "ava1_app_gen.h"
#include "klog_relay.h"

#define MSGBUF_HARD_CAP (1024u * 1024u)

static int io_error(uint8_t *out, size_t cap, size_t *out_len, const char *what, int err) {
    char cause[64];
    snprintf(cause, sizeof cause, "%s_errno_%d", what, err);
    return mgmt_error(out, cap, out_len, AVA1_ERR_IO, cause);
}

/* The newest `max` bytes of buf[0..n) into out. */
static int put_tail(const char *buf, size_t n, size_t max, uint8_t *out, size_t cap, size_t *out_len) {
    size_t start, len;
    if (max > cap) max = cap;
    start = sys_log_tail_start(buf, n, max);
    len = n - start;
    memcpy(out, buf + start, len);
    *out_len = sys_log_clean((char *)out, len);
    return AVA1_STATUS_OK;
}

int sys_log_syslog_rpc(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len) {
    size_t max = sys_log_max_bytes(body, len), need = 0, alloc, got;
    char *buf;
    int rc;
    if (sysctlbyname("kern.msgbuf", NULL, &need, NULL, 0) != 0) return io_error(out, cap, out_len, "syslog_size", errno);
    if (need == 0) {
        *out_len = 0;
        return AVA1_STATUS_OK;
    }
    alloc = need + need / 8 + 1024; /* the buffer is live: it can grow between the two calls */
    if (alloc > MSGBUF_HARD_CAP) alloc = MSGBUF_HARD_CAP;
    if (!(buf = malloc(alloc))) return mgmt_error(out, cap, out_len, AVA1_ERR_INTERNAL, "syslog_oom");
    got = alloc;
    if (sysctlbyname("kern.msgbuf", buf, &got, NULL, 0) != 0 && errno != ENOMEM) {
        int e = errno;
        free(buf);
        return io_error(out, cap, out_len, "syslog_read", e);
    }
    if (got > alloc) got = alloc;
    while (got > 0 && buf[got - 1] == 0) got--; /* the kernel's string ends in a NUL */
    rc = put_tail(buf, got, max, out, cap, out_len);
    free(buf);
    return rc;
}

int sys_log_klog_rpc(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len) {
    size_t max = sys_log_max_bytes(body, len);
    char *buf;
    ssize_t n = 0;
    int fd, rc, e;
    fd = open("/dev/klog", O_RDONLY | O_NONBLOCK);
    e = errno;
    /* Another program holds it (a kernel log server): its copy of the same lines instead. */
    if (fd < 0 && !klog_relay_available()) {
        if (e == EBUSY) return mgmt_error(out, cap, out_len, AVA1_ERR_BUSY, "klog_busy");
        return io_error(out, cap, out_len, "klog_open", e);
    }
    if (max > cap) max = cap;
    if (!(buf = malloc(max))) {
        if (fd >= 0) close(fd);
        return mgmt_error(out, cap, out_len, AVA1_ERR_INTERNAL, "klog_oom");
    }
    if (fd >= 0) {
        n = read(fd, buf, max); /* non-blocking: what is queued now, or nothing (EAGAIN) */
        close(fd);
    }
    rc = put_tail(buf, klog_read_result(fd < 0, (long)n, buf, max), max, out, cap, out_len);
    free(buf);
    return rc;
}

int sys_time_get_rpc(uint8_t *out, size_t cap, size_t *out_len) {
    struct timeval tv;
    struct timespec up;
    int n;
    if (gettimeofday(&tv, NULL) != 0) return io_error(out, cap, out_len, "time_get", errno);
    if (clock_gettime(CLOCK_MONOTONIC, &up) != 0) up.tv_sec = 0;
    n = snprintf((char *)out, cap, "{\"ok\":true,\"unix\":%lld,\"usec\":%ld,\"uptime_s\":%lld}", (long long)tv.tv_sec,
                 (long)tv.tv_usec, (long long)up.tv_sec);
    if (n < 0 || (size_t)n >= cap) return mgmt_error(out, cap, out_len, AVA1_ERR_INTERNAL, "internal");
    *out_len = (size_t)n;
    return AVA1_STATUS_OK;
}
#endif
