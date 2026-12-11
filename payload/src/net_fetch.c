/* Downloads made by the helper (stub until written). */
#include "net_fetch.h"

#include <stdio.h>

int net_fetch_mem(const char *url, size_t max, char **body, size_t *len, const net_fetch_opts_t *o, char *err, size_t ecap) { (void)url; (void)max; (void)o; *body = NULL; *len = 0; snprintf(err, ecap, "failed"); return -1; }
int net_fetch_file(const char *url, const char *path, uint64_t max, const net_fetch_opts_t *o, char *err, size_t ecap) { (void)url; (void)path; (void)max; (void)o; snprintf(err, ecap, "failed"); return -1; }
int net_fetch_split(const char *url, int *tls, char *host, size_t hcap, uint16_t *port, char *path, size_t pcap) { (void)url; (void)tls; (void)host; (void)hcap; (void)port; (void)path; (void)pcap; return -1; }
