/* The helper's tailnet node: settings on /data, lifecycle, and the tailnet.* call.
 * The protocol, the data plane and the forwarder are tailnet/ (one C core shared with
 * the engine); this file only decides when it runs and with what. See tailnet_node.h. */
#include "tailnet_node.h"

#include <errno.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <fcntl.h>
#include <netinet/in.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>

#include "config.h"
#include "json_lite.h"
#include "tailnet.h"
#include "wake.h"

/* The allow-list. The core accepts nothing else from the tailnet. Plain splices (flags 0): the
 * helper and Remote Play take a tailnet peer as they take a LAN one. */
static const tn_serve SERVE[] = {
    {6, 9295, 0, 0},  /* Remote Play session (TCP) */
    {17, 9295, 0, 0}, /* Remote Play pairing search, SRC3/RES3 (UDP) */
    {17, 9296, 0, 0}, /* Remote Play stream (UDP) */
    {17, 987, 0, 0},  /* Remote Play discovery (UDP) */
    {6, PS4UPLOAD_AVA1_PORT, 0, 0}, /* the helper (AVA1, TCP) */
};

#define ALLOW_MAX 32

/* "Also reach these ports on the PS4 over Tailscale" (off by default): more TCP ports, forwarded
 * by the core (tn_set_extra_ports) through the same gate as SERVE (the tailnet ACL and the device
 * list). Never these: the helper's own console-only ports, whose callers are trusted because they
 * can only come from the console itself (the forwarder's connections arrive from 127.0.0.1). */
static const uint16_t EXTRA_RESERVED[] = {
    PS4UPLOAD_LIFE_PORT,    /* the "still running" port */
    PS4UPLOAD_APP_API_PORT, /* PS4Upload Play's app API (app_api.h) */
    PS4UPLOAD_MINION_PORT,  /* Minion's pages: only this PS4's unless "other devices" is on */
    PS4UPLOAD_MINION_SERVE_PORT, /* a share's package for the PS4's installer (minion_smb.c) */
};
#define EXTRA_FTP_PORT 2121    /* the console's usual FTP server (ftpsrv) */
#define EXTRA_LIST_PORTS 1024  /* ports a list may name in all; more: "All TCP ports" */
#define EXTRA_LIST_MAX (TN_EXTRA_RANGES_MAX * 12 + 8)
_Static_assert(sizeof EXTRA_RESERVED / sizeof EXTRA_RESERVED[0] <= TN_EXTRA_RESERVED_MAX, "reserved ports fit");

typedef struct {
    int enabled;
    char control_url[256];
    char hostname[64];
    char control_addr[64];
    /* Which tailnet devices may reach the PS4: 1 every one the tailnet allows (an explicit
     * opt-in), 0 only `allow` (the default: the devices the app added, and the ones the user
     * ticked). Settings saved before the list existed (12.0.0) read as listed with nobody on
     * it: each PS4Upload app adds itself when it next talks to the PS4 at home. The list is never
     * started from the whole tailnet. */
    int allow_all;
    uint32_t allow[ALLOW_MAX];
    int n_allow;
    /* DERP relay addresses the app resolved for relays the DERP map names only by HostName (the
     * console has no DNS). Saved, so a relay still works after a restart with the app away. */
    tn_host_addr derp[TN_DERP_ADDRS_MAX];
    int n_derp;
    /* More ports (EXTRA_RESERVED above): the user's list, "All TCP ports", and the FTP passive
     * helper for EXTRA_FTP_PORT (which also turns that port on). All off by default. */
    tn_port_range extra[TN_EXTRA_RANGES_MAX];
    int n_extra;
    int extra_all;
    int ftp_pasv;
    /* "Extra public address" (off by default): addresses on a server the user controls whose
     * UDP port they forward to this PS4's tailnet UDP port (41641 unless taken), announced as more
     * direct-path candidates for a home router that allows none. IPv4 literals only: the console has
     * no DNS, and the node's UDP socket is IPv4. */
    tn_ep4 xeps[TN_EXTRA_EPS_MAX];
    int n_xeps;
} tn_settings;

#define XEPS_LIST_MAX (TN_EXTRA_EPS_MAX * 22 + 8)

/* "host=a.b.c.d,…": up to TN_DERP_ADDRS_MAX entries. */
#define DERP_LIST_MAX (TN_DERP_ADDRS_MAX * (TN_HOST_MAX + 17) + 8)

static pthread_mutex_t g_mu = PTHREAD_MUTEX_INITIALIZER;
static char g_dir[256] = TAILNET_NODE_DIR;
static tn_settings g_set;
static int g_loaded;
static tn_ctx *g_ctx;
/* The node's last error and warning, under their own lock: the node's thread sets them from
 * on_event, and stopping it (tn_destroy joins that thread) happens with g_mu held, so taking
 * g_mu in on_event would deadlock a stop that meets an error. Order: g_mu, then g_msg_mu. */
static pthread_mutex_t g_msg_mu = PTHREAD_MUTEX_INITIALIZER;
static char g_last_error[160];
static char g_warning[200];
/* Devices the list turned away that the user chose to ignore (op blocked_ignore), under g_mu.
 * In memory only: after a restart a device that tries again is shown again. */
#define IGNORED_MAX TN_DENIED_MAX
static uint32_t g_ignored[IGNORED_MAX];
static int g_n_ignored, g_next_ignored;
/* A rest was asked for and has not ended (tailnet_node_tick): the node keeps its keys and settings
 * but holds no sockets (tn_pause). Under g_mu; a node started meanwhile starts paused. */
static int g_paused;
static int g_tick_have;
static unsigned g_tick_wakes;
static int64_t g_tick_asked_s; /* the rest request that paused it */

/* ---- who is behind a connection from 127.0.0.1 ---- */

/* The forwarder's latest local ports, newest over oldest; more than the connections it can be
 * opening at once. Its own lock: the AVA1 server's accept loop and the node's data plane take it,
 * and neither may wait for a start or stop (g_mu). */
#define DIALS 64
static pthread_mutex_t g_dial_mu = PTHREAD_MUTEX_INITIALIZER;
static struct {
    uint16_t port;
    uint32_t ip; /* host order; 0 = none */
} g_dials[DIALS];
static unsigned g_next_dial;

void tailnet_node_test_dial(uint16_t from_port, uint32_t peer_ip) {
    unsigned i;
    pthread_mutex_lock(&g_dial_mu);
    for (i = 0; i < DIALS; i++)
        if (g_dials[i].port == from_port) g_dials[i].ip = 0; /* a port used again is its new owner's */
    g_dials[g_next_dial].port = from_port;
    g_dials[g_next_dial].ip = peer_ip;
    g_next_dial = (g_next_dial + 1) % DIALS;
    pthread_mutex_unlock(&g_dial_mu);
}

static void on_dial(void *user, uint16_t from_port, uint32_t peer_ip, uint16_t local_port) {
    (void)user;
    (void)local_port;
    tailnet_node_test_dial(from_port, peer_ip);
}

