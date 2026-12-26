/* A fake PS4 for the helper's C on this computer: every Sony library call and FreeBSD-only kernel
 * interface the helper uses, answered from memory, plus a control surface for the tests
 * (ctest_*; src/lib.rs). Nothing here touches this computer's processes, mounts or kernel.
 *
 * What it stands in for:
 *   - libkernel: notifications (kept, so a test reads the pairing code off the "TV"), app info,
 *     Neo (PS4 Pro) detection, temperatures, module loading and dlsym (libSceBgft and
 *     libSceUserService resolve to the fakes below).
 *   - libSceSystemService / libSceLncUtil: the running game (big app), launch, kill, reboot,
 *     power off, rest.
 *   - libSceUserService: the foreground user, names, login list, delete.
 *   - libSceRegMgr: a small key/value registry (int, string, binary).
 *   - libSceBgft / libSceAppInstUtil: the background installer (tasks, progress, stop,
 *     unregister) and installed titles.
 *   - libSceLibcMspace: the helper's pool, on this computer's malloc.
 *   - FreeBSD: sysctl (process table, kern.msgbuf), getmntinfo, unmount, kill (csrc/bsd/). */
#include <errno.h>
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/types.h>
#include <unistd.h>

#include "bsd/sys/mount.h"
#include "bsd/sys/sysctl.h"

/* The macros of csrc/bsd rename the helper's calls; this file defines the renamed ones. */
#undef kill
#undef sysctl
#undef sysctlbyname
#undef getmntinfo
#undef unmount

static pthread_mutex_t g_mu = PTHREAD_MUTEX_INITIALIZER;
#define LOCK() pthread_mutex_lock(&g_mu)
#define UNLOCK() pthread_mutex_unlock(&g_mu)

/* ---- notifications ---------------------------------------------------------------------- */

typedef struct {
    char useless1[45];
    char message[3075];
} notify_request_t;

static char g_last_note[3075];
static uint32_t g_notes;

int sceKernelSendNotificationRequest(int dev, notify_request_t *req, size_t size, int blocking) {
    (void)dev;
    (void)size;
    (void)blocking;
    LOCK();
    snprintf(g_last_note, sizeof g_last_note, "%s", req ? req->message : "");
    g_notes++;
    UNLOCK();
    return 0;
}

uint32_t ctest_notification_count(void) {
    uint32_t n;
    LOCK();
    n = g_notes;
    UNLOCK();
    return n;
}

/* The newest notification's text (NUL-terminated, cut to cap). */
void ctest_last_notification(char *out, size_t cap) {
    if (!cap) return;
    LOCK();
    snprintf(out, cap, "%s", g_last_note);
    UNLOCK();
}

/* ---- console identity, temperatures ------------------------------------------------------ */

static int g_neo = 1;
static int g_cpu_temp = 52, g_soc_temp = 48, g_temps_rc = 0;

int sceKernelIsAuthenticNeo(void) { return g_neo; }
void ctest_set_neo(int neo) { g_neo = neo; }

int sceKernelGetCpuTemperature(int *c) {
    if (g_temps_rc) return g_temps_rc;
    *c = g_cpu_temp;
    return 0;
}
int sceKernelGetSocSensorTemperature(int sensor, int *c) {
    (void)sensor;
    if (g_temps_rc) return g_temps_rc;
    *c = g_soc_temp;
    return 0;
}
void ctest_set_temps(int cpu, int soc, int rc) {
    g_cpu_temp = cpu;
    g_soc_temp = soc;
    g_temps_rc = rc;
}

/* ---- processes: app info and the kernel's process table ---------------------------------- */

typedef struct {
    uint32_t app_id;
    uint64_t unknown1;
    char title_id[14];
    char unknown2[0x3c];
} fake_app_info_t;

typedef struct {
    int pid, ppid;
    long flag;
    const char *comm;
    uint32_t app_id;
    const char *title_id;
    int alive;
} fake_proc_t;

/* The PS4's processes; pid 0 in the table is the test process itself (the helper). */
static fake_proc_t g_procs[] = {
    { 1, 0, 0x200, "init", 0, "", 1 },         /* P_SYSTEM: the kernel's own */
    { 50, 1, 0, "SceShellUI", 0x7, "NPXS20001", 1 },
    { 80, 1, 0, "eboot.bin", 0x60000101u, "CUSA00001", 1 },
    { 81, 1, 0, "ftpsrv-ps4.elf", 0, "", 1 },
    { 0, 1, 0, "ps4upload.elf", 0, "", 1 },
};
#define NPROCS (sizeof g_procs / sizeof g_procs[0])
static int g_killed[16];
static unsigned g_nkilled;

