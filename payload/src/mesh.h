/* The devices that use this helper: every phone, computer and server that connects.
 *
 * Who gets in (ava1_glue.c gives the AVA1 server mesh_admit and mesh_refused):
 *   - a device whose key is not known yet is trusted on first contact when it comes from a private
 *     address (10/8, 172.16/12, 192.168/16, link-local, this console);
 *   - from any other address, after "remove", or with require_approval on, it has to ask: it is
 *     listed for 10 minutes and gets in on its next try once a device already in answers Allow;
 *   - a blocked device is refused, trusted or not.
 *
 * What is kept: the device list, the settings and the keys that were removed, in <dir>/v1 (plain
 * text, each file bounded and replaced by a rename, so a power cut leaves the old or the new one).
 * Also shared documents (<dir>/v1/doc-<name>): JSON objects with a revision, written only by a
 * device that has the current one; any other is answered with what is there.
 * In memory only: presence (what each online device is doing), locks (they lapse), asks, events.
 *
 * Every reply is JSON. A refusal is {"ok":false,"err":"<token>"}; a lock someone else holds is an
 * answer, not a refusal ({"ok":true,"got":false,...}).
 *
 * Pure C (no Sony calls): tests/mesh_selftest.c runs it on this computer. One lock inside; hooks are
 * always called with it released. */
#ifndef PS4UPLOAD_MESH_H
#define PS4UPLOAD_MESH_H

#include <stddef.h>
#include <stdint.h>

#define MESH_MAX_DEVICES 64
#define MESH_ACTIVITY_MAX 1536u /* one device's presence (a JSON array) */
#define MESH_LOCKS_MAX 32
#define MESH_ASKS_MAX 8 /* devices waiting for an Allow or Decline */
#define MESH_EVENTS_MAX 32
#define MESH_REQ_MAX 8192u
/* One shared document (the devices' shared settings, a device's settings backup), and the request
 * that writes it: an AVA1 request carries at most 56 KiB (SPEC.md 7.4). */
#define MESH_DOC_REQ_MAX (56u * 1024u)
#define MESH_DOC_MAX (MESH_DOC_REQ_MAX - 256u)
#define MESH_DOCS_MAX 32
#define MESH_PRUNE_DEFAULT_DAYS 90u

typedef struct {
    uint8_t key[32];
    uint32_t ip;   /* network order */
    char name[64]; /* from the handshake: listed for a device that never says hello */
} mesh_online_t;

typedef struct {
    /* Devices with a live session now; returns how many (<= max). */
    int (*online)(mesh_online_t *out, int max);
    /* Remove a key from the trust store and end its sessions; 0 or -1. */
    int (*forget)(const uint8_t key[32]);
    /* Wall-clock milliseconds since 1970 (dates). */
    uint64_t (*now_ms)(void);
    /* Milliseconds on a clock that never jumps (expiry); NULL: CLOCK_MONOTONIC. */
    uint64_t (*mono_ms)(void);
    /* A device asks to connect (for a notification on the TV); NULL: nothing. */
    void (*asked)(const char *name);
} mesh_hooks_t;

/* Wall-clock milliseconds since 1970. */
uint64_t mesh_wall_ms(void);

/* Loads the list and settings from dir (made when missing). 0, or -1 when dir cannot be made (the
 * module then keeps everything in memory). Calling it again replaces the state (tests). */
int mesh_start(const char *dir, const mesh_hooks_t *hooks, const char *helper_version);

/* 1: the console goes to rest or has just woken, so saves that can wait do; 0: written now. */
void mesh_hold_saves(int on);

/* Whether a device at `ip` (network order; 0: unknown) is on a private network. */
int mesh_ip_private(uint32_t ip);

/* Handshake admission for a key that is not trusted yet: 1 trust it, 0 the pairing rules (it has to
 * ask, see above), -1 refuse (blocked). */
int mesh_admit(const uint8_t key[32], const char *name, uint32_t ip);
/* The same for a device that came through this console's own Tailscale (tailnet_node.h), which let
 * it in already: the owner's tailnet and the list of devices there. `ip` is its tailnet address. It
 * counts as one on the home network: "Ask before a new device connects", and a device removed or
 * blocked, hold for it too. */
int mesh_admit_tailnet(const uint8_t key[32], const char *name, uint32_t ip);
/* Nonzero when key is blocked. */
int mesh_refused(const uint8_t key[32]);

enum {
    MESH_HELLO = 1,    /* {name,kind,os,app} -> {you,helper,app_api,rev,new,settings} */
    MESH_STATE = 2,    /* {since,ev} -> {rev,same} | the whole picture (devices, asks, locks, events) */
    MESH_ACTIVITY = 3, /* {items:[...]} -> {ok,rev} */
    MESH_LOCK = 4,     /* {op:take|release,name,ttl,force,label,owner} -> {ok,got,...} */
    MESH_DEVICE = 5,   /* {op:rename|remove|block|unblock|allow|decline,id,name} -> {ok,rev} */
    MESH_SETTINGS = 6, /* {require_approval?,prune_days?} -> {ok,settings} */
    MESH_DOC_GET = 7,  /* {name} -> {rev,doc} (doc null: never written; err doc_unreadable: unknown) */
    MESH_DOC_PUT = 8,  /* {name,base,doc} -> {ok,saved,rev[,doc]} (never over a doc_unreadable one) */
    MESH_ANNOUNCE = 9, /* {kind,text} -> {ok,rev} */
};

/* Runs one call as `caller`. Writes the JSON reply into out (NUL-terminated) and returns its length,
 * or -1 when even a refusal does not fit. */
int mesh_call(int which, const uint8_t caller[32], const char *body, size_t n, char *out, size_t cap);

#endif
