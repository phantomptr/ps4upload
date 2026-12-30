/* Minion on the PS4: the pure parts of the Cheats and Payloads screens (minion_cheats.c,
 * minion_payloads.c). No system calls; host-tested by tests/minion_cheats_selftest.c and
 * tests/minion_payloads_selftest.c.
 *
 * Cheats: the public cheat repositories the engine reads (engine/crates/ps4upload-engine/src/
 * cheat_repos.rs), their index lines and GitHub tree entries, and the cheat file names GoldHEN reads
 * (cheats.rs parse_name).
 * Payloads: the known PS4 payloads (payload_catalog.rs CATALOG), a release's file to download
 * (payload_files / newest), payload file names, and "is this the PS4Upload helper itself". */
#ifndef PS4UPLOAD_MINION_CATALOG_H
#define PS4UPLOAD_MINION_CATALOG_H

#include <stddef.h>
#include <stdint.h>

/* ---- cheats ---- */

/* Where GoldHEN reads cheat files: <root>/cheats/{json,shn,mc4}/<file>; nexHEN: its own folder. */
#define MCHEAT_GOLDHEN_ROOT "/data/GoldHEN"
#define MCHEAT_NEXHEN_ROOT "/data/nexHEN"
#define MCHEAT_NEXHEN_DIR "/data/nexHEN/cheats"
/* A cheat file from a repository is small: more is refused (the engine's download cap). */
#define MCHEAT_FILE_MAX (8u << 20)

typedef struct {
    const char *id;           /* "goldhen", "henmix" */
    const char *index_base;   /* where index files are, "" for none */
    const char *index[3];     /* json.txt, shn.txt, mc4.txt (NULL: none) */
    const char *content_base; /* where the json/, shn/, mc4/ folders are */
    const char *tree_api;     /* GitHub's tree listing when there are no index files, else "" */
    const char *tree_prefix;  /* the folder in the tree holding the format folders */
} mcheat_repo_t;

#define MCHEAT_REPOS 2
extern const mcheat_repo_t mcheat_repos[MCHEAT_REPOS];
const mcheat_repo_t *mcheat_repo(const char *id);

/* "CUSA00004_01.07[_2].json" -> title id (upper case) and version ("" when the name has none):
 * 1 when the name starts with a title id (4 letters, 5 digits), else 0. As cheat_repos.rs
 * parse_filename. */
int mcheat_parse_filename(const char *fn, char tid[10], char ver[16]);
/* A PS4 title id (4 capital letters, 5 digits), never a PS5 one (PPSA). */
int mcheat_ps4_title(const char *tid);
/* A cheat file name GoldHEN reads, as cheats.rs parse_name without patches:
 * <TITLE>_<NN.NN>[_<digits>].<json|shn|mc4> (extension in any case). 1 with tid, ver and fmt
 * ("json", "shn", "mc4") filled; else 0. */
int mcheat_name_ok(const char *name, char tid[10], char ver[8], char fmt[5]);
/* An index line "file=game title" (blank and '#' lines skipped): 1 with the file name, else 0. */
int mcheat_index_line(const char *line, size_t n, char *file, size_t cap);
/* A tree path exactly "<prefix><fmt>/<file>", the file's extension its folder's: 1 with the file. */
int mcheat_tree_entry(const char *path, const char *prefix, char *file, size_t cap);
/* Each blob of a GitHub tree answer ({"tree":[{"path","type"},...]}) that mcheat_tree_entry takes:
 * fn(file, arg). How many, or -1 when the text is not such an answer. */
int mcheat_tree_each(const char *json, size_t n, const char *prefix, void (*fn)(const char *file, void *arg),
                     void *arg);
/* Made for the installed version: the file's version is known and the same text. */
int mcheat_version_matches(const char *file_ver, const char *game_ver);

/* ---- payloads ---- */

/* The most a payload file may be, downloaded or sent. */
#define MPAY_MAX_BYTES (32u << 20)

typedef struct {
    const char *id, *name, *host, *owner, *repo;
    const char *asset_hint; /* part of the PS4 build's file name; "" = a project page only */
    const char *homepage;
} mpay_entry_t;

#define MPAY_CATALOG 7
extern const mpay_entry_t mpay_catalog[MPAY_CATALOG];
const mpay_entry_t *mpay_find(const char *id);
/* The releases API of an entry (GitHub's, or Gitea's for another host): 1, or 0 when it does not fit. */
int mpay_releases_url(const mpay_entry_t *e, char *out, size_t cap);

typedef struct {
    char tag[96];
    char name[128];
    char url[1024];
    uint64_t size;    /* 0: not listed */
    char sha256[65];  /* lower-case hex, "" when the host lists none */
} mpay_asset_t;

/* The file to download from a releases list (JSON array, newest first): the newest full release
 * with a file (else the newest pre-release with one), drafts skipped; its file is the first .elf or
 * .bin not named for the PS5 whose name holds `hint` (any case). 1 found, 0 none, -1 not a list. */
int mpay_pick_release(const char *json, size_t n, const char *hint, mpay_asset_t *out);
/* A file named for the PS5 and not for the PS4 too. */
int mpay_names_ps5(const char *name);
/* A payload file's name: not empty, at most 120 bytes, no '/', '\\' or control byte, not starting
 * with '.', ending .elf or .bin (any case). 1 ok. */
int mpay_name_ok(const char *name);
/* 1 for a .bin name (any case). */
int mpay_is_bin(const char *name);
/* Anything but A-Z a-z 0-9 - _ . made '_', leading dots dropped (payload_catalog.rs safe_name). */
void mpay_safe_name(const char *in, char *out, size_t cap);
/* The first bytes are the ELF magic. */
int mpay_is_elf(const uint8_t *b, size_t n);
/* A name that is the helper's own ("ps4upload" in it, any case). */
int mpay_name_is_helper(const char *name);

/* "Is this the PS4Upload helper?" over a file read in pieces: its version marker, its AVA1 trust
 * slot, or its banner "PS4Upload helper <digit>" (ps4upload-core payload.rs is_helper_image). */
typedef struct {
    uint8_t tail[40];
    size_t tail_len;
    int found;
} mpay_scan_t;
void mpay_scan_init(mpay_scan_t *s);
void mpay_scan_feed(mpay_scan_t *s, const uint8_t *b, size_t n);

/* SHA-256 of a file read in pieces, for a release's listed digest. */
typedef struct {
    uint32_t h[8];
    uint64_t len;
    uint8_t buf[64];
    size_t used;
} mpay_sha256_t;
void mpay_sha256_init(mpay_sha256_t *c);
void mpay_sha256_feed(mpay_sha256_t *c, const uint8_t *b, size_t n);
void mpay_sha256_hex(mpay_sha256_t *c, char out[65]);

/* What a page does about one repository's listing. `have` and `at`: one was read, at that time;
 * `reading`: another page reads it now; `failed` and `failed_at`: the last try failed, then. Times
 * are monotonic milliseconds. A page never waits for another one's download, and a repository that
 * does not answer is not asked again with every page. */
#define MCHEAT_KEEP_MS (3600u * 1000u)
#define MCHEAT_RETRY_MS (60u * 1000u)
enum { MCHEAT_USE, MCHEAT_READ, MCHEAT_BEING_READ, MCHEAT_FAILED };
int mcheat_listing_plan(int have, uint64_t at, int reading, int failed, uint64_t failed_at, uint64_t now);

#endif
