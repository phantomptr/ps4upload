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
int proc_list_rpc(uint8_t *out, size_t cap, size_t *out_len);
int proc_kill_rpc(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len);
int net_ports_rpc(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len);

#endif
