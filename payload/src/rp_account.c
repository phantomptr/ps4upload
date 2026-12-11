/* rp.readiness (139, MgmtText, read-only): what Remote Play registration needs from this PS4:
 * the foreground user and the PSN account id (8 bytes, base64) of that user's registry slot.
 *
 *   {} -> {"ok":true,"foreground":n,"slot":s,"account_id":"<b64>","slots":[{"slot":1,"user_id":n},..],
 *          "signed_in":[n,..]}   (left out when the PS4 does not say who is signed in)
 *
 * The registry key numbers use Sony's entry formula (slot-1)*65536 + base, with the user-id and
 * account-id bases PS5Upload's helper reads on a PS5 (125829376, 125830400). Whether a PS4 uses
 * the same bases is checked by this very call: a slot whose user id equals the foreground user
 * proves the formula. Only reads (sceRegMgrGetInt/GetBin); nothing is written. Checked on a PS4
 * Pro (9.00): slot 1 holds the foreground user and its account id reads (empty slots say -1). */
#include "rp_account.h"

#include <pthread.h>
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

#include "accounts.h"
#include "apps.h"
#include "start_trace.h"
#include "users_manage.h"

int sceRegMgrGetInt(uint32_t key, int32_t *val);
int sceRegMgrGetBin(uint32_t key, void *buf, uint32_t size);

#define USER_ID_BASE 125829376u
#define ACCOUNT_ID_BASE 125830400u
#define SLOT_STRIDE 65536u
#define SLOTS 16

static void b64(const uint8_t *in, size_t n, char *out) {
    static const char t[] = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    size_t i = 0, j = 0;
    while (i < n) {
        size_t rem = n - i;
        uint32_t v = ((uint32_t)in[i] << 16) | ((rem > 1 ? in[i + 1] : 0) << 8) | (rem > 2 ? in[i + 2] : 0);
        out[j++] = t[(v >> 18) & 63];
        out[j++] = t[(v >> 12) & 63];
        out[j++] = rem > 1 ? t[(v >> 6) & 63] : '=';
        out[j++] = rem > 2 ? t[v & 63] : '=';
        i += 3;
    }
    out[j] = 0;
}

int rp_readiness(uint8_t *out, size_t cap, size_t *out_len) {
    int32_t fg = -1, uid;
    int slot = -1, n, w, rc;
    uint32_t s;
    uint8_t raw[8];
    char acct[16] = "", slots[512], signed_in[96] = "";
    size_t at = 0;
    int32_t ids[4] = {-1, -1, -1, -1};

    /* The user service's lock, then the registry's: never both at once. */
    if (apps_foreground_user(&fg) != 0) fg = -1;
    if (um_login_ids(ids) == 0) {
        char list[64] = "";
        size_t used = 0;
        int i;
        for (i = 0; i < 4; i++) {
            char one[16];
            int len;
            if (ids[i] <= 0) continue;
            len = snprintf(one, sizeof one, "%s%d", used ? "," : "", (int)ids[i]);
            if (len <= 0 || (size_t)len >= sizeof one || used + (size_t)len >= sizeof list) break;
            memcpy(list + used, one, (size_t)len + 1);
            used += (size_t)len;
        }
        snprintf(signed_in, sizeof signed_in, ",\"signed_in\":[%s]", list);
    }
    acc_reg_lock();
    slots[0] = 0;
    for (s = 1; s <= SLOTS; s++) {
        uid = 0;
        rc = sceRegMgrGetInt((s - 1) * SLOT_STRIDE + USER_ID_BASE, &uid);
        if (rc != 0 || uid <= 0) continue; /* -1: an empty slot */
        w = snprintf(slots + at, sizeof slots - at, "%s{\"slot\":%u,\"user_id\":%d}", at ? "," : "", s, uid);
        if (w > 0 && (size_t)w < sizeof slots - at) at += (size_t)w;
        if (fg > 0 && uid == fg) slot = (int)s;
    }
    if (slot > 0) {
        memset(raw, 0, sizeof raw);
        rc = sceRegMgrGetBin((uint32_t)(slot - 1) * SLOT_STRIDE + ACCOUNT_ID_BASE, raw, sizeof raw);
        if (rc == 0) {
            int any = 0, i;
            for (i = 0; i < 8; i++) any |= raw[i];
            if (any) b64(raw, sizeof raw, acct);
        }
    }
    acc_reg_unlock();
    /* Logged when it changes only: PS4Upload Play asks every few seconds (app_api.h). */
    {
        static pthread_mutex_t mu = PTHREAD_MUTEX_INITIALIZER;
        static int last_fg = -2, last_slot = -2, last_acct = -1;
        int changed;
        pthread_mutex_lock(&mu);
        changed = fg != last_fg || slot != last_slot || (acct[0] != 0) != last_acct;
        last_fg = fg;
        last_slot = slot;
        last_acct = acct[0] != 0;
        pthread_mutex_unlock(&mu);
        if (changed && slot > 0)
            start_tracef("RP readiness: foreground %d in slot %d, account id %s", fg, slot, acct[0] ? "read" : "missing");
        else if (changed)
            start_tracef("RP readiness: foreground %d not found in the registry slots", fg);
    }
    n = snprintf((char *)out, cap, "{\"ok\":true,\"foreground\":%d,\"slot\":%d,\"account_id\":\"%s\",\"slots\":[%s]%s}", fg,
                 slot, acct, slots, signed_in);
    if (n < 0 || (size_t)n >= cap) return -1;
    *out_len = (size_t)n;
    return 0;
}
