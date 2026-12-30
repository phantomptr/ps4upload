/* Host self-test for text_name.c: which names are text, how the others are shown, and that a name
 * that is only shown is told from one that is gone. */
#include "text_name.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

static int failures;
#define CHECK(c)                                                         \
    do {                                                                 \
        if (!(c)) {                                                      \
            fprintf(stderr, "FAIL %s:%d: %s\n", __FILE__, __LINE__, #c); \
            failures++;                                                  \
        }                                                                \
    } while (0)

static int ok(const char *s) { return text_utf8_ok(s, strlen(s)); }

static int shown_as(const char *name, const char *want) {
    char out[260];
    return text_shown_name(name, out, sizeof out) == strlen(want) && !strcmp(out, want);
}

int main(void) {
    const char *tmp = getenv("TMPDIR");
    char dir[300], raw[400], p[400];
    FILE *f;
    CHECK(ok("") && ok("a b.pkg") && ok("caf\xc3\xa9") && ok("\xe3\x82\xb2") && ok("\xf0\x9f\x8e\xae") && ok("\xf4\x8f\xbf\xbf"));
    CHECK(!ok("caf\xe9") && !ok("\xe9t\xe9") && !ok("\x83Q\x81[\x83\x80")); /* Latin-1, Shift-JIS */
    CHECK(!ok("\xc3") && !ok("\xe3\x82") && !ok("\xf0\x9f\x8e") && !ok("\x80") && !ok("\xc3\x28"));
    CHECK(!ok("\xc0\xaf") && !ok("\xe0\x80\xaf") && !ok("\xf0\x80\x80\xaf") && !ok("\xed\xa0\x80")); /* overlong, surrogate */
    CHECK(!ok("\xf4\x90\x80\x80") && !ok("\xf5\x80\x80\x80") && !ok("\xff"));
    CHECK(shown_as("caf\xc3\xa9", "caf\xc3\xa9") && shown_as("caf\xe9", "caf?") && shown_as("a\nb", "a?b"));
    CHECK(shown_as("\xc3\xa9 \xe9", "?? ?")); /* one bad byte: none of the others is shown either */

    snprintf(dir, sizeof dir, "%s/text_name_selftest.XXXXXX", tmp && tmp[0] && strlen(tmp) < 200 ? tmp : "/tmp");
    CHECK(mkdtemp(dir) != NULL);
    snprintf(raw, sizeof raw, "%s/caf\xe9.txt", dir);
    snprintf(p, sizeof p, "%s/caf?.txt", dir);
    f = fopen(raw, "w");
    if (f) { /* (a drive that takes only UTF-8 names, a Mac's: nothing to tell apart) */
        fclose(f);
        CHECK(text_name_only_shown(p) == 1);
        CHECK(unlink(raw) == 0);
    }
    CHECK(text_name_only_shown(p) == 0); /* gone */
    f = fopen(p, "w");                   /* a '?' that is really in the name */
    CHECK(f != NULL);
    if (f) fclose(f);
    CHECK(text_name_only_shown(p) == 0);
    CHECK(unlink(p) == 0 && rmdir(dir) == 0);
    CHECK(text_name_only_shown(p) == 0); /* the folder is gone too */
    if (failures) {
        fprintf(stderr, "%d failure(s)\n", failures);
        return 1;
    }
    puts("text_name selftest: ok");
    return 0;
}
