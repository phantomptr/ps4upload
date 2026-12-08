/* Host self-test for usb_eject.c: which mount points usb.eject accepts. */
#include "usb_eject.h"

#include <stdio.h>

static int failures;
#define CHECK(c)                                                         \
    do {                                                                 \
        if (!(c)) {                                                      \
            fprintf(stderr, "FAIL %s:%d: %s\n", __FILE__, __LINE__, #c); \
            failures++;                                                  \
        }                                                                \
    } while (0)

int main(void) {
    CHECK(usb_mount_point_ok("/mnt/usb0"));
    CHECK(usb_mount_point_ok("/mnt/usb7"));
    CHECK(!usb_mount_point_ok("/mnt/usb8"));
    CHECK(!usb_mount_point_ok("/mnt/usb0/"));
    CHECK(!usb_mount_point_ok("/mnt/usb01"));
    CHECK(!usb_mount_point_ok("/mnt/ext0"));
    CHECK(!usb_mount_point_ok("/user"));
    CHECK(!usb_mount_point_ok("/mnt/usb"));
    CHECK(!usb_mount_point_ok(NULL));
    if (failures) {
        fprintf(stderr, "%d failure(s)\n", failures);
        return 1;
    }
    puts("usb_eject selftest: ok");
    return 0;
}
