/* pkg.install (PS4Upload method 400): package installs through the PS4's background installer
 * (install.c). Returns 0 with the JSON reply in out, or -1 when it does not fit. */
#ifndef PS4UPLOAD_INSTALL_H
#define PS4UPLOAD_INSTALL_H

#include <stddef.h>
#include <stdint.h>

int install_rpc(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len);

/* install.cancel (213) {"task":n} -> {ok, task, unregistered} | {ok:false, err, code}: see install.c. */
int install_cancel_rpc(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len);

/* Whether the installed package of a game (or of its update) is on a drive. Only looked at. */
int install_pkg_there(const char *title_id, int patch);

/* Whether an installer call runs right now. */
int install_sony_busy(void);

#endif
