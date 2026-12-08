/* See notify_ring.h. */
#include "notify_ring.h"

#include <pthread.h>
#include <stdio.h>
#include <string.h>

typedef struct {
    uint64_t seq;
    uint64_t time;
    char text[NOTIFY_RING_TEXT + 1];
} entry_t;

static pthread_mutex_t g_mu = PTHREAD_MUTEX_INITIALIZER;
static entry_t g_ring[NOTIFY_RING_SLOTS];
static unsigned g_count, g_head; /* g_head: where the next one goes */
static uint64_t g_seq;

void notify_ring_add(const char *text, uint64_t unix_s) {
    entry_t *e;
    size_t n = text ? strlen(text) : 0;
    if (n > NOTIFY_RING_TEXT) n = NOTIFY_RING_TEXT;
    pthread_mutex_lock(&g_mu);
    e = &g_ring[g_head];
    e->seq = ++g_seq;
    e->time = unix_s;
    if (n) memcpy(e->text, text, n);
    e->text[n] = 0;
    g_head = (g_head + 1) % NOTIFY_RING_SLOTS;
    if (g_count < NOTIFY_RING_SLOTS) g_count++;
    pthread_mutex_unlock(&g_mu);
}

/* JSON string body of s (no quotes) into out at *at: 0, or -1 when it does not fit. */
static int put_escaped(char *out, size_t cap, size_t *at, const char *s) {
    for (; *s; s++) {
        unsigned char c = (unsigned char)*s;
        int w;
        if (c == '"' || c == '\\') w = snprintf(out + *at, cap - *at, "\\%c", c);
        else if (c < 0x20) w = snprintf(out + *at, cap - *at, "\\u%04x", c);
        else w = snprintf(out + *at, cap - *at, "%c", c);
        if (w < 0 || (size_t)w >= cap - *at) return -1;
        *at += (size_t)w;
    }
    return 0;
}

int notify_ring_list(uint64_t since_seq, char *out, size_t cap, size_t *out_len) {
    size_t at = 0;
    unsigned i, emitted = 0;
    int w, rc = 0;
    pthread_mutex_lock(&g_mu);
    w = snprintf(out, cap, "{\"ok\":true,\"notifications\":[");
    if (w < 0 || (size_t)w >= cap) rc = -1;
    else at = (size_t)w;
    for (i = 0; rc == 0 && i < g_count; i++) {
        const entry_t *e = &g_ring[(g_head + NOTIFY_RING_SLOTS - g_count + i) % NOTIFY_RING_SLOTS];
        if (e->seq <= since_seq) continue;
        w = snprintf(out + at, cap - at, "%s{\"seq\":%llu,\"time\":%llu,\"text\":\"", emitted ? "," : "",
                     (unsigned long long)e->seq, (unsigned long long)e->time);
        if (w < 0 || (size_t)w >= cap - at) {
            rc = -1;
            break;
        }
        at += (size_t)w;
        if (put_escaped(out, cap, &at, e->text) != 0) {
            rc = -1;
            break;
        }
        w = snprintf(out + at, cap - at, "\"}");
        if (w < 0 || (size_t)w >= cap - at) {
            rc = -1;
            break;
        }
        at += (size_t)w;
        emitted++;
    }
    if (rc == 0) {
        w = snprintf(out + at, cap - at, "],\"next_seq\":%llu}", (unsigned long long)g_seq);
        if (w < 0 || (size_t)w >= cap - at) rc = -1;
        else *out_len = at + (size_t)w;
    }
    pthread_mutex_unlock(&g_mu);
    return rc;
}

int notify_ring_clear(void) {
    int n;
    pthread_mutex_lock(&g_mu);
    n = (int)g_count;
    g_count = 0;
    g_head = 0;
    memset(g_ring, 0, sizeof g_ring);
    pthread_mutex_unlock(&g_mu);
    return n;
}

int notify_toast_text(const char *body, size_t len, char *out, size_t cap) {
    static const char key[] = "\"text\"";
    const char *p, *end = body + len;
    size_t o = 0, kl = sizeof key - 1;
    if (!body || cap < 2) return -1;
    for (p = body; p + kl <= end; p++)
        if (memcmp(p, key, kl) == 0) break;
    if (p + kl > end) return -1;
    p += kl;
    while (p < end && (*p == ' ' || *p == '\t')) p++;
    if (p >= end || *p != ':') return -1;
    p++;
    while (p < end && (*p == ' ' || *p == '\t')) p++;
    if (p >= end || *p != '"') return -1;
    for (p++; p < end && *p != '"'; p++) {
        char c = *p;
        if (c == '\\') {
            if (++p >= end) return -1;
            switch (*p) {
            case '"': c = '"'; break;
            case '\\': c = '\\'; break;
            case '/': c = '/'; break;
            case 'n': c = ' '; break;
            case 't': c = ' '; break;
            default: return -1;
            }
        } else if ((unsigned char)c < 0x20) {
            c = ' ';
        }
        if (o + 1 >= cap || o >= NOTIFY_RING_TEXT) return -1;
        out[o++] = c;
    }
    if (p >= end) return -1;
    while (o > 0 && out[o - 1] == ' ') o--;
    out[o] = 0;
    {
        size_t lead = 0;
        while (out[lead] == ' ') lead++;
        if (lead) memmove(out, out + lead, o - lead + 1);
        if (!out[0]) return -1;
    }
    return 0;
}
