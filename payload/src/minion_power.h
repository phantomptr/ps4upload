/* Minion on the PS4: the Power screen's cleanup (minion_power.c), declared for its host test.
 *
 * The engine's cleanup rules (engine/crates/ps4upload-engine/src/cleanup.rs), done by the helper
 * on its own drive: the data folder (/data) is looked through, and three kinds of leftovers are
 * listed:
 *   package       a .pkg file (installing copies the game; the file is not needed afterwards)
 *   partial       an upload that never finished: a <name>.ava-part file or folder
 *   empty_folder  a folder with nothing in it (/data/pkg and GoldHEN's folders stay)
 * Never offered or deleted: anything outside /data, the helper's own folder (/data/ps4upload),
 * the key folders (path_policy.h), anything the helper's path rules do not let it delete, saves,
 * another drive mounted inside, a link. The engine knows which uploads still run and leaves their
 * .ava-part alone; the helper does not, so one changed in the last MC_RECENT_S seconds is not
 * offered. A package the install queue still has to install is not offered either. */
#ifndef PS4UPLOAD_MINION_POWER_H
#define PS4UPLOAD_MINION_POWER_H

#include <stddef.h>
#include <stdint.h>

#ifndef MC_ROOT
#define MC_ROOT "/data"
#endif
#define MC_RECENT_S 900
#define MC_ITEMS_MAX 2000
#define MC_MAX_DEPTH 12
#define MC_MAX_DIRS 20000
#define MC_MAX_MS 40000u

enum { MC_PACKAGE = 0, MC_PARTIAL = 1, MC_EMPTY = 2 };

typedef struct {
    char path[512];
    int kind;
    uint64_t size;
} mc_item_t;

typedef struct {
    unsigned dirs, files;
    int stopped_early; /* a limit (folders, depth, time) was reached */
} mc_stats_t;

/* name ends with suffix, letters in any case. */
int mc_ends_ci(const char *name, const char *suffix);
/* A folder kept even when empty: MC_ROOT/pkg, MC_ROOT/GoldHEN and below. */
int mc_keep_empty(const char *path);
/* Whether the cleanup may delete `path` (see the top). */
int mc_may_delete(const char *path);
/* Looks through MC_ROOT: how many leftovers into items (at most max), sorted as the engine sorts
 * them (packages, then unfinished uploads, largest first; then empty folders by name). */
int mc_scan(mc_item_t *items, int max, mc_stats_t *st);
/* Deletes one leftover the scan found, checked again: 0 (gone; *freed its bytes), or -1 with why
 * ("changed": a folder that is not empty any more; "busy"; "not_allowed"; or the system's words). */
int mc_delete(const mc_item_t *it, uint64_t *freed, char *why, size_t cap);

#endif
