/* Minion on the PS4: the pieces every page is made of (minion_pages.c), after the engine's Minion
 * (engine/crates/ps4upload-engine/src/minion/html.rs and pages.rs): the same screens, words, style
 * and script, drawn by the helper itself.
 *
 * Each GET draws a whole page (plain HTML forms for the PS4's old browser: no script is needed to
 * use them; minion.js only moves the focus and refreshes progress). Each change is a POST form that
 * carries the session's token (mp_check); anything that removes or replaces something asks first on
 * a page of its own. Everything that comes from outside (names, paths, messages, translations) is
 * escaped (mb_esc, mp_t, mp_tf); a value in a link goes through mb_enc too.
 *
 * Each screen's file exports a route table (MINION_ROUTES below); minion_pages.c walks them. */
#ifndef PS4UPLOAD_MINION_PAGE_H
#define PS4UPLOAD_MINION_PAGE_H

#include <stddef.h>
#include <stdint.h>

#include "minion_http.h"

/* One request being answered. */
typedef struct {
    const mh_req_t *req;
    const char *body; /* the form body (application/x-www-form-urlencoded), NUL-ended */
    size_t body_len;
    int fd;
    const char *lang; /* the page's language ("en", "pt-BR", ...) */
    char sid[33];     /* the session (cookie minion_sid): 32 hex */
    int new_sid;      /* no session yet: one is set with this answer, and no POST is taken */
    char token[33];   /* the token this session's forms carry */
    int app;          /* shown in the PS4Upload Minion app's own window (cookie minionapp) */
    int answered;     /* a response was written */
    char keep[320];   /* a whole "Set-Cookie: ...\r\n" line of the screen's own, sent with the answer; "" none */
} mpg_t;

/* The screens, in the order the top bar lists them. */
typedef enum {
    NAV_HOME = 0,
    NAV_INSTALL,
    NAV_COLLECTION,
    NAV_QUEUE,
    NAV_GAMES,
    NAV_CHEATS,
    NAV_PAYLOADS,
    NAV_SAVES,
    NAV_POWER,
    NAV_LANGUAGE,
    NAV_COUNT
} mnav_t;

/* ---- words (minion_tr.h underneath) ---- */
/* The text, not escaped: key in the page's language, else English, else fallback. Every key a page
 * uses is a `minion_*` key in client/src/i18n/locales (en.ts the source); `fallback` is its English
 * text, used until the generated table has it. */
const char *mp_tr(const mpg_t *pg, const char *key, const char *fallback);
/* The text, escaped for HTML. */
void mp_t(mb_t *b, const mpg_t *pg, const char *key, const char *fallback);
/* The text with "{name}" filled from vars (name, value, ..., NULL), all escaped. */
void mp_tf(mb_t *b, const mpg_t *pg, const char *key, const char *fallback, const char *const *vars);

/* mp_t, with the controller's button symbols (✕ ○ △ □) drawn: text outside attributes only. */
void mp_t_glyphs(mb_t *b, const mpg_t *pg, const char *key, const char *fallback);

/* ---- fields ---- */
/* The query's field `key` (decoded) into out: 1 found, 0 not, -1 bad or too long. */
int mp_query(const mpg_t *pg, const char *key, char *out, size_t cap);
/* The form body's field. */
int mp_form(const mpg_t *pg, const char *key, char *out, size_t cap);
/* The form body's field, its nth time (0 the first). */
int mp_form_nth(const mpg_t *pg, const char *key, int nth, char *out, size_t cap);

/* ---- pieces of a page ---- */
/* A form that posts `fields` (name, value, ..., NULL) and the page's token to `action` (a path such
 * as "/games/uninstall"), as one button. Everything is escaped here. `cls` "", "alt" or "bad". */
void mp_post_button(mb_t *b, const mpg_t *pg, const char *action, const char *const *fields, const char *label,
                    const char *cls);
