/* Minion on the PS4: the pure pieces of Install, Queue and Collection (host-tested by
 * tests/minion_pkg_selftest.c). No system calls.
 *
 *   - a package's header, entry table and param.sfo, read through a reader (a file on the PS4, a
 *     network share, a link), after the engine's library.rs package_from: title, version, kind and
 *     where its icon0.png is (only when that entry is not encrypted);
 *   - which sources Minion takes (minion_queue.h): a path under the roots Install offers, a saved
 *     share's "smb://<id>/<rel>", an http(s) link;
 *   - a small JSON reader for Minion's own files (queue.json, folders.json);
 *   - the Collection's grouping by title id and its next step (after the engine's
 *     collection/group.rs: the game first, then the newest update; add-ons when the game is not
 *     installed). */
#ifndef PS4UPLOAD_MINION_PKG_H
#define PS4UPLOAD_MINION_PKG_H

#include <stddef.h>
#include <stdint.h>

#include "pkg_header.h"

/* What is read in one go from the start of a package on a share or at a link. */
#define MPK_HEAD (64u * 1024u)
/* An icon bigger than this is not served. */
#define MPK_ICON_MAX (4u << 20)

enum { MPK_GAME = 0, MPK_UPDATE, MPK_ADDON, MPK_OTHER };

typedef struct {
    pkg_info_t h;        /* the header: content id, title id, type, size, patch */
    char title[128];     /* TITLE, "" when the package has no readable param.sfo */
    char version[12];    /* APP_VER, else VERSION */
    char category[8];    /* CATEGORY: gd, gp, ac, ... */
    char system_ver[8];  /* SYSTEM_VER as firmware ("5.05"), "" when it does not say */
    int kind;            /* MPK_GAME ... */
    uint64_t icon_off;   /* icon0.png: where it is, 0 length when none or encrypted */
    uint32_t icon_len;
    /* A package in parts on the PS4 (pkg_parts.h, set by msrc_info): how many (0 or 1: one file), and
     * what keeps them from being installed, "" or "part_missing: Game_1.pkg" (or part_size,
     * part_foreign). */
    unsigned parts;
    char part_err[200];
} mpk_info_t;

/* Exactly `len` bytes at `off` into buf: 0, else -1. */
typedef int (*mpk_read_fn)(void *arg, uint64_t off, void *buf, size_t len);

/* The package's header (required) and param.sfo (optional): 0, or -1 with *why (static English
 * words: "not a PS4 package", "too short"). file_size 0 when it is not known (a link). */
int mpk_read_info(mpk_read_fn rd, void *arg, uint64_t file_size, mpk_info_t *out, const char **why);
/* A param.sfo's field (string, or a number as text): 1 found, 0 not, -1 malformed. */
int mpk_sfo_get(const uint8_t *b, size_t n, const char *key, char *out, size_t cap);
/* SYSTEM_VER 0x05050000 as "5.05" ("" for 0). */
void mpk_firmware_text(uint32_t v, char out[8]);
/* A kind's English word for the label ("Game", "Update", "Add-on", "Other"). */
const char *mpk_kind_word(int kind);

/* ---- sources ---- */
enum { MPK_SRC_BAD = 0, MPK_SRC_LOCAL, MPK_SRC_SMB, MPK_SRC_LINK };
/* The roots Install offers on the PS4: "/data", "/mnt/usb0".."/mnt/usb7", "/mnt/ext0". */
extern const char *const mpk_roots[];
extern const int mpk_n_roots;
/* A path under one of the roots (allow_root: or the root itself), absolute, without ".", ".." or
 * empty names, control bytes or a backslash, and not in a key folder (path_policy.h). 1 ok. */
int mpk_local_ok(const char *p, int allow_root);
/* "smb://<8 lowercase hex>/<rel>" (rel may be "" with allow_top): id and rel split out; rel has no
 * ".", ".." or empty names, no control bytes or backslash. 1 ok. */
int mpk_smb_ok(const char *src, int allow_top, char id[9], char *rel, size_t rcap);
/* "http://host[:port]/..." or https://: printable, no quotes, backslash, '<' '>' or spaces,
 * under 500 bytes, a host. 1 ok; *https set. */
int mpk_link_ok(const char *u, int *https);
/* Which source it is (a package's: smb rel must name something, local not the root). */
int mpk_src_kind(const char *src);
/* The last name of a path or link ("x.pkg"), into out. */
void mpk_file_name(const char *src, char *out, size_t cap);
/* 1 when the name ends in ".pkg" (any case). */
int mpk_is_pkg_name(const char *name);
/* A folder name Minion lists: not "." or "..", no control byte, slash or backslash. */
int mpk_name_ok(const char *name);

/* ---- a small JSON reader (bounded, never recurses) ---- */
/* The elements of the top-level array `key` of object `json`: how many (at most max), each as
 * (start, length) of its raw text; -1 when there is no such array. */