static fake_proc_t *proc_by_pid(int pid) {
    size_t i;
    for (i = 0; i < NPROCS; i++) {
        int p = g_procs[i].pid ? g_procs[i].pid : (int)getpid();
        if (p == pid && g_procs[i].alive) return &g_procs[i];
    }
    return NULL;
}

int sceKernelGetAppInfo(pid_t pid, fake_app_info_t *info) {
    fake_proc_t *p;
    int rc = -1;
    LOCK();
    if ((p = proc_by_pid((int)pid)) != NULL && p->app_id) {
        memset(info, 0, sizeof *info);
        info->app_id = p->app_id;
        snprintf(info->title_id, sizeof info->title_id, "%s", p->title_id);
        rc = 0;
    }
    UNLOCK();
    return rc;
}

static void fill_ki(struct ctest_kinfo_proc *ki, const fake_proc_t *p) {
    memset(ki, 0, sizeof *ki);
    ki->ki_structsize = (int)sizeof *ki;
    ki->ki_pid = p->pid ? p->pid : (int)getpid();
    ki->ki_ppid = p->ppid;
    ki->ki_flag = p->flag;
    ki->ki_rssize = 256;
    snprintf(ki->ki_comm, sizeof ki->ki_comm, "%s", p->comm);
    ki->ki_numthreads = 3;
}

static char g_msgbuf[8192] = "<6>ps4: kernel up\n<6>ps4: usb0 attached\n";
static int g_msgbuf_set;

int ctest_sysctl(const int *name, unsigned namelen, void *old, size_t *oldlen, const void *newp, size_t newlen) {
    (void)newp;
    (void)newlen;
    if (namelen != 4 || name[0] != CTL_KERN || name[1] != KERN_PROC) {
        errno = ENOENT;
        return -1;
    }
    LOCK();
    if (name[2] == KERN_PROC_PROC) {
        size_t n = 0, i, need;
        for (i = 0; i < NPROCS; i++) n += g_procs[i].alive ? 1 : 0;
        need = n * sizeof(struct ctest_kinfo_proc);
        if (!old) {
            *oldlen = need;
        } else if (*oldlen < need) {
            UNLOCK();
            errno = ENOMEM;
            return -1;
        } else {
            struct ctest_kinfo_proc *ki = old;
            for (i = 0; i < NPROCS; i++)
                if (g_procs[i].alive) fill_ki(ki++, &g_procs[i]);
            *oldlen = need;
        }
        UNLOCK();
        return 0;
    }
    if (name[2] == KERN_PROC_PID) {
        fake_proc_t *p = proc_by_pid(name[3]);
        if (!p || !old || *oldlen < sizeof(struct ctest_kinfo_proc)) {
            UNLOCK();
            if (oldlen) *oldlen = 0;
            return 0; /* FreeBSD answers an empty table for a pid that is gone */
        }
        fill_ki(old, p);
        *oldlen = sizeof(struct ctest_kinfo_proc);
        UNLOCK();
        return 0;
    }
    UNLOCK();
    errno = EINVAL;
    return -1;
}

int ctest_sysctlbyname(const char *name, void *old, size_t *oldlen, const void *newp, size_t newlen) {
    size_t n;
    (void)newp;
    (void)newlen;
    if (strcmp(name, "kern.msgbuf") != 0) {
        errno = ENOENT;
        return -1;
    }
    LOCK();
    n = strlen(g_msgbuf) + 1;
    if (!old) {
        *oldlen = n;
    } else {
        size_t k = *oldlen < n ? *oldlen : n;
        memcpy(old, g_msgbuf, k);
        *oldlen = k;
    }
    UNLOCK();
    return 0;
}

void ctest_set_msgbuf(const char *text) {
    LOCK();
    snprintf(g_msgbuf, sizeof g_msgbuf, "%s", text);
    g_msgbuf_set = 1;
    UNLOCK();
}

int ctest_kill(pid_t pid, int sig) {
    fake_proc_t *p;
    (void)sig;
    LOCK();
    p = proc_by_pid((int)pid);
    if (!p || !p->pid) { /* never the test process itself */
        UNLOCK();
        errno = ESRCH;
        return -1;
    }
    p->alive = 0;
    if (g_nkilled < sizeof g_killed / sizeof g_killed[0]) g_killed[g_nkilled++] = (int)pid;
    UNLOCK();
    return 0;
}