uint32_t tailnet_node_peer_at(uint16_t from_port) {
    uint32_t ip = 0;
    unsigned i;
    pthread_mutex_lock(&g_dial_mu);
    for (i = 0; i < DIALS; i++)
        if (g_dials[i].ip && g_dials[i].port == from_port) ip = g_dials[i].ip;
    pthread_mutex_unlock(&g_dial_mu);
    return ip;
}

int tailnet_node_let_in(uint32_t ip_net) {
    uint32_t ip = ntohl(ip_net);
    int found = 0;
    unsigned i;
    pthread_mutex_lock(&g_dial_mu);
    for (i = 0; i < DIALS; i++) found |= g_dials[i].ip && g_dials[i].ip == ip;
    pthread_mutex_unlock(&g_dial_mu);
    return found;
}

int tailnet_node_accept(int fd, struct sockaddr *sa, unsigned *len) {
    struct sockaddr_in a;
    socklen_t al = sizeof a;
    int c;
    memset(&a, 0, sizeof a);
    c = accept(fd, (struct sockaddr *)&a, &al);
    if (c < 0) return c;
    if (a.sin_family == AF_INET && a.sin_addr.s_addr == htonl(INADDR_LOOPBACK)) {
        uint32_t ip = tailnet_node_peer_at(ntohs(a.sin_port));
        if (ip) a.sin_addr.s_addr = htonl(ip);
    }
    if (sa && len) {
        memcpy(sa, &a, *len < sizeof a ? *len : sizeof a);
        *len = sizeof a;
    }
    return c;
}

/* ---- small helpers ---- */

/* A string as the inside of a JSON string: `"` and `\\` backslashed, anything not plain ASCII '?'
 * (names here are DNS labels and the core's own words). Cut at cap, always ended. */
static void json_escape_into(const char *src, char *dst, size_t cap) {
    size_t n = 0;
    for (; *src && n + 3 < cap; src++) {
        unsigned char ch = (unsigned char)*src;
        if (ch == '"' || ch == '\\') dst[n++] = '\\';
        dst[n++] = ch < 0x20 || ch > 0x7e ? '?' : (char)ch;
    }
    dst[n] = 0;
}

/* Replace `path` with these bytes through the sibling `tmp` (a crash leaves the old file or the new
 * one, never a short one). 0 on success. */
static int atomic_file_write(const char *path, const char *tmp, const void *data, size_t n, mode_t mode) {
    int fd = open(tmp, O_WRONLY | O_CREAT | O_TRUNC | O_NOFOLLOW, mode), rc = 0;
    size_t off = 0;
    if (fd < 0) return -1;
    while (off < n) {
        ssize_t w = write(fd, (const char *)data + off, n - off);
        if (w < 0 && errno == EINTR) continue;
        if (w <= 0) {
            rc = -1;
            break;
        }
        off += (size_t)w;
    }
    if (rc == 0 && fsync(fd) != 0) rc = -1;
    if (close(fd) != 0) rc = -1;
    if (rc == 0 && rename(tmp, path) != 0) rc = -1;
    if (rc != 0) (void)unlink(tmp);
    return rc;
}

void tailnet_node_set_dir(const char *dir) {
    snprintf(g_dir, sizeof g_dir, "%s", dir);
    g_loaded = 0;
}

static void path_of(char *out, size_t cap, const char *name) { snprintf(out, cap, "%s/%s", g_dir, name); }

/* "100.64.0.1" -> host order, 0 when not an IPv4 in 100.64.0.0/10. */
static uint32_t parse_tailnet_ip(const char *s, size_t n) {
    uint32_t v = 0, part = 0;
    int dots = 0, digits = 0;
    for (size_t i = 0; i < n; i++) {
        char ch = s[i];
        if (ch >= '0' && ch <= '9') {
            part = part * 10 + (uint32_t)(ch - '0');
            if (++digits > 3 || part > 255) return 0;
        } else if (ch == '.') {
            if (!digits || ++dots > 3) return 0;
            v = v << 8 | part;
            part = 0;
            digits = 0;
        } else {
            return 0;
        }
    }
    if (dots != 3 || !digits) return 0;
    v = v << 8 | part;
    return (v >> 22) == (100u << 2 | 1u) ? v : 0; /* 100.64.0.0/10 */
}

/* A comma-separated list of tailnet IPs into the settings; -1 on a bad entry or too many. */
static int parse_allow(const char *list, tn_settings *s) {
    int n = 0;
    const char *p = list;
    while (*p) {
        while (*p == ' ' || *p == ',') p++;
        if (!*p) break;
        const char *e = p;
        while (*e && *e != ',' && *e != ' ') e++;
        uint32_t ip = parse_tailnet_ip(p, (size_t)(e - p));
        int dup = 0;
        for (int i = 0; i < n; i++) dup |= s->allow[i] == ip;
        if (!ip || (!dup && n >= ALLOW_MAX)) return -1;
        if (!dup) s->allow[n++] = ip;
        p = e;
    }
    s->n_allow = n;
    return 0;
}

/* A DNS host name: letters, digits, '-', '_' and '.', 1 to TN_HOST_MAX - 1 characters. */
static int host_ok(const char *s, size_t n) {
    if (!n || n >= TN_HOST_MAX) return 0;
    for (size_t i = 0; i < n; i++) {
        char ch = s[i];
        if (!((ch >= 'a' && ch <= 'z') || (ch >= 'A' && ch <= 'Z') || (ch >= '0' && ch <= '9') || ch == '-' ||
              ch == '_' || ch == '.'))
            return 0;
    }
    return 1;
}

/* "a.b.c.d" -> host order, 0 when not an IPv4 address (or 0.0.0.0). */
static uint32_t parse_ip4(const char *s, size_t n) {
    uint32_t v = 0, part = 0;
    int dots = 0, digits = 0;
    for (size_t i = 0; i < n; i++) {
        char ch = s[i];
        if (ch >= '0' && ch <= '9') {
            part = part * 10 + (uint32_t)(ch - '0');
            if (++digits > 3 || part > 255) return 0;
        } else if (ch == '.') {
            if (!digits || ++dots > 3) return 0;
            v = v << 8 | part;
            part = 0;
            digits = 0;
        } else {
            return 0;
        }
    }
    if (dots != 3 || !digits) return 0;
    return v << 8 | part;
}

/* "host=a.b.c.d,…" into the settings; -1 on a bad entry or too many (nothing changed). A name
 * listed twice keeps its last address. */
