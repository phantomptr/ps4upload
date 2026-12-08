/* What the Processes screen may do to a process (proc_list.c), as pure functions the host tests
 * run (tests/proc_rules_selftest.c).
 *
 * kind: "app" (a game or app: an app id and a title id that is not Sony's NPXS), "payload" (a
 * homebrew ELF: a name ending .elf other than Sony's own), else "system".
 * A kill is refused, whatever the app asked, for: pid 0 and 1, the helper's own process, a kernel
 * process (P_SYSTEM or P_KTHREAD), and the PS4's home screen and core services (SceShellUI,
 * SceShellCore, SceSysCore, mini-syscore.elf, SceSysAvControl.elf, GnmCompositor.elf): killing any
 * of those takes the PS4 down. */
#ifndef PS4UPLOAD_PROC_RULES_H
#define PS4UPLOAD_PROC_RULES_H

#include <stdint.h>

#define PROC_FLAG_KTHREAD 0x00004L
#define PROC_FLAG_SYSTEM 0x00200L

const char *proc_rules_kind(const char *comm, uint32_t app_id, const char *title_id);

/* NULL when the kill may go ahead, else why not: "kernel", "helper" or "system_core". */
const char *proc_rules_refusal(int pid, int self_pid, const char *comm, long flags);

/* JSON-escapes at most `max` bytes of `in` (stopping at a NUL) into out (NUL-terminated): " and \
 * escaped, control and non-ASCII bytes as '?'. The length written. */
unsigned proc_rules_escape(const char *in, unsigned max, char *out, unsigned cap);

#endif
