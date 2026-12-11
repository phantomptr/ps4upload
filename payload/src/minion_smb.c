/* Minion on the PS4: network shares (stub until written). */
#include "minion_smb.h"

#include <stdio.h>
#include <string.h>

int msmb_shares(msmb_share_t *out, int max) { (void)out; (void)max; return 0; }
int msmb_share_get(const char *id, msmb_share_t *out) { (void)id; (void)out; return 0; }
int msmb_share_save(msmb_share_t *s, const char *password, char *err, size_t ecap) { (void)s; (void)password; snprintf(err, ecap, "failed"); return -1; }
int msmb_share_remove(const char *id) { (void)id; return -1; }
int msmb_discover(const char *host, uint16_t port, const char *user, const char *password, const char *domain, char names[][96], int max, char *err, size_t ecap) { (void)host; (void)port; (void)user; (void)password; (void)domain; (void)names; (void)max; snprintf(err, ecap, "failed"); return -1; }
int msmb_list(const char *id, const char *rel, msmb_entry_t *out, int max, int *more, char *err, size_t ecap) { (void)id; (void)rel; (void)out; (void)max; if (more) *more = 0; snprintf(err, ecap, "failed"); return -1; }
int msmb_stat(const char *id, const char *rel, msmb_entry_t *out, char *err, size_t ecap) { (void)id; (void)rel; (void)out; snprintf(err, ecap, "failed"); return -1; }
long msmb_read(const char *id, const char *rel, uint64_t off, void *buf, size_t len, char *err, size_t ecap) { (void)id; (void)rel; (void)off; (void)buf; (void)len; snprintf(err, ecap, "failed"); return -1; }
int msmb_split(const char *src, char id[9], char *rel, size_t rcap) { (void)src; (void)id; (void)rel; (void)rcap; return -1; }
uint32_t msmb_serve_start(const char *id, const char *rel, char *url, size_t ucap, uint64_t *size, char *err, size_t ecap) { (void)id; (void)rel; (void)url; (void)ucap; (void)size; snprintf(err, ecap, "failed"); return 0; }
void msmb_serve_stop(uint32_t session) { (void)session; }
uint64_t msmb_serve_read(uint32_t session) { (void)session; return 0; }
void msmb_shutdown(void) {}
