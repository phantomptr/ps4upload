/* Minion on the PS4: the pages' own listener, PS4UPLOAD_MINION_PORT (9133) on every address.
 *
 * Who may connect: this PS4 itself (127.0.0.1, or the PS4's own addresses: its browser), and with
 * "lan" on (minion_conf.h) any device on the network. Anyone else is closed at accept, unanswered.
 * Every request then passes the Host rule (127.0.0.1, localhost or this PS4's address, with the
 * port: a page that renamed itself to point here is refused) and, when it carries an Origin, that
 * Origin must be this page's own. Answers carry X-Frame-Options DENY, a Content-Security-Policy
 * (default-src 'self', frame-ancestors 'none') and nosniff. Changes need the session's form token
 * (minion_page.h). Only Minion's pages and files are served here: never the helper's keys, its
 * methods or any file Minion's pages do not offer.
 *
 * One accept thread and MINION_WORKERS workers. A connection has 15 s from accept to the end of its
 * request and its answer's own deadline; one address holds at most 12 at once; at most 48 wait.
 * After rest mode (a clock gap), or when the listener keeps failing, it is bound again. */
#ifndef PS4UPLOAD_MINION_SERVER_H
#define PS4UPLOAD_MINION_SERVER_H

#include <stddef.h>
#include <stdint.h>

#define MINION_WORKERS 6

/* The PS4's firmware ("9.00"), for Home (the helper's start, before minion_server_start). */
void minion_set_firmware(const char *fw);

/* Starts the listener when Minion is on (minion_conf.h); 0, or -1 (no thread). Never fatal. */
int minion_server_start(void);
/* Stops it and waits a bounded time for the workers (a page in flight finishes on its own). */
void minion_server_stop(void);
/* Applies a settings change: starts, stops, or lets other devices in or out. */
void minion_server_apply(void);
/* 1 while the listener is bound. */
int minion_server_running(void);
/* 1 while the helper is stopping (a long page loop should end). */
int minion_server_stopping(void);

/* This PS4's IPv4 addresses (not 127.x), refreshed every few seconds: how many, into out. */
int minion_own_addrs(char out[][16], int max);
/* A request that was refused, in the log: at most ten a minute, whoever sends them. */
void minion_log_refused(const char *path, const char *why);
/* What a page said went wrong (`text`: as shown, one line of it), in the log: twenty a minute at most. */
void minion_log_failed(const char *path, const char *text);

/* Writes all of p within the request's deadline (the worker's): 1 all went, else 0. */
int minion_send_all(int fd, const void *p, size_t n);
/* The deadline of the request on this thread is pushed back by ms (a long answer: a big list). */
void minion_extend_deadline(unsigned ms);

#endif
