/* Minion on the PS4: the install queue (stub until written). */
#include "minion_queue.h"
#include "minion_page.h"

#include <stdio.h>
#include <string.h>

uint32_t mq_add(const char *src, const char *label, int replace, char *err, size_t ecap) { (void)src; (void)label; (void)replace; snprintf(err, ecap, "failed"); return 0; }
int mq_snapshot(mq_item_t *out, int max, int *paused) { (void)out; (void)max; if (paused) *paused = 0; return 0; }
int mq_get(uint32_t id, mq_item_t *out) { (void)id; (void)out; return 0; }
int mq_act(uint32_t id, const char *act) { (void)id; (void)act; return -1; }
int mq_stop(uint32_t id, char *err, size_t ecap) { (void)id; snprintf(err, ecap, "failed"); return -1; }
void mq_pause(int on) { (void)on; }
int mq_clear(void) { return 0; }
void mq_sig(char out[24]) { snprintf(out, 24, "0"); }
void mq_row_html(mb_t *b, const mpg_t *pg, const mq_item_t *it, int buttons) { (void)b; (void)pg; (void)it; (void)buttons; }
void mq_state_text(const mpg_t *pg, const mq_item_t *it, char *out, size_t cap) { (void)pg; (void)it; if (cap) out[0] = 0; }
int mq_start(void) { return 0; }
void mq_shutdown(void) {}

const mroute_t minion_routes_queue[] = { { 0, "", NULL } };