/* The hidden token field, for a form a page writes itself. */
void mp_token_field(mb_t *b, const mpg_t *pg);
/* A link that looks like a button. `href` is a raw path (escaped here); `label` raw. */
void mp_link_button(mb_t *b, const char *href, const char *label, const char *cls);
/* A message box: kind "ok", "warn", "bad" or "" (plain); `html` already escaped. */
void mp_note(mb_t *b, const char *kind, const char *html);
/* A progress bar (`id` names it for the script: p-<id>; "" or NULL for none). */
void mp_bar(mb_t *b, const char *id, unsigned pct);

/* ---- answers (each writes the whole response; one per request) ---- */
/* The page around `body` (already HTML): top bar, title (raw), footer, script. `poll_sig` non-NULL:
 * the script asks /queue.json every few seconds and reloads when its sig differs. */
void mp_page(mpg_t *pg, mnav_t nav, const char *title, mb_t *body, const char *poll_sig);
/* A page with one message and a way back to `back` (a path, "/" for Home). `html` escaped. */
void mp_result(mpg_t *pg, mnav_t nav, const char *kind, const char *html, const char *back);
/* "Something went wrong: {error}" (minion_error) with a way back. `error` raw. */
void mp_fail(mpg_t *pg, mnav_t nav, const char *error, const char *back);
/* A POST must carry the session's token. 1: it does. 0: it did not, and the "this page is out of
 * date" page (403) was sent: the handler returns at once. */
int mp_check(mpg_t *pg);
/* 303 to `path`. */
void mp_redirect(mpg_t *pg, const char *path);
/* Raw bytes. `extra` NULL or complete "Name: value\r\n" lines. */
void mp_send(mpg_t *pg, int status, const char *ctype, const void *body, size_t len, const char *extra);
/* JSON text (mb_t's) as application/json, no-store. */
void mp_send_json(mpg_t *pg, int status, mb_t *json);
void mp_not_found(mpg_t *pg);
/* A file from the PS4 (an icon): at most `max` bytes, with its content type; 404 when missing. */
void mp_send_file(mpg_t *pg, const char *path, const char *ctype, size_t max);

/* ---- routes ---- */
#define MR_GET 1
#define MR_POST 2
typedef void (*mroute_fn)(mpg_t *pg);
typedef struct {
    int methods;      /* MR_GET, MR_POST or both */
    const char *path; /* exact, "" ends a table */
    mroute_fn fn;
} mroute_t;

/* Each screen's table (its own file). */
extern const mroute_t minion_routes_games[];      /* minion_games.c: /games, /games/uninstall, /icon/game */
extern const mroute_t minion_routes_saves[];      /* minion_saves.c: /saves... */
extern const mroute_t minion_routes_power[];      /* minion_power.c: /power..., /cleanup... */
extern const mroute_t minion_routes_install[];    /* minion_install.c: /install..., /shares... */
extern const mroute_t minion_routes_queue[];      /* minion_queue.c: /queue..., /queue.json */
extern const mroute_t minion_routes_collection[]; /* minion_collection.c: /collection... */
extern const mroute_t minion_routes_cheats[];     /* minion_cheats.c: /cheats... */
extern const mroute_t minion_routes_payloads[];   /* minion_payloads.c: /payloads... */

/* The helper's stop, after minion_server_stop: waits up to `ms` for a look through the Collection's
 * folders to end (it sees the stop between two packages). 1 none runs any more. */
int minion_collection_wait(int ms);

/* The request's route (minion_pages.c): the server calls it after its checks. */
void minion_route(const mh_req_t *req, const char *body, size_t body_len, int fd);

/* The engine's Minion address PS4Upload keeps on this PS4 while it is on for it
 * (/data/ps4upload-minion/url.txt): 1 and `out` set, else 0. For what only the computer has. */
int minion_engine_url(char *out, size_t cap);
/* The button to it. In the app's window the address says so ("app=1"), for ○ there (minion.js). */
void mp_computer_button(mb_t *b, const mpg_t *pg, const char *engine, const char *label);

#endif