static int parse_derp(const char *list, tn_settings *s) {
    tn_host_addr tmp[TN_DERP_ADDRS_MAX];
    int n = 0;
    const char *p = list;
    while (*p) {
        while (*p == ' ' || *p == ',') p++;
        if (!*p) break;
        const char *e = p;
        while (*e && *e != ',' && *e != ' ') e++;
        const char *eq = memchr(p, '=', (size_t)(e - p));
        if (!eq || !host_ok(p, (size_t)(eq - p))) return -1;
        uint32_t ip = parse_ip4(eq + 1, (size_t)(e - eq - 1));
        if (!ip) return -1;
        int at = -1;
        for (int i = 0; i < n; i++)
            if (strlen(tmp[i].host) == (size_t)(eq - p) && !strncmp(tmp[i].host, p, (size_t)(eq - p))) at = i;
        if (at < 0) {
            if (n >= TN_DERP_ADDRS_MAX) return -1;
            at = n++;
            memset(&tmp[at], 0, sizeof tmp[at]);
            memcpy(tmp[at].host, p, (size_t)(eq - p));
        }
        tmp[at].ip = ip;
        p = e;
    }
    memset(s->derp, 0, sizeof s->derp);
    memcpy(s->derp, tmp, (size_t)n * sizeof tmp[0]);
    s->n_derp = n;
    return 0;
}

/* "host=a.b.c.d,…" of the saved relay addresses. */
static void derp_str(char *out, size_t cap) {
    size_t len = 0;
    char ip[16];
    out[0] = 0;
    for (int i = 0; i < g_set.n_derp; i++) {
        int k = snprintf(out + len, cap - len, "%s%s=%s", i ? "," : "", g_set.derp[i].host,
                         tn_ip4_str(g_set.derp[i].ip, ip));
        if (k < 0 || (size_t)k >= cap - len) break;
        len += (size_t)k;
    }
}

static int extra_reserved(unsigned port) {
    for (size_t i = 0; i < sizeof EXTRA_RESERVED / sizeof EXTRA_RESERVED[0]; i++)
        if (EXTRA_RESERVED[i] == port) return 1;
    return 0;
}

/* "2121, 8084 744,2122-2130": ports and ranges, by commas or spaces, into the settings (in the
 * order given, repeats dropped). -1 with *err set on a bad entry ("bad_ports"), a port of the
 * helper's own that is never forwarded ("reserved_port"; a range around one is fine, the port
 * itself is skipped), or too many ("too_many_ports": more than TN_EXTRA_RANGES_MAX entries or
 * EXTRA_LIST_PORTS ports); nothing changed then. Empty: no list. */
static int parse_extra(const char *list, tn_settings *s, const char **err) {
    tn_port_range tmp[TN_EXTRA_RANGES_MAX];
    int n = 0;
    unsigned total = 0;
    const char *p = list;
    while (*p) {
        while (*p == ' ' || *p == ',') p++;
        if (!*p) break;
        unsigned v[2] = {0, 0};
        int k = 0, digits = 0;
        for (; *p && *p != ' ' && *p != ','; p++) {
            if (*p >= '0' && *p <= '9' && digits < 5) {
                v[k] = v[k] * 10 + (unsigned)(*p - '0');
                digits++;
            } else if (*p == '-' && k == 0 && digits) {
                k = 1;
                digits = 0;
            } else {
                *err = "bad_ports";
                return -1;
            }
        }
        if (!digits) {
            *err = "bad_ports";
            return -1;
        }
        unsigned lo = v[0], hi = k ? v[1] : v[0];
        if (!lo || hi > 65535 || hi < lo) {
            *err = "bad_ports";
            return -1;
        }
        if (lo == hi && extra_reserved(lo)) {
            *err = "reserved_port";
            return -1;
        }
        int dup = 0;
        for (int i = 0; i < n; i++) dup |= tmp[i].lo == lo && tmp[i].hi == hi;
        if (dup) continue;
        total += hi - lo + 1;
        if (n >= TN_EXTRA_RANGES_MAX || total > EXTRA_LIST_PORTS) {
            *err = "too_many_ports";
            return -1;
        }
        tmp[n].lo = (uint16_t)lo;
        tmp[n].hi = (uint16_t)hi;
        n++;
    }
    memcpy(s->extra, tmp, (size_t)n * sizeof tmp[0]);
    s->n_extra = n;
    return 0;
}

/* "2121,8084,2122-2130" of the saved list. */
static void extra_str(const tn_settings *s, char *out, size_t cap) {
    size_t len = 0;
    out[0] = 0;
    for (int i = 0; i < s->n_extra; i++) {
        int k = s->extra[i].lo == s->extra[i].hi
                    ? snprintf(out + len, cap - len, "%s%u", i ? "," : "", (unsigned)s->extra[i].lo)
                    : snprintf(out + len, cap - len, "%s%u-%u", i ? "," : "", (unsigned)s->extra[i].lo,
                               (unsigned)s->extra[i].hi);
        if (k < 0 || (size_t)k >= cap - len) break;
        len += (size_t)k;
    }
}

static int extra_on(const tn_settings *s) { return s->extra_all || s->n_extra > 0 || s->ftp_pasv; }

/* "a.b.c.d:p,…" of the saved extra public addresses. */
static void xeps_str(const tn_settings *s, char *out, size_t cap) {
    size_t len = 0;
    char ip[16];
    out[0] = 0;
    for (int i = 0; i < s->n_xeps; i++) {
        int k = snprintf(out + len, cap - len, "%s%s:%u", i ? "," : "", tn_ip4_str(s->xeps[i].ip, ip),
                         (unsigned)s->xeps[i].port);
        if (k < 0 || (size_t)k >= cap - len) break;
        len += (size_t)k;
    }
}

/* The user's list into the settings; -1 with *err (tn_parse_extra_endpoints' codes) and nothing
 * changed on a bad one. */
static int parse_xeps(const char *list, tn_settings *s, const char **err) {
    tn_ep4 v[TN_EXTRA_EPS_MAX];
    int n = tn_parse_extra_endpoints(list, v, TN_EXTRA_EPS_MAX, err);
    if (n < 0) return -1;
    memset(s->xeps, 0, sizeof s->xeps);
    memcpy(s->xeps, v, (size_t)n * sizeof v[0]);
    s->n_xeps = n;
    return 0;
}

static void push_allow_locked(void);
static void push_derp_locked(void);
static void push_extra_locked(void);
static void push_xeps_locked(void);

