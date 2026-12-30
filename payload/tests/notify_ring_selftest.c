/* Host self-test for notify_ring.c and notify.c: the helper's own notification list, the toast
 * text, and which toasts are kept in the list. */
#include "notify_ring.h"

#include <stdio.h>
#include <string.h>

#include "notify.h"

/* The PS4's own call, stood in for: the last text it was asked to show (the message starts 45
 * bytes into the request, as notify.c lays it out). */
static char g_shown[512];
static int g_shows;
int sceKernelSendNotificationRequest(int device, void *req, size_t len, int blocking);
int sceKernelSendNotificationRequest(int device, void *req, size_t len, int blocking) {
    (void)device;
    (void)blocking;
    if (len > 45) snprintf(g_shown, sizeof g_shown, "%s", (const char *)req + 45);
    g_shows++;
    return 0;
}

static int failures;
#define CHECK(c)                                                         \
    do {                                                                 \
        if (!(c)) {                                                      \
            fprintf(stderr, "FAIL %s:%d: %s\n", __FILE__, __LINE__, #c); \
            failures++;                                                  \
        }                                                                \
    } while (0)

static int text(const char *body, char *out, size_t cap) { return notify_toast_text(body, strlen(body), out, cap); }

int main(void) {
    char out[4096], t[NOTIFY_RING_TEXT + 1];
    size_t n = 0;
    int i;

    CHECK(notify_ring_list(0, out, sizeof out, &n) == 0);
    CHECK(strcmp(out, "{\"ok\":true,\"notifications\":[],\"next_seq\":0}") == 0 && n == strlen(out));
    notify_ring_add("PS4Upload 0.0.2 ready", 100);
    notify_ring_add("say \"hi\"\\", 101);
    CHECK(notify_ring_list(0, out, sizeof out, &n) == 0);
    CHECK(strstr(out, "{\"seq\":1,\"time\":100,\"text\":\"PS4Upload 0.0.2 ready\"}") != NULL);
    CHECK(strstr(out, "\"text\":\"say \\\"hi\\\"\\\\\"") != NULL);
    CHECK(strstr(out, "\"next_seq\":2}") != NULL);
    CHECK(notify_ring_list(1, out, sizeof out, &n) == 0 && strstr(out, "\"seq\":1,") == NULL && strstr(out, "\"seq\":2,"));
    CHECK(notify_ring_list(0, out, 20, &n) == -1);

    /* Full: the oldest go, oldest first in the list. */
    for (i = 0; i < NOTIFY_RING_SLOTS + 5; i++) notify_ring_add("x", 200 + (unsigned)i);
    CHECK(notify_ring_list(0, out, sizeof out, &n) == 0);
    CHECK(strstr(out, "\"seq\":2,") == NULL && strstr(out, "\"seq\":8,") != NULL);
    CHECK(strstr(out, "\"seq\":8,") < strstr(out, "\"seq\":39,"));
    CHECK(notify_ring_clear() == NOTIFY_RING_SLOTS);
    CHECK(notify_ring_list(0, out, sizeof out, &n) == 0 && strstr(out, "\"notifications\":[]") && strstr(out, "\"next_seq\":39"));
    notify_ring_add("after", 300);
    CHECK(notify_ring_list(0, out, sizeof out, &n) == 0 && strstr(out, "\"seq\":40,"));

    CHECK(text("{\"text\":\"Hello PS4\"}", t, sizeof t) == 0 && strcmp(t, "Hello PS4") == 0);
    CHECK(text("{\"text\" : \"  a\\nb\\t\\\"c\\\" \\/ \"}", t, sizeof t) == 0 && strcmp(t, "a b \"c\" /") == 0);
    CHECK(text("{\"text\":\"Grüße\"}", t, sizeof t) == 0 && strcmp(t, "Grüße") == 0);
    CHECK(text("{\"text\":\"   \"}", t, sizeof t) == -1);
    CHECK(text("{\"text\":\"\\u0041\"}", t, sizeof t) == -1);
    CHECK(text("{\"other\":\"x\"}", t, sizeof t) == -1);
    CHECK(text("{\"text\":\"unterminated}", t, sizeof t) == -1);
    {
        char big[600];
        memset(big, 0, sizeof big);
        strcpy(big, "{\"text\":\"");
        memset(big + 9, 'a', NOTIFY_RING_TEXT + 1);
        strcat(big, "\"}");
        CHECK(text(big, t, sizeof t) == -1);
        big[9 + NOTIFY_RING_TEXT] = '"';
        big[9 + NOTIFY_RING_TEXT + 1] = '}';
        big[9 + NOTIFY_RING_TEXT + 2] = 0;
        CHECK(text(big, t, sizeof t) == 0 && strlen(t) == NOTIFY_RING_TEXT);
    }

    /* A toast is shown and kept; the pairing code is shown and NOT kept: the list is read by other
     * devices, and the code must be readable only at the TV. */
    (void)notify_ring_clear();
    g_shows = 0;
    CHECK(notify("PS4Upload helper ready") == 0 && g_shows == 1);
    CHECK(strcmp(g_shown, "PS4Upload helper ready") == 0);
    CHECK(notify_ring_list(0, out, sizeof out, &n) == 0 && strstr(out, "PS4Upload helper ready") != NULL);
    CHECK(notify_pair_code("Phone", 4711) == 0 && g_shows == 2);
    CHECK(strcmp(g_shown, "PS4Upload pairing: enter 004711 in the app (Phone)") == 0);
    CHECK(notify_ring_list(0, out, sizeof out, &n) == 0);
    CHECK(strstr(out, "004711") == NULL && strstr(out, "pairing") == NULL);
    CHECK(strstr(out, "PS4Upload helper ready") != NULL); /* the list itself is as it was */
    if (failures) {
        fprintf(stderr, "%d failure(s)\n", failures);
        return 1;
    }
    puts("notify_ring selftest: ok");
    return 0;
}
