/* Minion on the PS4: the helper's own install queue. Packages are installed one at a time through
 * the PS4's background installer (install.h: a file on the PS4 or a USB drive by its path; a
 * package on a network share or at an http link by its address, the share's through the helper's
 * own loopback server, minion_smb.h). The queue is kept in MINION_DATA_DIR/queue.json, so it
 * survives a helper restart (an install that was running is shown as stopped).
 *
 * A source ("src") is one of:
 *   /data/..., /mnt/usb<N>/..., /mnt/ext<N>/...   a .pkg on the PS4 or a drive
 *   smb://<share id>/<path>                       a .pkg on a saved network share
 *   http://... (https:// when the installer takes it)  a .pkg at a link */
#ifndef PS4UPLOAD_MINION_QUEUE_H
#define PS4UPLOAD_MINION_QUEUE_H

#include <stddef.h>
#include <stdint.h>

/* Enough for a game with a few hundred add-ons, each a package of its own. */
#define MQ_MAX 512

enum {
    MQ_WAITING = 0,
    MQ_STARTING,   /* reading the package, handing it to the installer */
    MQ_INSTALLING, /* the installer has it: done/size move */
    MQ_DONE,
    MQ_FAILED,
    MQ_STOPPED, /* stopped by the user, or the helper restarted */
};

typedef struct {
    uint32_t id;
    int state;
    char src[1024];
    char label[256];     /* the package's title, else its file name */
    char title_id[10];
    char content_id[40];
    char version[12];
    uint64_t size, done; /* bytes; done moves while installing */
    int task;            /* the installer's task, -1 when none */
    int replace;         /* 1: uninstall what is there first (asked first); 2: the PS4 took that uninstall
                          * and the files were still there: waited for, never asked a second time */
    char err[200];       /* why it failed (the installer's or the helper's words) */
    int64_t added_ms, finished_ms; /* wall clock */
} mq_item_t;

/* Adds a package: its id (>0), or 0 with err set (a source Minion does not take, a full queue). */
uint32_t mq_add(const char *src, const char *label, int replace, char *err, size_t ecap);
/* 1 while a package with this source waits or installs. */
int mq_has_open(const char *src);
/* Many at once: between mq_hold(1) and mq_hold(0) the queue is not written to its file, which the
 * second call does. */
void mq_hold(int on);
/* A copy of the queue, oldest first: how many (at most max). *paused set when not NULL. */
int mq_snapshot(mq_item_t *out, int max, int *paused);
/* One item by id: 1 found. */
int mq_get(uint32_t id, mq_item_t *out);
/* "up", "down", "remove" (not while it installs), "retry" (a failed or stopped one waits again),
 * "reinstall" (the same, removing what is installed first): 0, or -1 when it cannot. */
int mq_act(uint32_t id, const char *act);
/* Stops what installs now (the installer's cancel): 0 (also off the PS4's download list), 1
 * (stopped, still listed there), or -1 with err. */
int mq_stop(uint32_t id, char *err, size_t ecap);
/* Pause (1) or go on (0): a paused queue starts nothing new. */
void mq_pause(int on);
/* Removes the finished, failed and stopped items: how many. */
int mq_clear(void);
/* A short signature of what is listed (ids and states): a page reloads when it changes. */
void mq_sig(char out[24]);

/* 1 while an install would not go on without this helper: it serves a share's package to the
 * installer, or removes the old copy first (a file or a link the PS4 installs by itself). Never
 * waits. */
int mq_needs_helper(void);
/* How many packages it still starts or installs; 0 while it is paused and none installs. A PS4 at rest
 * would leave them. */
int mq_to_do(void);

/* One item as a row, as the Queue page and Home show it: its name, its state in words (element
 * id "s-<id>") and a bar while it installs ("p-<id>"), the ids /queue.json's items use; with
 * `buttons`, the row's actions (move, remove, retry, stop). */
#include "minion_page.h"
void mq_row_html(mb_t *b, const mpg_t *pg, const mq_item_t *it, int buttons);
/* What is wrong with a package in parts ("part_missing: Game_1.pkg", mpk_info_t part_err), in words
 * (not escaped): 1, or 0 when `err` is about something else. */
int mq_part_text(const mpg_t *pg, const char *err, char *out, size_t cap);
/* The item's state in words, raw (not escaped): "Waiting", "Installing 42%", "Failed: <why>". */
void mq_state_text(const mpg_t *pg, const mq_item_t *it, char *out, size_t cap);

/* Starts the queue's thread (the helper's start) and stops it (the helper's stop, bounded). */
int mq_start(void);
void mq_shutdown(void);
/* After it, once no console call is left: waits up to `ms` more for a worker that was in one, so
 * that it does not run on in code that is gone (a process shared with other payloads). */
void mq_shutdown_wait(int ms);

#ifdef MINION_QUEUE_HOST_TEST
/* The test's own queue file, poll interval, and the queue read again from its file. */
void mq_test_file(const char *path);
void mq_test_tick(unsigned ms);
void mq_test_reset(void);
/* queue.json's text: its length, or -1; and back (0, or -1). */
int mq_format(const mq_item_t *items, int n, int paused, uint32_t next_id, mb_t *out);
int mq_parse(const char *text, size_t len, mq_item_t *items, int max, int *n, int *paused, uint32_t *next_id);
#endif

#endif
