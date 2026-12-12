/* Minion on the PS4: the owner's switches, kept by the helper in /data/ps4upload/minion.json.
 *
 *   enabled  on by default (as PS5Upload's): the pages answer on PS4UPLOAD_MINION_PORT (9133)
 *   lan      off by default: only this PS4's own browser may open the pages; on, other devices on
 *            the home network may too
 *   lang     the app's language ("" for the browser's): the pages' language unless the PS4 picked
 *
 * The app changes them through minion.tile (AVA1 method 152, MgmtText JSON):
 *   {"enabled"?:bool,"lan"?:bool,"lang"?:"de"}
 *     -> {"ok":true,"supported":true,"enabled","lan","lang","port":9133,"running":bool,
 *         "addrs":["192.168.1.50",...]}
 *      | {"ok":false,"err":"bad_request"|"save_failed"}
 * A choice that could not be kept says save_failed and is not applied. */
#ifndef PS4UPLOAD_MINION_CONF_H
#define PS4UPLOAD_MINION_CONF_H

#include <stddef.h>
#include <stdint.h>

#define MINION_CONF_FILE "/data/ps4upload/minion.json"
/* What the pages keep on the PS4 (queue, game folders, network shares, save backups, downloads). */
#define MINION_DATA_DIR "/data/ps4upload/minion"

typedef struct {
    int enabled;
    int lan;
    char lang[8];
} minion_conf_t;

/* The settings now (read from the file once; defaults when there is none or it is unreadable). */
void minion_conf_get(minion_conf_t *out);
/* The minion.tile method (above): 0 with the JSON reply in out, or -1 when it does not fit. */
int minion_tile_rpc(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len);

/* Pure, host-tested: the file's text into c (defaults first; unknown keys ignored). */
void minion_conf_parse(const char *text, size_t n, minion_conf_t *c);
/* c as the file's text: its length, or -1. */
int minion_conf_format(const minion_conf_t *c, char *out, size_t cap);

#ifdef MINION_HOST_TEST
void minion_conf_test_file(const char *path);
#endif

#endif
