/* Starts the helper's real AVA1 server (payload/src/ava1_glue.c) on this computer.
 *
 * ava1_glue.c is built with -Dava1_server_start=ctest_ava1_server_start (build.rs): its server
 * config arrives here, and only the address changes: 127.0.0.1 (no firewall prompt, nothing
 * reachable from the network) on a port the system picks, read back with ctest_port(). The
 * trust store, the data layer, the method table and every handler are the helper's own. */
#include <errno.h>
#include <string.h>

#include "ava1_glue.h"
#include "ava1_server.h"
#include "monocypher.h"

int ctest_ava1_server_start(const ava1_server_cfg_t *cfg);

static int g_pairing_window = -1;

/* The pairing window the next start gets (-1: the helper's own, 300 s). */
void ctest_set_pairing_window(int seconds) { g_pairing_window = seconds; }

/* The address new devices seem to connect from (network order; 0: their own, 127.0.0.1). */
static uint32_t g_admit_ip;
static int (*g_admit)(const uint8_t key[32], const char *peer_name, uint32_t ip);
void ctest_set_admit_ip(uint32_t ip) { g_admit_ip = ip; }
static int admit(const uint8_t key[32], const char *peer_name, uint32_t ip) {
    return g_admit(key, peer_name, g_admit_ip ? g_admit_ip : ip);
}

int ctest_ava1_server_start(const ava1_server_cfg_t *cfg) {
    ava1_server_cfg_t c = *cfg;
    int rc;
    c.port = 0;
    c.bind_loopback = 1;
    if (g_pairing_window >= 0) c.pairing_window_s = (uint32_t)g_pairing_window;
    g_admit = c.admit_new;
    if (g_admit) c.admit_new = admit;
    rc = ava1_server_start(&c);
    crypto_wipe(&c, sizeof c);
    return rc;
}

static int g_stops;

/* node.shutdown's request_stop: counted (the test process keeps running). */
static void on_stop(void) { __atomic_add_fetch(&g_stops, 1, __ATOMIC_SEQ_CST); }

int ctest_stop_requests(void) { return __atomic_load_n(&g_stops, __ATOMIC_SEQ_CST); }

/* The helper as main.c starts it, minus the console's own steps (elevation, takeover, the
 * "still running" port). 0, or the start's negative errno. */
int ctest_helper_start(const char *firmware, int elevated) {
    glue_cfg_t g;
    memset(&g, 0, sizeof g);
    g.instance_id = 0x1234abcd5678ef00ull;
    g.started_at_unix = 1765000000ull;
    g.startup_reason = STARTUP_FRESH;
    g.elevated = elevated;
    if (firmware) {
        strncpy(g.firmware, firmware, sizeof g.firmware - 1);
    }
    g.request_stop = on_stop;
    return ava1_payload_start(&g);
}

uint16_t ctest_port(void) { return ava1_server_port(); }

void ctest_helper_stop(int wait_ms) { ava1_payload_stop(wait_ms); }
