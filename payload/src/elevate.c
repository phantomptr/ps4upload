/* Privileges for the helper (elevate.h).
 *
 * Root ids, out of the loader's jail: prison0 and the real root folder, as the SDK's ELF loader
 * gives the payloads it starts. All through the SDK's own calls: no kernel offsets of our own.
 *
 * KERNEL_ADDRESS_ROOTVNODE and KERNEL_ADDRESS_PRISON0 are the *values* (the root vnode pointer and
 * the prison0 pointer, read by the SDK's start code from pid 1), not addresses to read from. The
 * 0.0.1 helper read 8 bytes at KERNEL_ADDRESS_ROOTVNODE and installed that as its root folder; the
 * next open() hung in the kernel, and with it every payload sharing the process (2026-12-07, PS4
 * Pro 9.00: FTP stopped answering). Each pointer is now checked to be a kernel address before use,
 * and every step is logged before it runs.
 *
 * Left out until a hardware test needs them: Sce capabilities and the authid. On the PS5 a forged
 * system authid crashed the console. Not tested on a PS4 yet. */
#include "elevate.h"

#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>

#include <ps4/kernel.h>

#include "start_trace.h"

static volatile int g_done;

/* Kernel pointers on the PS4 live in the top half of the address space. */
static int kernel_ptr_ok(intptr_t p) { return ((uint64_t)p >> 48) == 0xffff; }

int elevate_self(void) {
    pid_t pid = getpid();
    intptr_t root = KERNEL_ADDRESS_ROOTVNODE;
    intptr_t prison = KERNEL_ADDRESS_PRISON0;
    intptr_t cur_root = kernel_get_proc_rootdir(pid);
    intptr_t cur_prison = kernel_get_ucred_prison(pid);
    int bad = 0;

    start_tracef("ELEVATE begin uid=%d root=%s%s prison=%s%s", (int)getuid(),
                 kernel_ptr_ok(root) ? "ok" : "BAD", cur_root == root ? " (already)" : "",
                 kernel_ptr_ok(prison) ? "ok" : "BAD", cur_prison == prison ? " (already)" : "");

    if (kernel_set_ucred_uid(pid, 0) != 0) bad |= 1 << 0;
    if (kernel_set_ucred_ruid(pid, 0) != 0) bad |= 1 << 1;
    if (kernel_set_ucred_svuid(pid, 0) != 0) bad |= 1 << 2;
    if (kernel_set_ucred_rgid(pid, 0) != 0) bad |= 1 << 3;
    if (kernel_set_ucred_svgid(pid, 0) != 0) bad |= 1 << 4;

    if (!kernel_ptr_ok(prison)) {
        bad |= 1 << 6;
    } else if (cur_prison != prison && kernel_set_ucred_prison(pid, prison) != 0) {
        bad |= 1 << 6;
    }
    if (!kernel_ptr_ok(root)) {
        bad |= 1 << 7;
    } else {
        if (cur_root != root && kernel_set_proc_rootdir(pid, root) != 0) bad |= 1 << 8;
        if (kernel_get_proc_jaildir(pid) != root && kernel_set_proc_jaildir(pid, root) != 0) bad |= 1 << 9;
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
