/* PS4Upload Minion - the PS4 app's portable part (no system calls): which address to open, the
 * address file, the PS4's language, the messages. Tested on the computer (tests/test_minion.c).
 * SPDX-License-Identifier: GPL-3.0-or-later */
#ifndef PS4UPLOAD_MINION_H
#define PS4UPLOAD_MINION_H

#include <stddef.h>

/* Minion on this PS4: the PS4Upload helper's own pages (payload/src/minion_server.c), on by
 * default, at this address (the PS4Upload Minion app, or the PS4's own browser). */
#define MINION_HELPER_PORT 9133
#define MINION_HELPER_URL "http://127.0.0.1:9133/"
/* The same, as the app opens it in its own window: the pages then show "Close Minion"
 * (payload/src/minion_pages.c). */
#define MINION_HELPER_APP_URL MINION_HELPER_URL "?app=1"
/* How long the app waits for the helper to answer before trying the computer's Minion. */
#define MINION_HELPER_WAIT_MS 1500

/* The computer's Minion ("Minion from this computer" in the PS4Upload app): the engine writes its
 * address here through the helper (engine/crates/ps4upload-engine/src/minion/app_file.rs). */
#define MINION_DIR "/data/ps4upload-minion"
#define MINION_URL_FILE MINION_DIR "/url.txt"
/* The helper's pages create this file when "Close Minion" is pressed; the app deletes it and ends. */
#define MINION_CLOSE_FILE MINION_DIR "/close"
/* The longest address taken. */
#define MINION_URL_MAX 500

enum {
    MINION_URL_OK = 0,   /* an http or https address */
    MINION_URL_NONE = 1, /* no file, or an empty one: the computer's Minion is off */
    MINION_URL_BAD = 2,  /* something else: not used */
};

/* The address in the file's `n` bytes (n < 0: no file), trimmed, into `out` (cap bytes). */
int minion_read_url(const char *raw, long n, char *out, size_t cap);

enum {
    MINION_OPEN_HELPER = 0,   /* the helper answered: its pages on this PS4 */
    MINION_OPEN_COMPUTER = 1, /* no helper, but the computer's address file */
    MINION_OPEN_NONE = 2,     /* neither: the PS4's notification says what to do */
};

/* What the app opens: the helper's pages when `helper_answered`, else the computer's address from
 * the file's `n` bytes (n < 0: no file; a file that cannot be used counts as none). The address
 * goes into `out` (cap bytes; empty for MINION_OPEN_NONE). */
int minion_pick(int helper_answered, const char *raw, long n, char *out, size_t cap);

/* The messages, in one language. */
typedef struct {
    const char *code;        /* "en", "pt-BR" */
    const char *not_running; /* no helper pages and no computer address */
    const char *no_browser;  /* the browser did not open; "{url}" is the address */
} minion_words;

/* The messages in the PS4's language (SCE_SYSTEM_SERVICE_PARAM_ID_LANG; English otherwise). */
const minion_words *minion_words_for(int system_lang);
/* Every language, `*count` of them (the tests). */
const minion_words *minion_words_all(size_t *count);

/* `text` with "{url}" replaced by `url`, into `out` (cap bytes, always ended). */
void minion_fill(char *out, size_t cap, const char *text, const char *url);

#endif
