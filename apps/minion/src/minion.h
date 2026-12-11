/* PS4Upload Minion - the PS4 app's portable part (no system calls): the address file, the
 * PS4's language, the messages. Tested on the computer (tests/test_minion.c).
 * SPDX-License-Identifier: GPL-3.0-or-later */
#ifndef PS4UPLOAD_MINION_H
#define PS4UPLOAD_MINION_H

#include <stddef.h>

/* The folder PS4Upload keeps Minion's address in (the engine writes it through the helper:
 * engine/crates/ps4upload-engine/src/minion/app_file.rs). */
#define MINION_DIR "/data/ps4upload-minion"
#define MINION_URL_FILE MINION_DIR "/url.txt"
/* The longest address taken. */
#define MINION_URL_MAX 500

enum {
    MINION_URL_OK = 0,   /* an http or https address */
    MINION_URL_NONE = 1, /* no file, or an empty one: Minion is off */
    MINION_URL_BAD = 2,  /* something else: not used */
};

/* The address in the file's `n` bytes (n < 0: no file), trimmed, into `out` (cap bytes). */
int minion_read_url(const char *raw, long n, char *out, size_t cap);

/* The messages, in one language. */
typedef struct {
    const char *code; /* "en", "pt-BR" */
    const char *off;  /* no address: Minion is off */
    const char *bad;  /* an address that cannot be used */
    const char *no_browser; /* the browser did not open; "{url}" is the address */
} minion_words;

/* The messages in the PS4's language (SCE_SYSTEM_SERVICE_PARAM_ID_LANG; English otherwise). */
const minion_words *minion_words_for(int system_lang);
/* Every language, `*count` of them (the tests). */
const minion_words *minion_words_all(size_t *count);

/* `text` with "{url}" replaced by `url`, into `out` (cap bytes, always ended). */
void minion_fill(char *out, size_t cap, const char *text, const char *url);

#endif
