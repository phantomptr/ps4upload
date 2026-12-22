/* tailnet_node.c on the host: the tailnet call's ops, settings on disk, start/stop/logout, the status
 * JSON, rest mode, and who is behind a connection from 127.0.0.1. The control server here is a
 * closed local port, so the node runs and retries: it never leaves this computer. The protocol and
 * the forwarder are tested in tailnet/ (make -C tailnet test). */
#include <arpa/inet.h>
#include <errno.h>
#include <netinet/in.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <unistd.h>

#include "json_lite.h"
#include "tailnet_node.h"

static int fails, passes;
#define CHECK(c)                                                                   \
    do {                                                                           \
        if (c) passes++;                                                           \
        else {                                                                     \
            fails++;                                                               \
            fprintf(stderr, "%s:%d: FAIL: %s\n", __FILE__, __LINE__, #c);          \
        }                                                                          \
    } while (0)

static char out[65536];

static int call(const char *body) {
    int n = tailnet_node_call(body, strlen(body), out, sizeof out);
    if (n >= 0) out[n] = 0;
    return n;
}

static int is(const char *key, const char *want) {
    char v[256];
    return json_lite_str(out, strlen(out), key, v, sizeof v) == 1 && !strcmp(v, want);
}

static int boolean(const char *key) {
    int b = -1;
    json_lite_bool(out, strlen(out), key, &b);
    return b;
}

static int has(const char *t) { return strstr(out, t) != NULL; }

static int file_has(const char *path, const char *needle) {
    char buf[2048];
    size_t n;
    FILE *f = fopen(path, "r");
    if (!f) return 0;
    n = fread(buf, 1, sizeof buf - 1, f);
    fclose(f);
    buf[n] = 0;
    return strstr(buf, needle) != NULL;
}

static void ops(const char *dir) {
    char path[512], state[512];
    struct stat st;
    snprintf(path, sizeof path, "%s/settings.json", dir);
    snprintf(state, sizeof state, "%s/tailnet-state.json", dir);

    /* nothing saved: off, the default control server; a start does nothing */
    CHECK(call("") > 0 && boolean("ok") == 1 && boolean("enabled") == 0 && is("state", "off"));
    CHECK(is("control_url", TAILNET_DEFAULT_CONTROL) && is("allow_mode", "listed") && is("allow", ""));
    CHECK(tailnet_node_boot() == 0 && call("") > 0 && is("state", "off"));

    CHECK(call("{\"op\":\"reboot\"}") > 0 && has("unknown_op"));
    CHECK(call("{\"op\":\"enable\",\"control_url\":\"ftp://x\"}") > 0 && has("bad_request"));
    CHECK(call("{\"op\":7}") > 0 && has("bad_request"));
    CHECK(call("not json") > 0 && has("\"ok\":false"));

    /* on, against a closed port */
    CHECK(call("{\"op\":\"enable\",\"control_url\":\"http://127.0.0.1:9\",\"hostname\":\"Den \\\"PS4\\\"\","
               "\"control_addr\":\"127.0.0.1\",\"authkey\":\"tskey-test\"}") > 0);
    CHECK(boolean("ok") == 1 && boolean("enabled") == 1 && !is("state", "off") && is("hostname", "Den \"PS4\""));
    CHECK(file_has(path, "\"enabled\":true") && file_has(path, "http://127.0.0.1:9"));
    CHECK(!file_has(path, "tskey")); /* used once, never stored */
    CHECK(stat(path, &st) == 0 && (st.st_mode & 0777) == 0600);
    CHECK(stat(state, &st) == 0 && (st.st_mode & 077) == 0); /* the keys: this user's only */
    CHECK(has("\"peers\":[]") && has("\"serving\":{\"udp_flows\":0,\"tcp_conns\":0}"));

    /* off keeps the sign-in; a restart keeps on and off as they were; sign out forgets the keys */
    CHECK(call("{\"op\":\"disable\"}") > 0 && boolean("enabled") == 0 && is("state", "off"));
    CHECK(access(state, F_OK) == 0 && boolean("signed_in") == 1);
    CHECK(call("{\"op\":\"enable\"}") > 0 && boolean("enabled") == 1);
    tailnet_node_shutdown();
    tailnet_node_set_dir(dir);
    CHECK(tailnet_node_boot() == 0 && call("") > 0 && !is("state", "off"));
    CHECK(call("{\"op\":\"logout\"}") > 0 && boolean("enabled") == 0 && access(state, F_OK) != 0);

    /* starts and stops, some meeting the node's own connection error */
    {
        int i;
        for (i = 0; i < 40; i++) {
            CHECK(call("{\"op\":\"enable\"}") > 0 && boolean("enabled") == 1);
            usleep((useconds_t)(i % 20) * 200);
            CHECK(call("{\"op\":\"disable\"}") > 0 && boolean("enabled") == 0);
        }
    }

    /* the list of devices */
    CHECK(call("{\"op\":\"allow_add\",\"ip\":\"100.64.0.7\"}") > 0 && is("allow", "100.64.0.7"));
    CHECK(tailnet_node_allows(0x64400007u) && !tailnet_node_allows(0x64400008u));
    CHECK(call("{\"op\":\"allow_add\",\"ip\":\"192.168.1.2\"}") > 0 && has("bad_request"));
    CHECK(call("{\"op\":\"allow\",\"allow_mode\":\"all\",\"allow\":\"\"}") > 0 && is("allow_mode", "all"));
    CHECK(tailnet_node_allows(0x64400008u));
    CHECK(call("{\"op\":\"allow\",\"allow_mode\":\"listed\",\"allow\":\"100.64.0.9\"}") > 0 && !tailnet_node_allows(0x64400007u));

    /* never the helper's own console-only ports */
    CHECK(call("{\"op\":\"ports\",\"extra_ports\":\"9131\"}") > 0 && has("reserved_port"));
    CHECK(call("{\"op\":\"ports\",\"extra_ports\":\"9132\"}") > 0 && has("reserved_port"));
    CHECK(call("{\"op\":\"ports\",\"extra_ports\":\"9133\"}") > 0 && has("reserved_port"));
    CHECK(call("{\"op\":\"ports\",\"extra_ports\":\"9134\"}") > 0 && has("reserved_port"));
    CHECK(call("{\"op\":\"ports\",\"extra_ports\":\"2121\"}") > 0 && has("\"list\":\"2121\""));
    CHECK(call("{\"op\":\"ports\",\"extra_ports\":\"\"}") > 0 && has("\"on\":false"));
}

/* Rest mode: asking for rest pauses; a wake, or no rest within a few minutes, resumes. */
static void rest(void) {
    CHECK(call("{\"op\":\"enable\"}") > 0);
    tailnet_node_tick_at(0, 0, 1000);
    CHECK(!tailnet_node_paused());
    tailnet_node_tick_at(0, 1001, 1001);
    CHECK(tailnet_node_paused());
    tailnet_node_tick_at(0, 1001, 1010);
    CHECK(tailnet_node_paused());
    tailnet_node_tick_at(1, 0, 9000); /* woke */
    CHECK(!tailnet_node_paused());
    tailnet_node_tick_at(1, 9100, 9100); /* asked again, and the PS4 stayed on */
    CHECK(tailnet_node_paused());
    tailnet_node_tick_at(1, 9100, 9300);
    CHECK(!tailnet_node_paused());
    tailnet_node_tick_at(1, 9100, 9301); /* the same request does not pause it again */
    CHECK(!tailnet_node_paused());
    CHECK(call("{\"op\":\"disable\"}") > 0);
}

/* The AVA1 server sees the peer behind a forwarded connection, and the console's own as they are. */
static void behind(void) {
    struct sockaddr_in a, me, from;
    socklen_t al = sizeof a;
    int l = socket(AF_INET, SOCK_STREAM, 0), pass;
    const uint32_t peer = 0x64650203u; /* 100.101.2.3 */
    memset(&a, 0, sizeof a);
    a.sin_family = AF_INET;
    a.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    CHECK(bind(l, (struct sockaddr *)&a, sizeof a) == 0 && listen(l, 4) == 0);
    CHECK(getsockname(l, (struct sockaddr *)&a, &al) == 0);
    for (pass = 0; pass < 2; pass++) {
        int c = socket(AF_INET, SOCK_STREAM, 0), s;
        unsigned fl = sizeof from;
        al = sizeof me;
        memset(&me, 0, sizeof me);
        me.sin_family = AF_INET;
        me.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
        CHECK(bind(c, (struct sockaddr *)&me, sizeof me) == 0 && getsockname(c, (struct sockaddr *)&me, &al) == 0);
        if (pass == 0) tailnet_node_test_dial(ntohs(me.sin_port), peer);
        CHECK(connect(c, (struct sockaddr *)&a, sizeof a) == 0);
        memset(&from, 0, sizeof from);
        s = tailnet_node_accept(l, (struct sockaddr *)&from, &fl);
        CHECK(s >= 0 && from.sin_port == me.sin_port);
        CHECK(from.sin_addr.s_addr == (pass == 0 ? htonl(peer) : htonl(INADDR_LOOPBACK)));
        close(c);
        close(s);
    }
    close(l);
    CHECK(tailnet_node_let_in(htonl(peer)));
    CHECK(!tailnet_node_let_in(htonl(peer + 1)) && !tailnet_node_let_in(htonl(INADDR_LOOPBACK)) && !tailnet_node_let_in(0));
    /* a port used again is its new owner's */
    tailnet_node_test_dial(4000, peer);
    tailnet_node_test_dial(4000, peer + 5);
    CHECK(tailnet_node_peer_at(4000) == peer + 5 && tailnet_node_peer_at(4001) == 0);
}

int main(void) {
    const char *base = getenv("TMPDIR");
    char dir[400], cmd[440];
    snprintf(dir, sizeof dir, "%s/ps4u-tailnet-node-XXXXXX", base && base[0] ? base : "/tmp");
    if (!mkdtemp(dir)) return 2;
    tailnet_node_set_dir(dir);
    ops(dir);
    rest();
    behind();
    tailnet_node_shutdown();
    snprintf(cmd, sizeof cmd, "rm -rf '%s'", dir);
    if (system(cmd) != 0) fails++;
    printf("tailnet_node_selftest: %d passed, %d failed\n", passes, fails);
    return fails ? 1 : 0;
}
