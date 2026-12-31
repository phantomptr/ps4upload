/* Host tests for mesh.c: who gets in (private and public addresses, approval, removed, blocked, a
 * full list), the device list (hello, rename, prune, reload from disk), presence, locks, events and
 * settings, and the shared documents. Files go to a fresh folder. */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

#include "mesh.h"

static int failures = 0;

#define CHECK(expr)                                                 \
    do {                                                            \
        if (!(expr)) {                                              \
            fprintf(stderr, "FAIL line %d: %s\n", __LINE__, #expr); \
            failures++;                                             \
        }                                                           \
    } while (0)

static char g_dir[256];
static uint64_t g_now = 1700000000000ull;
static mesh_online_t g_on[8];
static int g_non;
static uint8_t g_forgot[16][32];
static int g_nforgot;

static int hook_online(mesh_online_t *out, int max) {
    int i;
    for (i = 0; i < g_non && i < max; i++) out[i] = g_on[i];
    return i;
}
static int hook_forget(const uint8_t key[32]) {
    if (g_nforgot < 16) memcpy(g_forgot[g_nforgot++], key, 32);
    return 0;
}
static uint64_t hook_now(void) { return g_now; }

static uint64_t g_mono = 5000;
static uint64_t hook_mono(void) { return g_mono; }

static void key_of(int n, uint8_t k[32]) {
    memset(k, 0, 32);
    k[0] = (uint8_t)n;
    k[31] = 0xAB;
}

static void online(int n, uint32_t ip) {
    key_of(n, g_on[g_non].key);
    g_on[g_non].ip = ip;
    g_non++;
}

static char g_out[256 * 1024];
static int g_asked;
static void hook_asked(const char *name) {
    (void)name;
    g_asked++;
}
static const mesh_hooks_t ALL = { hook_online, hook_forget, hook_now, hook_mono, hook_asked };

static const char *call(int which, int who, const char *body) {
    uint8_t k[32];
    int n;
    key_of(who, k);
    n = mesh_call(which, k, body, strlen(body), g_out, sizeof g_out);
    CHECK(n >= 0);
    return n >= 0 ? g_out : "";
}

static int has(const char *hay, const char *needle) { return strstr(hay, needle) != NULL; }

static void reload(void) {
    g_non = 0;
    g_nforgot = 0;
    g_asked = 0;
    CHECK(mesh_start(g_dir, &ALL, "0.0.9") == 0);
}

static void start(void) {
    char cmd[400];
    snprintf(cmd, sizeof cmd, "rm -rf '%s/v1'", g_dir);
    if (system(cmd) != 0) fprintf(stderr, "could not clear %s\n", g_dir);
    reload();
}

/* a.b.c.d in network order */
static uint32_t ip4(unsigned a, unsigned b, unsigned c, unsigned d) {
    uint8_t q[4] = { (uint8_t)a, (uint8_t)b, (uint8_t)c, (uint8_t)d };
    uint32_t v;
    memcpy(&v, q, 4);
    return v;
}

static int admit(int who, const char *name, uint32_t ip) {
    uint8_t k[32];
    key_of(who, k);
    return mesh_admit(k, name, ip);
}

static int refused(int who) {
    uint8_t k[32];
    key_of(who, k);
    return mesh_refused(k);
}

static const char *device(int by, const char *op, int who) {
    char body[160];
    snprintf(body, sizeof body, "{\"op\":\"%s\",\"id\":\"%02x000000000000000000000000000000000000000000000000000000000000ab\"}", op,
             (unsigned)who);
    return call(MESH_DEVICE, by, body);
}

#define HOME ip4(192, 168, 0, 7)

static void test_private(void) {
    CHECK(mesh_ip_private(ip4(10, 0, 0, 1)) && mesh_ip_private(ip4(192, 168, 1, 2)) && mesh_ip_private(ip4(127, 0, 0, 1)));
    CHECK(mesh_ip_private(ip4(172, 16, 0, 1)) && mesh_ip_private(ip4(172, 31, 255, 1)) && mesh_ip_private(ip4(169, 254, 3, 4)));
    CHECK(!mesh_ip_private(0) && !mesh_ip_private(ip4(8, 8, 8, 8)) && !mesh_ip_private(ip4(172, 32, 0, 1)));
    CHECK(!mesh_ip_private(ip4(172, 15, 0, 1)) && !mesh_ip_private(ip4(192, 169, 0, 1)) && !mesh_ip_private(ip4(11, 0, 0, 1)));
    CHECK(!mesh_ip_private(ip4(100, 64, 0, 1)) && !mesh_ip_private(ip4(1, 168, 192, 10)));
}

static void test_home_network(void) {
    start();
    CHECK(admit(1, "MacBook", HOME) == 1 && refused(1) == 0);
    online(1, HOME);
    CHECK(has(call(MESH_STATE, 1, "{}"), "\"via\":\"network\"") && has(g_out, "\"ip\":\"192.168.0.7\""));
    CHECK(has(g_out, "\"require_approval\":false"));
}

static void test_public_address(void) {
    start();
    online(1, HOME);
    CHECK(admit(2, "Stranger", ip4(203, 0, 113, 9)) == 0); /* never by itself */
    CHECK(admit(3, "Nobody", 0) == 0);                       /* nor from an address not known */
    CHECK(g_asked == 2);
    CHECK(has(call(MESH_STATE, 1, "{}"), "\"name\":\"Stranger\",\"ip\":\"203.0.113.9\""));
    CHECK(has(device(1, "allow", 2), "\"ok\":true"));
    CHECK(admit(2, "Stranger", ip4(203, 0, 113, 9)) == 1);
}

static void test_approval(void) {
    start();
    online(1, HOME);
    call(MESH_HELLO, 1, "{\"name\":\"Mac\",\"app\":\"0.0.9\"}");
    call(MESH_SETTINGS, 1, "{\"require_approval\":true}");
    CHECK(admit(2, "Pixel", HOME) == 0);
    CHECK(admit(2, "Pixel", HOME) == 0 && g_asked == 1); /* the same ask */
    CHECK(has(call(MESH_STATE, 1, "{}"), "\"asks\":[{\"id\":\"02") && has(g_out, "Pixel asks to connect"));
    CHECK(has(device(1, "decline", 2), "\"ok\":true"));
    CHECK(admit(2, "Pixel", HOME) == 0 && g_asked == 1);
    CHECK(has(call(MESH_STATE, 1, "{}"), "\"asks\":[]"));
    CHECK(has(device(1, "allow", 2), "not_found")); /* answered already */
    g_mono += 10u * 60u * 1000u;                      /* its time is up: it may ask again */
    CHECK(admit(2, "Pixel", HOME) == 0);
    CHECK(has(device(1, "allow", 2), "\"ok\":true"));
    CHECK(admit(2, "Pixel", HOME) == 1);
    CHECK(has(call(MESH_STATE, 1, "{}"), "\"via\":\"approved\""));
    /* The setting is kept; a new device still asks after a restart. */
    reload();
    CHECK(admit(3, "Phone", HOME) == 0);
    call(MESH_SETTINGS, 1, "{\"require_approval\":false}");
    CHECK(admit(3, "Phone", HOME) == 1);
    /* Eight made-up keys from one address hold one place. */
    call(MESH_SETTINGS, 1, "{\"require_approval\":true}");
    g_asked = 0;
    {
        int i;
        for (i = 10; i < 30; i++) CHECK(admit(i, "x", ip4(192, 168, 0, 66)) == 0);
    }
    CHECK(g_asked == 1);
}

/* A device through the PS4's own Tailscale: in as one at home is, with its real address; "Ask before
 * a new device connects", a removed and a blocked device hold for it as well. */
static void test_tailscale(void) {
    uint8_t k[32];
    start();
    online(1, HOME);
    key_of(2, k);
    CHECK(mesh_admit_tailnet(k, "Laptop away", ip4(100, 101, 2, 3)) == 1);
    CHECK(has(call(MESH_STATE, 1, "{}"), "\"via\":\"tailscale\"") && has(g_out, "\"ip\":\"100.101.2.3\""));
    /* The same address not through this PS4's Tailscale: asks. */
    CHECK(admit(3, "Stranger", ip4(100, 101, 2, 4)) == 0);
    reload();
    CHECK(has(call(MESH_STATE, 1, "{}"), "\"via\":\"tailscale\""));
    /* Blocked: refused, trusted or not. */
    CHECK(has(device(1, "block", 2), "\"ok\":true"));
    CHECK(mesh_admit_tailnet(k, "Laptop away", ip4(100, 101, 2, 3)) == -1 && refused(2) == 1);
    /* Removed: asks before it comes back. */
    key_of(4, k);
    CHECK(mesh_admit_tailnet(k, "Phone", ip4(100, 101, 2, 5)) == 1);
    CHECK(has(device(1, "remove", 4), "\"ok\":true"));
    CHECK(mesh_admit_tailnet(k, "Phone", ip4(100, 101, 2, 5)) == 0);
    /* Ask first: it asks, shown with its Tailscale address. */
    call(MESH_SETTINGS, 1, "{\"require_approval\":true}");
    key_of(5, k);
    CHECK(mesh_admit_tailnet(k, "Tablet", ip4(100, 101, 2, 6)) == 0);
    CHECK(has(call(MESH_STATE, 1, "{}"), "\"name\":\"Tablet\",\"ip\":\"100.101.2.6\""));
    CHECK(has(device(1, "allow", 5), "\"ok\":true"));
    CHECK(mesh_admit_tailnet(k, "Tablet", ip4(100, 101, 2, 6)) == 1);
    CHECK(has(call(MESH_STATE, 1, "{}"), "\"via\":\"approved\""));
}

static void test_blocked_and_removed(void) {
    start();
    online(1, HOME);
    CHECK(admit(2, "Pixel", HOME) == 1);
    CHECK(has(device(1, "block", 2), "\"ok\":true") && g_nforgot == 1);
    CHECK(refused(2) == 1 && admit(2, "Pixel", HOME) == -1);
    reload();
    CHECK(refused(2) == 1 && admit(2, "Pixel", HOME) == -1);
    device(1, "unblock", 2);
    CHECK(refused(2) == 0 && admit(2, "Pixel", HOME) == 1);
    /* Removed: out, and it asks before it comes back, after a restart too. */
    CHECK(has(device(1, "remove", 2), "\"ok\":true"));
    CHECK(refused(2) == 0 && admit(2, "Pixel", HOME) == 0);
    reload();
    CHECK(admit(2, "Pixel", HOME) == 0);
    CHECK(has(device(1, "allow", 2), "\"ok\":true") && admit(2, "Pixel", HOME) == 1);
    device(1, "remove", 2);
    /* Its session still shows as online while it is being ended: a poll does not let it in. */
    online(2, HOME);
    call(MESH_STATE, 1, "{}");
    CHECK(admit(2, "Pixel", HOME) == 0);
    g_non = 1;
    call(MESH_HELLO, 2, "{\"name\":\"Pixel\",\"app\":\"1\"}"); /* in by the code, or it sent the helper */
    CHECK(admit(2, "Pixel", HOME) == 1);
}

static void test_full_list(void) {
    int i;
    start();
    for (i = 1; i <= MESH_MAX_DEVICES; i++) {
        g_now += 1000;
        CHECK(admit(i, "x", HOME) == 1);
    }
    CHECK(g_nforgot == 0);
    online(1, HOME);
    CHECK(admit(100, "new", HOME) == 1); /* the one unseen longest that is not connected makes room */
    CHECK(g_nforgot == 1 && g_forgot[0][0] == 2);
    g_non = 0;
    for (i = 1; i <= MESH_MAX_DEVICES + 1; i++) device(1, "block", i);
    device(1, "block", 100);
    CHECK(admit(120, "new", HOME) == 0); /* only blocked devices: nobody gets in by itself */
}

static void test_hello_and_state(void) {
    const char *r;
    start();
    online(1, HOME);
    online(2, HOME);
    CHECK(has(call(MESH_ACTIVITY, 1, "{\"items\":[]}"), "say_hello_first"));
    r = call(MESH_HELLO, 1, "{\"name\":\"The \\\"Mac\\\" \\u00e9\",\"kind\":\"desktop\",\"os\":\"macOS\",\"app\":\"0.0.9\"}");
    CHECK(has(r, "\"ok\":true") && has(r, "\"new\":true") && has(r, "\"app_api\":true") && has(r, "\"helper\":\"0.0.9\""));
    CHECK(has(call(MESH_HELLO, 1, "{\"app\":\"0.0.9\"}"), "\"new\":false"));
    CHECK(has(call(MESH_ACTIVITY, 1, "{\"items\":[{\"kind\":\"upload\",\"title\":\"A\"}]}"), "\"ok\":true"));
    CHECK(has(call(MESH_ACTIVITY, 1, "{\"items\":[1,]}"), "bad_request"));
    r = call(MESH_STATE, 2, "{}");
    CHECK(has(r, "\"name\":\"The \\\"Mac\\\" \xc3\xa9\"") && has(r, "\"title\":\"A\"") && has(r, "\"online\":true"));
    {
        char same[64];
        unsigned long long rev = strtoull(strstr(r, "\"rev\":") + 6, NULL, 10);
        snprintf(same, sizeof same, "{\"since\":%llu}", rev);
        CHECK(has(call(MESH_STATE, 2, same), "\"same\":true"));
    }
    g_non = 0;
    online(2, HOME);
    r = call(MESH_STATE, 2, "{}");
    CHECK(has(r, "\"online\":false") && !has(r, "\"title\":\"A\"")); /* gone: its work is not shown */
    CHECK(has(call(99, 1, "{}"), "bad_method"));
}

/* A device can call itself anything: the list must stay JSON every app reads. */
static void test_odd_names(void) {
    char body[600], name[64];
    const char *s;
    start();
    online(1, HOME);
    CHECK(admit(2, "bad\xff\xc3(\n\tname\xe2\x82", HOME) == 1);
    s = call(MESH_STATE, 1, "{}");
    CHECK(has(s, "bad?" "?(  name?" "?"));
    memset(body, 0, sizeof body);
    snprintf(body, sizeof body, "{\"app\":\"1\",\"name\":\"");
    while (strlen(body) < 500) strcat(body, "\xc3\xa9");
    strcat(body, "\"}");
    call(MESH_HELLO, 1, body);
    s = strstr(call(MESH_STATE, 1, "{}"), "\xc3\xa9");
    CHECK(s != NULL);
    memset(name, 0, sizeof name);
    if (s) memcpy(name, s, 62);
    CHECK(s && strlen(name) == 62 && s[62] == '"'); /* 31 whole characters */
}

static void test_persist_and_prune(void) {
    struct stat st;
    char path[400];
    start();
    online(1, HOME);
    call(MESH_HELLO, 1, "{\"name\":\"Mac\",\"kind\":\"desktop\",\"app\":\"0.0.9\"}");
    CHECK(admit(2, "Pixel", HOME) == 1);
    call(MESH_DEVICE, 1, "{\"op\":\"rename\",\"id\":\"02000000000000000000000000000000000000000000000000000000000000ab\",\"name\":\"Kitchen\\tphone\"}");
    reload();
    online(1, HOME);
    CHECK(has(call(MESH_STATE, 1, "{}"), "\"nick\":\"Kitchen phone\"") && has(g_out, "\"name\":\"Mac\""));
    snprintf(path, sizeof path, "%s/v1/devices", g_dir);
    CHECK(stat(path, &st) == 0 && st.st_size < 65536 && (st.st_mode & 0777) == 0600);
    snprintf(path, sizeof path, "%s/v1/devices.tmp", g_dir);
    CHECK(stat(path, &st) != 0);
    g_now += 91ull * 86400000ull;
    CHECK(!has(call(MESH_STATE, 1, "{}"), "Kitchen") && g_nforgot == 1);
    CHECK(admit(2, "Pixel", HOME) == 1); /* only old, not removed */

    /* seen while the PS4's clock said 1970: not old once the clock is set */
    {
        uint64_t set = g_now;
        g_now = 86400000ull;
        start();
        online(1, HOME);
        call(MESH_HELLO, 1, "{\"name\":\"Mac\",\"app\":\"0.0.9\"}");
        CHECK(admit(2, "Pixel", HOME) == 1);
        g_now = set;
        g_nforgot = 0;
        CHECK(has(call(MESH_STATE, 1, "{}"), "\"name\":\"Pixel\"") && g_nforgot == 0);
    }
}

static int on_drive(const char *what) {
    static char text[64 * 1024];
    char path[400];
    FILE *f;
    size_t n = 0;
    snprintf(path, sizeof path, "%s/v1/devices", g_dir);
    f = fopen(path, "rb");
    if (f) {
        n = fread(text, 1, sizeof text - 1, f);
        fclose(f);
    }
    text[n] = 0;
    return has(text, what);
}

/* Around rest mode: a device seen again waits, a new one and what a person changed do not. */
static void test_saves_wait(void) {
    char t[32];
    start();
    CHECK(admit(1, "Mac", HOME) == 1);
    online(1, HOME);
    call(MESH_HELLO, 1, "{\"name\":\"Mac\",\"app\":\"0.0.9\"}");
    mesh_hold_saves(1);
    snprintf(t, sizeof t, "%llu", (unsigned long long)(g_now += 5000));
    CHECK(admit(1, "Mac", HOME) == 1);
    call(MESH_HELLO, 1, "{\"name\":\"Mac\",\"app\":\"0.0.9\"}");
    CHECK(!on_drive(t));
    CHECK(admit(2, "Pixel", HOME) == 1 && on_drive("Pixel") && on_drive(t));
    snprintf(t, sizeof t, "%llu", (unsigned long long)(g_now += 5000));
    CHECK(admit(1, "Mac", HOME) == 1 && !on_drive(t));
    call(MESH_DEVICE, 1, "{\"op\":\"rename\",\"id\":\"02000000000000000000000000000000000000000000000000000000000000ab\",\"name\":\"Kitchen\"}");
    CHECK(on_drive("Kitchen") && on_drive(t));
    snprintf(t, sizeof t, "%llu", (unsigned long long)(g_now += 5000));
    CHECK(admit(1, "Mac", HOME) == 1 && !on_drive(t));
    mesh_hold_saves(0);
    CHECK(on_drive(t));
    snprintf(t, sizeof t, "%llu", (unsigned long long)(g_now += 5000));
    CHECK(admit(1, "Mac", HOME) == 1 && on_drive(t));
}

static void test_events(void) {
    start();
    online(1, HOME);
    call(MESH_HELLO, 1, "{\"name\":\"Mac\",\"app\":\"0.0.9\"}");
    CHECK(has(call(MESH_ANNOUNCE, 1, "{\"kind\":\"restart\",\"text\":\"sending helper v0.0.9\"}"), "\"ok\":true"));
    CHECK(has(call(MESH_STATE, 1, "{}"), "\"kind\":\"restart\"") && has(g_out, "Mac: sending helper v0.0.9"));
    CHECK(!has(call(MESH_STATE, 1, "{\"ev\":99}"), "\"kind\":\"restart\""));
    CHECK(has(call(MESH_ANNOUNCE, 1, "{}"), "bad_request"));
}

/* A folder that cannot be made: the rules still hold, in memory. */
static void test_no_folder(void) {
    g_non = 0;
    CHECK(mesh_start("/nonexistent/folder", &ALL, "0.0.9") == -1);
    CHECK(admit(1, "Mac", HOME) == 1);
    online(1, HOME);
    /* it holds now, and the answer says that it was not kept */
    CHECK(has(device(1, "block", 2), "\"err\":\"not_saved\""));
    CHECK(admit(2, "x", HOME) == -1);
}

/* The list cannot be written (its temporary file's name is taken by a folder). */
static void test_list_not_written(void) {
    char p[400];
    start();
    online(1, HOME);
    CHECK(admit(2, "Pixel", HOME) == 1);
    snprintf(p, sizeof p, "%s/v1/devices.tmp", g_dir);
    CHECK(mkdir(p, 0700) == 0);
    CHECK(has(device(1, "block", 2), "\"err\":\"not_saved\"") && g_nforgot == 1);
    CHECK(refused(2) == 1);
    CHECK(has(device(1, "unblock", 2), "\"err\":\"not_saved\""));
    CHECK(rmdir(p) == 0);
    CHECK(has(device(1, "block", 2), "\"ok\":true"));
}

static void test_locks(void) {
    const char *r;
    start();
    online(1, HOME);
    online(2, HOME);
    call(MESH_HELLO, 1, "{\"name\":\"Mac\"}");
    call(MESH_HELLO, 2, "{\"name\":\"Phone\"}");
    r = call(MESH_LOCK, 1, "{\"op\":\"take\",\"name\":\"install:CUSA01234\",\"label\":\"Installing Astro Bot\"}");
    CHECK(has(r, "\"got\":true"));
    r = call(MESH_LOCK, 2, "{\"op\":\"take\",\"name\":\"install:CUSA01234\"}");
    CHECK(has(r, "\"got\":false") && has(r, "\"by_name\":\"Mac\"") && has(r, "Installing Astro Bot"));
    CHECK(has(call(MESH_LOCK, 1, "{\"op\":\"take\",\"name\":\"install:CUSA01234\"}"), "\"got\":true")); /* renew */
    r = call(MESH_LOCK, 2, "{\"op\":\"take\",\"name\":\"install:CUSA01234\",\"force\":true}");
    CHECK(has(r, "\"got\":true"));
    CHECK(has(call(MESH_STATE, 1, "{}"), "\"kind\":\"takeover\""));
    /* The holder leaves: the lock lapses. */
    g_non = 1; /* only device 1 online */
    CHECK(has(call(MESH_LOCK, 1, "{\"op\":\"take\",\"name\":\"install:CUSA01234\"}"), "\"got\":true"));
    /* The console's date jumps a day ahead (set by hand, NTP): the lock does not lapse. */
    g_now += 86400000ull;
    g_non = 2;
    CHECK(has(call(MESH_LOCK, 2, "{\"op\":\"take\",\"name\":\"install:CUSA01234\"}"), "\"got\":false"));
    g_non = 1;
    /* Time runs out. */
    g_now += 61000;
    g_mono += 61000;
    online(2, HOME);
    CHECK(has(call(MESH_LOCK, 2, "{\"op\":\"take\",\"name\":\"install:CUSA01234\"}"), "\"got\":true"));
    /* Release only by the holder (or forced). */
    call(MESH_LOCK, 1, "{\"op\":\"release\",\"name\":\"install:CUSA01234\"}");
    CHECK(has(call(MESH_LOCK, 1, "{\"op\":\"take\",\"name\":\"install:CUSA01234\"}"), "\"got\":false"));
    call(MESH_LOCK, 2, "{\"op\":\"release\",\"name\":\"install:CUSA01234\"}");
    CHECK(has(call(MESH_LOCK, 1, "{\"op\":\"take\",\"name\":\"install:CUSA01234\"}"), "\"got\":true"));
    /* Two windows of one device (two browsers on one server) are two holders. */
    CHECK(has(call(MESH_LOCK, 1, "{\"op\":\"take\",\"name\":\"w\",\"owner\":\"tab1\"}"), "\"got\":true"));
    r = call(MESH_LOCK, 1, "{\"op\":\"take\",\"name\":\"w\",\"owner\":\"tab2\"}");
    CHECK(has(r, "\"got\":false") && has(r, "\"same_device\":true"));
    call(MESH_LOCK, 1, "{\"op\":\"release\",\"name\":\"w\",\"owner\":\"tab2\"}"); /* not its lock */
    CHECK(has(call(MESH_LOCK, 1, "{\"op\":\"take\",\"name\":\"w\",\"owner\":\"tab2\"}"), "\"got\":false"));
    call(MESH_LOCK, 1, "{\"op\":\"release\",\"name\":\"w\",\"owner\":\"tab1\"}");
    CHECK(has(call(MESH_LOCK, 1, "{\"op\":\"take\",\"name\":\"w\",\"owner\":\"tab2\"}"), "\"got\":true"));
    CHECK(has(call(MESH_LOCK, 1, "{\"op\":\"steal\",\"name\":\"x\"}"), "bad_op"));
    CHECK(has(call(MESH_LOCK, 1, "{\"op\":\"take\"}"), "bad_request"));
}

static void test_docs(void) {
    const char *r;
    start();
    r = call(MESH_DOC_GET, 1, "{\"name\":\"user\"}");
    CHECK(has(r, "\"rev\":0") && has(r, "\"doc\":null"));
    r = call(MESH_DOC_PUT, 1, "{\"name\":\"user\",\"base\":0,\"doc\":{\"keys\":{\"a\":{\"v\":\"1\",\"at\":5}}}}");
    CHECK(has(r, "\"saved\":true") && has(r, "\"rev\":1"));
    r = call(MESH_DOC_GET, 2, "{\"name\":\"user\"}");
    CHECK(has(r, "\"rev\":1") && has(r, "{\"keys\":{\"a\":{\"v\":\"1\",\"at\":5}}}"));
    /* A write against an old revision is answered with what is there. */
    r = call(MESH_DOC_PUT, 2, "{\"name\":\"user\",\"base\":0,\"doc\":{\"keys\":{}}}");
    CHECK(has(r, "\"saved\":false") && has(r, "\"rev\":1") && has(r, "\"a\":{\"v\":\"1\""));
    CHECK(has(call(MESH_DOC_PUT, 2, "{\"name\":\"../x\",\"base\":0,\"doc\":{}}"), "bad_request"));
    CHECK(has(call(MESH_DOC_PUT, 2, "{\"name\":\"user\",\"base\":1,\"doc\":[1]}"), "bad_request"));
    CHECK(has(call(MESH_DOC_PUT, 2, "{\"name\":\"user\",\"base\":1,\"doc\":{\"a\":}}"), "invalid_json"));
    /* Survives a restart. */
    reload();
    CHECK(has(call(MESH_DOC_GET, 1, "{\"name\":\"user\"}"), "\"rev\":1"));
}

/* The bytes of v1/doc-<name>, or "" (a static buffer). */
static const char *doc_file(const char *name) {
    static char text[4096];
    char path[512];
    size_t n = 0;
    FILE *f;
    snprintf(path, sizeof path, "%s/v1/doc-%s", g_dir, name);
    text[0] = 0;
    if ((f = fopen(path, "rb"))) {
        n = fread(text, 1, sizeof text - 1, f);
        fclose(f);
    }
    text[n] = 0;
    return text;
}

/* A document that is there but cannot be read is never answered as one never written and never written over. */
static void test_doc_unreadable(void) {
    char path[512];
    const char *r;
    FILE *f;
    start();
    CHECK(has(call(MESH_DOC_PUT, 1, "{\"name\":\"settings\",\"base\":0,\"doc\":{\"settings\":[{\"id\":\"a\"}]}}"),
              "\"saved\":true"));
    snprintf(path, sizeof path, "%s/v1/doc-settings", g_dir);
    /* It cannot be opened (when run as root, anything can: then this part proves nothing). */
    CHECK(chmod(path, 0) == 0);
    if (access(path, R_OK) != 0) {
        r = call(MESH_DOC_GET, 1, "{\"name\":\"settings\"}");
        CHECK(has(r, "\"ok\":false") && has(r, "\"err\":\"doc_unreadable\"") && !has(r, "\"doc\""));
        r = call(MESH_DOC_PUT, 1, "{\"name\":\"settings\",\"base\":0,\"doc\":{\"settings\":[]}}");
        CHECK(has(r, "\"err\":\"doc_unreadable\"") && !has(r, "\"saved\""));
    }
    CHECK(chmod(path, 0600) == 0);
    r = call(MESH_DOC_GET, 1, "{\"name\":\"settings\"}");
    CHECK(has(r, "\"rev\":1") && has(r, "{\"settings\":[{\"id\":\"a\"}]}"));
    /* It is not a document (cut short): the same, and it stays as it is. */
    if ((f = fopen(path, "wb"))) {
        fputs("4\n{\"settings\":[{\"id\":", f);
        fclose(f);
    }
    CHECK(has(call(MESH_DOC_GET, 1, "{\"name\":\"settings\"}"), "\"err\":\"doc_unreadable\""));
    CHECK(has(call(MESH_DOC_PUT, 1, "{\"name\":\"settings\",\"base\":0,\"doc\":{}}"), "\"err\":\"doc_unreadable\""));
    CHECK(has(call(MESH_DOC_PUT, 1, "{\"name\":\"settings\",\"base\":4,\"doc\":{}}"), "\"err\":\"doc_unreadable\""));
    CHECK(!strcmp(doc_file("settings"), "4\n{\"settings\":[{\"id\":"));
    /* One never written is still none. */
    r = call(MESH_DOC_GET, 1, "{\"name\":\"other\"}");
    CHECK(has(r, "\"ok\":true") && has(r, "\"rev\":0") && has(r, "\"doc\":null"));
}

/* A document that is not JSON every reader takes is refused, and what was there stays. */
static void test_doc_json(void) {
    static const char *const bad[] = {
        "{\"a\":01}",                 /* a leading zero */
        "{\"a\":-01}",                /* the same, negative */
        "{\"a\":1.}",                 /* no digit after the point */
        "{\"a\":\"\\x\"}",            /* not an escape */
        "{\"a\":\"\\u12\"}",          /* a short \u */
        "{\"a\":\"\\ud800\"}",        /* half a pair */
        "{\"a\":\"\\udc00\"}",        /* the other half, alone */
        "{\"a\":\"\\ud800\\u0041\"}", /* a pair that is not one */
        "{\"a\":\"\xc0\x80\"}",       /* an overlong UTF-8 form */
        "{\"a\":\"\xed\xa0\x80\"}",   /* a surrogate in UTF-8 */
        "{\"a\":\"\xf5\x80\x80\x80\"}", /* past U+10FFFF */
        "{\"a\":\"\xe2\x82\"}",       /* cut short */
        "{\"a\":\"\x80\"}",           /* a stray continuation byte */
        "{\"a\":\"tab\there\"}",      /* a control byte */
        "{\"a\":nul}",
    };
    char body[256];
    const char *r;
    size_t k;
    start();
    CHECK(has(call(MESH_DOC_PUT, 1, "{\"name\":\"user\",\"base\":0,\"doc\":{\"v\":1}}"), "\"saved\":true"));
    for (k = 0; k < sizeof bad / sizeof bad[0]; k++) {
        snprintf(body, sizeof body, "{\"name\":\"user\",\"base\":1,\"doc\":%s}", bad[k]);
        r = call(MESH_DOC_PUT, 1, body);
        if (!has(r, "\"err\":\"invalid_json\"")) fprintf(stderr, "accepted: %s -> %s\n", bad[k], r);
        CHECK(has(r, "\"err\":\"invalid_json\""));
    }
    CHECK(!strcmp(doc_file("user"), "1\n{\"v\":1}"));
    /* What every reader takes still goes in. */
    r = call(MESH_DOC_PUT, 1,
             "{\"name\":\"user\",\"base\":1,\"doc\":{\"a\":0,\"b\":-0.5e+3,\"c\":[10,true,null],"
             "\"d\":\"\\u00e9\\ud83d\\ude00\\\"\\\\\\/\\b\\f\\n\\r\\t\",\"e\":\"\xc3\xa9\xf0\x9f\x98\x80\"}}");
    CHECK(has(r, "\"saved\":true") && has(r, "\"rev\":2"));
}

/* A document as large as a request can carry is kept; one past it is refused. */
static void test_doc_size(void) {
    static char body[MESH_DOC_REQ_MAX + 128];
    const size_t ok = MESH_DOC_MAX;
    size_t n;
    start();
    n = (size_t)snprintf(body, sizeof body, "{\"name\":\"big\",\"base\":0,\"doc\":{\"v\":\"");
    memset(body + n, 'x', ok - n);
    snprintf(body + ok, 64, "\"}}");
    CHECK(has(call(MESH_DOC_PUT, 1, body), "\"saved\":true"));
    CHECK(has(call(MESH_DOC_GET, 1, "{\"name\":\"big\"}"), "\"rev\":1"));
    memset(body + ok, 'x', MESH_DOC_REQ_MAX - ok);
    snprintf(body + MESH_DOC_REQ_MAX, 64, "\"}}");
    CHECK(has(call(MESH_DOC_PUT, 1, body), "too_large"));
}

int main(void) {
    snprintf(g_dir, sizeof g_dir, "%s/mesh_selftest.XXXXXX", getenv("TMPDIR") ? getenv("TMPDIR") : "/tmp");
    if (!mkdtemp(g_dir)) return 1;
    test_private();
    test_home_network();
    test_public_address();
    test_approval();
    test_tailscale();
    test_blocked_and_removed();
    test_full_list();
    test_hello_and_state();
    test_odd_names();
    test_persist_and_prune();
    test_saves_wait();
    test_events();
    test_locks();
    test_no_folder();
    test_list_not_written();
    test_docs();
    test_doc_unreadable();
    test_doc_json();
    test_doc_size();
    {
        char cmd[400];
        snprintf(cmd, sizeof cmd, "rm -rf '%s'", g_dir);
        if (system(cmd) != 0) fprintf(stderr, "could not clear %s\n", g_dir);
    }
    if (failures) return 1;
    printf("mesh_selftest: ok\n");
    return 0;
}
