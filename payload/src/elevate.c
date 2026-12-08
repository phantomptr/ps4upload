/* Privileges for the helper (elevate.h).
 *
 * The SDK's start code already breaks the payload out of the loader's jail (crt1 sets the root and
 * jail folders); this repeats that, idempotently, and adds root ids and every capability, which the
 * filesystem methods need for /data, /user and the USB drives. All through the SDK's own calls: no
 * kernel offsets of our own.
 *
 * TODO(hardware): the authid. PS5Upload sets a system-process authid for Sony APIs; on the PS5 a
 * forged ShellCore authid crashed the console, so nothing is changed here until an install or
 * launch call on a real PS4 needs it. Not tested on a PS4 yet. */
#include "elevate.h"

#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>

#include <ps4/kernel.h>

#include "start_trace.h"

static volatile int g_done;

int elevate_self(void) {
    static const uint8_t full_caps[16] = { 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
                                           0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff };
    pid_t pid = getpid();
    intptr_t root;
    int bad = 0;
    if (kernel_set_ucred_uid(pid, 0) != 0) bad |= 1 << 0;
    if (kernel_set_ucred_ruid(pid, 0) != 0) bad |= 1 << 1;
    if (kernel_set_ucred_svuid(pid, 0) != 0) bad |= 1 << 2;
    if (kernel_set_ucred_rgid(pid, 0) != 0) bad |= 1 << 3;
    if (kernel_set_ucred_svgid(pid, 0) != 0) bad |= 1 << 4;
    if (kernel_set_ucred_caps(pid, full_caps) != 0) bad |= 1 << 5;
    if (KERNEL_ADDRESS_PRISON0 == 0 || kernel_set_ucred_prison(pid, KERNEL_ADDRESS_PRISON0) != 0) bad |= 1 << 6;
    root = KERNEL_ADDRESS_ROOTVNODE ? (intptr_t)kernel_getlong(KERNEL_ADDRESS_ROOTVNODE) : 0;
    if (root == 0) {
        bad |= 1 << 7;
    } else {
        if (kernel_set_proc_rootdir(pid, root) != 0) bad |= 1 << 8;
        if (kernel_set_proc_jaildir(pid, root) != 0) bad |= 1 << 9;
    }
    start_tracef("ELEVATE uid=%d mask=0x%x authid=0x%llx", (int)getuid(), (unsigned)bad,
                 (unsigned long long)kernel_get_ucred_authid(pid));
    if (bad == 0) g_done = 1;
    return bad;
}

int elevate_done(void) { return g_done; }

void firmware_string(char *out, size_t cap) {
    /* 0xMMmm.... (BCD-like: 0x09008031 is 9.00). */
    uint32_t fw = kernel_get_fw_version();
    if (!cap) return;
    if (fw == 0) {
        out[0] = 0;
        return;
    }
    snprintf(out, cap, "%x.%02x", (unsigned)((fw >> 24) & 0xff), (unsigned)((fw >> 16) & 0xff));
}
