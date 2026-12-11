/* Minion on the PS4: the Saves screen's own parts (minion_saves.c), declared for its host test.
 *
 * The PS4 keeps each user's saves in /user/home/<user id, 8 hex>/savedata/<title id>/ as pairs:
 * sdimg_<name> (the save image) and <name>.bin (its key), as the engine's saves.rs reads them.
 * A backup copies one title's pairs, for every user who has them, as they are, to
 * MINION_DATA_DIR/save-backups/<title id>/<YYYYMMDD-HHMMSS>/<user>/ on the PS4 (the engine's
 * layout); a put-back first keeps a copy of what the PS4 has now (<stamp>-before-restore), then
 * copies each pair back through temporary names in the save folder and renames them into place,
 * image then key. Only users that already have this game's save folder on the PS4 are written. */
#ifndef PS4UPLOAD_MINION_SAVES_H
#define PS4UPLOAD_MINION_SAVES_H

#include <stddef.h>
#include <stdint.h>

#include "minion_conf.h"

#ifndef MS_HOME
#define MS_HOME "/user/home"
#endif
#ifndef MS_BACKUPS
#define MS_BACKUPS MINION_DATA_DIR "/save-backups"
#endif
#define MS_BEFORE "-before-restore"

/* A user folder's name: eight digits or a-f. */
int ms_user_ok(const char *u);
/* A backup's name: "YYYYMMDD-HHMMSS", or that and "-before-restore". */
int ms_stamp_ok(const char *s);
/* "2026-12-08 14:03:59" for a backup's name. */
void ms_stamp_words(const char *s, char *out, size_t cap);
/* A save's file name: "sdimg_<name>" or "<name>.bin", the name without '/', control characters
 * or a dot or space at its end. Never one of Minion's own temporary names. */
int ms_save_file_ok(const char *f);
/* MS_HOME/<user>/savedata/<tid> when that folder exists and really is there (no link): 1. */
int ms_save_dir(const char *user, const char *tid, char *out, size_t cap);

enum { MS_OK = 0, MS_ERR = -1, MS_NO_SPACE = -2, MS_RUNNING = -3, MS_NOTHING = -4, MS_BUSY = -5 };

typedef struct {
    int files;   /* copied */
    int failed;  /* could not be */
    int users;   /* user folders written */
    int skipped; /* users of a backup with no save folder for the game on the PS4 */
    uint64_t bytes, need, free_bytes;
    char stamp[32];
    char why[160]; /* a failure's words (raw, English) */
} ms_result_t;

/* Backs up title `tid`'s saves (every user that has some): MS_OK, MS_NOTHING (no saves),
 * MS_NO_SPACE, MS_BUSY (another backup or put-back runs), MS_ERR (nothing is kept then). */
int ms_backup(const char *tid, ms_result_t *r);
/* Puts backup `stamp` of `tid` back: MS_OK, MS_RUNNING (a game runs), MS_NOTHING, MS_NO_SPACE,
 * MS_BUSY, MS_ERR. */
int ms_restore(const char *tid, const char *stamp, ms_result_t *r);

#ifdef MS_HOST_TEST
/* What the "is a game running" check answers in the host test. */
extern int ms_test_running;
#endif

#endif
