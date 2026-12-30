/* The Console screen's smaller parts (MgmtText JSON; console_hw.c). Not tested on a PS4 yet.
 *
 *   net.interfaces  (9)  {} -> {ok, interfaces:[{name, up, mtu, mac, ipv4}]} (sysctl; read-only)
 *   power.telemetry (81) {} -> {ok, status:"ok"|"partial"|"calls_failed"|"unsupported_firmware",
 *                               operating_seconds, boot_cycles, thermal_alert_flags, power_up_cause}
 *                          (null: not read). Only when asked for by hand: Sony calls never run on
 *                          a PS4 before.
 *   time.set        (83) {"unix":n} -> {ok, before, unix} | {ok:false, err:"bad_request"|"refused", code}
 *                          (sceKernelSettimeofday; 2013 to 2100)
 *   periph.control  (86) {"action":"beep"|"bd_power_off"|"bd_power_on"|"eject_disc"}
 *                          -> {ok, action, power_cycled?:true (eject refused: the drive's power was taken and given
 *                             back instead)} | {ok:false, err:"bad_request"|"unavailable"|"refused", code}
 * Each returns 0 with the reply in out, or -1 when it does not fit. */
#ifndef PS4UPLOAD_CONSOLE_HW_H
#define PS4UPLOAD_CONSOLE_HW_H

#include <stddef.h>
#include <stdint.h>

int net_interfaces_rpc(uint8_t *out, size_t cap, size_t *out_len);
int power_telemetry_rpc(uint8_t *out, size_t cap, size_t *out_len);
int time_set_rpc(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len);
int periph_rpc(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len);

/* For the host test. */

/* 1 when a clock may be set to `unix_s`. */
int time_set_ok(long long unix_s);
/* What an action calls: 0 with the function's name and its argument, or -1 for no such action.
 * *then: the argument of a second call when the first is refused, or -1. */
int periph_call(const char *action, const char **sym, int *arg, int *then);

#endif