int mpk_json_array(const char *json, size_t n, const char *key, const char **items, size_t *lens, int max);
/* A string value of a top-level key: 1 found, 0 absent, -1 malformed or too long. */
int mpk_json_str(const char *obj, size_t n, const char *key, char *out, size_t cap);
/* A boolean: 1 found (into *out), 0 absent, -1 not a boolean. */
int mpk_json_bool(const char *obj, size_t n, const char *key, int *out);
/* A whole number >= 0: 1 found, 0 absent, -1 not one. */
int mpk_json_u64(const char *obj, size_t n, const char *key, uint64_t *out);
/* A raw element that is a JSON string, decoded: 1, else -1. */
int mpk_json_strval(const char *p, size_t n, char *out, size_t cap);

/* ---- the Collection ---- */
#define MPK_SRC_CAP 1024
typedef struct {
    char src[MPK_SRC_CAP];
    char title_id[10];
    char content_id[40];
    char title[128];
    char version[12];
    int kind;
    int has_icon;
    uint64_t size;
} mpk_copy_t;

typedef struct {
    char title_id[10];
    char name[128];
    int game;        /* the newest game copy, -1 none */
    int update;      /* the newest update copy, -1 none */
    int n_copies;
    char newest[12]; /* the newest version among the game and update copies */
} mpk_title_t;

/* Copies grouped by title id, sorted by name: how many (at most max). */
int mpk_group(const mpk_copy_t *c, int n, mpk_title_t *out, int max);

enum { MPK_ST_UP_TO_DATE = 0, MPK_ST_UPDATE, MPK_ST_NOT_INSTALLED, MPK_ST_NEEDS_GAME };
/* Version compare: <0, 0, >0, or MPK_VER_UNKNOWN when either is not a version. */
#define MPK_VER_UNKNOWN (-1000)
typedef int (*mpk_cmp_fn)(const char *a, const char *b);
/* 1 when the PS4 has this add-on (minion_games.h mg_addon_installed). */
typedef int (*mpk_have_fn)(const char *title_id, const char *content_id);
/* The title's state on the PS4 and what to install next (copy indexes, in order: the game, the
 * newest update newer than it, then each add-on the PS4 lacks, its newest copy), at most max_next.
 * `have` is asked only when the game is installed; NULL: no add-on is offered then. */
int mpk_next(const mpk_copy_t *c, int n, const mpk_title_t *t, int installed, const char *inst_ver, mpk_cmp_fn cmp,
             mpk_have_fn have, int *next, int max_next, int *n_next);
/* "01.05" vs "1.5": part by part as numbers; MPK_VER_UNKNOWN when either has no digits. */
int mpk_ver_cmp(const char *a, const char *b);

/* ---- reading a package from its source (minion_src.c: the PS4's files, minion_smb.h,
 * net_fetch.h; not pure) ---- */
typedef struct {
    int kind;                /* MPK_SRC_* */
    int fd;                  /* a file on the PS4 */
    char id[9];              /* a share's id */
    char rel[MPK_SRC_CAP];   /* the path in the share */
    const char *url;         /* a link (the caller's string) */
    uint8_t *head;           /* the first MPK_HEAD bytes (a share or a link), malloc'd */
    size_t head_len;
    uint64_t size;           /* the file's size; 0 for a link (not known) */
    int (*cancelled)(void *); /* optional, for a link's reads */
    void *cancel_arg;
    struct pkg_parts *set;   /* a file on the PS4 that is the first of several parts: read as one */
    unsigned parts;          /* mpk_info_t's */
    char part_err[200];
} msrc_t;

/* Opens a package's source (checked: mpk_src_kind, a saved share, a regular file): 0, or -1 with
 * err a short token ("bad_source", "unknown_share", "not_found", a share's or a download's token). */
int msrc_open(msrc_t *s, const char *src, char *err, size_t ecap);
/* After mpk_read_info on it: part_err becomes "cut_short" when the file ends before its header says. */
void msrc_note_cut(msrc_t *s, const mpk_info_t *info);
/* mpk_read_fn over an open source (arg: the msrc_t). */
int msrc_read(void *arg, uint64_t off, void *buf, size_t len);
void msrc_close(msrc_t *s);
/* Open, read the package's facts, close: 0, or -1 with err (a token, or mpk_read_info's words). */
int msrc_info(const char *src, mpk_info_t *info, uint64_t *size, char *err, size_t ecap);
/* The package's icon0.png (malloc'd; the caller frees it): 0, or -1. */
int msrc_icon(const char *src, uint8_t **png, size_t *len);
/* A saved share by id: 1 found (into out), else 0. */
#include "minion_smb.h"
int msrc_share(const char *id, msmb_share_t *out);

/* ---- page pieces Install and Collection share (minion_install.c) ---- */
#include "minion_page.h"
/* A share's, a download's or the queue's error token in the page's words (raw); else the token. */
const char *mi_err(const mpg_t *pg, const char *tok);
/* "/data" when it is there; a drive root when something is mounted on it. */
int mi_mounted(const char *path);
/* A root's name for a page ("Internal storage", "/mnt/usb0"). */
const char *mi_root_label(const mpg_t *pg, const char *root);
/* The query's "t" is this session's token. */
int mi_query_token_ok(const mpg_t *pg);
typedef struct {
    char name[256];
    int is_dir;
    uint64_t size;
} mi_entry_t;
/* A checked local folder's folders and .pkg files (folders first, by name): how many (at most
 * max), -1 when it cannot be opened; *more when there were more. */
int mi_list_local(const char *path, mi_entry_t *out, int max, int *more);

#endif
