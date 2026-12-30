/* Host test: the Cheats screen's pure parts (src/minion_catalog.c): cheat file names as the engine
 * reads them (cheat_repos.rs parse_filename, cheats.rs parse_name), index lines, tree entries and
 * listings, and the installed-version match. */
#include <stdio.h>
#include <string.h>

#include "minion_catalog.h"

static int fails;
#define CHECK(c)                                                         \
    do {                                                                 \
        if (!(c)) {                                                      \
            fprintf(stderr, "%s:%d: CHECK(%s)\n", __FILE__, __LINE__, #c); \
            fails++;                                                     \
        }                                                                \
    } while (0)

static void collect(const char *file, void *arg) {
    char *out = arg;
    strcat(out, file);
    strcat(out, ";");
}

int main(void) {
    char tid[10], ver[16], v8[8], fmt[5], file[160], got[1024];

    /* parse_filename: the title upper-cased, the version only when it is digits and a dot */
    CHECK(mcheat_parse_filename("CUSA00004_01.07_2.json", tid, ver) && !strcmp(tid, "CUSA00004") && !strcmp(ver, "01.07"));
    CHECK(mcheat_parse_filename("cusa00004.json", tid, ver) && !strcmp(tid, "CUSA00004") && !ver[0]);
    CHECK(mcheat_parse_filename("CUSA00004_abc.json", tid, ver) && !ver[0]);
    CHECK(mcheat_parse_filename("CUSA00004_0107.json", tid, ver) && !ver[0]);
    CHECK(!mcheat_parse_filename("readme.md", tid, ver));
    CHECK(!mcheat_parse_filename("CUSA0004_01.00.json", tid, ver));
    CHECK(!mcheat_parse_filename("CUSA000045_01.00.json", tid, ver));

    /* When a repository's list is downloaded: one page at a time, and not at once again after a failure */
    CHECK(mcheat_listing_plan(0, 0, 0, 0, 0, 5000) == MCHEAT_READ);
    CHECK(mcheat_listing_plan(0, 0, 1, 0, 0, 5000) == MCHEAT_BEING_READ);
    CHECK(mcheat_listing_plan(0, 0, 0, 1, 5000, 5000 + MCHEAT_RETRY_MS - 1) == MCHEAT_FAILED);
    CHECK(mcheat_listing_plan(0, 0, 0, 1, 5000, 5000 + MCHEAT_RETRY_MS) == MCHEAT_READ);
    CHECK(mcheat_listing_plan(1, 5000, 0, 0, 0, 5000 + MCHEAT_KEEP_MS) == MCHEAT_USE);
    CHECK(mcheat_listing_plan(1, 5000, 0, 0, 0, 5001 + MCHEAT_KEEP_MS) == MCHEAT_READ);
    CHECK(mcheat_listing_plan(1, 5000, 1, 0, 0, 5001 + MCHEAT_KEEP_MS) == MCHEAT_USE); /* the old one meanwhile */
    CHECK(mcheat_listing_plan(1, 0, 0, 1, MCHEAT_KEEP_MS, MCHEAT_KEEP_MS + 9) == MCHEAT_USE);

    /* PS4 titles only */
    CHECK(mcheat_ps4_title("CUSA00004"));
    CHECK(mcheat_ps4_title("PLAS12345"));
    CHECK(!mcheat_ps4_title("PPSA01234"));
    CHECK(!mcheat_ps4_title("cusa00004"));
    CHECK(!mcheat_ps4_title("CUSA0000"));

    /* the names GoldHEN reads (and only those are saved) */
    CHECK(mcheat_name_ok("CUSA00004_01.07.json", tid, v8, fmt) && !strcmp(tid, "CUSA00004") && !strcmp(v8, "01.07") &&
          !strcmp(fmt, "json"));
    CHECK(mcheat_name_ok("CUSA00004_01.07_2.shn", tid, v8, fmt) && !strcmp(fmt, "shn"));
    CHECK(mcheat_name_ok("CUSA00004_01.07.MC4", tid, v8, fmt) && !strcmp(fmt, "mc4"));
    CHECK(!mcheat_name_ok("CUSA00004.xml", tid, v8, fmt));
    CHECK(!mcheat_name_ok("CUSA00004_01.07.txt", tid, v8, fmt));
    CHECK(!mcheat_name_ok("cusa00004_01.07.json", tid, v8, fmt));
    CHECK(!mcheat_name_ok("CUSA00004_1.07.json", tid, v8, fmt));
    CHECK(!mcheat_name_ok("CUSA00004_01.07_.json", tid, v8, fmt));
    CHECK(!mcheat_name_ok("CUSA00004_01.07_2_/../../x.json", tid, v8, fmt));
    CHECK(!mcheat_name_ok("CUSA00004_01.07_a.json", tid, v8, fmt));
    CHECK(!mcheat_name_ok("CUSA00004_01.07/x.json", tid, v8, fmt));
    CHECK(!mcheat_name_ok("", tid, v8, fmt));
    CHECK(!mcheat_name_ok(NULL, tid, v8, fmt));

    /* index lines */
    CHECK(mcheat_index_line(" CUSA00004_01.07.json = Some Game \r", 36, file, sizeof file) &&
          !strcmp(file, "CUSA00004_01.07.json"));
    CHECK(!mcheat_index_line("# note", 6, file, sizeof file));
    CHECK(!mcheat_index_line("=x", 2, file, sizeof file));
    CHECK(!mcheat_index_line("   ", 3, file, sizeof file));
    CHECK(!mcheat_index_line("no equals", 9, file, sizeof file));

    /* tree entries */
    CHECK(mcheat_tree_entry("cheats/json/CUSA00004_01.07.json", "cheats/", file, sizeof file) &&
          !strcmp(file, "CUSA00004_01.07.json"));
    CHECK(mcheat_tree_entry("cheats/shn/CUSA00004_01.07.SHN", "cheats/", file, sizeof file));
    CHECK(!mcheat_tree_entry("cheats/json/a/b.json", "cheats/", file, sizeof file));
    CHECK(!mcheat_tree_entry("cheats/json/readme.md", "cheats/", file, sizeof file));
    CHECK(!mcheat_tree_entry("cheats/json/x.shn", "cheats/", file, sizeof file));
    CHECK(!mcheat_tree_entry("other/json/x.json", "cheats/", file, sizeof file));
    CHECK(!mcheat_tree_entry("cheats/xml/x.xml", "cheats/", file, sizeof file));

    /* a tree listing: blobs only, the prefix's format folders only */
    {
        const char *j = "{\"sha\":\"x\",\"tree\":[{\"path\":\"cheats\",\"type\":\"tree\"},"
                        "{\"path\":\"cheats/json/CUSA00004_01.07.json\",\"mode\":\"100644\",\"type\":\"blob\",\"size\":12},"
                        "{\"type\":\"blob\",\"path\":\"cheats/mc4/CUSA11111_01.00.mc4\"},"
                        "{\"path\":\"cheats/json/sub\",\"type\":\"tree\"},"
                        "{\"path\":\"README.md\",\"type\":\"blob\"}],\"truncated\":false}";
        got[0] = 0;
        CHECK(mcheat_tree_each(j, strlen(j), "cheats/", collect, got) == 2);
        CHECK(!strcmp(got, "CUSA00004_01.07.json;CUSA11111_01.00.mc4;"));
        CHECK(mcheat_tree_each("{\"tree\":[]}", 11, "cheats/", collect, got) == 0);
        CHECK(mcheat_tree_each("{\"message\":\"API rate limit\"}", 28, "cheats/", collect, got) == -1);
        CHECK(mcheat_tree_each("{\"tree\":[{\"path\":", 17, "cheats/", collect, got) == -1);
        CHECK(mcheat_tree_each("[]", 2, "cheats/", collect, got) == -1);
    }

    /* the installed version */
    CHECK(mcheat_version_matches("01.07", "01.07"));
    CHECK(!mcheat_version_matches("01.07", "01.08"));
    CHECK(!mcheat_version_matches("", ""));
    CHECK(!mcheat_version_matches("01.07", NULL));

    /* the repositories: the engine's two */
    CHECK(mcheat_repo("goldhen") && mcheat_repo("goldhen")->index[0] && !strcmp(mcheat_repo("goldhen")->index[2], "mc4.txt"));
    CHECK(mcheat_repo("henmix") && !mcheat_repo("henmix")->index[0] && mcheat_repo("henmix")->tree_api[0]);
    CHECK(!mcheat_repo("other"));
    CHECK(!mcheat_repo(NULL));
    {
        int i;
        for (i = 0; i < MCHEAT_REPOS; i++) {
            CHECK(!strncmp(mcheat_repos[i].content_base, "https://raw.githubusercontent.com/", 34));
            CHECK(!mcheat_repos[i].tree_api[0] || !strncmp(mcheat_repos[i].tree_api, "https://api.github.com/", 23));
        }
    }

    if (fails) {
        fprintf(stderr, "minion_cheats_selftest: %d failed\n", fails);
        return 1;
    }
    printf("minion_cheats_selftest: ok\n");
    return 0;
}
