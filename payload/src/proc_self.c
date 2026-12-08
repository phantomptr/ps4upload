/* proc_self.h */
#include "proc_self.h"

#include <stdio.h>
#include <string.h>
#include <sys/param.h>
#include <sys/sysctl.h>
#include <sys/user.h>
#include <unistd.h>

void proc_self_name(char *out, size_t cap) {
    static struct kinfo_proc kp; /* large: off the small thread stacks */
    size_t len = sizeof kp, i;
    int mib[4] = { CTL_KERN, KERN_PROC, KERN_PROC_PID, (int)getpid() };
    if (!cap) return;
    memset(&kp, 0, sizeof kp);
    if (sysctl(mib, 4, &kp, &len, NULL, 0) != 0 || len == 0) {
        snprintf(out, cap, "?");
        return;
    }
    kp.ki_comm[sizeof kp.ki_comm - 1] = 0;
    snprintf(out, cap, "%s", kp.ki_comm[0] ? kp.ki_comm : "?");
    for (i = 0; out[i]; i++)
        if ((unsigned char)out[i] < 0x20 || (unsigned char)out[i] > 0x7e) out[i] = '?';
}