/* Processes proc.kill stopped, in order (at most cap); the count. */
unsigned ctest_killed(int *out, unsigned cap) {
    unsigned i, n;
    LOCK();
    n = g_nkilled;
    for (i = 0; i < n && i < cap; i++) out[i] = g_killed[i];
    UNLOCK();
    return n;
}

/* ---- mounts ------------------------------------------------------------------------------- */

static struct ctest_statfs g_mounts[3];
static int g_usb0_mounted = 1, g_unmount_errno, g_unmounts;

static void mount_row(struct ctest_statfs *m, const char *on, const char *from, const char *fs, uint64_t blocks,
                      uint64_t avail, uint64_t flags) {
    memset(m, 0, sizeof *m);
    snprintf(m->f_mntonname, sizeof m->f_mntonname, "%s", on);
    snprintf(m->f_mntfromname, sizeof m->f_mntfromname, "%s", from);
    snprintf(m->f_fstypename, sizeof m->f_fstypename, "%s", fs);
    m->f_bsize = 32768;
    m->f_blocks = blocks;
    m->f_bfree = avail;
    m->f_bavail = (int64_t)avail;
    m->f_flags = flags;
}

int ctest_getmntinfo(struct ctest_statfs **mntbufp, int flags) {
    int n = 0;
    (void)flags;
    LOCK();
    mount_row(&g_mounts[n++], "/system", "/dev/da0x4.crypt", "exfatfs", 1000, 10, 0x1); /* not wanted */
    mount_row(&g_mounts[n++], "/user", "/dev/da0x15.crypt", "ufs", 30000000, 12000000, 0);
    if (g_usb0_mounted) mount_row(&g_mounts[n++], "/mnt/usb0", "/dev/da1s1", "exfatfs", 4000000, 3000000, 0);
    UNLOCK();
    *mntbufp = g_mounts;
    return n;
}

int ctest_unmount(const char *dir, int flags) {
    (void)flags;
    LOCK();
    g_unmounts++;
    if (g_unmount_errno) {
        errno = g_unmount_errno;
        UNLOCK();
        return -1;
    }
    if (strcmp(dir, "/mnt/usb0") == 0) g_usb0_mounted = 0;
    UNLOCK();
    return 0;
}

/* The USB drive in usb0: mounted or not; an errno the next unmount fails with (0: it works). */
void ctest_set_usb0(int mounted, int unmount_errno) {
    LOCK();
    g_usb0_mounted = mounted;
    g_unmount_errno = unmount_errno;
    UNLOCK();
}
int ctest_unmount_count(void) { return g_unmounts; }

/* ---- the running game, launcher, power ---------------------------------------------------- */

static int g_big_app; /* 0: no game; else its app id (0x6000xxxx) */
static int g_launches, g_kills, g_reboots, g_poweroffs, g_standbys;
static char g_last_launch[16];
static int g_launch_rc; /* 0: launches work (answer an app id) */

int sceSystemServiceGetAppIdOfBigApp(void) { return g_big_app ? g_big_app : -1; }
int sceLncUtilInitialize(void) { return 0; }
static int g_launch_delay_ms;

/* A launch takes this long to answer. */
void ctest_set_launch_delay_ms(int ms) { g_launch_delay_ms = ms; }

int sceLncUtilLaunchApp(const char *title_id, const char **argv, void *param) {
    (void)argv;
    (void)param;
    if (g_launch_delay_ms > 0) usleep((useconds_t)g_launch_delay_ms * 1000u);
    LOCK();
    g_launches++;
    snprintf(g_last_launch, sizeof g_last_launch, "%s", title_id);
    if (g_launch_rc) {
        UNLOCK();
        return g_launch_rc;
    }
    g_big_app = 0x60000101;
    UNLOCK();
    return g_big_app;
}
int sceLncUtilKillApp(uint32_t app_id) {
    LOCK();
    g_kills++;
    if ((int)app_id == g_big_app) g_big_app = 0;
    UNLOCK();
    return 0;
}
int sceSystemServiceRequestReboot(void) { return ++g_reboots, 0; }
int sceSystemServiceRequestPowerOff(void) { return ++g_poweroffs, 0; }
int sceSystemStateMgrEnterStandby(void) { return ++g_standbys, 0; }

void ctest_set_big_app(int app_id) { g_big_app = app_id; }
void ctest_set_launch_rc(int rc) { g_launch_rc = rc; }
/* 0 launches, 1 kills, 2 reboots, 3 power offs, 4 rests. */
int ctest_count(int what) {
    switch (what) {
    case 0: return g_launches;
    case 1: return g_kills;
    case 2: return g_reboots;
    case 3: return g_poweroffs;
    case 4: return g_standbys;
    default: return -1;
    }
}
void ctest_last_launch(char *out, size_t cap) { snprintf(out, cap, "%s", g_last_launch); }