static void load_settings(void) {
    /* As large as save_settings writes (a full allow list and a long address pass 1 KiB, and a
     * cut file read as an empty allow list: every device blocked). */
    char path[320], buf[4096 + 64];
    if (g_loaded) return;
    g_loaded = 1;
    memset(&g_set, 0, sizeof g_set);
    snprintf(g_set.control_url, sizeof g_set.control_url, "%s", TAILNET_DEFAULT_CONTROL);
    path_of(path, sizeof path, "settings.json");
    FILE *f = fopen(path, "r");
    if (!f) return; /* never set up: the list starts empty (allow_all 0) */
    size_t n = fread(buf, 1, sizeof buf - 1, f);
    fclose(f);
    buf[n] = 0;
    int b = 0;
    if (json_lite_bool(buf, n, "enabled", &b) == 1) g_set.enabled = b;
    char url[256];
    if (json_lite_str(buf, n, "control_url", url, sizeof url) == 1 && url[0]) snprintf(g_set.control_url, sizeof g_set.control_url, "%s", url);
    (void)json_lite_str(buf, n, "hostname", g_set.hostname, sizeof g_set.hostname);
    (void)json_lite_str(buf, n, "control_addr", g_set.control_addr, sizeof g_set.control_addr);
    char mode[16], list[ALLOW_MAX * 16 + 8];
    /* No allow_mode (12.0.0 settings): listed, nobody yet. */
    if (json_lite_str(buf, n, "allow_mode", mode, sizeof mode) == 1) g_set.allow_all = !strcmp(mode, "all");
    if (json_lite_str(buf, n, "allow", list, sizeof list) == 1) {
        tn_settings tmp = g_set;
        if (parse_allow(list, &tmp) == 0) g_set = tmp;
    }
    char derp[DERP_LIST_MAX];
    if (json_lite_str(buf, n, "derp_addrs", derp, sizeof derp) == 1) (void)parse_derp(derp, &g_set);
    char extra[EXTRA_LIST_MAX];
    const char *perr = NULL;
    if (json_lite_str(buf, n, "extra_ports", extra, sizeof extra) == 1) (void)parse_extra(extra, &g_set, &perr);
    if (json_lite_bool(buf, n, "all_ports", &b) == 1) g_set.extra_all = b;
    if (json_lite_bool(buf, n, "ftp_pasv", &b) == 1) g_set.ftp_pasv = b;
    char xeps[XEPS_LIST_MAX];
    if (json_lite_str(buf, n, "extra_endpoints", xeps, sizeof xeps) == 1) (void)parse_xeps(xeps, &g_set, &perr);
}

/* "a.b.c.d,…" of the saved list. */
static void allow_str(char *out, size_t cap) {
    size_t len = 0;
    char ip[16];
    out[0] = 0;
    for (int i = 0; i < g_set.n_allow; i++) {
        int k = snprintf(out + len, cap - len, "%s%s", i ? "," : "", tn_ip4_str(g_set.allow[i], ip));
        if (k < 0 || (size_t)k >= cap - len) break;
        len += (size_t)k;
    }
}

static int save_settings(void) {
    char path[320], tmp[330], url[300], host[100], addr[80], list[ALLOW_MAX * 16 + 8], derp[DERP_LIST_MAX],
        extra[EXTRA_LIST_MAX], xeps[XEPS_LIST_MAX], buf[4096];
    mkdir(g_dir, 0700);
    path_of(path, sizeof path, "settings.json");
    snprintf(tmp, sizeof tmp, "%s.tmp", path);
    json_escape_into(g_set.control_url, url, sizeof url);
    json_escape_into(g_set.hostname, host, sizeof host);
    json_escape_into(g_set.control_addr, addr, sizeof addr);
    allow_str(list, sizeof list);
    derp_str(derp, sizeof derp); /* names and IPv4s only (parse_derp): nothing to escape */
    extra_str(&g_set, extra, sizeof extra); /* digits, '-' and ',' only */
    xeps_str(&g_set, xeps, sizeof xeps);    /* digits, '.', ':' and ',' only */
    int n = snprintf(buf, sizeof buf,
                     "{\"enabled\":%s,\"control_url\":\"%s\",\"hostname\":\"%s\",\"control_addr\":\"%s\","
                     "\"allow_mode\":\"%s\",\"allow\":\"%s\",\"derp_addrs\":\"%s\",\"extra_ports\":\"%s\","
                     "\"all_ports\":%s,\"ftp_pasv\":%s,\"extra_endpoints\":\"%s\"}\n",
                     g_set.enabled ? "true" : "false", url, host, addr, g_set.allow_all ? "all" : "listed", list, derp,
                     extra, g_set.extra_all ? "true" : "false", g_set.ftp_pasv ? "true" : "false", xeps);
    if (n <= 0 || (size_t)n >= sizeof buf) return -1;
    return atomic_file_write(path, tmp, buf, (size_t)n, 0600);
}

/* The node's lines in stderr.log, at most LOG_BURST per minute (a failing network must not fill
 * /data); what was dropped is counted on the next line that gets through. Called from the node's
 * two threads. */
#define LOG_BURST 40
static pthread_mutex_t g_log_mu = PTHREAD_MUTEX_INITIALIZER;
static int64_t g_log_window_s;
static unsigned g_log_n, g_log_dropped;

static int log_allowed(void) {
    struct timespec ts;
    int64_t now = clock_gettime(CLOCK_MONOTONIC, &ts) == 0 ? (int64_t)ts.tv_sec : 0;
    int ok;
    unsigned dropped = 0;
    pthread_mutex_lock(&g_log_mu);
    if (now - g_log_window_s >= 60 || now < g_log_window_s) {
        g_log_window_s = now;
        g_log_n = 0;
        dropped = g_log_dropped;
        g_log_dropped = 0;
    }
    ok = g_log_n < LOG_BURST;
    if (ok) g_log_n++;
    else g_log_dropped++;
    pthread_mutex_unlock(&g_log_mu);
    if (dropped) fprintf(stderr, "[tailnet] (%u lines not logged in the last minute)\n", dropped);
    return ok;
}

static void on_event(void *user, const tn_event *ev) {
    (void)user;
    /* Every line but state changes, sign-in and the network going away or coming back goes through
     * the limit; those are rare. */
    if (ev->type != TN_EV_STATE && ev->type != TN_EV_LOGIN_URL && ev->type != TN_EV_NETMAP &&
        ev->type != TN_EV_NET_DOWN && ev->type != TN_EV_NET_UP && !log_allowed()) {
        if (ev->type == TN_EV_ERROR || ev->type == TN_EV_WARN) {
            /* still remembered for the app's status, just not written */
            pthread_mutex_lock(&g_msg_mu);
            snprintf(ev->type == TN_EV_ERROR ? g_last_error : g_warning,
                     ev->type == TN_EV_ERROR ? sizeof g_last_error : sizeof g_warning, "%s", ev->text ? ev->text : "");
            pthread_mutex_unlock(&g_msg_mu);
        }
        return;
    }
    switch (ev->type) {
    case TN_EV_STATE:
        fprintf(stderr, "[tailnet] state: %s\n", ev->text);
        if (ev->state == TN_ST_RUNNING) {
            /* In: the error that kept it out is over (the app shows `error` while it is set). */
            pthread_mutex_lock(&g_msg_mu);
            g_last_error[0] = 0;
            pthread_mutex_unlock(&g_msg_mu);
        }
        break;
    case TN_EV_LOGIN_URL:
        fprintf(stderr, "[tailnet] waiting for sign-in\n"); /* the URL itself goes to the app only */
        break;
    case TN_EV_ERROR:
        pthread_mutex_lock(&g_msg_mu);
        snprintf(g_last_error, sizeof g_last_error, "%s", ev->text ? ev->text : "");
        pthread_mutex_unlock(&g_msg_mu);
        fprintf(stderr, "[tailnet] %s\n", ev->text ? ev->text : "error");
        break;
    case TN_EV_WARN:
        pthread_mutex_lock(&g_msg_mu);
        snprintf(g_warning, sizeof g_warning, "%s", ev->text ? ev->text : "");
        pthread_mutex_unlock(&g_msg_mu);
        fprintf(stderr, "[tailnet] %s\n", ev->text ? ev->text : "");
        break;
    case TN_EV_PATH:
        fprintf(stderr, "[tailnet] %s\n", ev->text);
        break;
    case TN_EV_NET_DOWN:
        fprintf(stderr, "[tailnet] %s\n", ev->text ? ev->text : "network going away");
        break;
    case TN_EV_NET_UP:
        fprintf(stderr, "[tailnet] network back: %s\n", ev->text ? ev->text : "");
        break;
    case TN_EV_LOG:
        /* The core's own lines at the level it was given (0: the ones that explain a failure,
         * e.g. "clock jumped +3600 s: re-establishing paths", "map poll: no message for 120 s"). */
        fprintf(stderr, "[tailnet] %s\n", ev->text ? ev->text : "");
        break;
    default:
        break;
    }
}

