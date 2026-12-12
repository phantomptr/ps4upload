/* PS4Upload Minion - the portable part on the computer: which address to open, the address file,
 * the languages, the messages. make -C apps/minion unit
 * SPDX-License-Identifier: GPL-3.0-or-later */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "../src/minion.h"

static int fails;
#define CHECK(c)                                                    \
    do {                                                            \
        if (!(c)) {                                                 \
            fprintf(stderr, "%s:%d: %s\n", __FILE__, __LINE__, #c); \
            fails++;                                                \
        }                                                           \
    } while (0)

static int url_of(const char *text, char *out, size_t cap) {
    return minion_read_url(text, text ? (long)strlen(text) : -1, out, cap);
}

int main(void) {
    char out[MINION_URL_MAX + 1], msg[1024], big[MINION_URL_MAX + 40];
    size_t count, i, j;
    const minion_words *all;

    /* The engine writes the address and a newline. */
    CHECK(url_of("http://192.168.1.10:19310/minion\n", out, sizeof out) == MINION_URL_OK);
    CHECK(strcmp(out, "http://192.168.1.10:19310/minion") == 0);
    CHECK(url_of("  https://nas.local/ps4/minion \r\n", out, sizeof out) == MINION_URL_OK);
    CHECK(strcmp(out, "https://nas.local/ps4/minion") == 0);
    /* No file, an empty one: off. */
    CHECK(minion_read_url(NULL, -1, out, sizeof out) == MINION_URL_NONE);
    CHECK(url_of("", out, sizeof out) == MINION_URL_NONE);
    CHECK(url_of(" \n\n", out, sizeof out) == MINION_URL_NONE && out[0] == 0);
    /* Anything that is not one plain http(s) address. */
    CHECK(url_of("ftp://192.168.1.10/", out, sizeof out) == MINION_URL_BAD);
    CHECK(url_of("http://", out, sizeof out) == MINION_URL_BAD);
    CHECK(url_of("javascript:alert(1)", out, sizeof out) == MINION_URL_BAD);
    CHECK(url_of("http://a b/minion", out, sizeof out) == MINION_URL_BAD);
    CHECK(url_of("http://a/minion\nhttp://b/", out, sizeof out) == MINION_URL_BAD);
    CHECK(url_of("http://a/\"x", out, sizeof out) == MINION_URL_BAD);
    CHECK(url_of("http://a/\xc3\xa9", out, sizeof out) == MINION_URL_BAD);
    memset(big, 'a', sizeof big - 1);
    memcpy(big, "http://", 7);
    big[sizeof big - 1] = 0;
    CHECK(url_of(big, out, sizeof out) == MINION_URL_BAD);
    big[MINION_URL_MAX] = 0;
    CHECK(url_of(big, out, sizeof out) == MINION_URL_OK);
    CHECK(url_of("http://a/b", out, 5) == MINION_URL_BAD);

    /* Which address: the helper's pages on this PS4 first, whatever the file says. */
    {
        const char *file = "http://192.168.1.10:19310/minion\n";
        long fn = (long)strlen(file);
        CHECK(minion_pick(1, file, fn, out, sizeof out) == MINION_OPEN_HELPER);
        CHECK(strcmp(out, "http://127.0.0.1:9133/") == 0);
        CHECK(minion_pick(1, NULL, -1, out, sizeof out) == MINION_OPEN_HELPER);
        CHECK(strcmp(out, MINION_HELPER_URL) == 0);
        /* No helper: the computer's address. */
        CHECK(minion_pick(0, file, fn, out, sizeof out) == MINION_OPEN_COMPUTER);
        CHECK(strcmp(out, "http://192.168.1.10:19310/minion") == 0);
        /* Neither: no file, an empty one, or one that cannot be used. */
        CHECK(minion_pick(0, NULL, -1, out, sizeof out) == MINION_OPEN_NONE && out[0] == 0);
        CHECK(minion_pick(0, "\n", 1, out, sizeof out) == MINION_OPEN_NONE && out[0] == 0);
        CHECK(minion_pick(0, "javascript:alert(1)", 19, out, sizeof out) == MINION_OPEN_NONE && out[0] == 0);
        /* A buffer too small for the helper's address opens nothing rather than a cut one. */
        CHECK(minion_pick(1, NULL, -1, out, 5) == MINION_OPEN_NONE && out[0] == 0);
    }

    /* 21 languages, each with its two messages; English for anything else. */
    all = minion_words_all(&count);
    CHECK(count == 21);
    for (i = 0; i < count; i++) {
        CHECK(all[i].not_running && strstr(all[i].not_running, "PS4Upload"));
        /* The setting it names: Settings › This PS4 › Minion. */
        CHECK(strstr(all[i].not_running, "\xe2\x80\xba") != NULL);
        CHECK(strstr(all[i].not_running, "{url}") == NULL);
        CHECK(all[i].no_browser && strstr(all[i].no_browser, "{url}"));
        CHECK(strlen(all[i].not_running) < 1000 && strlen(all[i].no_browser) < 1000);
        for (j = 0; j < i; j++) CHECK(strcmp(all[i].code, all[j].code) != 0);
    }
    CHECK(strcmp(minion_words_for(1)->code, "en") == 0);
    CHECK(strcmp(minion_words_for(-1)->code, "en") == 0);
    CHECK(strcmp(minion_words_for(999)->code, "en") == 0);
    CHECK(strcmp(minion_words_for(0)->code, "ja") == 0);
    CHECK(strcmp(minion_words_for(4)->code, "de") == 0);
    CHECK(strcmp(minion_words_for(17)->code, "pt-BR") == 0);
    CHECK(strcmp(minion_words_for(11)->code, "zh-CN") == 0);
    CHECK(strcmp(minion_words_for(10)->code, "zh-TW") == 0);

    /* The address goes into the message. */
    minion_fill(msg, sizeof msg, minion_words_for(1)->no_browser, "http://10.0.0.2:19310/minion");
    CHECK(strstr(msg, "type http://10.0.0.2:19310/minion") != NULL);
    CHECK(strstr(msg, "{url}") == NULL);
    minion_fill(msg, 8, "abc {url} def", "http://x");
    CHECK(strlen(msg) == 7 && strcmp(msg, "abc htt") == 0);
    minion_fill(msg, sizeof msg, "no address", "http://x");
    CHECK(strcmp(msg, "no address") == 0);

    if (fails) {
        fprintf(stderr, "%d failed\n", fails);
        return 1;
    }
    puts("test_minion: ok");
    return 0;
}
