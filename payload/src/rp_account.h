/* rp.readiness (139): the foreground user's PSN account id for Remote Play registration, read
 * from the registry (rp_account.c). 0 with the JSON reply in out, -1 when it does not fit. */
#ifndef PS4UPLOAD_RP_ACCOUNT_H
#define PS4UPLOAD_RP_ACCOUNT_H

#include <stddef.h>
#include <stdint.h>

int rp_readiness(uint8_t *out, size_t cap, size_t *out_len);

#endif