/* Start with the current settings; caller holds g_mu. */
static int start_locked(const char *authkey) {
    if (g_ctx) return 0;
    char dir[256];
    snprintf(dir, sizeof dir, "%s", g_dir);
    mkdir(dir, 0700);
    tn_config cfg;
    memset(&cfg, 0, sizeof cfg);
    cfg.state_dir = dir;
    cfg.control_url = g_set.control_url;
    cfg.control_addr = g_set.control_addr[0] ? g_set.control_addr : NULL;
    cfg.auth_key = authkey && *authkey ? authkey : NULL;
    cfg.hostname = g_set.hostname[0] ? g_set.hostname : "ps4-ps4u";
    cfg.os = "ps4";
    cfg.app = "ps4upload";
    cfg.cb = on_event;
    cfg.serve = SERVE;
    cfg.n_serve = sizeof SERVE / sizeof SERVE[0];
    cfg.thread_stack = 256 * 1024;
    /* A console needs far less than the desktop defaults (6.4 MiB): a home tailnet. */
    cfg.max_peers = 64;
    cfg.max_regions = 64;
    cfg.max_rules = 64;
    cfg.map_msg_max = 1u << 20;
    cfg.json_tokens_max = 16384;
    tn_ctx *c = NULL;
    int r = tn_os_ready() ? tn_create(&cfg, &c) : TN_E_IO;
    if (r == 0) {
        tn_set_dial_cb(c, on_dial, NULL); /* before it can take a connection */
        r = tn_start(c);
    }
    if (r != 0) {
        pthread_mutex_lock(&g_msg_mu);
        snprintf(g_last_error, sizeof g_last_error, "%s", tn_strerror(r));
        pthread_mutex_unlock(&g_msg_mu);
        fprintf(stderr, "[tailnet] could not start: %s\n", tn_strerror(r));
        if (c) tn_destroy(c);
        return -1;
    }
    fprintf(stderr, "[tailnet] started (%zu KiB)%s\n", tn_memory_footprint(c) / 1024,
            "");
    g_ctx = c;
    /* Two control errors in a row also count as the network going away (a console about to rest);
     * it comes back by itself once the network has been healthy for a while. */
    tn_set_net_policy(c, TN_NETPOL_SELF_RESUME | TN_NETPOL_CONTROL_STREAK);
    if (g_paused) tn_pause(c);
    push_allow_locked();
    push_derp_locked();
    push_extra_locked();
    push_xeps_locked();
    pthread_mutex_lock(&g_msg_mu);
    g_last_error[0] = 0;
    pthread_mutex_unlock(&g_msg_mu);
    return 0;
}

/* The saved list into the running node; caller holds g_mu. */
static void push_allow_locked(void) {
    if (!g_ctx) return;
    (void)tn_set_peer_allow(g_ctx, g_set.allow, g_set.allow_all ? -1 : g_set.n_allow);
}

/* The saved extra ports into the running node; caller holds g_mu. */
static void push_extra_locked(void) {
    if (!g_ctx) return;
    tn_extra_ports x;
    memset(&x, 0, sizeof x);
    x.all = (uint8_t)g_set.extra_all;
    x.n_ranges = (uint16_t)g_set.n_extra;
    memcpy(x.ranges, g_set.extra, (size_t)g_set.n_extra * sizeof x.ranges[0]);
    x.n_reserved = (uint16_t)(sizeof EXTRA_RESERVED / sizeof EXTRA_RESERVED[0]);
    memcpy(x.reserved, EXTRA_RESERVED, sizeof EXTRA_RESERVED);
    x.ftp_port = g_set.ftp_pasv ? EXTRA_FTP_PORT : 0;
    int r = tn_set_extra_ports(g_ctx, extra_on(&g_set) ? &x : NULL);
    if (r != 0) fprintf(stderr, "[tailnet] extra ports not set: %s\n", tn_strerror(r));
}

/* The saved extra public addresses into the running node (it logs what it announces); caller holds
 * g_mu. */
static void push_xeps_locked(void) {
    if (!g_ctx) return;
    int r = tn_set_extra_endpoints(g_ctx, g_set.xeps, g_set.n_xeps);
    if (r != 0) fprintf(stderr, "[tailnet] extra public address not set: %s\n", tn_strerror(r));
}

/* The saved relay addresses into the running node; caller holds g_mu. */
static void push_derp_locked(void) {
    if (!g_ctx) return;
    (void)tn_set_derp_addrs(g_ctx, g_set.derp, g_set.n_derp);
}

/* A rest that was asked for and has not come after this long is not coming. */
#define REST_GIVE_UP_S 180

static void set_paused_locked(int paused) {
    if (paused == g_paused) return;
    g_paused = paused;
    if (!g_ctx) return;
    if (paused) tn_pause(g_ctx);
    else tn_resume(g_ctx);
    fprintf(stderr, "[tailnet] %s\n", paused ? "paused: the console is going to rest" : "resumed");
}

void tailnet_node_tick_at(unsigned wakes, int64_t rest_asked_s, int64_t now_s) {
    if (pthread_mutex_trylock(&g_mu) != 0) return;
    if (!g_tick_have) {
        g_tick_have = 1;
        g_tick_wakes = wakes;
    }
    if (wakes != g_tick_wakes) { /* woke (the core notices the clock jump by itself too) */
        g_tick_wakes = wakes;
        set_paused_locked(0);
    } else if (rest_asked_s && rest_asked_s != g_tick_asked_s) {
        g_tick_asked_s = rest_asked_s;
        set_paused_locked(1);
    } else if (g_paused && now_s - g_tick_asked_s >= REST_GIVE_UP_S) {
        set_paused_locked(0);
    }
    pthread_mutex_unlock(&g_mu);
}

#ifndef TAILNET_NODE_HOST_TEST
void tailnet_node_tick(void) { tailnet_node_tick_at(wake_count(), wake_rest_asked(), (int64_t)time(NULL)); }
#endif

int tailnet_node_paused(void) {
    pthread_mutex_lock(&g_mu);
    int p = g_paused;
    pthread_mutex_unlock(&g_mu);
    return p;
}

