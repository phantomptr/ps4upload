/* Minion on the PS4, on this computer: the helper's page server with every screen, the PS4's own
 * calls answered by stand-ins (no games, no drives, no installer), so the pages, forms, tokens and
 * checks can be opened in a desktop browser at http://127.0.0.1:9133/. Not part of the helper.
 *
 *   make -C payload minion-harness && payload/build/harness/minion_harness   (Ctrl-C ends it)
 *
 * Network shares and downloads are the stubs (nothing leaves this computer). */
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#include "minion_queue.h"
#include "minion_server.h"

static int reply(uint8_t *out, size_t cap, size_t *out_len, const char *t) {
    size_t n = strlen(t);
    if (n >= cap) return -1;
    memcpy(out, t, n);
    *out_len = n;
    return 0;
}

int acc_users_rpc(uint8_t *out, size_t cap, size_t *out_len) {
    return reply(out, cap, out_len, "{\"ok\":true,\"users\":[]}");
}
int apps_lifecycle(const char *b, size_t n, uint8_t *out, size_t cap, size_t *out_len) {
    (void)b, (void)n;
    return reply(out, cap, out_len, "{\"ok\":true,\"running\":false,\"app_id\":0}");
}
int apps_power(const char *b, size_t n, uint8_t *out, size_t cap, size_t *out_len) {
    (void)b, (void)n;
    return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"not_a_ps4\",\"code\":0}");
}
int apps_temps(uint8_t *out, size_t cap, size_t *out_len) {
    return reply(out, cap, out_len, "{\"ok\":true,\"cpu\":52,\"soc\":61,\"cpu_usage_pct\":null}");
}
int ava1_platform_random(uint8_t *buf, size_t n) {
    arc4random_buf(buf, n);
    return 0;
}
int ava1_server_local_rpc_enter(void) { return 0; }
void ava1_server_local_rpc_leave(void) {}
int fan_celsius_ok(long long c) { return c >= 60 && c <= 79; }
int fan_threshold_rpc(const char *b, size_t n, uint8_t *out, size_t cap, size_t *out_len) {
    (void)b, (void)n;
    return reply(out, cap, out_len, "{\"ok\":true,\"celsius\":79}");
}
int install_cancel_rpc(const char *b, size_t n, uint8_t *out, size_t cap, size_t *out_len) {
    (void)b, (void)n;
    return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"not_a_ps4\",\"code\":0}");
}
int install_rpc(const char *b, size_t n, uint8_t *out, size_t cap, size_t *out_len) {
    (void)b, (void)n;
    return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"not_a_ps4\",\"code\":0}");
}
void apps_tick_carry(int busy) { (void)busy; }
int ava1_payload_working(void) { return 0; }
int ava1_recv_settle(const char *path, int all) {
    (void)path, (void)all;
    return 0;
}
int pkg_serve_reads(const char *path) {
    (void)path;
    return 0;
}
int install_pkg_there(const char *tid, int patch) {
    (void)tid, (void)patch;
    return 0;
}
int net_interfaces_rpc(uint8_t *out, size_t cap, size_t *out_len) {
    return reply(out, cap, out_len, "{\"ok\":true,\"interfaces\":[{\"name\":\"lo0\",\"ipv4\":\"127.0.0.1\"}]}");
}
int proc_title_running(const char *tid) {
    (void)tid;
    return 0;
}
void start_trace(const char *s) { fprintf(stderr, "[trace] %s\n", s); }
void start_tracef(const char *fmt, ...) { (void)fmt; }
int usb_eject_rpc(const char *b, size_t n, uint8_t *out, size_t cap, size_t *out_len) {
    (void)b, (void)n;
    return reply(out, cap, out_len, "{\"ok\":false,\"err\":\"not_mounted\",\"code\":0}");
}
int usb_mount_point_ok(const char *p) { return p && !strncmp(p, "/mnt/usb", 8) && p[8] >= '0' && p[8] <= '7' && !p[9]; }

/* Network shares: saved ones are kept (minion_smb.c's host build), but no server is reached. */
#include "minion_smb.h"
static int no_server(char *err, size_t ecap) {
    snprintf(err, ecap, "unreachable");
    return -1;
}
int msmb_discover(const char *host, uint16_t port, const char *user, const char *password, const char *domain,
                  char names[][96], int max, char *err, size_t ecap) {
    (void)host, (void)port, (void)user, (void)password, (void)domain, (void)names, (void)max;
    return no_server(err, ecap);
}
int msmb_list(const char *id, const char *rel, msmb_entry_t *out, int max, int *more, char *err, size_t ecap) {
    (void)id, (void)rel, (void)out, (void)max;
    if (more) *more = 0;
    return no_server(err, ecap);
}
int msmb_stat(const char *id, const char *rel, msmb_entry_t *out, char *err, size_t ecap) {
    (void)id, (void)rel, (void)out;
    return no_server(err, ecap);
}
long msmb_read(const char *id, const char *rel, uint64_t off, void *buf, size_t len, char *err, size_t ecap) {
    (void)id, (void)rel, (void)off, (void)buf, (void)len;
    return no_server(err, ecap);
}
uint32_t msmb_serve_start(const char *id, const char *rel, char *url, size_t ucap, uint64_t *size, char *err,
                          size_t ecap) {
    (void)id, (void)rel, (void)url, (void)ucap, (void)size;
    no_server(err, ecap);
    return 0;
}
void msmb_serve_stop(uint32_t session) { (void)session; }

static volatile sig_atomic_t g_stop;
static void on_sig(int s) {
    (void)s;
    g_stop = 1;
}

int main(void) {
    signal(SIGINT, on_sig);
    signal(SIGTERM, on_sig);
    signal(SIGPIPE, SIG_IGN);
    minion_set_firmware("9.00");
    mq_start();
    if (minion_server_start() != 0) return 1;
    fprintf(stderr, "Minion pages on http://127.0.0.1:9133/ (Ctrl-C ends)\n");
    while (!g_stop) pause();
    minion_server_stop();
    mq_shutdown();
    return 0;
}
