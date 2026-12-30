/* Minion on the PS4: network shares (SMB), read-only, in the helper itself (libsmb2,
 * payload/third_party/libsmb2, after PS5Upload's share code).
 *
 * Saved shares live in PS4UPLOAD_SMB_DIR/shares.json (0600): name, server, share, user, domain,
 * start folder and the password, which is never shown or sent anywhere but to that server. A
 * share's id is 8 lowercase hex. The folder is a key folder (path_policy.c): the file methods
 * neither read nor change it. An older helper kept the file and its key in MINION_DATA_DIR, where
 * they could be read: they are moved once (msmb_carry_over).
 *
 * Every call signs in, does one thing and signs out (a share that went away costs nothing), with a
 * time limit on the connection and on each answer. Errors are short tokens: "unreachable",
 * "auth" (the server refused the sign-in), "no_share", "not_found", "not_a_folder", "bad_path",
 * "timeout", "no_memory", "unknown_share", "failed"; and when a share is saved: "bad_host",
 * "bad_share", "bad_name" (name, user or domain), "full" (MSMB_MAX_SHARES saved); when serving:
 * "busy" (MSMB_SERVE_MAX sessions open), "not_a_file".
 *
 * Installing from a share: msmb_serve_start serves one package to the PS4's installer on its
 * loopback (http://127.0.0.1:PS4UPLOAD_MINION_SERVE_PORT/<session>/<name>.pkg, byte ranges), read
 * from the share as the installer asks; the session ends with msmb_serve_stop or when it is idle for
 * a few minutes. Only the installer on this PS4 can reach it (127.0.0.1 only). */
#ifndef PS4UPLOAD_MINION_SMB_H
#define PS4UPLOAD_MINION_SMB_H

#include <stddef.h>
#include <stdint.h>

#define MSMB_MAX_SHARES 16
#define MSMB_PASSWORD_MAX 128 /* bytes */
#define MSMB_SERVE_MAX 4      /* serving sessions at once */

typedef struct {
    char id[9];
    char name[64];
    char host[128];
    uint16_t port;    /* 445 when 0 */
    char share[96];
    char user[64];
    char domain[64];
    char start[512];  /* the folder Minion opens first, "" the share's top */
    int has_password;
} msmb_share_t;

typedef struct {
    char name[256];
    int is_dir;
    uint64_t size;
    int64_t mtime;
} msmb_entry_t;

/* ---- saved shares ---- */
int msmb_shares(msmb_share_t *out, int max);
int msmb_share_get(const char *id, msmb_share_t *out);
/* Saves (a new one when s->id is ""; its id is written back). password NULL keeps the saved one.
 * Signs in and opens the start folder first: 0, or -1 with err. */
int msmb_share_save(msmb_share_t *s, const char *password, char *err, size_t ecap);
int msmb_share_remove(const char *id);
/* What an older helper saved in Minion's folder goes to the key folder now (every call above does
 * it too, when it is the first): for the helper's start, so the passwords do not stay readable
 * until someone opens Sources. Plain file calls on the helper's own folders, nothing else. */
void msmb_carry_over(void);

/* ---- one server ---- */
/* The shares a server offers (names, at most max, 96 bytes each): how many, or -1 with err. */
int msmb_discover(const char *host, uint16_t port, const char *user, const char *password, const char *domain,
                  char names[][96], int max, char *err, size_t ecap);

/* ---- on a saved share (rel: a path inside the share, '/' separated, no "..") ---- */
/* A folder's entries (folders first, then by name): how many (at most max), or -1 with err.
 * *more set when there were more. */
int msmb_list(const char *id, const char *rel, msmb_entry_t *out, int max, int *more, char *err, size_t ecap);
int msmb_stat(const char *id, const char *rel, msmb_entry_t *out, char *err, size_t ecap);
/* Reads up to len bytes at off: how many, or -1 with err. */
long msmb_read(const char *id, const char *rel, uint64_t off, void *buf, size_t len, char *err, size_t ecap);

/* "smb://<id>/<rel>" split: 0, or -1 when it is not one (no "..", no empty id). */
int msmb_split(const char *src, char id[9], char *rel, size_t rcap);
/* A path inside a share as typed or linked ("/a/b/", "a/b") into its plain form ("a/b"; "" the
 * top): 0, or -1 (a "..", ".", backslash, control byte, empty part, bad UTF-8, too long). */
int msmb_rel_normalize(const char *in, char *out, size_t cap);

/* ---- serving a package to the installer ---- */
/* The address the installer reads it from (url) and its size: a session id (>0), or 0 with err. */
uint32_t msmb_serve_start(const char *id, const char *rel, char *url, size_t ucap, uint64_t *size, char *err,
                          size_t ecap);
void msmb_serve_stop(uint32_t session);
/* An install that is followed keeps its session, also while the PS4 has it paused or waiting: one
 * neither read nor kept for 5 minutes goes. */
void msmb_serve_keep(uint32_t session);
/* Bytes the installer read so far (the session's furthest point), 0 when unknown. */
uint64_t msmb_serve_read(uint32_t session);
/* The helper's stop: the server's thread ends. */
void msmb_shutdown(void);

#ifdef MINION_SMB_HOST_TEST
/* Pure parts, for tests/minion_smb_selftest.c (no SMB in that build: a save skips the sign-in). */
void msmb_test_dir(const char *dir);                     /* shares.json and its key go here */
/* Where an older helper left them, and the file that notes they were carried over (NULL: nothing to
 * carry over, as after msmb_test_dir). */
void msmb_test_old_dir(const char *old_dir, const char *note);
int msmb_test_password(const char *id, char *out, size_t cap); /* the saved password: 0, or -1 */
/* A session last read `idle_ms` ago; and whether it is still there `later_ms` from now. */
void msmb_test_session(uint32_t id, unsigned idle_ms);
int msmb_test_session_there(uint32_t id, unsigned later_ms);
/* "Range: bytes=..." value against size: 1 (*a..*b), 0 (no usable range: the whole), -1 (416). */
int msmb_range_parse(const char *v, uint64_t size, uint64_t *a, uint64_t *b);
int msmb_serve_url(uint32_t session, const char *rel, char *url, size_t cap);
/* "/<8 hex>/<name>" (a request's target): 0 and its session, or -1. */
int msmb_target_session(const char *target, uint32_t *session);
#endif

#endif