/* ---- the user service --------------------------------------------------------------------- */

typedef struct {
    int32_t id;
    char name[17];
} fake_user_t;
static fake_user_t g_users[4] = { { 0x10000001, "Alice" }, { 0x10000002, "Bob" }, { -1, "" }, { -1, "" } };
static int32_t g_fg_user = 0x10000001;

int sceUserServiceInitialize(void *params) {
    (void)params;
    return 0;
}
int sceUserServiceGetForegroundUser(int32_t *u) {
    if (g_fg_user <= 0) return (int)0x80960007u; /* nobody signed in */
    *u = g_fg_user;
    return 0;
}
void ctest_set_foreground_user(int32_t u) { g_fg_user = u; }

static int uss_get_name(int32_t uid, char *buf, size_t size) {
    int i, rc = (int)0x80960002u;
    LOCK();
    for (i = 0; i < 4; i++)
        if (g_users[i].id == uid && uid > 0) {
            snprintf(buf, size, "%s", g_users[i].name);
            rc = 0;
        }
    UNLOCK();
    return rc;
}
static int uss_set_name(int32_t uid, const char *name) {
    int i, rc = (int)0x80960002u;
    LOCK();
    for (i = 0; i < 4; i++)
        if (g_users[i].id == uid && uid > 0) {
            snprintf(g_users[i].name, sizeof g_users[i].name, "%s", name);
            rc = 0;
        }
    UNLOCK();
    return rc;
}
static int uss_destroy(int32_t uid) {
    int i, rc = (int)0x80960002u;
    LOCK();
    for (i = 0; i < 4; i++)
        if (g_users[i].id == uid && uid > 0) {
            g_users[i].id = -1;
            g_users[i].name[0] = 0;
            rc = 0;
        }
    UNLOCK();
    return rc;
}
/* Signed in: the foreground user only. */
static int uss_login(int32_t ids[4]) {
    int i;
    for (i = 0; i < 4; i++) ids[i] = -1;
    if (g_fg_user > 0) ids[0] = g_fg_user;
    return 0;
}

/* ---- the registry ------------------------------------------------------------------------- */

#define REG_MAX 256
#define REG_NOT_FOUND ((int)0x800d0203u)
typedef struct {
    uint32_t key;
    int type; /* 1 int, 2 str, 3 bin */
    int32_t i;
    uint32_t len;
    uint8_t b[64];
} reg_t;
static reg_t g_reg[REG_MAX];
static unsigned g_nreg;
static int g_reg_set_rc; /* nonzero: every set fails with it */

static reg_t *reg_find(uint32_t key) {
    unsigned i;
    for (i = 0; i < g_nreg; i++)
        if (g_reg[i].key == key) return &g_reg[i];
    return NULL;
}
static reg_t *reg_slot(uint32_t key) {
    reg_t *r = reg_find(key);
    if (!r && g_nreg < REG_MAX) {
        r = &g_reg[g_nreg++];
        memset(r, 0, sizeof *r);
        r->key = key;
    }
    return r;
}

