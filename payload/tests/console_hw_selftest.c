/* Host self-test for console_hw.c: which clock may be set, and what each action calls. */
#include "console_hw.h"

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
    const char *sym = NULL;
    int arg = -1, then = -1;
    CHECK(time_set_ok(1765500000LL) && time_set_ok(1356998400LL));
    CHECK(!time_set_ok(0) && !time_set_ok(-5) && !time_set_ok(1356998399LL) && !time_set_ok(4102444800LL));
    CHECK(periph_call("beep", &sym, &arg, &then) == 0 && !strcmp(sym, "sceKernelIccSetBuzzer") && arg == 1 && then == -1);
    CHECK(periph_call("eject_disc", &sym, &arg, &then) == 0 && !strcmp(sym, "sceKernelIccControlBDPowerState") && arg == 2 && then == 0);
    CHECK(periph_call("bd_power_off", &sym, &arg, &then) == 0 && arg == 0 && then == -1);
    CHECK(periph_call("usb_port_off", &sym, &arg, &then) != 0 && periph_call("", &sym, &arg, &then) != 0);
    if (failures) {
        fprintf(stderr, "%d failure(s)\n", failures);
        return 1;
    }
    puts("console_hw selftest: ok");
    return 0;
}
