/* A package in parts on the PS4 or a USB drive, read as the one file it was (after PS5Upload's
 * pkg_parts.h). The engine reads the same sets on the computer (split_pkg.rs).
 *
 *   Game.pkg + Game.pkg.0, Game.pkg.1, ...
 *   Game_0.pkg + Game_1.pkg, Game_2.pkg, ...  (also _00, _01: a number is spelled with the first
 *                                              one's width or with 1 to 3 digits)
 *   Game.pkg.001 + Game.pkg.002, ...          (counted from 1, or from 0: at least two digits, all
 *                                              as wide as the first one's)
 *
 * A PS4 package's header says exactly how long the package is: parts are taken in order until they
 * are that long, so a whole package is a set of one whatever lies beside it. A later _N.pkg with a
 * package header of its own is another package: it ends the set. The layouts never mix, and
 * parts are taken up to the first number that is not there.
 *
 * The parts are only ever read. Each is opened without following a link, and has to be as long and
 * as old as when the set was found: a part that changes in between is an error, never other bytes.
 * Plain POSIX, tested on the host (tests/pkg_parts_selftest.c). */
#ifndef PS4UPLOAD_PKG_PARTS_H
#define PS4UPLOAD_PKG_PARTS_H

#include <stddef.h>
#include <stdint.h>

#define PKG_PARTS_MAX 1024u
#define PKG_PARTS_PATH_MAX 1024u
#define PKG_PARTS_NAME_MAX 160u

typedef struct pkg_parts pkg_parts_t;

/* `path` is named as the first part of a set that is counted (Game.pkg.001, Game.pkg.000): a package
 * although it does not end in .pkg. */
int pkg_parts_counted_first(const char *path);

/* The set whose first part is `first` (an absolute path). A lone package is a set of one. NULL with
 * a token in *cause ("not_found", "not_a_file", "read_failed", "no_memory"). */
pkg_parts_t *pkg_parts_find(const char *first, const char **cause);
/* The same set for another thread (one set, one thread at a time). NULL without memory. */
pkg_parts_t *pkg_parts_dup(const pkg_parts_t *p);
void pkg_parts_free(pkg_parts_t *p);

unsigned pkg_parts_count(const pkg_parts_t *p);
uint64_t pkg_parts_total(const pkg_parts_t *p);
/* Part `i`'s path. 0, or -1 when it does not fit or there is no such part. */
int pkg_parts_path(const pkg_parts_t *p, unsigned i, char *out, size_t cap);

/* Whether the set can be installed: NULL, or what is wrong, with the part's name in `name` (cut to
 * its end, and safe to put in JSON as it is: pkg_parts_safe_name):
 *   "part_missing"  the part that should come next is not there
 *   "part_size"     a part is not as long as it should be (cut off, or still being copied)
 *   "part_foreign"  the part that should come next is a package of its own
 *   "read_failed"   the set could not be read (no name)
 * A lone package that is not named as a first part passes: nothing says it had more. */
const char *pkg_parts_check(pkg_parts_t *p, char *name, size_t cap);

/* Bytes read at `off` of the whole (fewer than n at the end of a part; 0 at the end of the set), or
 * PKG_PARTS_IO, or PKG_PARTS_CHANGED when a part is gone or no longer the file that was found. */
#define PKG_PARTS_IO (-1)
#define PKG_PARTS_CHANGED (-2)
long long pkg_parts_pread(pkg_parts_t *p, void *buf, size_t n, uint64_t off);
/* The same as an mpk_read_fn (ctx is the set): exactly `len` bytes, 0 or -1. */
int pkg_parts_read(void *ctx, uint64_t off, void *buf, size_t len);

/* `path` is a later part of a package in parts: "<base>_<n>.pkg" beside a "<base>_0.pkg" (or _00...),
 * or "<base>.pkg.001" beside a "<base>.pkg.000", with no package header of its own. It installs with
 * its first part. */
int pkg_parts_is_later(const char *path);
/* `path` is a later part whatever lies beside it: named as one ("Game_2.pkg", "Game.pkg.1",
 * "Game.pkg.002") and with no package header of its own. 0 too when it can't be read. */
int pkg_parts_bare_later(const char *path);

/* A file name (the last part of `path`) as it can be shown: control bytes, quotes, backslashes and
 * broken UTF-8 become '?', and a long one keeps its end, which has the part's number. */
void pkg_parts_safe_name(const char *path, char *out, size_t cap);

#endif
