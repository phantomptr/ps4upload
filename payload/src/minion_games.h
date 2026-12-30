/* Minion on the PS4: the installed games, read by the helper itself (no database code): every
 * title folder in /user/app (and /mnt/ext0/user/app, extended storage) with its param.sfo in
 * /user/appmeta/<title id>/ (title, content id, version, category) and its icon0.png. A patch's
 * version (/user/patch/<title id>) is the one that runs. Read-only. */
#ifndef PS4UPLOAD_MINION_GAMES_H
#define PS4UPLOAD_MINION_GAMES_H

#include <stddef.h>
#include <stdint.h>

typedef struct {
    char title_id[10];   /* CUSA12345 */
    char name[128];      /* TITLE, else the title id */
    char content_id[40]; /* CONTENT_ID */
    char version[12];    /* APP_VER (the patch's when one is installed), else VERSION */
    char category[4];    /* gd, gde, gda, ... */
    int extended;        /* on extended storage */
    uint64_t size;       /* the app folder's bytes when known, else 0 */
} mg_game_t;

/* The installed games, sorted by name: how many (at most max; -1 when /user/app cannot be read). */
int mg_list(mg_game_t *out, int max);
/* One game by title id: 1 found, else 0. */
int mg_find(const char *title_id, mg_game_t *out);
/* 1 when the add-on with this content id is installed for the title, on the internal drive or an
 * extended one. Its package has to be there: a folder without it is an install that never ended. */
int mg_addon_installed(const char *title_id, const char *content_id);
/* The bytes of the installed game's package (app.pkg) on whichever drive it is; 0 when none is there. */
uint64_t mg_app_pkg_size(const char *title_id);
/* The game's icon file (/user/appmeta/<tid>/icon0.png) into out: 1 when it exists. */
int mg_icon_path(const char *title_id, char *out, size_t cap);

/* Pure, host-tested: a param.sfo's field (string or integer as text) into out: 1 found, else 0. */
int mg_sfo_field(const uint8_t *sfo, size_t n, const char *key, char *out, size_t cap);
/* "CUSA12345": four capital letters and five digits. */
int mg_title_id_ok(const char *t);
/* Compares two versions "01.05" / "1.5" as numbers, part by part: <0, 0, >0. */
int mg_version_cmp(const char *a, const char *b);

#endif
