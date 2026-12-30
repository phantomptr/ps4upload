/* hw.fan_threshold (76, MgmtText): the temperature at which the PS4's fan speeds up.
 *
 *   {"op":"get"}                -> {"ok":true,"celsius":n,"raw_ok":true}
 *   {"op":"set","celsius":n}    -> {"ok":true,"celsius":n,"before":b,"read_back":r}
 *                                | {"ok":false,"err":"bad_request"|"out_of_range"|"unavailable"|"refused","errno"}
 *
 * The PS4's fan controller (ICC) through /dev/icc_fan, as PS4 fan-control payloads do: a 28-byte
 * profile (the size the ioctl numbers encode) read with 0xC01C8F08, byte 5 (the threshold in °C)
 * changed, written back with 0xC01C8F07, then read again to check. Only that byte changes. When
 * the read is refused nothing is written ("refused"): the other 27 bytes would be made up, and what
 * the fan does with them could not be read back. 79 °C is what those tools call the PS4's own; the helper takes 60..79 only. The PS4 keeps its own overheating protection. The value lasts
 * until the PS4 loses power or another program changes it.
 *
 * Implemented from the documented behaviour of the public PS4 fan-control tools (README credits);
 * no code is taken from them. Tried on a PS4 Pro (FW 9.00), which had 83 there before. */
#ifndef PS4UPLOAD_FAN_H
#define PS4UPLOAD_FAN_H

#include <stddef.h>
#include <stdint.h>

#define FAN_MIN_C 60
#define FAN_MAX_C 79
#define FAN_DEFAULT_C 79
#define FAN_PROFILE_BYTES 0x1C
#define FAN_THRESHOLD_BYTE 5
#define FAN_IOCTL_SET 0xC01C8F07UL
#define FAN_IOCTL_GET 0xC01C8F08UL

/* Host-tested: 1 when `c` may be set. */
int fan_celsius_ok(long long c);
/* Host-tested: `profile` with only the threshold byte changed. */
void fan_profile_set(uint8_t profile[FAN_PROFILE_BYTES], int celsius);

int fan_threshold_rpc(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len);

#endif
