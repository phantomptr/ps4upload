/* Host self-test for rp_pair.c: off unless asked, and what becomes of a program that behaves,
 * hangs, dies, or never comes. The program is a thread here. */
#include "rp_pair.h"

#include <arpa/inet.h>
#include <netinet/in.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <unistd.h>

static int failures, launches, kills, no_account;
#define CHECK(c)                                                         \
    do {                                                                 \
        if (!(c)) {                                                      \
            fprintf(stderr, "FAIL %s:%d: %s\n", __FILE__, __LINE__, #c); \
            failures++;                                                  \
        }                                                                \
    } while (0)

/* What the made-up program says after its hello; a number in it waits for the helper's word. */
static const char *script = "";
static enum { ENDS, HANGS, NEVER, NO_LOADER, WRONG_TOKEN } mode;
static char heard[32], g_token[64], g_stop[16];
static uint16_t g_port;
static pthread_t g_thread;
static int g_joinable;

static void *program(void *arg) {
    struct sockaddr_in a;
    char line[128];
    int fd = socket(AF_INET, SOCK_STREAM, 0);
    (void)arg;
    memset(&a, 0, sizeof a);
    a.sin_family = AF_INET;
    a.sin_port = htons(g_port);
    a.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    if (connect(fd, (struct sockaddr *)&a, sizeof a) != 0) {
        close(fd);
        return NULL;
    }
    snprintf(line, sizeof line, "hello %s 4242\n", mode == WRONG_TOKEN ? "nope" : g_token);
    (void)send(fd, line, strlen(line), 0);
    (void)send(fd, script, strlen(script), 0);
    if (mode == HANGS) usleep(600 * 1000);
    if (strstr(script, "pin ")) {
        ssize_t n = recv(fd, heard, sizeof heard - 1, 0);
        heard[n > 0 ? n : 0] = 0;
        static const char end[] = "begin clear\nrc clear 00000000\nend ok\n";
        if (mode == ENDS) (void)send(fd, end, sizeof end - 1, 0);
    }
    close(fd);
    return NULL;
}

static int t_account(char *out, size_t cap) {
    snprintf(out, cap, "%s", no_account ? "" : "AAECAwQFBgc=");
    return 0;
}
static int t_launch(uint16_t port, const char *token, const char *stop_after) {
    launches++;
    snprintf(g_token, sizeof g_token, "%s", token);
    snprintf(g_stop, sizeof g_stop, "%s", stop_after);
    g_port = port;
    if (mode == NO_LOADER) return -1;
    if (mode != NEVER) g_joinable = pthread_create(&g_thread, NULL, program, NULL) == 0;
    return 0;
}
static void t_kill(int pid) {
    CHECK(pid == 4242);
    kills++;
}
static void t_log(const char *line) { CHECK(strstr(line, "12345678") == NULL); }

#define MARKER "build/host/rp-pair-try"
static const rp_pair_ops_t OPS = { t_account, t_launch, t_kill, t_log, MARKER, 400, 300, 300 };

static char out[1024];
static void join(void) {
    if (g_joinable) pthread_join(g_thread, NULL);
    g_joinable = 0;
}
static const char *ask(const char *body) {
    size_t n = 0;
    out[0] = 0;
    CHECK(rp_pair_request(&OPS, body, strlen(body), out, sizeof out, &n) == 0);
    CHECK(n == strlen(out));
    return out;
}
static void cancel(const char *body) {
    size_t n = 0;
    CHECK(rp_pair_cancel(&OPS, body, strlen(body), out, sizeof out, &n) == 0);
    join();
}
static int has(const char *s) {
    int ok = strstr(out, s) != NULL;
    if (!ok) fprintf(stderr, "  in %s\n", out);
    return ok;
}
static int marked(void) { return access(MARKER, F_OK) == 0; }

#define GO "{\"experimental\":true}"
#define PIN "begin load\nrc load 00000005\nbegin init\nrc init 80fc0003\nbegin pin\nrc pin 00000000\npin 12345678\n"

int main(void) {
    (void)unlink(MARKER);

    /* Off unless asked in so many words: nothing is sent. */
    (void)ask("{}");
    CHECK(has("experimental_off"));
    (void)ask("{\"experimental\":false}");
    CHECK(has("experimental_off"));
    (void)ask("{\"experimental\":1}");
    CHECK(has("experimental_off"));
    (void)ask("{\"experimental\":true,\"stop_after\":\"all\"}");
    CHECK(has("bad_request"));
    no_account = 1;
    (void)ask(GO);
    CHECK(has("no_account"));
    no_account = 0;
    CHECK(launches == 0 && !marked());

    /* One step, for testing. */
    script = "begin load\nrc load 00000005\nend ok\n";
    (void)ask("{\"experimental\": true, \"stop_after\":\"load\"}");
    join();
    CHECK(has("\"ok\":true") && has("{\"call\":\"load\",\"rc\":\"0x00000005\"}") && strstr(out, "\"pin\"") == NULL);
    CHECK(strcmp(g_stop, "load") == 0 && !marked());

    /* The number, then the word that it was used. */
    script = PIN;
    (void)ask(GO);
    CHECK(has("\"pin\":\"12345678\"") && has("AAECAwQFBgc=") && has("{\"call\":\"init\",\"rc\":\"0x80fc0003\"}"));
    CHECK(strcmp(g_stop, "pin") == 0 && marked());
    cancel("{\"done\":true}");
    CHECK(strcmp(heard, "done\n") == 0 && !marked() && kills == 0);
    /* ... or given up, also by the next request. */
    (void)ask(GO);
    cancel("{}");
    CHECK(strcmp(heard, "cancel\n") == 0 && !marked());
    cancel("{}");
    (void)ask(GO);
    heard[0] = 0;
    {
        pthread_t first = g_thread;
        g_joinable = 0;
        (void)ask(GO);
        pthread_join(first, NULL);
    }
    CHECK(has("\"pin\":\"12345678\""));
    cancel("{}");
    CHECK(!marked());

    /* What it says went wrong; a word it must not say. */
    script = "begin load\nrc load 00000005\nbegin init\nrc init 80fc0001\nend init_failed\n";
    (void)ask(GO);
    join();
    CHECK(has("\"err\":\"init_failed\"") && has("0x80fc0001") && !marked());
    script = "end x\",\"y\n";
    (void)ask(GO);
    join();
    CHECK(has("\"err\":\"stopped\""));
    script = "pin 12x45678\n";
    (void)ask(GO);
    join();
    CHECK(has("\"err\":\"bad_pin\"") && strcmp(heard, "cancel\n") == 0);
    script = "shared\n";
    (void)ask(GO);
    join();
    CHECK(has("shared_process") && !marked() && kills == 0);

    mode = NO_LOADER;
    (void)ask(GO);
    CHECK(has("no_loader") && !marked());

    /* It hangs in a call: ended, and the last try until someone says otherwise. */
    mode = HANGS;
    script = "begin load\nrc load 00000005\nbegin init\n";
    (void)ask(GO);
    join();
    CHECK(has("\"err\":\"hung\"") && has("{\"call\":\"init\",\"rc\":null}") && kills == 1 && marked());
    launches = 0;
    (void)ask(GO);
    CHECK(has("last_try_failed") && launches == 0);
    /* It dies in one. */
    mode = ENDS;
    script = "begin load\n";
    (void)ask("{\"experimental\":true,\"again\":true}");
    join();
    CHECK(has("\"err\":\"stopped\"") && kills == 2 && marked());
    mode = NEVER;
    (void)ask("{\"experimental\":true,\"again\":true}");
    CHECK(has("did_not_start") && marked());
    mode = WRONG_TOKEN;
    (void)ask("{\"experimental\":true,\"again\":true}");
    join();
    CHECK(has("did_not_start") && kills == 2);
    /* Dies while its number waits. */
    mode = HANGS;
    script = PIN;
    (void)ask("{\"experimental\":true,\"again\":true}");
    cancel("{\"done\":true}");
    CHECK(kills == 3 && marked());
    /* One that works clears it. */
    mode = ENDS;
    (void)ask("{\"experimental\":true,\"again\":true}");
    cancel("{\"done\":true}");
    CHECK(!marked());
    if (failures) {
        fprintf(stderr, "%d failure(s)\n", failures);
        return 1;
    }
    puts("rp_pair selftest: ok");
    return 0;
}
