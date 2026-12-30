/* hw.fan_threshold: see fan.h. */
#include "fan.h"

#include <string.h>

int fan_celsius_ok(long long c) { return c >= FAN_MIN_C && c <= FAN_MAX_C; }

void fan_profile_set(uint8_t profile[FAN_PROFILE_BYTES], int celsius) {
    profile[FAN_THRESHOLD_BYTE] = (uint8_t)celsius;
}

#ifndef FAN_HOST_TEST
#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <stdarg.h>
#include <stdio.h>
#include <sys/ioctl.h>
#include <unistd.h>

#include "apps.h"
#include "start_trace.h"

static pthread_mutex_t g_fan = PTHREAD_MUTEX_INITIALIZER;

static int reply(uint8_t *out, size_t cap, size_t *out_len, const char *fmt, ...) __attribute__((format(printf, 4, 5)));
static int reply(uint8_t *out, size_t cap, size_t *out_len, const char *fmt, ...) {
    va_list ap;
    int n;
    va_start(ap, fmt);
    n = vsnprintf((char *)out, cap, fmt, ap);
    va_end(ap);
    if (n < 0 || (size_t)n >= cap) return -1;
    *out_len = (size_t)n;
    return 0;
}

/* The profile now (28 bytes, zeroed first): 0, or -1 with errno. */
static int read_profile(int fd, uint8_t p[FAN_PROFILE_BYTES]) {
    memset(p, 0, FAN_PROFILE_BYTES);
    return ioctl(fd, FAN_IOCTL_GET, p) == 0 ? 0 : -1;
}

int fan_threshold_rpc(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len) {
    char op[8];
    long long c = 0;
    uint8_t p[FAN_PROFILE_BYTES], back[FAN_PROFILE_BYTES];
    int fd, before = -1, read_back = -1, rc, e;
    if (apps_json_str(body, len, "op", op, sizeof op) != 0 || (strcmp(op, "get") != 0 && strcmp(op, "set") != 0))
        return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"bad_request\"}");
    if (strcmp(op, "set") == 0) {
        if (apps_json_int(body, len, "celsius", &c) != 0) return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"bad_request\"}");
        if (!fan_celsius_ok(c))
            return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"out_of_range\",\"min\":%d,\"max\":%d}", FAN_MIN_C, FAN_MAX_C);
    }
    pthread_mutex_lock(&g_fan);
    fd = open("/dev/icc_fan", O_RDONLY, 0);
    if (fd < 0) {
        e = errno;
        pthread_mutex_unlock(&g_fan);
        start_tracef("FAN open /dev/icc_fan errno %d", e);
        return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"unavailable\",\"errno\":%d}", e);
    }
    if (read_profile(fd, p) == 0) before = p[FAN_THRESHOLD_BYTE];
    if (before < 0 || strcmp(op, "get") == 0) {
        e = errno;
        close(fd);
        pthread_mutex_unlock(&g_fan);
        if (before < 0) start_tracef("FAN profile not read, errno %d%s", e, strcmp(op, "get") ? ": nothing set" : "");
        if (before < 0) return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"refused\",\"errno\":%d}", e);
        return reply(out, cap, out_len, "{\"ok\":true,\"celsius\":%d}", before);
    }
    fan_profile_set(p, (int)c);
    start_tracef("FAN threshold %d -> %lld begin", before, c);
    rc = ioctl(fd, FAN_IOCTL_SET, p);
    e = rc ? errno : 0;
    start_tracef("FAN threshold set end rc=%d errno=%d", rc, e);
    if (rc == 0 && read_profile(fd, back) == 0) read_back = back[FAN_THRESHOLD_BYTE];
    close(fd);
    pthread_mutex_unlock(&g_fan);
    fprintf(stderr, "[fan] threshold %lld C (was %d, reads %d): rc=%d errno=%d\n", c, before, read_back, rc, e);
    if (rc != 0) return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"refused\",\"errno\":%d}", e);
    return reply(out, cap, out_len, "{\"ok\":true,\"celsius\":%lld,\"before\":%d,\"read_back\":%d}", c, before, read_back);
}
#endif
