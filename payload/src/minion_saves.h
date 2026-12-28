/* Minion on the PS4: the Saves screen's own parts (minion_saves.c), declared for its host test.
 *
 * The PS4 keeps each user's saves in /user/home/<user id, 8 hex>/savedata/<title id>/ as pairs:
 * sdimg_<name> (the save image) and <name>.bin (its key), as the engine's saves.rs reads them.
 * A backup copies one title's pairs, for every user who has them, as they are, to
 * <root>/<title id>/<YYYYMMDD-HHMMSS>/<user>/ (the engine's layout), with backup.json beside the
 * user folders (its name, if one was given, and a number that only goes up: the PS4's clock can go
 * back to 1970, #157). backup.json is written last: a folder without a whole one was cut off, is
 * neither listed nor put back, and goes with the title's next backup. The root is MINION_DATA_DIR/save-backups on the PS4, or
 * /mnt/usbN/PS4Upload/save-backups on a USB drive (where new backups go is a choice); a put-back first keeps a copy of what the PS4 has now (<stamp>-before-restore), then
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
/* Where backups can be: 0 this PS4 (MS_BACKUPS), 1 to 8 the USB drives usb0 to usb7. */
#define MS_AT_MAX 9
#ifndef MS_USB_FMT
#define MS_USB_FMT "/mnt/usb%d"
#endif
#define MS_USB_DIR "/PS4Upload/save-backups"
#ifndef MS_WHERE_FILE
#define MS_WHERE_FILE MINION_DATA_DIR "/saves-where"
#endif
#define MS_LABEL_MAX 60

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

/* The name the PS4 shows for `tid`'s saves (MAINTITLE of a save's .sfo in
 * MS_HOME/<user>/savedata_meta/user/<tid>/), for a game that is not installed: 1 found, else 0. */
int ms_save_title(const char *tid, char *out, size_t cap);
/* A save's own picture there (<name>_icon0.png): 1 found (its path into out), else 0. */
int ms_save_icon(const char *tid, char *out, size_t cap);

/* The backups' folder `at` holds, into out: 1 when it can be used (a USB drive must be connected),
 * else 0. */
int ms_root(int at, char *out, size_t cap);
/* Where new backups go: the place chosen, or 0 when none was or its drive is gone. */
int ms_where(void);
/* Chooses where new backups go: 0, or -1 (no such place now, or it could not be kept). */
int ms_set_where(int at);
/* A backup's name: at most MS_LABEL_MAX bytes of UTF-8, no control characters, '"' or '\\'. "" is
 * fine (no name). */
int ms_label_ok(const char *s);

enum { MS_OK = 0, MS_ERR = -1, MS_NO_SPACE = -2, MS_RUNNING = -3, MS_NOTHING = -4, MS_BUSY = -5 };

typedef struct {
    int files;   /* copied */
    int failed;  /* could not be */
    int users;   /* user folders written */
    int skipped; /* users of a backup with no save folder for the game on the PS4 */
    uint64_t bytes, need, free_bytes;
    char stamp[32];
    int at;        /* where the backup is */
    char why[160]; /* a failure's words (raw, English) */
} ms_result_t;

/* One backup, as the Saves screen lists it. */
typedef struct {
    int at;
    char stamp[32];
    char label[MS_LABEL_MAX + 1];
    long seq; /* 0: made before backups were numbered */
} ms_entry_t;

/* 1 while a backup, put-back or delete runs. Never waits. */
int ms_busy(void);

/* The whole backups of `tid` on every place there is, newest first (by number, then by name): how many
 * are in out, at most max (the newest ones). *total (may be NULL): how many there are. */
int ms_list(const char *tid, ms_entry_t *out, int max, int *total);

/* One game of the Saves screen. */
typedef struct {
    char tid[10];
    uint64_t size;
    uint32_t users; /* bit i: the i-th user */
    char name[128]; /* the game's title, else its saves' title, else the title id */
    int installed;
    int pinned;
    int backups;     /* how many, once read */
    ms_entry_t last; /* the newest, when there is one */
} ms_title_t;

enum { MS_SORT_LAST, MS_SORT_NAME, MS_SORT_ID, MS_SORT_SIZE };
/* The pinned games first, then: the one backed up last first (by the PS4's clock; those without a
 * backup after them, A to Z), A to Z, by title id, or the largest first. */
void ms_sort(ms_title_t *t, int n, int sort);

/* The pinned games, as the browser keeps them (a cookie): title ids with a '.' between them. Few
 * enough that the whole Cookie header stays far below what mh_req_t takes: a longer one is dropped,
 * and the page's session with it. */
#define MS_PINS_MAX 20
#define MS_PINS_TEXT (MS_PINS_MAX * 10) /* the text, with its end */
typedef struct {
    int n;
    char tid[MS_PINS_MAX][10];
} ms_pins_t;
/* Reads what is a title id, each once; anything else is left out. */
void ms_pins_read(const char *text, ms_pins_t *p);
void ms_pins_text(const ms_pins_t *p, char out[MS_PINS_TEXT]);
int ms_pinned(const ms_pins_t *p, const char *tid);
/* Pins or unpins: 0, or -1 (MS_PINS_MAX are pinned already, or not a title id). */
int ms_pin(ms_pins_t *p, const char *tid, int on);

/* Backs up title `tid`'s saves (every user that has some), named `label` (NULL or "": none), where
 * ms_where() says: MS_OK, MS_NOTHING (no saves),
 * MS_NO_SPACE, MS_BUSY (another backup or put-back runs), MS_ERR (nothing is kept then). */
int ms_backup(const char *tid, const char *label, ms_result_t *r);
/* Puts backup `stamp` of `tid` (at place `at`) back; what the PS4 had is kept first, on
 * the PS4: MS_OK, MS_RUNNING (a game runs), MS_NOTHING, MS_NO_SPACE,
 * MS_BUSY, MS_ERR. */
int ms_restore(const char *tid, int at, const char *stamp, ms_result_t *r);
/* Deletes backup `stamp` of `tid` at place `at`: MS_OK, MS_BUSY, MS_ERR (no such backup). */
int ms_delete(const char *tid, int at, const char *stamp, ms_result_t *r);

#ifdef MS_HOST_TEST
/* What the "is a game running" check answers in the host test. */
extern int ms_test_running;
/* The helper "stops" once this many looks at it said no; -1 never. */
extern int ms_test_stop_after;
#endif

#endif
