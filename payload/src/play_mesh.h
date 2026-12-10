/* The engines connected to this helper, for PS4Upload Play's app API (app_api.h), after
 * PS5Upload's mesh hello and play grants, cut down to what the app reads (the list of devices is
 * mesh.h's: mesh.hello goes to both, and mesh.h answers it). Engines send them over
 * AVA1 (MgmtText: a JSON body in, a JSON answer out), kept in memory only: a helper restart forgets
 * them and the engine sends them again on its next session.
 *
 *   mesh.hello (173)  {"name","kind","os","app"[,"play":{"port":N,"join_ws":"/..","app_ws":"/.."}]}
 *       -> {"ok":true,"you":"<64 hex>","helper":"<version>","app_api":true,"rev":N,"new":bool,
 *           "settings":{"require_approval":false,"prune_days":0}}
 *       Who the engine is and where PS4Upload Play on this console reaches it. A hello without
 *       "play" clears it. Strings are cut to their bound; a path must start with '/'.
 *
 *   play.grant (204)  {"grant":"<64 hex>"[,"ttl_s":N,"port":N,"engine_name":"..","engine_id":".."]}
 *                     | {"grant":null}
 *       -> {"ok":true,"expires_s":N}  (a bad body: {"ok":false,"err":"bad_request"})
 *       A one-time pairing grant for PS4Upload Play: one per engine (a new one replaces the old),
 *       kept ttl_s seconds (30..600, default 300), handed out once by play_mesh_grants_take_json.
 *       "port" is where the app reaches the engine (else the hello's play port). The engine's id
 *       is always the caller's AVA1 key, never the body's.
 *
 * Readers (the app API, loopback only):
 *   play_mesh_engines_json      {"engine": E | null, "online": [E, ...]}
 *       E = {"id":"<64 hex>","name","kind","version","addr":"a.b.c.d","tailnet":bool,"port":N|null,
 *            "join_ws":".."|null,"app_ws":".."|null}
 *       "online" is every device with a live AVA1 session; "engine" is the online one that offered
 *       Play in its hello (the one heard from last when there are several).
 *   play_mesh_grants_take_json  {"grants":[{"engine_id","name","kind","addr","port","app_ws","grant",
 *                                "expires_s"}]}: every live grant, each removed as it is handed out
 *                                (back if the answer could not be sent: play_mesh_grants_sent).
 *
 * Pure (no sockets, no Sony calls): the live sessions come in through a hook (ava1_server_online on
 * the console, a fake in tests/app_api_selftest.c). One lock inside. */
#ifndef PS4UPLOAD_PLAY_MESH_H
#define PS4UPLOAD_PLAY_MESH_H

#include <stddef.h>
#include <stdint.h>

#define PLAY_MESH_MAX 8            /* engines remembered */
#define PLAY_MESH_REQ_MAX 4096u    /* a mesh.hello / play.grant body */
#define PLAY_GRANT_TTL_DEFAULT_S 300u
#define PLAY_GRANT_TTL_MIN_S 30u
#define PLAY_GRANT_TTL_MAX_S 600u

typedef struct {
    uint8_t key[32];
    uint32_t ip;   /* network order */
    char name[64]; /* what the device called itself in its handshake */
} play_mesh_online_t;

/* Devices with a live session now; returns how many (<= max). */
typedef int (*play_mesh_online_fn)(play_mesh_online_t *out, int max);
void play_mesh_set_online(play_mesh_online_fn fn);

/* Forgets every engine and grant (tests). */
void play_mesh_reset(void);

/* The AVA1 methods. caller is the peer's key, ip (play.grant) where its session comes from
 * (network order, 0: unknown), now_ms CLOCK_MONOTONIC. The JSON answer goes to out; its length, or -1 when cap
 * cannot hold it. */
int play_mesh_hello_json(const uint8_t caller[32], const char *body, size_t n, uint64_t now_ms,
                         const char *helper_version, char *out, size_t cap);
int play_mesh_grant_json(const uint8_t caller[32], uint32_t ip, const char *body, size_t n, uint64_t now_ms,
                         char *out, size_t cap);

/* The readers (see above); length, or -1. */
int play_mesh_engines_json(uint64_t now_ms, char *out, size_t cap);
int play_mesh_grants_take_json(uint64_t now_ms, char *out, size_t cap);
/* After the take's answer was sent (1) or could not be (0: its grants are offered again). */
void play_mesh_grants_sent(int sent, uint64_t now_ms);

#endif
