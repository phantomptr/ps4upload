/* The mounted drives' ids: see drive_ids.h. */
#include "drive_ids.h"

#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

#ifdef __ORBIS__
#include <sys/types.h>
#include <sys/disk.h>
#include <sys/ioctl.h>
#include <sys/sysctl.h>
#endif

#include "plog.h"

#define SLOTS 16
/* A look-up still running after this is hung (a dying disk): no list waits for it again. */
#define HUNG_MS 5000

enum { EMPTY = 0, PENDING = 1, DONE = 2 };

typedef struct {
    int state;
    unsigned gen;   /* the list that last saw this mount */
    unsigned token; /* which look-up owns the slot */
    int kind;
    char on[96], from[96];
    uint32_t fsid0, fsid1;
    uint64_t blocks;
    char id[DRIVE_ID_MAX];
    char why_dev[DRIVE_ID_WHY_MAX]; /* the device's steps */
    char why_mark[96];              /* the marker file's, as last looked at */
    uint64_t started_ms;
} slot_t;

typedef struct {
    int slot;
    unsigned token;
    int kind, marker_only;
    char on[96], from[96];
} job_t;

static pthread_mutex_t g_mu = PTHREAD_MUTEX_INITIALIZER;
static slot_t g_slots[SLOTS];
static unsigned g_gen, g_token;
static int g_stop, g_live; /* under g_mu: no new look-ups; threads running */

static uint64_t now_ms(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (uint64_t)t.tv_sec * 1000u + (uint64_t)t.tv_nsec / 1000000u;
}

static int hung(const slot_t *s, uint64_t now) { return s->state == PENDING && now - s->started_ms >= HUNG_MS; }

/* ---- the reads, on the console ---- */

static int op_ident(void *ctx, const char *dev, char *ident, size_t cap, char *note, size_t ncap) {
    (void)ctx;
#ifdef __ORBIS__
    {
        char buf[DISK_IDENT_SIZE];
        int fd = open(dev, O_RDONLY | O_NONBLOCK);
        if (fd < 0) {
            snprintf(note, ncap, "open errno %d", errno);
            return -1;
        }
        memset(buf, 0, sizeof buf);
        if (ioctl(fd, DIOCGIDENT, buf) != 0) {
            snprintf(note, ncap, "ioctl errno %d", errno);
            close(fd);
            return -1;
        }
        close(fd);
        buf[sizeof buf - 1] = 0;
        snprintf(ident, cap, "%s", buf);
        return 0;
    }
#else
    (void)dev;
    (void)ident;
    (void)cap;
    snprintf(note, ncap, "not a PS4");
    return -1;
#endif
}

static int op_geom(void *ctx, const char *disk, char *ident, size_t cap, char *note, size_t ncap) {
    (void)ctx;
#ifdef __ORBIS__
    {
        size_t len = 0;
        char *xml;
        int rc;
        if (sysctlbyname("kern.geom.confxml", NULL, &len, NULL, 0) != 0 || len == 0 || len > 4u * 1024 * 1024) {
            snprintf(note, ncap, "sysctl errno %d", errno);
            return -1;
        }
        len += 16384; /* it can grow while we look */
        if (!(xml = malloc(len + 1))) {
            snprintf(note, ncap, "no memory");
            return -1;
        }
        if (sysctlbyname("kern.geom.confxml", xml, &len, NULL, 0) != 0) {
            snprintf(note, ncap, "sysctl read errno %d", errno);
            free(xml);
            return -1;
        }
        xml[len] = 0;
        rc = drive_id_geom_ident(xml, len, disk, ident, cap);
        if (rc != 0) snprintf(note, ncap, "no ident in %u bytes", (unsigned)len);
        free(xml);
        return rc;
    }
#else
    (void)disk;
    (void)ident;
    (void)cap;
    snprintf(note, ncap, "not a PS4");
    return -1;
#endif
}

static long op_sector(void *ctx, const char *dev, unsigned long long at, unsigned char *buf, size_t want, char *note,
                      size_t ncap) {
    (void)ctx;
#ifdef __ORBIS__
    {
        ssize_t got;
        int fd = open(dev, O_RDONLY);
        if (fd < 0) {
            snprintf(note, ncap, "open errno %d", errno);
            return -1;
        }
        got = pread(fd, buf, want, (off_t)at);
        if (got < 0) snprintf(note, ncap, "read errno %d", errno);
        close(fd);
        return got < 0 ? -1 : (long)got;
    }
#else
    (void)dev;
    (void)at;
    (void)buf;
    (void)want;
    snprintf(note, ncap, "not a PS4");
    return -1;
#endif
}

