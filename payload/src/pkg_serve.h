/* A package in parts (pkg_parts.h), served as the one file it was to this PS4's own installer:
 * http://127.0.0.1:PS4UPLOAD_PARTS_SERVE_PORT/<session>/<content id>.pkg, with byte ranges. Only
 * this PS4 can reach it, and only the package of an open session can be asked for.
 *
 * The server runs only while a package is installed from it: its listener and its thread start with
 * the first session and end with the last, whatever way that ends:
 *   - the install is done, failed or was cancelled (pkg_serve_task_over: install.c says so when it
 *     is asked about the task; the server also asks by itself, pkg_serve_set_state, so it ends too
 *     when nobody follows the install);
 *   - a part was changed or taken away (nothing more of it is sent, never other bytes);
 *   - it could not be started (pkg_serve_stop), or nobody read it for 5 minutes and the PS4 does not
 *     know the task;
 *   - the helper stops (pkg_serve_shutdown).
 * No call here waits for the installer, and the server never holds the installer's lock. After rest
 * mode the listener is bound again. Host-tested: tests/pkg_parts_selftest.c. */
#ifndef PS4UPLOAD_PKG_SERVE_H
#define PS4UPLOAD_PKG_SERVE_H

#include <stddef.h>
#include <stdint.h>

#include "path_hold.h"
#include "pkg_parts.h"

#define PKG_SERVE_MAX 4 /* packages at once */

/* Serves `set` (this owns it from here on, also when it fails). `name` is the file name in the
 * address: letters, digits, '-' and '_'. The session (> 0) and its address in url, or 0 with a token
 * in *err: "busy" (PKG_SERVE_MAX are served), "failed". */
uint32_t pkg_serve_start(pkg_parts_t *set, const char *name, char *url, size_t ucap, const char **err);
/* The installer took it as `task`. */
void pkg_serve_task(uint32_t session, int task);
/* That install is over. */
void pkg_serve_task_over(int task);
void pkg_serve_stop(uint32_t session);
/* A whole package file at `path` was handed to the installer as `task`: it reads the file itself. */
void pkg_serve_whole(const char *path, int task);
/* 1 while an install may still read the file at `path`: a part of a package served here, or a whole one
 * whose task is not known to be over. Asks about the task (the set_state call), so never under a lock. */
int pkg_serve_reads(const char *path);
/* Tells `use` about every package file an install that goes on reads from a drive here (HOLD_USE). Asks
 * about the tasks as pkg_serve_reads does, so never under a lock. */
void pkg_serve_each(path_hold_use_fn use, void *ctx);
/* How many packages are served now. */
int pkg_serve_open(void);
/* 1 while the PS4 takes one: not when it has it paused, or is stuck, for TICK_STUCK_S (power_tick.h). */
int pkg_serve_moving(void);
/* The helper stops: every session ends; waits up to `wait_ms` for the thread. 1 when it is gone. */
int pkg_serve_shutdown(int wait_ms);

/* How a task stands, asked by the server's thread every few seconds: 1 it goes on (also paused), 0
 * it is over, -1 not known now. It must not wait for a lock. */
void pkg_serve_set_state(int (*state)(int task));

#ifdef PKG_SERVE_HOST_TEST
extern unsigned pkg_serve_test_idle_ms, pkg_serve_test_ask_ms;
int pkg_serve_test_running(void); /* the thread is there */
#endif

#endif