void tailnet_node_test_denied(unsigned int ip, unsigned int port) {
    pthread_mutex_lock(&g_mu);
    if (g_ctx) tn_test_peer_denied(g_ctx, ip, 6, (uint16_t)port);
    pthread_mutex_unlock(&g_mu);
}

static int ignored_locked(uint32_t ip) {
    for (int i = 0; i < g_n_ignored; i++)
        if (g_ignored[i] == ip) return 1;
    return 0;
}

static void ignore_locked(uint32_t ip) {
    if (ignored_locked(ip)) return;
    g_ignored[g_next_ignored] = ip;
    g_next_ignored = (g_next_ignored + 1) % IGNORED_MAX;
    if (g_n_ignored < IGNORED_MAX) g_n_ignored++;
}

int tailnet_node_allows(unsigned int ip) {
    pthread_mutex_lock(&g_mu);
    load_settings();
    int ok = g_set.allow_all;
    for (int i = 0; i < g_set.n_allow && !ok; i++) ok = g_set.allow[i] == ip;
    pthread_mutex_unlock(&g_mu);
    return ok;
}

static void stop_locked(void) {
    if (!g_ctx) return;
    tn_ctx *c = g_ctx;
    g_ctx = NULL;
    tn_destroy(c);
}

int tailnet_node_boot(void) {
    pthread_mutex_lock(&g_mu);
    load_settings();
    int r = g_set.enabled ? start_locked(NULL) : 0;
    pthread_mutex_unlock(&g_mu);
    return r;
}

void tailnet_node_shutdown(void) {
    pthread_mutex_lock(&g_mu);
    stop_locked();
    pthread_mutex_unlock(&g_mu);
}

static int put(char *out, size_t cap, size_t *len, const char *fmt, const char *s1) {
    int n = snprintf(out + *len, cap - *len, fmt, s1);
    if (n < 0 || (size_t)n >= cap - *len) return -1;
    *len += (size_t)n;
    return 0;
}

/* {"ok":true,"enabled":…,"state":"running","login_url":…,"control_url":…,"hostname":…,
 *  "ip":"100.x.y.z","name":…,"home_derp":900,"derp_connected":true,"home_latency_ms":1.2,
 *  "udp_port":41641,"endpoints":["a.b.c.d:p",…],"key_expiry":unix|0,"warning":…,"error":…,
 *  "serving":{"udp_flows":n,"tcp_conns":n},"peers":[{"name","ip","online","path","direct",
 *  "derp_region","latency_ms","last_rx_ms"}…],"extra_ports":{"on","all","list","ftp","active",
 *  "total","refused"},"extra_endpoints":{"list","max","hits"},"blocked_recent":[{"ip","name","port","proto",
 *  "count","first","last"}…]} — caller holds g_mu. */