int sceRegMgrGetInt(uint32_t key, int32_t *v) {
    reg_t *r;
    int rc = REG_NOT_FOUND;
    LOCK();
    if ((r = reg_find(key)) && r->type == 1) {
        *v = r->i;
        rc = 0;
    }
    UNLOCK();
    return rc;
}
int sceRegMgrGetStr(uint32_t key, char *buf, uint32_t size) {
    reg_t *r;
    int rc = REG_NOT_FOUND;
    LOCK();
    if ((r = reg_find(key)) && r->type == 2 && size) {
        uint32_t n = r->len < size - 1 ? r->len : size - 1;
        memcpy(buf, r->b, n);
        buf[n] = 0;
        rc = 0;
    }
    UNLOCK();
    return rc;
}
int sceRegMgrGetBin(uint32_t key, void *buf, uint32_t size) {
    reg_t *r;
    int rc = REG_NOT_FOUND;
    LOCK();
    if ((r = reg_find(key)) && r->type == 3) {
        memset(buf, 0, size);
        memcpy(buf, r->b, r->len < size ? r->len : size);
        rc = 0;
    }
    UNLOCK();
    return rc;
}
int sceRegMgrSetInt(uint32_t key, int32_t v) {
    reg_t *r;
    LOCK();
    if (g_reg_set_rc || !(r = reg_slot(key))) {
        UNLOCK();
        return g_reg_set_rc ? g_reg_set_rc : -1;
    }
    r->type = 1;
    r->i = v;
    UNLOCK();
    return 0;
}
int sceRegMgrSetStr(uint32_t key, const char *s, uint32_t size) {
    reg_t *r;
    uint32_t n = (uint32_t)strnlen(s, size);
    LOCK();
    if (g_reg_set_rc || !(r = reg_slot(key))) {
        UNLOCK();
        return g_reg_set_rc ? g_reg_set_rc : -1;
    }
    r->type = 2;
    r->len = n < sizeof r->b ? n : (uint32_t)sizeof r->b;
    memcpy(r->b, s, r->len);
    UNLOCK();
    return 0;
}
int sceRegMgrSetBin(uint32_t key, const void *buf, uint32_t size) {
    reg_t *r;
    LOCK();
    if (g_reg_set_rc || !(r = reg_slot(key))) {
        UNLOCK();
        return g_reg_set_rc ? g_reg_set_rc : -1;
    }
    r->type = 3;
    r->len = size < sizeof r->b ? size : (uint32_t)sizeof r->b;
    memcpy(r->b, buf, r->len);
    UNLOCK();
    return 0;
}
void ctest_reg_set_fail(int rc) { g_reg_set_rc = rc; }
/* An empty registry (each test seeds its own). */
void ctest_reg_clear(void) {
    LOCK();
    g_nreg = 0;
    UNLOCK();
}
/* The tests seed and read the registry through the same calls. */
int ctest_reg_put_int(uint32_t key, int32_t v) { return sceRegMgrSetInt(key, v); }
int ctest_reg_put_str(uint32_t key, const char *s) { return sceRegMgrSetStr(key, s, (uint32_t)strlen(s) + 1); }
int ctest_reg_put_bin(uint32_t key, const uint8_t *b, uint32_t n) { return sceRegMgrSetBin(key, b, n); }
int ctest_reg_get_int(uint32_t key, int32_t *v) { return sceRegMgrGetInt(key, v); }
int ctest_reg_get_str(uint32_t key, char *buf, uint32_t size) { return sceRegMgrGetStr(key, buf, size); }

/* ---- the background installer (libSceBgft) and installed titles --------------------------- */

typedef struct {
    int user_id;
    int entitlement_type;
    const char *id;
    const char *content_url;
    const char *content_ex_url;
    const char *content_name;
    const char *icon_path;
    const char *sku_id;
    int option;
    const char *playgo_scenario_id;
    const char *release_date;
    const char *package_type;
    const char *package_sub_type;
    unsigned long package_size;
} bgft_param_t;
typedef struct {
    bgft_param_t param;
    unsigned int slot;
} bgft_param_ex_t;
typedef struct {
    unsigned int bits;
    int error_result;
    unsigned long length;
    unsigned long transferred;
    unsigned long length_total;
    unsigned long transferred_total;
    unsigned int num_index;
    unsigned int num_total;
    unsigned int rest_sec;
    unsigned int rest_sec_total;
    int preparing_percent;
    int local_copy_percent;
} bgft_progress_t;

typedef struct {
    int task;
    int started, stopped, unregistered;
    unsigned long size;
    char content_id[40];
    char url[512];
    char type[8];
    int user_id;
} fake_task_t;
static fake_task_t g_tasks[32];
static int g_ntasks;
static char g_installed[16][40]; /* content ids (and title ids, for AppExists) */
static int g_ninstalled;
static int g_bgft_inits;
static char g_listed[40]; /* a content id with a download on the PS4's list already */

/* A download of this content id is on the PS4's list already ("": none). */
void ctest_mark_listed(const char *id) {
    LOCK();
    snprintf(g_listed, sizeof g_listed, "%s", id);
    UNLOCK();
}

static int installed(const char *id) {
    int i;
    for (i = 0; i < g_ninstalled; i++)
        if (strcmp(g_installed[i], id) == 0) return 1;
    return 0;
}

/* A content id or title id the PS4 has installed. */
void ctest_mark_installed(const char *id) {
    LOCK();
    if (g_ninstalled < 16) snprintf(g_installed[g_ninstalled++], 40, "%s", id);
    UNLOCK();
}

