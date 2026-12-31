/* Processes and ports over AVA1 (MgmtText JSON in and out; proc_list.c):
 *   proc.list (58)  {}                    -> {ok, procs:[{pid, ppid, name, title_id, app_id, memory_mib,
 *                                             threads, kind, is_self, protected: null|helper|kernel|system}], self, truncated}
 *   proc.kill (60)  {"pid":n, "name"?}    -> {ok:true, pid, name} | {ok:false, err:"protected", why, name}
 *                                            | {ok:false, err:"not_found"|"changed"|"refused"|"bad_request"}
 *                                            (only games/apps and homebrew payloads; why: kernel|helper|system)
 *   net.ports (147) {}                    -> {ok, ports:[{port, proto}] (in use), checked:[ports], next:-1, elapsed_ms}
 *                                            (a fixed list of ports, see proc_list.c)
 * Each returns 0 with the reply in out, or -1 when it does not fit. */
#ifndef PS4UPLOAD_PROC_LIST_H
#define PS4UPLOAD_PROC_LIST_H

#include <stddef.h>
#include <stdint.h>

/* Whether title `title_id` (CUSA12345) runs now: 1 yes, 0 no, -1 when the process table cannot
 * be read. */
int proc_title_running(const char *title_id);
/* The game in front (the eboot.bin of what the PS4 calls its big app): 1 with its process and
 * title id, 0 when there is none, -1 when the PS4 did not say. */
int proc_game_in_front(int *pid, char *title, size_t cap);
/* The title id of app `app_id` (the PS4's big app, say): 1 with it, 0 when no process has that
 * app id, -1 when the process table cannot be read. */
int proc_app_title(uint32_t app_id, char *title, size_t cap);
/* Whether any game's or app's process is there (Minion's own window does not count): 1 yes, 0 no, -1
 * when the process table cannot be read. */
int proc_game_runs(void);
int proc_list_rpc(uint8_t *out, size_t cap, size_t *out_len);
int proc_kill_rpc(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len);
int net_ports_rpc(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len);

#endif