static int status_json(char *out, size_t cap) {
    tn_status st;
    static tn_peer_status ps[64];
    char e1[600], e2[300], ip[16];
    size_t len = 0;
    memset(&st, 0, sizeof st);
    if (g_ctx) tn_get_status(g_ctx, &st, ps, 64);
    if (put(out, cap, &len, "{\"ok\":true,\"enabled\":%s", g_set.enabled ? "true" : "false") < 0) return -1;
    if (put(out, cap, &len, ",\"state\":\"%s\"", g_ctx ? tn_state_name(st.state) : "off") < 0) return -1;
    json_escape_into(st.login_url, e1, sizeof e1);
    if (put(out, cap, &len, ",\"login_url\":\"%s\"", e1) < 0) return -1;
    json_escape_into(g_set.control_url, e1, sizeof e1);
    if (put(out, cap, &len, ",\"control_url\":\"%s\"", e1) < 0) return -1;
    json_escape_into(g_set.hostname, e2, sizeof e2);
    if (put(out, cap, &len, ",\"hostname\":\"%s\"", e2) < 0) return -1;
    {
        char path[320], list[ALLOW_MAX * 16 + 8];
        path_of(path, sizeof path, "tailnet-state.json");
        if (put(out, cap, &len, ",\"signed_in\":%s", access(path, F_OK) == 0 ? "true" : "false") < 0) return -1;
        if (put(out, cap, &len, ",\"allow_mode\":\"%s\"", g_set.allow_all ? "all" : "listed") < 0) return -1;
        allow_str(list, sizeof list);
        if (put(out, cap, &len, ",\"allow\":\"%s\"", list) < 0) return -1;
    }
    {
        /* Relays the DERP map names only by HostName: the app resolves them ("derp_resolve") and
         * sends back "derp_addrs" (op derp_addrs), since the console has no DNS. */
        char derp[DERP_LIST_MAX], hosts[TN_DERP_ADDRS_MAX][TN_HOST_MAX], eh[TN_HOST_MAX * 6];
        derp_str(derp, sizeof derp);
        if (put(out, cap, &len, ",\"derp_addrs\":\"%s\",\"derp_resolve\":[", derp) < 0) return -1;
        int nh = g_ctx ? tn_derp_hosts_unresolved(g_ctx, hosts, TN_DERP_ADDRS_MAX) : 0;
        for (int i = 0; i < nh; i++) {
            json_escape_into(hosts[i], eh, sizeof eh);
            if (put(out, cap, &len, i ? ",\"%s\"" : "\"%s\"", eh) < 0) return -1;
        }
        if (put(out, cap, &len, "]%s", "") < 0) return -1;
    }
    if (put(out, cap, &len, ",\"ip\":\"%s\"", st.self_addr4 ? tn_ip4_str(st.self_addr4, ip) : "") < 0) return -1;
    json_escape_into(st.self_name, e2, sizeof e2);
    if (put(out, cap, &len, ",\"name\":\"%s\"", e2) < 0) return -1;
    int n = snprintf(out + len, cap - len,
                     ",\"home_derp\":%d,\"derp_connected\":%s,\"home_latency_ms\":%.2f,\"udp_port\":%u,\"key_expiry\":%lld"
                     ",\"serving\":{\"udp_flows\":%u,\"tcp_conns\":%u},\"endpoints\":[",
                     (int)st.home_derp, st.derp_connected ? "true" : "false",
                     st.home_latency_us >= 0 ? st.home_latency_us / 1000.0 : -1.0, (unsigned)st.udp_port,
                     (long long)st.key_expiry, st.fwd_udp_flows, st.fwd_tcp_conns);
    if (n < 0 || (size_t)n >= cap - len) return -1;
    len += (size_t)n;
    for (uint32_t i = 0; i < st.n_endpoints && i < 8; i++) {
        n = snprintf(out + len, cap - len, "%s\"%s:%u\"", i ? "," : "", tn_ip4_str(st.endpoints[i].ip, ip),
                     (unsigned)st.endpoints[i].port);
        if (n < 0 || (size_t)n >= cap - len) return -1;
        len += (size_t)n;
    }
    char e3[sizeof e2];
    pthread_mutex_lock(&g_msg_mu);
    json_escape_into(g_warning, e2, sizeof e2);
    json_escape_into(g_last_error, e3, sizeof e3);
    pthread_mutex_unlock(&g_msg_mu);
    if (put(out, cap, &len, "],\"warning\":\"%s\"", e2) < 0) return -1;
    memcpy(e2, e3, sizeof e2);
    if (put(out, cap, &len, ",\"error\":\"%s\",\"peers\":[", e2) < 0) return -1;
    for (uint32_t i = 0; i < st.n_peers && i < 64; i++) {
        const tn_peer_status *p = &ps[i];
        char dir[24] = "";
        if (p->path == TN_PATH_DIRECT)
            snprintf(dir, sizeof dir, "%s:%u", tn_ip4_str(p->direct.ip, ip), (unsigned)p->direct.port);
        json_escape_into(p->name, e2, sizeof e2);
        n = snprintf(out + len, cap - len,
                     "%s{\"name\":\"%s\",\"ip\":\"%s\",\"online\":%s,\"path\":\"%s\",\"direct\":\"%s\",\"derp_region\":%d,"
                     "\"latency_ms\":%.2f,\"last_rx_ms\":%lld}",
                     i ? "," : "", e2, tn_ip4_str(p->addr4, ip), p->online ? "true" : "false",
                     p->path == TN_PATH_DIRECT ? "direct" : p->path == TN_PATH_DERP ? "relayed" : "idle", dir,
                     (int)p->derp_region, p->latency_us >= 0 ? p->latency_us / 1000.0 : -1.0, (long long)p->last_rx_ms);
        if (n < 0 || (size_t)n >= cap - len) return -1;
        len += (size_t)n;
    }
    /* "blocked_recent": devices the list turned away (newest first), named from the peer list,
     * without the ones the user chose to ignore. Only while listing devices: with every device
     * let in there is nothing to turn away. */
    {
        /* "extra_ports": "Also reach these ports" and its counters (0 while the node is off). */
        char list[EXTRA_LIST_MAX];
        tn_extra_stats xs;
        memset(&xs, 0, sizeof xs);
        if (g_ctx) tn_get_extra_stats(g_ctx, &xs);
        extra_str(&g_set, list, sizeof list);
        n = snprintf(out + len, cap - len,
                     "],\"extra_ports\":{\"on\":%s,\"all\":%s,\"list\":\"%s\",\"ftp\":%s,\"active\":%u,\"total\":%llu,"
                     "\"refused\":%llu",
                     extra_on(&g_set) ? "true" : "false", g_set.extra_all ? "true" : "false", list,
                     g_set.ftp_pasv ? "true" : "false", (unsigned)xs.active, (unsigned long long)xs.total,
                     (unsigned long long)xs.refused);
        if (n < 0 || (size_t)n >= cap - len) return -1;
        len += (size_t)n;
    }
    {
        /* "extra_endpoints": the extra public addresses announced (op endpoints), and how many
         * peers first reached this PS4 from an address they never announced while one was set. */
        char xeps[XEPS_LIST_MAX];
        xeps_str(&g_set, xeps, sizeof xeps);
        n = snprintf(out + len, cap - len, "},\"extra_endpoints\":{\"list\":\"%s\",\"max\":%d,\"hits\":%llu", xeps,
                     TN_EXTRA_EPS_MAX, (unsigned long long)(g_ctx ? tn_extra_endpoint_hits(g_ctx) : 0));
        if (n < 0 || (size_t)n >= cap - len) return -1;
        len += (size_t)n;
    }
    if (put(out, cap, &len, "},\"blocked_recent\":[%s", "") < 0) return -1;
    if (g_ctx && !g_set.allow_all) {
        tn_denied den[TN_DENIED_MAX];
        int nd = tn_peer_denied(g_ctx, den, TN_DENIED_MAX), shown = 0;
        for (int i = 0; i < nd; i++) {
            if (ignored_locked(den[i].ip)) continue;
            const char *name = "";
            for (uint32_t j = 0; j < st.n_peers && j < 64; j++)
                if (ps[j].addr4 == den[i].ip) name = ps[j].name;
            json_escape_into(name, e2, sizeof e2);
            n = snprintf(out + len, cap - len,
                         "%s{\"ip\":\"%s\",\"name\":\"%s\",\"port\":%u,\"proto\":\"%s\",\"count\":%u,\"first\":%lld,\"last\":%lld}",
                         shown ? "," : "", tn_ip4_str(den[i].ip, ip), e2, (unsigned)den[i].port,
                         den[i].proto == 17 ? "udp" : "tcp", (unsigned)den[i].count, (long long)den[i].first_s,
                         (long long)den[i].last_s);
            if (n < 0 || (size_t)n >= cap - len) return -1;
            len += (size_t)n;
            shown++;
        }
    }
    if (put(out, cap, &len, "]}%s", "") < 0) return -1;
    return (int)len;
}

static int err_json(char *out, size_t cap, const char *err) {
    int n = snprintf(out, cap, "{\"ok\":false,\"err\":\"%s\"}", err);
    return n > 0 && (size_t)n < cap ? n : -1;
}

