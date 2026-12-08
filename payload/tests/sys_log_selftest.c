/* Host self-test for sys_log.c: the log tail starts at a whole line, the size asked for is
 * clamped, and control bytes are made visible. */
#include "sys_log.h"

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

int main(void) {
    const char *log = "one\ntwo\nthree\n";
    char raw[] = "a\0b\x01\tc\nd\x7f";
    static char longline[10000];
    size_t n = strlen(log);
    CHECK(sys_log_tail_start(log, n, 100) == 0);
    CHECK(sys_log_tail_start(log, n, 8) == 8);         /* "three\n" from the cut "ee\n"? no: next line */
    CHECK(strcmp(log + sys_log_tail_start(log, n, 7), "three\n") == 0);
    CHECK(sys_log_tail_start(log, n, 2) == n - 2);      /* the cut is in the last line: kept */
    memset(longline, 'x', sizeof longline - 1);
    CHECK(sys_log_tail_start(longline, sizeof longline - 1, 100) == sizeof longline - 1 - 100);

    CHECK(sys_log_max_bytes(NULL, 0) == SYS_LOG_DEFAULT);
    CHECK(sys_log_max_bytes("{\"max_bytes\":1000}", 18) == 1000);
    CHECK(sys_log_max_bytes("{\"max_bytes\":99999999}", 22) == SYS_LOG_MAX);
    CHECK(sys_log_max_bytes("{\"max_bytes\":0}", 15) == SYS_LOG_DEFAULT);
    CHECK(sys_log_max_bytes("{}", 2) == SYS_LOG_DEFAULT);

    CHECK(sys_log_clean(raw, sizeof raw - 1) == sizeof raw - 1);
    CHECK(memcmp(raw, "a?b?\tc\nd?", sizeof raw - 1) == 0);
    if (failures) {
        fprintf(stderr, "%d failure(s)\n", failures);
        return 1;
    }
    puts("sys_log selftest: ok");
    return 0;
}
