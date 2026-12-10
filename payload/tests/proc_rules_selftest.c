/* Host self-test for proc_rules.c: which processes are games, payloads or the system, and that
 * only games, apps and homebrew payloads may be stopped. */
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

static const char *refusal(int pid, const char *comm, long flags, uint32_t app_id, const char *tid) {
    return proc_rules_refusal(pid, 77, comm, flags, proc_rules_kind(comm, app_id, tid));
}

int main(void) {
    char out[32];
    CHECK(is(proc_rules_kind("eboot.bin", 0x60000012u, "CUSA07211"), "app"));
    CHECK(is(proc_rules_kind("SceShellUI", 0x60000001u, "NPXS20001"), "system"));
    CHECK(is(proc_rules_kind("eboot.bin", 0x60000012u, ""), "system"));
    CHECK(is(proc_rules_kind("ftp.elf", 0, ""), "payload"));
    CHECK(is(proc_rules_kind("ftp.ELF", 0, ""), "payload"));
    CHECK(is(proc_rules_kind("ftp.elf", 0x60000003u, "NPXS20000"), "system"));
    CHECK(is(proc_rules_kind("SceSysAvControl.elf", 0, ""), "system"));
    CHECK(is(proc_rules_kind("mini-syscore.elf", 0, ""), "system"));
    CHECK(is(proc_rules_kind("GnmCompositor.elf", 0, ""), "system"));
    CHECK(is(proc_rules_kind("orbis_audiod.elf", 0, ""), "system"));
    CHECK(is(proc_rules_kind("fs_cleaner.elf", 0, ""), "system"));
    CHECK(is(proc_rules_kind("SceVdecProxy.elf", 0, ""), "system"));
    CHECK(is(proc_rules_kind("eboot.bin", 0, ""), "system"));
    CHECK(is(proc_rules_kind("", 0, NULL), "system"));

    { /* uninstall's guard: that title, running under a real app id */
        static const char full[14] = { 'C', 'U', 'S', 'A', '0', '7', '2', '1', '1', 0 };
        static const char unterminated[9] = { 'C', 'U', 'S', 'A', '0', '7', '2', '1', '1' };
        CHECK(proc_rules_runs_title(0x60000012u, full, sizeof full, "CUSA07211"));
        CHECK(proc_rules_runs_title(0x60000012u, unterminated, sizeof unterminated, "CUSA07211"));
        CHECK(!proc_rules_runs_title(0, full, sizeof full, "CUSA07211"));
        CHECK(!proc_rules_runs_title(0x60000012u, full, sizeof full, "CUSA07212"));
        CHECK(!proc_rules_runs_title(0x60000012u, full, sizeof full, "CUSA0721"));
        CHECK(!proc_rules_runs_title(0x60000012u, full, sizeof full, ""));
        CHECK(!proc_rules_runs_title(0x60000012u, "", 14, "CUSA07211"));
        CHECK(!proc_rules_runs_title(0x60000012u, NULL, 14, "CUSA07211"));
        CHECK(!proc_rules_runs_title(0x60000012u, unterminated, sizeof unterminated, "CUSA072110"));
    }

    CHECK(is(refusal(0, "kernel", 0, 0, ""), "kernel"));
    CHECK(is(refusal(1, "init", 0, 0, ""), "kernel"));
    CHECK(is(refusal(77, "payload.elf", 0, 0, ""), "helper"));
    CHECK(is(refusal(12, "pager.elf", PROC_FLAG_SYSTEM, 0, ""), "kernel"));
    CHECK(is(refusal(12, "kthr.elf", PROC_FLAG_KTHREAD, 0, ""), "kernel"));
    CHECK(is(refusal(40, "SceShellUI", 0, 0x60000001u, "NPXS20001"), "system"));
    CHECK(is(refusal(41, "SceShellCore", 0, 0, ""), "system"));
    CHECK(is(refusal(42, "SceVdecProxy.elf", 0, 0, ""), "system"));
    CHECK(is(refusal(43, "orbis_audiod.elf", 0, 0, ""), "system"));
    CHECK(is(refusal(44, "some_daemon", 0, 0, ""), "system"));
    CHECK(is(refusal(46, "", 0, 0, ""), "system"));
    CHECK(refusal(90, "eboot.bin", 0, 0x60000012u, "CUSA07211") == NULL);
    CHECK(refusal(91, "ftp.elf", 0, 0, "") == NULL);
    CHECK(is(proc_rules_refusal(92, 77, "ftp.elf", 0, NULL), "system"));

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
