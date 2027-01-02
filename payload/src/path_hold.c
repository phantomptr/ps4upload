/* See path_hold.h. */
#include "path_hold.h"

#include <limits.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <strings.h>

#include "path_policy.h"

/* Operations (AVA1 runs at most 32 jobs), times two paths each, and Minion's and the shell's. */
#define HOLDS_MAX 80

typedef struct {
    int id; /* 0: free */
    int mode, quiet;
    char *path;
} hold_t;

static pthread_mutex_t g_mu = PTHREAD_MUTEX_INITIALIZER;
static hold_t g_h[HOLDS_MAX];
static int g_last;
static void (*g_jobs)(path_hold_use_fn use, void *ctx); /* __atomic */

/* `path` as it is compared, in memory of its own; NULL when it can't be. */
static char *as_held(const char *path, int mode) {
    char *buf = malloc(3 * (size_t)PATH_MAX), *given = buf, *real = buf + PATH_MAX, *out = buf + 2 * (size_t)PATH_MAX, *slash;
    const char *p;
    char *held = NULL;
    size_t n = strlen(path);
    int w = -1;
    if (!buf) return NULL;
    while (n > 1 && path[n - 1] == '/') n--;
    if (path[0] != '/' || n >= PATH_MAX) goto done;
    memcpy(given, path, n);
    given[n] = 0;
    slash = strrchr(given, '/');
    if (mode != HOLD_TAKE || slash == given) {
        if (path_really(given, out, PATH_MAX) == 0) w = 0;
    } else {
        *slash = 0;
        if (path_really(given, real, PATH_MAX) == 0) {
            w = snprintf(out, PATH_MAX, "%s/%s", strcmp(real, "/") == 0 ? "" : real, slash + 1);
            if (w >= PATH_MAX) w = -1;
        }
        *slash = '/';
    }
    p = w < 0 ? given : out;
    if (strncmp(p, "/user/data", 10) == 0 && (p[10] == '/' || p[10] == 0)) p += 5;
    held = strdup(p);
done:
    free(buf);
    return held;
}

/* One is the other, or a folder above it. */
static int touch(const char *a, const char *b) {
    size_t la = strlen(a), lb = strlen(b), n = la < lb ? la : lb;
    const char *rest = la < lb ? b : a;
    if (n == 1) return 1; /* "/" */
    if (strncmp(a, "/mnt/", 5) == 0 ? strncasecmp(a, b, n) != 0 : strncmp(a, b, n) != 0) return 0;
    return rest[n] == 0 || rest[n] == '/';
}

static int in_the_way(const char *path, int mode, const char *other, int other_mode) {
    if ((mode != HOLD_TAKE && other_mode != HOLD_TAKE) || !touch(path, other)) return 0;
    /* something else in the folder things are put into may go */
    if (mode == HOLD_INTO) return strlen(other) <= strlen(path);
    if (other_mode == HOLD_INTO) return strlen(path) <= strlen(other);
    return 1;
}

typedef struct {
    const char *path;
    int mode, hit;
} ask_t;

static void ask_job(void *ctx, const char *path, int mode) {
    ask_t *a = ctx;
    char *p;
    if (a->hit || !(p = as_held(path, mode))) return;
    a->hit = in_the_way(a->path, a->mode, p, mode);
    free(p);
}

static int hold(const char *path, int mode, int quiet) {
    void (*jobs)(path_hold_use_fn, void *) = __atomic_load_n(&g_jobs, __ATOMIC_ACQUIRE);
    char *p = as_held(path, mode), *own = p ? strdup(p) : NULL;
    int i, at = -1, id = HOLD_NONE;
    if (!own) {
        free(p);
        return HOLD_NONE;
    }
    pthread_mutex_lock(&g_mu);
    for (i = 0; i < HOLDS_MAX; i++) {
        if (!g_h[i].id) at = i;
        else if (in_the_way(p, mode, g_h[i].path, g_h[i].mode)) break;
    }
    if (i < HOLDS_MAX) {
        id = 0;
    } else if (at >= 0) {
        g_last = g_last < INT_MAX ? g_last + 1 : 1;
        g_h[at].id = id = g_last;
        g_h[at].mode = mode;
        g_h[at].quiet = quiet;
        g_h[at].path = p;
        p = NULL;
    }
    pthread_mutex_unlock(&g_mu);
    free(p);
    if (id > 0 && jobs) { /* held first, then asked: a transfer that begins now sees it */
        ask_t a = { own, mode, 0 };
        jobs(ask_job, &a);
        if (a.hit) {
            path_let_go(id);
            id = 0;
        }
    }
    free(own);
    return id;
}

int path_hold(const char *path, int mode) { return hold(path, mode, 0); }
int path_hold_quiet(const char *path, int mode) { return hold(path, mode, 1); }

void path_let_go(int id) {
    char *p = NULL;
    int i;
    if (id <= 0) return;
    pthread_mutex_lock(&g_mu);
    for (i = 0; i < HOLDS_MAX; i++)
        if (g_h[i].id == id) {
            p = g_h[i].path;
            g_h[i].path = NULL;
            g_h[i].id = 0;
        }
    pthread_mutex_unlock(&g_mu);
    free(p);
}

int path_hold_taken(const char *path) {
    char *p = as_held(path, HOLD_USE);
    int i, yes = 0;
    if (!p) return 0;
    pthread_mutex_lock(&g_mu);
    for (i = 0; i < HOLDS_MAX && !yes; i++)
        yes = g_h[i].id && g_h[i].mode == HOLD_TAKE && !g_h[i].quiet && strlen(g_h[i].path) <= strlen(p) &&
              touch(p, g_h[i].path);
    pthread_mutex_unlock(&g_mu);
    free(p);
    return yes;
}

void path_hold_set_jobs(void (*each)(path_hold_use_fn use, void *ctx)) { __atomic_store_n(&g_jobs, each, __ATOMIC_RELEASE); }
