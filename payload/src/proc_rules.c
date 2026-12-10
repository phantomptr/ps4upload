/* See proc_rules.h. No Sony call and no system call here: host-tested. */
#include "proc_rules.h"

#include <string.h>
#include <strings.h>

/* Sony's own programs whose names end .elf (prefix match: the kernel cuts a name at 19
 * characters). Anything starting "Sce" is Sony's too. */
static const char *const SONY_ELF[] = { "mini-syscore", "GnmCompositor", "orbis_", "fs_cleaner", "SceSysAvControl" };

static int sony_name(const char *comm) {
    size_t i;
    if (strncmp(comm, "Sce", 3) == 0 || strncmp(comm, "sce", 3) == 0) return 1;
    for (i = 0; i < sizeof SONY_ELF / sizeof SONY_ELF[0]; i++)
        if (strncmp(comm, SONY_ELF[i], strlen(SONY_ELF[i])) == 0) return 1;
    return 0;
}

const char *proc_rules_kind(const char *comm, uint32_t app_id, const char *title_id) {
    if (app_id != 0) {
        if (title_id && title_id[0] && strncmp(title_id, "NPXS", 4) != 0) return "app";
        return "system";
    }
    if (comm && comm[0] && !sony_name(comm)) {
        const char *ext = strrchr(comm, '.');
        if (ext && strcasecmp(ext, ".elf") == 0) return "payload";
    }
    return "system";
}

int proc_rules_runs_title(uint32_t app_id, const char *title_id, unsigned max, const char *want) {
    size_t n;
    if (app_id == 0 || !title_id || !want || !want[0]) return 0;
    n = strlen(want);
    if (n > max || strncmp(title_id, want, n) != 0) return 0;
    return n == max || title_id[n] == 0;
}

const char *proc_rules_refusal(int pid, int self_pid, const char *comm, long flags, const char *kind) {
    if (pid <= 1) return "kernel";
    if (pid == self_pid) return "helper";
    if (flags & (PROC_FLAG_SYSTEM | PROC_FLAG_KTHREAD)) return "kernel";
    if (!comm || !comm[0] || !kind) return "system";
    if (strcmp(kind, "app") != 0 && strcmp(kind, "payload") != 0) return "system";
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