static long op_marker(void *ctx, const char *path, char *buf, size_t cap, char *note, size_t ncap) {
    ssize_t got;
    int fd = open(path, O_RDONLY | O_NOFOLLOW);
    (void)ctx;
    if (fd < 0) {
        if (errno == ENOENT) snprintf(note, ncap, "none");
        else snprintf(note, ncap, "open errno %d", errno);
        return -1;
    }
    got = read(fd, buf, cap);
    if (got < 0) snprintf(note, ncap, "read errno %d", errno);
    close(fd);
    return got < 0 ? -1 : (long)got;
}

static const drive_id_ops_t OPS = { op_ident, op_geom, op_sector, op_marker };

static void *look_up(void *arg) {
    job_t *job = arg;
    char id[DRIVE_ID_MAX] = "", why_dev[DRIVE_ID_WHY_MAX] = "", why_mark[96] = "";
    /* A device read wants a sector-aligned buffer. */
    unsigned char *raw = malloc(DRIVE_ID_UFS_BYTES + 4096u);
    if (raw) {
        unsigned char *buf = (unsigned char *)(((uintptr_t)raw + 4095u) & ~(uintptr_t)4095u);
        (void)drive_id_lookup(&OPS, NULL, job->kind, job->on, job->from, job->marker_only, buf, id, why_dev,
                              sizeof why_dev, why_mark, sizeof why_mark);
        free(raw);
    } else {
        snprintf(why_dev, sizeof why_dev, "no memory");
    }
    if (!job->marker_only)
        PLOG(id[0] ? PLOG_INFO : PLOG_WARN, PLOG_FILES, "drive %s (%s): %s [%s%s%s]", job->on, job->from,
             id[0] ? id : "no id", why_dev, why_mark[0] ? "; " : "", why_mark);
    pthread_mutex_lock(&g_mu);
    {
        slot_t *s = &g_slots[job->slot];
        if (s->state == PENDING && s->token == job->token) {
            snprintf(s->id, sizeof s->id, "%s", id);
            if (!job->marker_only) snprintf(s->why_dev, sizeof s->why_dev, "%s", why_dev);
            snprintf(s->why_mark, sizeof s->why_mark, "%s", why_mark);
            s->state = DONE;
        }
    }
    free(job);
    g_live--;
    pthread_mutex_unlock(&g_mu);
    return NULL;
}

/* Starts a look-up on a filled-in slot. g_mu is held. */
static void dispatch(int slot, int marker_only) {
    slot_t *s = &g_slots[slot];
    job_t *job;
    pthread_t t;
    pthread_attr_t attr;
    int rc;
    if (g_stop || !(job = calloc(1, sizeof *job))) {
        s->state = DONE;
        return;
    }
    s->token = ++g_token;
    s->state = PENDING;
    s->started_ms = now_ms();
    job->slot = slot;
    job->token = s->token;
    job->kind = s->kind;
    job->marker_only = marker_only;
    snprintf(job->on, sizeof job->on, "%s", s->on);
    snprintf(job->from, sizeof job->from, "%s", s->from);
    pthread_attr_init(&attr);
    pthread_attr_setdetachstate(&attr, PTHREAD_CREATE_DETACHED);
    g_live++;
    rc = pthread_create(&t, &attr, look_up, job);
    pthread_attr_destroy(&attr);
    if (rc != 0) {
        g_live--;
        free(job);
        s->state = DONE; /* no id for now */
    }
}

/* The slot of a mount, its look-up started unless it is known or under way; -1 when it is no drive
 * (or there is no room). g_mu is held. */
static int begin(const drive_mount_t *m, unsigned gen) {
    int kind = drive_id_read_kind(m->on, m->fstype, m->from), i, at = -1;
    slot_t *s;
    if (kind == DRIVE_ID_READ_NONE || strlen(m->on) >= sizeof g_slots[0].on || strlen(m->from) >= sizeof g_slots[0].from)
        return -1;
    for (i = 0; i < SLOTS; i++) {
        s = &g_slots[i];
        if (s->state != EMPTY && strcmp(s->on, m->on) == 0 && strcmp(s->from, m->from) == 0 && s->fsid0 == m->fsid0 &&
            s->fsid1 == m->fsid1 && s->blocks == m->blocks) {
            s->gen = gen;
            if (s->state == DONE && s->id[0] == 0) dispatch(i, 1);
            return i;
        }
    }
    for (i = 0; i < SLOTS && at < 0; i++)
        if (g_slots[i].state == EMPTY) at = i;
    if (at < 0) return -1;
    s = &g_slots[at];
    memset(s, 0, sizeof *s);
    snprintf(s->on, sizeof s->on, "%s", m->on);
    snprintf(s->from, sizeof s->from, "%s", m->from);
    s->fsid0 = m->fsid0;
    s->fsid1 = m->fsid1;
    s->blocks = m->blocks;
    s->gen = gen;
    s->kind = kind;
    dispatch(at, 0);
    return at;
}

