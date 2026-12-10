/* What the Processes screen may do to a process (proc_list.c), as pure functions the host tests
 * run (tests/proc_rules_selftest.c).
 *
 * kind: "app" (a game or app: an app id and a title id that is not Sony's NPXS, from
 * sceKernelGetAppInfo), "payload" (homebrew: no app id and a name ending .elf that is not one of
 * Sony's own: not Sce*, mini-syscore, GnmCompositor, orbis_*, fs_cleaner, ...), else "system".
 *
 * A kill goes ahead ONLY for an "app" or a "payload", and never for pid 0 and 1, the helper's own
 * process or a kernel process (P_SYSTEM or P_KTHREAD). Every other process is refused outright:
 * stopping one of the PS4's own services can take the PS4 down. */
#ifndef PS4UPLOAD_PROC_RULES_H
#define PS4UPLOAD_PROC_RULES_H

#include <stdint.h>

#define PROC_FLAG_KTHREAD 0x00004L
#define PROC_FLAG_SYSTEM 0x00200L

const char *proc_rules_kind(const char *comm, uint32_t app_id, const char *title_id);

/* 1 when a process with this app id and title id (sceKernelGetAppInfo; `max` bytes, maybe not
 * NUL-terminated) is title `want` running: a real app id and exactly that title id. */
int proc_rules_runs_title(uint32_t app_id, const char *title_id, unsigned max, const char *want);

/* NULL when the kill may go ahead, else why not: "kernel", "helper" or "system" (`kind` from
 * proc_rules_kind for the same process). */
const char *proc_rules_refusal(int pid, int self_pid, const char *comm, long flags, const char *kind);

/* JSON-escapes at most `max` bytes of `in` (stopping at a NUL) into out (NUL-terminated): " and \
 * escaped, control and non-ASCII bytes as '?'. The length written. */
unsigned proc_rules_escape(const char *in, unsigned max, char *out, unsigned cap);

#endif
