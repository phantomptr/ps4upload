/* Minion on the PS4: Games (stub until written). */
#include "minion_games.h"
#include "minion_page.h"

#include <string.h>

int mg_list(mg_game_t *out, int max) { (void)out; (void)max; return 0; }
int mg_find(const char *title_id, mg_game_t *out) { (void)title_id; (void)out; return 0; }
int mg_icon_path(const char *title_id, char *out, size_t cap) { (void)title_id; if (cap) out[0] = 0; return 0; }
int mg_sfo_field(const uint8_t *sfo, size_t n, const char *key, char *out, size_t cap) { (void)sfo; (void)n; (void)key; if (cap) out[0] = 0; return 0; }
int mg_title_id_ok(const char *t) { (void)t; return 0; }
int mg_version_cmp(const char *a, const char *b) { return strcmp(a, b); }

const mroute_t minion_routes_games[] = { { 0, "", NULL } };
