/* See rp_probe.h. */
#include "rp_probe.h"

#include <pthread.h>
#include <stdarg.h>
#include <stdio.h>
#include <string.h>

#include "apps.h"
#include "rp_pair.h"

#define CALLS 4

typedef struct {
    const char *name, *path;
    const char *calls[CALLS];
    /* 0 not looked, 1 no file, 2 not loaded, 3 looked */
    int state, code;
    int have[CALLS];
} lib_t;

static lib_t g_libs[] = {
    { "remoteplay",
      "/system/common/lib/libSceRemoteplay.sprx",
      { "sceRemoteplayInitialize", "sceRemoteplayGeneratePinCode", "sceRemoteplayConfirmDeviceRegist",
        "sceRemoteplayNotifyPinCodeError" },
      0, 0, { 0 } },
    { "mouse",
      "/system/common/lib/libSceMouse.sprx",
      { "sceMouseInit", "sceMouseVirtualDeviceAddDevice", "sceMouseVirtualDeviceInsertData",
        "sceMouseVirtualDeviceDeleteDevice" },
      0, 0, { 0 } },
    { "keyboard",
      "/system/common/lib/libSceKeyboard.sprx",
      { "sceKeyboardInit", "sceKeyboardVirtualDeviceAddDevice", "sceKeyboardVirtualDeviceInsertData",
        "sceKeyboardVirtualDeviceDeleteDevice" },
      0, 0, { 0 } },
};
#define LIBS (sizeof g_libs / sizeof g_libs[0])

static pthread_mutex_t g_mu = PTHREAD_MUTEX_INITIALIZER;

void rp_probe_reset(void) {
    size_t i;
    for (i = 0; i < LIBS; i++) g_libs[i].state = g_libs[i].code = 0;
}

static int put(char *out, size_t cap, size_t *at, const char *fmt, ...) __attribute__((format(printf, 4, 5)));
static int put(char *out, size_t cap, size_t *at, const char *fmt, ...) {
    va_list ap;
    int n;
    va_start(ap, fmt);
    n = vsnprintf(out + *at, cap - *at, fmt, ap);
    va_end(ap);
    if (n < 0 || (size_t)n >= cap - *at) return -1;
    *at += (size_t)n;
    return 0;
}

static void look(const rp_probe_ops_t *ops, lib_t *l) {
    int h, i;
    if (l->state != 0) return; /* once per run of the helper */
    if (!ops->file(l->path)) {
        l->state = 1;
        return;
    }
    h = ops->load(l->path);
    if (h < 0) {
        l->state = 2;
        l->code = h;
        return;
    }
    for (i = 0; i < CALLS; i++) l->have[i] = ops->look(h, l->calls[i]);
    l->state = 3;
}

static int put_calls(char *out, size_t cap, size_t *at, const char *key, const lib_t *l, int have) {
    int i, n = 0;
    if (put(out, cap, at, ",\"%s\":[", key) != 0) return -1;
    for (i = 0; l->state == 3 && i < CALLS; i++)
        if (l->have[i] == have && put(out, cap, at, "%s\"%s\"", n++ ? "," : "", l->calls[i]) != 0) return -1;
    return put(out, cap, at, "]");
}

int rp_probe_json(const rp_probe_ops_t *ops, const char *body, size_t len, char *out, size_t cap, size_t *out_len) {
    static const char *const states[] = { "not_looked", "no_file", "not_loaded", "looked" };
    char want[16] = "";
    size_t at = 0, i;
    int rc = -1;
    pthread_mutex_lock(&g_mu);
    if (apps_json_str(body, len, "look", want, sizeof want) == 0)
        for (i = 0; i < LIBS; i++)
            if (strcmp(want, g_libs[i].name) == 0) look(ops, &g_libs[i]);
    if (put(out, cap, &at, "{\"ok\":true,\"auto_pair\":%s,\"libs\":[", rp_pair_offered() ? "true" : "false") != 0) goto done;
    for (i = 0; i < LIBS; i++) {
        const lib_t *l = &g_libs[i];
        if (put(out, cap, &at, "%s{\"lib\":\"%s\",\"file\":%s,\"state\":\"%s\"", i ? "," : "", l->name,
                ops->file(l->path) ? "true" : "false", states[l->state]) != 0)
            goto done;
        if (l->state == 2 && put(out, cap, &at, ",\"code\":\"0x%08x\"", (unsigned)l->code) != 0) goto done;
        if (put_calls(out, cap, &at, "have", l, 1) != 0 || put_calls(out, cap, &at, "missing", l, 0) != 0) goto done;
        if (put(out, cap, &at, "}") != 0) goto done;
    }
    if (put(out, cap, &at, "]}") != 0) goto done;
    *out_len = at;
    rc = 0;
done:
    pthread_mutex_unlock(&g_mu);
    return rc;
}

#ifndef RP_PROBE_HOST_TEST
#include <unistd.h>

#include "start_trace.h"

int sceKernelLoadStartModule(const char *path, size_t argc, const void *argv, uint32_t flags, void *opt, int *res);
int sceKernelDlsym(int handle, const char *symbol, void **addr);

static int c_file(const char *path) { return access(path, F_OK) == 0; }

static int c_load(const char *path) {
    int h;
    start_tracef("PROBE load %s begin", path);
    h = sceKernelLoadStartModule(path, 0, NULL, 0, NULL, NULL);
    start_tracef("PROBE load end 0x%x", (unsigned)h);
    return h;
}

static int c_look(int handle, const char *name) {
    void *p = NULL;
    int rc = sceKernelDlsym(handle, name, &p);
    start_tracef("PROBE %s: %s (0x%x)", name, rc == 0 && p ? "there" : "not there", (unsigned)rc);
    return rc == 0 && p != NULL;
}

int rp_status_rpc(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len) {
    static const rp_probe_ops_t ops = { c_file, c_load, c_look };
    return rp_probe_json(&ops, body, len, (char *)out, cap, out_len);
}
#endif