static int bgft_init(void *params) {
    (void)params;
    g_bgft_inits++;
    return 0;
}
static int bgft_register(const bgft_param_t *p, int *task) {
    fake_task_t *t;
    LOCK();
    if (installed(p->id)) {
        UNLOCK();
        return (int)0x80990088u; /* already installed */
    }
    if (g_listed[0] && strcmp(g_listed, p->id) == 0) {
        UNLOCK();
        return (int)0x80990015u; /* a download of it is on the list already */
    }
    if (g_ntasks >= 32) {
        UNLOCK();
        return (int)0x80990001u;
    }
    t = &g_tasks[g_ntasks];
    memset(t, 0, sizeof *t);
    t->task = 100 + g_ntasks;
    t->size = p->package_size;
    t->user_id = p->user_id;
    snprintf(t->content_id, sizeof t->content_id, "%s", p->id);
    snprintf(t->url, sizeof t->url, "%s", p->content_url);
    snprintf(t->type, sizeof t->type, "%s", p->package_type);
    *task = t->task;
    g_ntasks++;
    UNLOCK();
    return 0;
}
static int bgft_register_local(bgft_param_ex_t *p, int *task) { return bgft_register(&p->param, task); }
static int bgft_register_url(bgft_param_t *p, int *task) { return bgft_register(p, task); }
static fake_task_t *task_of(int task) {
    int i;
    for (i = 0; i < g_ntasks; i++)
        if (g_tasks[i].task == task && !g_tasks[i].unregistered) return &g_tasks[i];
    return NULL;
}
static int bgft_start(int task) {
    fake_task_t *t;
    LOCK();
    t = task_of(task);
    if (t) t->started = 1;
    UNLOCK();
    return t ? 0 : (int)0x80990002u;
}
static int bgft_progress(int task, bgft_progress_t *pr) {
    fake_task_t *t;
    LOCK();
    t = task_of(task);
    if (t) {
        pr->length = t->size;
        pr->transferred = t->stopped ? t->size / 2 : t->size; /* a started task finishes at once */
        pr->rest_sec = 0;
    }
    UNLOCK();
    return t ? 0 : (int)0x80990002u;
}
static int bgft_stop(int task) {
    fake_task_t *t;
    LOCK();
    t = task_of(task);
    if (t) t->stopped = 1;
    UNLOCK();
    return t ? 0 : (int)0x80990002u;
}
static int bgft_unregister(int task) {
    fake_task_t *t;
    LOCK();
    t = task_of(task);
    if (t) t->unregistered = 1;
    UNLOCK();
    return t ? 0 : (int)0x80990002u;
}

/* The installer's tasks, as JSON lines into out: {task,content_id,url,type,size,started,stopped,unregistered,user}. */
size_t ctest_bgft_tasks(char *out, size_t cap) {
    size_t at = 0;
    int i, w;
    LOCK();
    for (i = 0; i < g_ntasks && at < cap; i++) {
        const fake_task_t *t = &g_tasks[i];
        w = snprintf(out + at, cap - at,
                     "{\"task\":%d,\"content_id\":\"%s\",\"url\":\"%s\",\"type\":\"%s\",\"size\":%lu,\"started\":%d,"
                     "\"stopped\":%d,\"unregistered\":%d,\"user\":%d}\n",
                     t->task, t->content_id, t->url, t->type, t->size, t->started, t->stopped, t->unregistered,
                     t->user_id);
        if (w < 0 || (size_t)w >= cap - at) break;
        at += (size_t)w;
    }
    UNLOCK();
    return at;
}
int ctest_bgft_inits(void) { return g_bgft_inits; }

static int g_uninstalls, g_uninstall_patches;
int sceAppInstUtilInitialize(void) { return 0; }
int sceAppInstUtilAppExists(const char *title_id, int *exists) {
    LOCK();
    *exists = installed(title_id);
    UNLOCK();
    return 0;
}
int sceAppInstUtilAppUnInstall(const char *title_id) {
    int i;
    LOCK();
    g_uninstalls++;
    for (i = 0; i < g_ninstalled; i++)
        if (strcmp(g_installed[i], title_id) == 0) g_installed[i][0] = 0;
    UNLOCK();
    return 0;
}
int sceAppInstUtilAppUnInstallPat(const char *title_id) {
    (void)title_id;
    return ++g_uninstall_patches, 0;
}
/* One add-on: the fake drive has no /user/addcont, so the helper answers not_installed before
 * this is reached; it is here for the link. */
int sceAppInstUtilAppUnInstallAddcont(const char *title_id, const char *addcont_name) {
    (void)title_id;
    (void)addcont_name;
    return 0;
}
int ctest_uninstalls(int patches) { return patches ? g_uninstall_patches : g_uninstalls; }

