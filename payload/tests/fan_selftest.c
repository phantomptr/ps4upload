/* Host self-test for fan.c: the threshold range and that only its byte changes. */
#include "fan.h"

#include <stdio.h>
#include <string.h>

static int failures;
#define CHECK(c)                                                         \
    do {                                                                 \
        if (!(c)) {                                                      \
            fprintf(stderr, "FAIL %s:%d: %s\n", __FILE__, __LINE__, #c); \
            failures++;                                                  \
        }                                                                \
    } while (0)

int main(void) {
    uint8_t p[FAN_PROFILE_BYTES], want[FAN_PROFILE_BYTES];
    size_t i;
    CHECK(fan_celsius_ok(60) && fan_celsius_ok(79) && fan_celsius_ok(70));
    CHECK(!fan_celsius_ok(59) && !fan_celsius_ok(80) && !fan_celsius_ok(-1) && !fan_celsius_ok(255));
    CHECK(FAN_DEFAULT_C == FAN_MAX_C);
    /* The ioctl numbers encode a 28-byte in/out buffer (FreeBSD _IOWR: size in bits 16..28). */
    CHECK(((FAN_IOCTL_SET >> 16) & 0x1fff) == FAN_PROFILE_BYTES);
    CHECK(((FAN_IOCTL_GET >> 16) & 0x1fff) == FAN_PROFILE_BYTES);
    for (i = 0; i < sizeof p; i++) p[i] = (uint8_t)(0xA0 + i);
    memcpy(want, p, sizeof p);
    want[FAN_THRESHOLD_BYTE] = 65;
    fan_profile_set(p, 65);
    CHECK(memcmp(p, want, sizeof p) == 0);
    if (failures) {
        fprintf(stderr, "%d failure(s)\n", failures);
        return 1;
    }
    puts("fan selftest: ok");
    return 0;
}
