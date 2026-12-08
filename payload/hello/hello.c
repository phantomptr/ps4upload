/* PS4Upload hello: the smallest payload built like the helper (same SDK, same flags).
 * It shows a notification, writes /data/ps4upload/hello.txt and exits. If this starts and the
 * helper does not, the problem is in the helper; if this does not start either, it is the loader
 * or the toolchain. It also logs which process it ran in (pid, parent, name): whether the loader
 * shares one process between payloads. Nothing here needs elevated rights. */
#include <stdio.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>

#include "config.h"
#include "notify.h"
#include "proc_self.h"

int main(void) {
    FILE *f;
    char name[32];
    proc_self_name(name, sizeof name);
    (void)mkdir(PS4UPLOAD_ROOT, 0777);
    f = fopen(PS4UPLOAD_ROOT "/hello.txt", "a");
    if (f) {
        fprintf(f, "%s hello: pid %d ppid %d process %s uid %d time %lld\n", PS4UPLOAD_HELPER_VERSION,
                (int)getpid(), (int)getppid(), name, (int)getuid(), (long long)time(NULL));
        fclose(f);
    }
    notify("PS4Upload hello: the loader runs our payloads");
    return 0;
}
