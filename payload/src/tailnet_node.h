/* "Put this PS4 on Tailscale": the helper's tailnet node (tailnet/ in the repo root). Off until the
 * owner turns it on. NOT TESTED ON A PS4 YET.
 *
 * When on, the console joins the owner's tailnet with its keys under the trust store
 * (/data/ps4upload/ava/tailnet, which no path-taking call can read or change) and serves exactly
 * these ports to it, an allow-list enforced in the core (tailnet/src/dp.c inbound_ok) on top of the
 * tailnet's own ACL and the device list below:
 *   TCP 9295  Remote Play session        -> 127.0.0.1:9295 (lwIP, spliced)
 *   UDP 9295  Remote Play pairing search -> 127.0.0.1:9295 (relayed)
 *   UDP 9296  Remote Play stream         -> 127.0.0.1:9296 (relayed)
 *   UDP 987   Remote Play discovery      -> 127.0.0.1:987 (relayed)
 *   TCP 9130  this helper (AVA1)         -> 127.0.0.1:9130 (lwIP, spliced)
 * Nothing else reaches the console from the tailnet unless the owner turns on more ports (op
 * "ports"), never the helper's own console-only ports (9131, 9132). The console never dials out.
 *
 * Who is behind a connection: every spliced one comes from 127.0.0.1. The core says which local
 * port it connects from before it does (tn_set_dial_cb), and the AVA1 server accepts through
 * tailnet_node_accept (the Makefile renames accept in ava1_server.c), which gives that connection
 * its peer's tailnet address: the device list, the "wants to connect" ask and the limits by address
 * all see the real one.
 *
 * Rest mode: asking for rest pauses the node (no sockets); a wake, or no rest after all, resumes it
 * (tailnet_node_tick). A socket error that says the network is going away closes every socket too;
 * the core comes back by itself once the network has been healthy for a while. */
#ifndef PS4UPLOAD_TAILNET_NODE_H
#define PS4UPLOAD_TAILNET_NODE_H

#include <stddef.h>
#include <stdint.h>

#include "config.h"

struct sockaddr;

#define TAILNET_NODE_DIR PS4UPLOAD_AVA1_DIR "/tailnet"
#define TAILNET_REQ_MAX 4096u
#define TAILNET_DEFAULT_CONTROL "https://controlplane.tailscale.com"

/* At helper start: join the tailnet if the saved settings say so. 0, or -1 (logged). */
int tailnet_node_boot(void);
/* At helper exit. */
void tailnet_node_shutdown(void);

/* The tailnet management call (AVA1 method tailnet). Body is JSON:
 *   {"op":"status"}                                   (also an empty body)
 *   {"op":"enable","control_url":"https://…","hostname":"…","authkey":"…","control_addr":"a.b.c.d"}
 *       all fields optional; control_addr is the engine's DNS answer for the control host
 *       (the console has no resolver of its own)
 *   {"op":"disable"}                                  leave the tailnet, keep the keys
 *   {"op":"logout"}                                   leave and forget the keys (sign out)
 *   {"op":"rename","hostname":"…"}                    the device name, any time (applied now
 *       when on: the node starts again under it; the address stays)
 *   {"op":"renew"}                                    renew the sign-in, same node (a login URL)
 *   {"op":"allow","allow_mode":"all|listed","allow":"100.a.b.c,100.d.e.f"}
 *       which tailnet devices may reach the PS4: every one the tailnet allows, or only these
 *   {"op":"allow_add","ip":"100.a.b.c"}               add one device to the list (the app adds
 *       itself when it talks to the PS4 at home)
 *   {"op":"ports","extra_ports":"2121,8084,2122-2130","all_ports":false,"ftp_pasv":true}
 *       more TCP ports reachable over Tailscale (any field; absent keeps it). Errors: bad_ports,
 *       reserved_port (one of the helper's own console-only ports), too_many_ports (more than 32
 *       entries or 1024 ports: use all_ports)
 *   {"op":"endpoints","extra_endpoints":"203.0.113.5:40000,…"}
 *       extra public addresses (the whole list, "" none): UDP addresses the user forwards to the
 *       node's UDP port, announced as more direct-path candidates (tn_set_extra_endpoints).
 *       Errors: bad_endpoint, ipv6_unsupported, not_public, too_many_endpoints (more than 4)
 *   {"op":"blocked_ignore","ip":"100.a.b.c"}          stop showing a device the list turned
 *       away (in memory, until the helper restarts)
 * Answers the status JSON (see tailnet_node.c status_json) into out. Its "blocked_recent" lists
 * the devices the list turned away lately (the core's tn_peer_denied: at most 8, one per
 * address, nothing logged). Its "extra_ports" is {on, all, list, ftp, active, total, refused}: the
 * setting and the core's counters (connections open now, accepted and refused since the node
 * started). Its "extra_endpoints" is {list, max, hits}. Returns its length or -1. */
int tailnet_node_call(const char *body, size_t len, char *out, size_t cap);

/* About once a second, from the thread that watches the clocks (wake.h). Never waits: a start or
 * stop in progress is looked at again on the next call. */
void tailnet_node_tick(void);
/* [tailnet_node_tick] with the readings given (the host test): the wakes so far, when a rest was
 * asked for (wall seconds, 0 never), and the wall clock. */
void tailnet_node_tick_at(unsigned wakes, int64_t rest_asked_s, int64_t now_s);
/* 1 while paused for rest (tests). */
int tailnet_node_paused(void);

/* accept(2) for the AVA1 server: a connection the forwarder made gets its peer's tailnet address
 * in place of 127.0.0.1. */
int tailnet_node_accept(int fd, struct sockaddr *sa, unsigned *len);
/* The peer behind the local port a connection from 127.0.0.1 comes from (host order), 0 for none. */
uint32_t tailnet_node_peer_at(uint16_t from_port);
/* Is this address (network order) a tailnet device the forwarder let in? */
int tailnet_node_let_in(uint32_t ip_net);
/* Tests: as the core says who it connects for. */
void tailnet_node_test_dial(uint16_t from_port, uint32_t peer_ip);

/* Is this tailnet IPv4 (host order) allowed by the saved list? For tests. */
int tailnet_node_allows(unsigned int ip);
/* Tests: a TCP connection from this tailnet IPv4 (host order) to `port`, as the core notes one
 * the list turns away (nothing when the node is off or the address is let in). */
void tailnet_node_test_denied(unsigned int ip, unsigned int port);

/* Tests: use another state directory (before anything else). */
void tailnet_node_set_dir(const char *dir);

#endif
