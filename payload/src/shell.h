/* The built-in shell (shell.exec, AVA1 method 87): the PS4 has no /bin/sh a payload may use and a
 * payload cannot fork, so the helper runs a fixed set of commands itself (`help` lists them).
 *
 *   {"cmd":"ls /data","cwd":"/","session_id":"x"}
 *     -> {"ok":true,"exit_code":0,"timed_out":false,"stdout":"...","cwd":"/","session_id":"x",
 *         "truncated":false}
 *      | {"ok":false,"err":"bad_request"}
 *
 * A session id keeps its folder between calls (`cd`); without one, `cwd` is where it runs.
 *
 * What a path may be is the helper's own rule (path_policy.h), no wider than its file methods:
 * reading, anything but its key folders; changing, only inside /data and the drives, never a
 * save. `kill` stops only what the Processes list would. Not tested on a PS4 yet. */
#ifndef PS4UPLOAD_SHELL_H
#define PS4UPLOAD_SHELL_H

#include <stddef.h>
#include <stdint.h>

/* 0 with the reply in out, or -1 when it does not fit. */
int shell_rpc(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len);

/* ---- the parts, for the host test ---- */

/* Splits a command line into words in place ('literal', "weak", \x): how many, at most `max`. */
int shell_split(char *cmd, char *argv[], int max);
/* `arg` as a clean absolute path, from `cwd` when relative ("." and ".." taken out): 0, or -1. */
int shell_path(const char *cwd, const char *arg, char *out, size_t cap);
/* 1 when `name` matches the pattern: star, ?, [a-z] and \x. */
int shell_glob(const char *pat, const char *name);
/* An extended regular expression anywhere in `line`: 1 found, 0 not, -1 a pattern that is not one
 * or takes too long. */
int shell_regex(const char *re, const char *line, int nocase);
/* One command, run in `cwd` (which `cd` changes): its exit code, and its output in *text (the
 * caller frees it; NULL when there is no memory). 127: no such command. */
int shell_run(char *cwd, size_t cwd_cap, const char *cmd, char **text);

#endif