/* ---- modules and dlsym -------------------------------------------------------------------- */

#define H_BGFT 0x1001
#define H_USS 0x1002
static int g_modules_off;

int sceKernelLoadStartModule(const char *path, size_t argc, const void *argv, uint32_t flags, void *opt, int *res) {
    (void)argc;
    (void)argv;
    (void)flags;
    (void)opt;
    if (res) *res = 0;
    if (g_modules_off) return (int)0x80020002u;
    if (strstr(path, "libSceBgft")) return H_BGFT;
    if (strstr(path, "libSceUserService")) return H_USS;
    return (int)0x80020002u; /* not found */
}

/* Nonzero: no module loads (the installer and the user calls are unavailable). Before first use. */
void ctest_set_modules_off(int off) { g_modules_off = off; }

int sceKernelDlsym(int handle, const char *symbol, void **addr) {
    static const struct {
        int h;
        const char *name;
        void *fn;
    } T[] = {
        { H_BGFT, "sceBgftServiceIntInit", (void *)bgft_init },
        { H_BGFT, "sceBgftServiceIntDownloadRegisterTaskByStorageEx", (void *)bgft_register_local },
        { H_BGFT, "sceBgftServiceIntDownloadRegisterTask", (void *)bgft_register_url },
        { H_BGFT, "sceBgftServiceIntDebugDownloadRegisterPkg", (void *)bgft_register_local },
        { H_BGFT, "sceBgftServiceDownloadStartTask", (void *)bgft_start },
        { H_BGFT, "sceBgftServiceDownloadGetProgress", (void *)bgft_progress },
        { H_BGFT, "sceBgftServiceDownloadStopTask", (void *)bgft_stop },
        { H_BGFT, "sceBgftServiceIntDownloadUnregisterTask", (void *)bgft_unregister },
        { H_USS, "sceUserServiceGetUserName", (void *)uss_get_name },
        { H_USS, "sceUserServiceSetUserName", (void *)uss_set_name },
        { H_USS, "sceUserServiceDestroyUser", (void *)uss_destroy },
        { H_USS, "sceUserServiceGetForegroundUser", (void *)sceUserServiceGetForegroundUser },
        { H_USS, "sceUserServiceGetLoginUserIdList", (void *)uss_login },
    };
    size_t i;
    for (i = 0; i < sizeof T / sizeof T[0]; i++)
        if (T[i].h == handle && strcmp(T[i].name, symbol) == 0) {
            *addr = T[i].fn;
            return 0;
        }
    *addr = NULL;
    return (int)0x80020002u;
}

/* The users the user service knows, as "id:name;" pairs. */
void ctest_users(char *out, size_t cap) {
    size_t at = 0;
    int i, w;
    if (!cap) return;
    out[0] = 0;
    LOCK();
    for (i = 0; i < 4; i++) {
        if (g_users[i].id <= 0) continue;
        w = snprintf(out + at, cap - at, "%d:%s;", (int)g_users[i].id, g_users[i].name);
        if (w < 0 || (size_t)w >= cap - at) break;
        at += (size_t)w;
    }
    UNLOCK();
}

/* ---- the helper's pool (libSceLibcMspace) on this computer's malloc ----------------------- */

void *sceLibcMspaceCreate(const char *name, void *base, size_t capacity, unsigned int flag) {
    (void)name;
    (void)capacity;
    (void)flag;
    return base; /* any non-NULL handle: the calls below never look at it */
}
void *sceLibcMspaceMalloc(void *msp, size_t size) {
    (void)msp;
    return malloc(size);
}
void *sceLibcMspaceCalloc(void *msp, size_t n, size_t size) {
    (void)msp;
    return calloc(n, size);
}
void *sceLibcMspaceRealloc(void *msp, void *p, size_t size) {
    (void)msp;
    return realloc(p, size);
}
int sceLibcMspaceFree(void *msp, void *p) {
    (void)msp;
    free(p);
    return 0;
}
int sceLibcMspacePosixMemalign(void *msp, void **p, size_t boundary, size_t size) {
    (void)msp;
    return posix_memalign(p, boundary, size);
}
size_t sceLibcMspaceMallocUsableSize(void *p) {
    (void)p;
    return 0;
}

/* ---- guest controllers (vpad_ps4.c is not built here) ------------------------------------- */

/* As a PS4 whose libScePad has no virtual-device calls answers. */
int vpad_rpc(uint16_t method, const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len) {
    static const char no[] = "{\"ok\":false,\"err\":\"vpad_unsupported\"}";
    (void)method;
    (void)body;
    (void)len;
    if (cap < sizeof no - 1) return -1;
    memcpy(out, no, sizeof no - 1);
    *out_len = sizeof no - 1;
    return 0;
}