int tailnet_node_call(const char *body, size_t len, char *out, size_t cap) {
    char op[20] = "status", url[256] = "", host[64] = "", key[256] = "", addr[64] = "";
    if (len > 4096) return err_json(out, cap, "bad_request");
    if (len > 0 && json_lite_str(body, len, "op", op, sizeof op) < 0) return err_json(out, cap, "bad_request");
    pthread_mutex_lock(&g_mu);
    load_settings();
    int r = 0;
    if (!strcmp(op, "enable")) {
        if (json_lite_str(body, len, "control_url", url, sizeof url) < 0 ||
            json_lite_str(body, len, "hostname", host, sizeof host) < 0 ||
            json_lite_str(body, len, "authkey", key, sizeof key) < 0 ||
            json_lite_str(body, len, "control_addr", addr, sizeof addr) < 0 ||
            (url[0] && strncmp(url, "https://", 8) && strncmp(url, "http://", 7))) {
            pthread_mutex_unlock(&g_mu);
            return err_json(out, cap, "bad_request");
        }
        int changed = 0;
        if (url[0] && strcmp(url, g_set.control_url)) {
            snprintf(g_set.control_url, sizeof g_set.control_url, "%s", url);
            changed = 1;
        }
        if (host[0] && strcmp(host, g_set.hostname)) {
            snprintf(g_set.hostname, sizeof g_set.hostname, "%s", host);
            changed = 1;
        }
        if (addr[0]) snprintf(g_set.control_addr, sizeof g_set.control_addr, "%s", addr);
        g_set.enabled = 1;
        if (save_settings() != 0) fprintf(stderr, "[tailnet] settings not saved (errno %d)\n", errno);
        if (changed || key[0]) stop_locked(); /* new server, name or key: a fresh start */
        r = start_locked(key);
        memset(key, 0, sizeof key);
    } else if (!strcmp(op, "disable") || !strcmp(op, "logout")) {
        stop_locked();
        g_set.enabled = 0;
        if (save_settings() != 0) fprintf(stderr, "[tailnet] settings not saved (errno %d)\n", errno);
        if (!strcmp(op, "logout")) {
            char path[320];
            path_of(path, sizeof path, "tailnet-state.json"); /* the node and machine keys */
            if (unlink(path) != 0 && errno != ENOENT) r = -1;
            pthread_mutex_lock(&g_msg_mu);
            g_warning[0] = 0;
            pthread_mutex_unlock(&g_msg_mu);
        }
    } else if (!strcmp(op, "rename")) {
        /* The device name, any time: kept while off, applied now while on (the node starts
         * again under it; control keeps its address). */
        if (json_lite_str(body, len, "hostname", host, sizeof host) != 1 || !host[0]) {
            pthread_mutex_unlock(&g_mu);
            return err_json(out, cap, "bad_request");
        }
        if (strcmp(host, g_set.hostname)) {
            snprintf(g_set.hostname, sizeof g_set.hostname, "%s", host);
            if (save_settings() != 0) fprintf(stderr, "[tailnet] settings not saved (errno %d)\n", errno);
            if (g_ctx) {
                stop_locked();
                r = start_locked(NULL);
            }
        }
    } else if (!strcmp(op, "renew")) {
        /* Same node, a new sign-in: a status shortly after carries the login URL. */
        if (!g_ctx) {
            pthread_mutex_unlock(&g_mu);
            return err_json(out, cap, "not_running");
        }
        r = tn_reauth(g_ctx) == 0 ? 0 : -1;
    } else if (!strcmp(op, "allow") || !strcmp(op, "allow_add")) {
        char mode[16] = "", list[ALLOW_MAX * 16 + 8] = "";
        tn_settings next = g_set;
        if (!strcmp(op, "allow")) {
            if (json_lite_str(body, len, "allow_mode", mode, sizeof mode) < 0 ||
                json_lite_str(body, len, "allow", list, sizeof list) < 0 ||
                (mode[0] && strcmp(mode, "all") && strcmp(mode, "listed")) || parse_allow(list, &next) != 0) {
                pthread_mutex_unlock(&g_mu);
                return err_json(out, cap, "bad_request");
            }
            if (mode[0]) next.allow_all = !strcmp(mode, "all");
        } else {
            uint32_t ip = 0;
            if (json_lite_str(body, len, "ip", list, sizeof list) == 1) ip = parse_tailnet_ip(list, strlen(list));
            if (!ip) {
                pthread_mutex_unlock(&g_mu);
                return err_json(out, cap, "bad_request");
            }
            int have = 0;
            for (int i = 0; i < next.n_allow; i++) have |= next.allow[i] == ip;
            if (!have) {
                if (next.n_allow >= ALLOW_MAX) {
                    pthread_mutex_unlock(&g_mu);
                    return err_json(out, cap, "too_many");
                }
                next.allow[next.n_allow++] = ip;
            }
        }
        g_set = next;
        if (save_settings() != 0) fprintf(stderr, "[tailnet] settings not saved (errno %d)\n", errno);
        push_allow_locked();
    } else if (!strcmp(op, "derp_addrs")) {
        /* The app's addresses for the relay names in "derp_resolve" (the whole list each time). */
        char list[DERP_LIST_MAX] = "";
        tn_settings next = g_set;
        if (json_lite_str(body, len, "derp_addrs", list, sizeof list) < 0 || parse_derp(list, &next) != 0) {
            pthread_mutex_unlock(&g_mu);
            return err_json(out, cap, "bad_request");
        }
        int same = next.n_derp == g_set.n_derp && !memcmp(next.derp, g_set.derp, sizeof next.derp);
        if (!same) {
            g_set = next;
            if (save_settings() != 0) fprintf(stderr, "[tailnet] settings not saved (errno %d)\n", errno);
            push_derp_locked();
        }
    } else if (!strcmp(op, "ports")) {
        /* "Also reach these ports": any of the three fields; an absent one keeps what is saved. */
        char list[EXTRA_LIST_MAX] = "";
        int all = 0, ftp = 0;
        const char *perr = "bad_request";
        tn_settings next = g_set;
        int hl = json_lite_str(body, len, "extra_ports", list, sizeof list);
        int ha = json_lite_bool(body, len, "all_ports", &all);
        int hf = json_lite_bool(body, len, "ftp_pasv", &ftp);
        if (hl < 0 || ha < 0 || hf < 0 || (hl == 1 && parse_extra(list, &next, &perr) != 0)) {
            pthread_mutex_unlock(&g_mu);
            return err_json(out, cap, hl < 0 ? "bad_ports" : perr);
        }
        if (ha == 1) next.extra_all = all;
        if (hf == 1) next.ftp_pasv = ftp;
        g_set = next;
        if (save_settings() != 0) fprintf(stderr, "[tailnet] settings not saved (errno %d)\n", errno);
        push_extra_locked();
        extra_str(&g_set, list, sizeof list);
        fprintf(stderr, "[tailnet] more ports: %s%s%s\n", g_set.extra_all ? "all TCP ports" : list[0] ? list : "none",
                g_set.ftp_pasv ? ", FTP passive helper on 2121" : "", g_ctx ? "" : " (applied when Tailscale is on)");
    } else if (!strcmp(op, "endpoints")) {
        /* "Extra public address": the whole list each time ("" clears it). */
        char list[XEPS_LIST_MAX] = "";
        const char *perr = "bad_endpoint";
        tn_settings next = g_set;
        int hl = json_lite_str(body, len, "extra_endpoints", list, sizeof list);
        if (hl != 1 || parse_xeps(list, &next, &perr) != 0) {
            pthread_mutex_unlock(&g_mu);
            return err_json(out, cap, hl == 1 ? perr : hl < 0 ? "bad_endpoint" : "bad_request");
        }
        g_set = next;
        if (save_settings() != 0) fprintf(stderr, "[tailnet] settings not saved (errno %d)\n", errno);
        push_xeps_locked();
        xeps_str(&g_set, list, sizeof list);
        fprintf(stderr, "[tailnet] extra public address: %s%s\n", list[0] ? list : "none",
                g_ctx ? "" : " (applied when Tailscale is on)");
    } else if (!strcmp(op, "blocked_ignore")) {
        /* "Ignore" on "<device> tried to reach this PS4": stop showing it (until a restart). */
        char ipbuf[24] = "";
        uint32_t ip = 0;
        if (json_lite_str(body, len, "ip", ipbuf, sizeof ipbuf) == 1) ip = parse_tailnet_ip(ipbuf, strlen(ipbuf));
        if (!ip) {
            pthread_mutex_unlock(&g_mu);
            return err_json(out, cap, "bad_request");
        }
        ignore_locked(ip);
    } else if (strcmp(op, "status") != 0) {
        pthread_mutex_unlock(&g_mu);
        return err_json(out, cap, "unknown_op");
    }
    int n = r == 0 ? status_json(out, cap) : -1;
    pthread_mutex_unlock(&g_mu);
    if (n < 0) return err_json(out, cap, r ? "start_failed" : "too_big");
    return n;
}