static void read_out(const drive_mount_t *m, int slot, uint64_t now, char *id, char *why) {
    const slot_t *s;
    if (slot < 0) {
        /* A drive slot that is no drive (an image, a view): say so. */
        if (strncmp(m->on, "/mnt/", 5) != 0) return;
        if (drive_id_read_kind(m->on, m->fstype, m->from) == DRIVE_ID_READ_NONE)
            snprintf(why, DRIVE_ID_WHY_MAX, "not a drive: %s", m->fstype);
        else
            snprintf(why, DRIVE_ID_WHY_MAX, "no room to look it up");
        return;
    }
    s = &g_slots[slot];
    if (s->state == DONE) snprintf(id, DRIVE_ID_MAX, "%s", s->id);
    if (s->state == DONE || s->why_dev[0]) /* looking at its marker again: the last answer stands */
        snprintf(why, DRIVE_ID_WHY_MAX, "%s%s%s", s->why_dev, s->why_dev[0] && s->why_mark[0] ? "; " : "", s->why_mark);
    else if (hung(s, now))
        snprintf(why, DRIVE_ID_WHY_MAX, "the drive did not answer the lookup (over %d s)", HUNG_MS / 1000);
    else
        snprintf(why, DRIVE_ID_WHY_MAX, "still looking (over %d ms)", DRIVE_IDS_WAIT_MS);
}

void drive_ids_for(const drive_mount_t *m, int n, char (*ids)[DRIVE_ID_MAX], char (*whys)[DRIVE_ID_WHY_MAX]) {
    int i, waited, pending;
    unsigned gen;
    int *slots;
    for (i = 0; i < n; i++) {
        int own = strcmp(m[i].on, "/user") == 0 || strcmp(m[i].on, "/data") == 0;
        snprintf(ids[i], DRIVE_ID_MAX, "%s", own ? "internal" : "");
        whys[i][0] = 0;
    }
    if (n <= 0 || !(slots = malloc((size_t)n * sizeof *slots))) return;
    pthread_mutex_lock(&g_mu);
    gen = ++g_gen;
    /* A mount that is gone is forgotten before the new ones are looked at: another drive in the same
     * port can look the same (two sticks of one model) and must never get the old one's id. */
    for (i = 0; i < SLOTS; i++) {
        int k, there = 0;
        for (k = 0; k < n && !there; k++)
            there = strcmp(g_slots[i].on, m[k].on) == 0 && strcmp(g_slots[i].from, m[k].from) == 0;
        if (g_slots[i].state != EMPTY && !there) memset(&g_slots[i], 0, sizeof g_slots[i]);
    }
    for (i = 0; i < n; i++) slots[i] = begin(&m[i], gen);
    for (i = 0; i < SLOTS; i++)
        if (g_slots[i].state != EMPTY && g_slots[i].gen != gen) memset(&g_slots[i], 0, sizeof g_slots[i]);
    for (waited = 0;; waited += 10) {
        uint64_t now = now_ms();
        for (pending = 0, i = 0; i < n; i++)
            if (slots[i] >= 0 && g_slots[slots[i]].state == PENDING && !hung(&g_slots[slots[i]], now)) pending = 1;
        if (!pending || waited >= DRIVE_IDS_WAIT_MS) break;
        pthread_mutex_unlock(&g_mu);
        usleep(10 * 1000);
        pthread_mutex_lock(&g_mu);
        /* another list meanwhile may have dropped a slot this one counted on */
        for (i = 0; i < n; i++)
            if (slots[i] >= 0 && strcmp(g_slots[slots[i]].on, m[i].on) != 0) slots[i] = -1;
    }
    for (i = 0; i < n; i++) read_out(&m[i], slots[i], now_ms(), ids[i], whys[i]);
    pthread_mutex_unlock(&g_mu);
    free(slots);
}

void drive_ids_stop(void) {
    int i, live = 1;
    for (i = 0; i < 150 && live; i++) {
        pthread_mutex_lock(&g_mu);
        g_stop = 1;
        live = g_live;
        pthread_mutex_unlock(&g_mu);
        if (live) usleep(20 * 1000);
    }
}
