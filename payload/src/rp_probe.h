/* rp.status (137, MgmtText JSON): what this PS4 has for pairing without typing a number, and for a
 * mouse and a keyboard of the console's own.
 *
 *   {}                                   -> {"ok":true,"auto_pair":false,"libs":[{"lib":"remoteplay",
 *                                            "file":b,"state":s,"code":"0x..","have":[..],"missing":[..]}, ..]}
 *   {"look":"remoteplay"|"mouse"|"keyboard"} -> the same, after looking that library's calls up
 *
 * state: "not_looked" (only whether its file is there is known), "no_file", "not_loaded" (with the
 * PS4's code), "looked" (have and missing say which calls it has).
 *
 * On a 9.00 PS4 Pro (2026-12-10): libSceRemoteplay has all four calls. libSceMouse and
 * libSceKeyboard have Init but no VirtualDevice* call, the ones a PS5 makes its own mouse and
 * keyboard with: a PS4 cannot have them, so the app offers neither.
 *
 * It only looks: none of the calls is made here (rp_pair.h has pairing). Looking one
 * up loads its library into the helper, which runs the library's own start code, so it is done only
 * when asked, one library at a time and once per run of the helper. `auto_pair`: the number can be
 * made here (rp_pair_offered). */
#ifndef PS4UPLOAD_RP_PROBE_H
#define PS4UPLOAD_RP_PROBE_H

#include <stddef.h>
#include <stdint.h>

typedef struct {
    int (*file)(const char *path);                /* 1 when it is there */
    int (*load)(const char *path);                /* its handle, or the PS4's error (< 0) */
    int (*look)(int handle, const char *name);    /* 1 when the library has that call */
} rp_probe_ops_t;

int rp_probe_json(const rp_probe_ops_t *ops, const char *body, size_t len, char *out, size_t cap, size_t *out_len);
void rp_probe_reset(void); /* tests */

/* The method on the console; 0, or -1 when the reply does not fit. */
int rp_status_rpc(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len);

#endif
