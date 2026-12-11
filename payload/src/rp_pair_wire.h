/* Between the helper (rp_pair.c) and its pairing program (rppair/main.c), a small ELF the helper
 * carries and sends to the PS4's own ELF loader, which runs it as a process of its own.
 *
 * The helper fills in the slot below in the ELF's bytes; the program connects to the port in it on
 * 127.0.0.1 and says, a line each:
 *   hello <token> <its pid>
 *   shared                  it is in the helper's own process: it calls nothing and returns
 *   begin <call>            before each call
 *   rc <call> <8 hex>       what it answered
 *   pin <8 digits>          the number; it then waits
 *   end <word>              "ok", or why it ends; nothing after this
 * and hears one: "done" (paired: the number is used up) or "cancel" (the number is made unusable).
 * The connection closing is a cancel. */
#ifndef PS4UPLOAD_RP_PAIR_WIRE_H
#define PS4UPLOAD_RP_PAIR_WIRE_H

#include <stdint.h>

#define RPP_MAGIC "PS4U-RP-PAIR-01" /* 15 characters and the NUL */
#define RPP_TOKEN 32

typedef struct {
    char magic[16];
    uint32_t port, helper_pid;
    char token[RPP_TOKEN + 4];
    char stop_after[8]; /* "load", "init", "clear", or "pin" */
} rpp_slot_t;
_Static_assert(sizeof(rpp_slot_t) == 16 + 8 + 36 + 8, "rpp_slot_t");

/* One call longer than this will not come back: the program ends itself, and the helper ends it a
 * little later when that did not work. */
#define RPP_CALL_S 10
/* How long a number is kept for. */
#define RPP_PIN_S 120

#endif
