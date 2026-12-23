/* Remote Play pairing with nothing to type: the PS4 makes the number, the engine pairs with it.
 * Tested on a PS4 Pro (9.00). Only for a request that says so: an engine from before rp.status's
 * `auto_pair` sends a bare one to ask. (MgmtText JSON; rp_pair.c)
 *
 *   rp.request (136) {"experimental":true,"stop_after"?:"load"|"init"|"clear"|"pin","again"?:true}
 *     -> {"ok":true,"account_id":"<b64>","steps":[{"call":"init","rc":"0x00000000"},..],"pin"?:"12345678"}
 *      | {"ok":false,"err":e,"steps":[..]}
 *          experimental_off  not asked for with "experimental":true: nothing ran
 *          last_try_failed   a try before this one crashed or hung, also before a restart of the
 *                            PS4: nothing ran ("again":true tries all the same)
 *          no_account        the user in front has no PSN account id
 *          no_loader         the PS4's ELF loader (9021) did not take the program
 *          did_not_start     it took it, and nothing came of it
 *          shared_process    the loader runs every program in the helper's process: nothing ran
 *          hung / stopped    a call never came back / the program died in it (the last step)
 *          load_failed, not_there, init_failed, pin_failed, bad_pin
 *   rp.cancel (138) {"done"?:true} -> {"ok":true}   the number is given up (or, done, was used)
 *
 * The calls run in a program of their own (rppair/main.c), which the helper sends to the PS4's ELF
 * loader on 127.0.0.1:9021: the helper itself makes none of them. `stop_after` ends it after that
 * call, for testing. One try at a time. Before the program is sent, a file says that a try is
 * under way; it goes when the try ends as it should, so one that took the PS4 down is the last
 * until someone says otherwise. Remote Play's own setting is never written. */
#ifndef PS4UPLOAD_RP_PAIR_H
#define PS4UPLOAD_RP_PAIR_H

#include <stddef.h>
#include <stdint.h>

typedef struct {
    /* The account id (base64) of the user in front: 0, or -1. */
    int (*account)(char *out, size_t cap);
    /* Sends the program, its slot filled in: 0, or -1 when no loader took it. */
    int (*launch)(uint16_t port, const char *token, const char *stop_after);
    void (*kill)(int pid);
    void (*log)(const char *line);
    const char *marker; /* the file that says a try is under way */
    int start_ms, call_ms, end_ms;
} rp_pair_ops_t;

int rp_pair_request(const rp_pair_ops_t *ops, const char *body, size_t len, char *out, size_t cap, size_t *out_len);
/* rp.status's `auto_pair`: no try on this PS4 crashed or hung. */
int rp_pair_offered(void);
int rp_pair_cancel(const rp_pair_ops_t *ops, const char *body, size_t len, char *out, size_t cap, size_t *out_len);

/* The two methods on the console; 0, or -1 when the reply does not fit. */
int rp_request_rpc(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len);
int rp_cancel_rpc(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len);

#endif
