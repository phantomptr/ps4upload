/* The PS4 kernel's (FreeBSD 9) sysctl as the helper uses it, for this computer: the process table
 * (KERN_PROC_PROC, KERN_PROC_PID) and kern.msgbuf. Every call goes to the fake PS4 (fake_bsd.c),
 * never to this computer's kernel; proc.kill's kill() too, so a test never signals a real
 * process. Only the helper's own sources see this folder (build.rs). */
#ifndef PS4UPLOAD_CTEST_SYS_SYSCTL_H
#define PS4UPLOAD_CTEST_SYS_SYSCTL_H

#include <stddef.h>
#include <sys/types.h>

#define CTL_KERN 1
#define KERN_PROC 14
#define KERN_PROC_PID 1
#define KERN_PROC_PROC 8

/* The fields of FreeBSD's struct kinfo_proc the helper reads; ki_numthreads last (KI_NEED). */
struct ctest_kinfo_proc {
    int ki_structsize;
    int ki_pid;
    int ki_ppid;
    long ki_flag;
    long ki_rssize;
    char ki_comm[20];
    int ki_numthreads;
};
#define kinfo_proc ctest_kinfo_proc

int ctest_sysctl(const int *name, unsigned namelen, void *old, size_t *oldlen, const void *newp, size_t newlen);
int ctest_sysctlbyname(const char *name, void *old, size_t *oldlen, const void *newp, size_t newlen);
int ctest_kill(pid_t pid, int sig);
#define sysctl ctest_sysctl
#define sysctlbyname ctest_sysctlbyname
#define kill ctest_kill

/* Linux's sockaddr_in has no sin_len (FreeBSD and macOS do): the helper's net.ports sets it. */
#if defined(__linux__)
#define sin_len sin_zero[0]
#endif

#endif
