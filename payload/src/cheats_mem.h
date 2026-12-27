/* Cheats in the running game (MgmtText JSON; cheats_mem.c). The engine reads the cheat files and
 * checks the game's version; the helper only changes the bytes, and only in the game that is in
 * front now.
 *
 *   cheats.status (109) {} -> {"ok":true,"supported":b,"why":"","game_running":b,"game_title_id":"CUSA12345",
 *                              "game_pid":n}   (the process table and the app in front: no memory is read)
 *   cheats.toggle (106) {"title_id":"CUSA12345","pid":n,"on":0|1,"w":"<loc>;<loc>;..."}
 *       loc: a:<hex address>:<on hex>:<off hex>        an address in the game
 *            <n>:<hex offset>:<on hex>:<off hex>       from where module n is loaded (0: the game's
 *                                                      own program, eboot.bin)
 *     -> {"ok":true,"changed":n}                       (n 0: it was that way already; off: or
 *                                                       nothing of the cheat is in the game)
 *      | {"ok":false,"err":e,"at":i}                   nothing is left changed, but for write_lost:
 *          bad_request    not a request this takes (at: the location, from 1)
 *          not_supported  this PS4's kernel calls are not there
 *          no_game        no game is in front (any more)
 *          other_game     another game is, or the game was started again since
 *          not_ready      the game's code is not loaded yet: worth trying again
 *          unreadable     a location cannot be read
 *          mismatch       a location holds neither the cheat's bytes nor the original ones
 *          write_failed   a write did not take; what was written is put back
 *          write_lost     the same, and something could not be put back: restart the game
 *
 * All or nothing: every location is read first and must hold the cheat's or the original bytes;
 * every write is read back; a failed one puts the earlier ones back. The game keeps running
 * meanwhile, so code caves are written before the jumps into them, and after them when turning
 * off. The calls are behind an ops table (host test: tests/cheats_mem_selftest.c). */
#ifndef PS4UPLOAD_CHEATS_MEM_H
#define PS4UPLOAD_CHEATS_MEM_H

#include <stddef.h>
#include <stdint.h>

#define CM_LOCS_MAX 512
#define CM_BYTES_MAX 256
#define CM_BODY_MAX (56u * 1024u)
/* Where a PS4 program is loaded, for when the module list does not say. */
#define CM_PS4_EXE_BASE 0x400000ULL

typedef struct {
    int pid;
    char title[16];
} cm_game_t;

typedef struct {
    /* 1 when the calls below are there, else 0 with *why. */
    int (*supported)(const char **why);
    /* The game in front: 1, 0 when none is, -1 when the PS4 did not say. */
    int (*game)(cm_game_t *g);
    /* Where module `handle` of the game is loaded; 0 when it is not known. */
    uint64_t (*base)(int pid, uint32_t handle);
    /* 0 when all `len` bytes were read / written. */
    int (*read)(int pid, uint64_t addr, uint8_t *out, size_t len);
    int (*write)(int pid, uint64_t addr, const uint8_t *b, size_t len);
    /* Before the first write of a request, for the log. */
    void (*writing)(const cm_game_t *g, int locs, int on);
} cm_ops_t;

int cheats_mem_status(const cm_ops_t *ops, char *out, size_t cap, size_t *out_len);
int cheats_mem_toggle(const cm_ops_t *ops, const char *body, size_t len, char *out, size_t cap, size_t *out_len);

/* The two methods on the console; 0, or -1 when the reply does not fit. */
int cheats_status_rpc(uint8_t *out, size_t cap, size_t *out_len);
int cheats_toggle_rpc(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len);

#endif
