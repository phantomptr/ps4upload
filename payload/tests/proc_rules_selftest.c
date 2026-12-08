/* Host self-test for proc_rules.c: which processes are games, payloads or the system, and which
 * the helper never kills. */
#include "proc_rules.h"

#include <stdio.h>
#include <string.h>

static int failures;
#define CHECK(c)                                                         \
    do {                                                                 \
        if (!(c)) {                                                      \
            fprintf(stderr, "FAIL %s:%d: %s\n", __FILE__, __LINE__, #c); \
            failures++;                                                  \
        }                                                                \
    } while (0)

static int is(const char *a, const char *b) { return a && b && strcmp(a, b) == 0; }

int main(void) {
    char out[32];
    CHECK(is(proc_rules_kind("eboot.bin", 0x60000012u, "CUSA07211"), "app"));
    CHECK(is(proc_rules_kind("SceShellUI", 0x60000001u, "NPXS20001"), "system"));
    CHECK(is(proc_rules_kind("ftp.elf", 0, ""), "payload"));
    CHECK(is(proc_rules_kind("SceSysAvControl.elf", 0, ""), "system"));
    CHECK(is(proc_rules_kind("mini-syscore.elf", 0, ""), "system"));
    CHECK(is(proc_rules_kind("eboot.bin", 0x60000012u, ""), "system"));
    CHECK(is(proc_rules_kind("", 0, NULL), "system"));

    CHECK(is(proc_rules_refusal(0, 77, "kernel", 0), "kernel"));
    CHECK(is(proc_rules_refusal(1, 77, "init", 0), "kernel"));
    CHECK(is(proc_rules_refusal(77, 77, "payload.elf", 0), "helper"));
    CHECK(is(proc_rules_refusal(12, 77, "pagedaemon", PROC_FLAG_SYSTEM), "kernel"));
    CHECK(is(proc_rules_refusal(12, 77, "kthr", PROC_FLAG_KTHREAD), "kernel"));
    CHECK(is(proc_rules_refusal(40, 77, "SceShellUI", 0), "system_core"));
    CHECK(is(proc_rules_refusal(41, 77, "SceShellCore", 0), "system_core"));
    CHECK(is(proc_rules_refusal(42, 77, "SceSysCore.elf", 0), "system_core"));
    CHECK(is(proc_rules_refusal(43, 77, "mini-syscore.elf", 0), "system_core"));
    CHECK(is(proc_rules_refusal(44, 77, "SceSysAvControl.elf", 0), "system_core"));
    CHECK(is(proc_rules_refusal(45, 77, "GnmCompositor.elf", 0), "system_core"));
    CHECK(is(proc_rules_refusal(46, 77, "", 0), "system_core"));
    CHECK(proc_rules_refusal(90, 77, "eboot.bin", 0) == NULL);
    CHECK(proc_rules_refusal(91, 77, "ftp.elf", 0) == NULL);

    CHECK(proc_rules_escape("a\"b\\c", 16, out, sizeof out) == 7 && strcmp(out, "a\\\"b\\\\c") == 0);
    CHECK(proc_rules_escape("ab\x01\xffz", 16, out, sizeof out) == 5 && strcmp(out, "ab??z") == 0);
    CHECK(proc_rules_escape("abcdef", 3, out, sizeof out) == 3 && strcmp(out, "abc") == 0);
    CHECK(proc_rules_escape("abcdef", 16, out, 4) == 1 && strcmp(out, "a") == 0);
    if (failures) {
        fprintf(stderr, "%d failure(s)\n", failures);
        return 1;
    }
    puts("proc_rules selftest: ok");
    return 0;
}
