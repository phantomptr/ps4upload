/* See proc_rules.h. No Sony call and no system call here: host-tested. */
#include "proc_rules.h"

#include <string.h>
#include <strings.h>

const char *proc_rules_kind(const char *comm, uint32_t app_id, const char *title_id) {
    if (app_id != 0 && title_id && title_id[0]) return strncmp(title_id, "NPXS", 4) == 0 ? "system" : "app";
    if (comm && comm[0] && strcmp(comm, "mini-syscore.elf") != 0 && strncmp(comm, "Sce", 3) != 0) {
        const char *ext = strrchr(comm, '.');
        if (ext && strcasecmp(ext, ".elf") == 0) return "payload";
    }
    return "system";
}

/* The PS4's home screen and the services it cannot live without (prefix match: the kernel cuts
 * a process name at 19 characters). */
static const char *const CORE[] = { "SceShellUI", "SceShellCore", "SceSysCore", "mini-syscore", "SceSysAvControl",
                                    "GnmCompositor" };

const char *proc_rules_refusal(int pid, int self_pid, const char *comm, long flags) {
    size_t i;
    if (pid <= 1) return "kernel";
    if (pid == self_pid) return "helper";
    if (flags & (PROC_FLAG_SYSTEM | PROC_FLAG_KTHREAD)) return "kernel";
    if (!comm || !comm[0]) return "system_core"; /* nothing to tell it by: never */
    for (i = 0; i < sizeof CORE / sizeof CORE[0]; i++)
        if (strncmp(comm, CORE[i], strlen(CORE[i])) == 0) return "system_core";
    return NULL;
}

unsigned proc_rules_escape(const char *in, unsigned max, char *out, unsigned cap) {
    unsigned i, w = 0;
    if (cap == 0) return 0;
    for (i = 0; i < max && in[i] && w + 3 < cap; i++) {
        unsigned char c = (unsigned char)in[i];
        if (c == '"' || c == '\\') {
            out[w++] = '\\';
            out[w++] = (char)c;
        } else if (c < 0x20 || c >= 0x7f) {
            out[w++] = '?';
        } else {
            out[w++] = (char)c;
        }
    }
    out[w] = 0;
    return w;
}