void vpad_console_stop(void) {}

/* ---- cheats and automatic pairing (cheats_mem.c and rp_pair.c are not built here) ---------- */

static int console_only(uint8_t *out, size_t cap, size_t *out_len) {
    static const char no[] = "{\"ok\":false,\"err\":\"not_supported\"}";
    if (sizeof no - 1 > cap) return -1;
    memcpy(out, no, sizeof no - 1);
    *out_len = sizeof no - 1;
    return 0;
}

int cheats_status_rpc(uint8_t *out, size_t cap, size_t *out_len);
int cheats_status_rpc(uint8_t *out, size_t cap, size_t *out_len) {
    return console_only(out, cap, out_len);
}

int cheats_toggle_rpc(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len);
int cheats_toggle_rpc(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len) {
    (void)body, (void)len;
    return console_only(out, cap, out_len);
}

int rp_request_rpc(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len);
int rp_request_rpc(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len) {
    (void)body, (void)len;
    return console_only(out, cap, out_len);
}

/* No PS4 here to make a pairing number. */
int rp_pair_offered(void);
int rp_pair_offered(void) { return 0; }

int rp_cancel_rpc(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len);
int rp_cancel_rpc(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len) {
    (void)body, (void)len;
    return console_only(out, cap, out_len);
}

/* ---- the console's Tailscale (tailnet_node.c is not built here): off, and turning it on fails - */

int tailnet_node_call(const char *body, size_t len, char *out, size_t cap) {
    (void)body;
    (void)len;
    return snprintf(out, cap, "{\"ok\":true,\"enabled\":false,\"state\":\"off\"}");
}

int tailnet_node_let_in(uint32_t ip_net) {
    (void)ip_net;
    return 0;
}

/* console_hw.c is the console's own (build.rs): here each of its methods says it is not on this PS4. */
static int not_here(uint8_t *out, size_t cap, size_t *out_len) {
    static const char text[] = "{\"ok\":false,\"err\":\"unavailable\"}";
    if (cap < sizeof text) return -1;
    memcpy(out, text, sizeof text - 1);
    *out_len = sizeof text - 1;
    return 0;
}
int net_interfaces_rpc(uint8_t *out, size_t cap, size_t *out_len) { return not_here(out, cap, out_len); }
int power_telemetry_rpc(uint8_t *out, size_t cap, size_t *out_len) { return not_here(out, cap, out_len); }
int time_set_rpc(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len) {
    (void)body;
    (void)len;
    return not_here(out, cap, out_len);
}
int periph_rpc(const char *body, size_t len, uint8_t *out, size_t cap, size_t *out_len) {
    (void)body;
    (void)len;
    return not_here(out, cap, out_len);
}

/* Minion's network shares: minion_smb.c is built in its host-test mode (build.rs), which keeps the
 * saved shares but has no SMB client; here, as in payload/harness/minion_harness.c, no server is
 * ever reached. */
#include "minion_smb.h"
static int no_server(char *err, size_t ecap) {
    snprintf(err, ecap, "unreachable");
    return -1;
}
int msmb_discover(const char *host, uint16_t port, const char *user, const char *password, const char *domain,
                  char names[][96], int max, char *err, size_t ecap) {
    (void)host, (void)port, (void)user, (void)password, (void)domain, (void)names, (void)max;
    return no_server(err, ecap);
}
int msmb_list(const char *id, const char *rel, msmb_entry_t *out, int max, int *more, char *err, size_t ecap) {
    (void)id, (void)rel, (void)out, (void)max;
    if (more) *more = 0;
    return no_server(err, ecap);
}
int msmb_stat(const char *id, const char *rel, msmb_entry_t *out, char *err, size_t ecap) {
    (void)id, (void)rel, (void)out;
    return no_server(err, ecap);
}
long msmb_read(const char *id, const char *rel, uint64_t off, void *buf, size_t len, char *err, size_t ecap) {
    (void)id, (void)rel, (void)off, (void)buf, (void)len;
    return no_server(err, ecap);
}
uint32_t msmb_serve_start(const char *id, const char *rel, char *url, size_t ucap, uint64_t *size, char *err,
                          size_t ecap) {
    (void)id, (void)rel, (void)url, (void)ucap, (void)size;
    no_server(err, ecap);
    return 0;
}
void msmb_serve_stop(uint32_t session) { (void)session; }
