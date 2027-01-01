/* Host test of src/path_policy.c (`make -C payload host-test`): which paths the helper reads,
 * writes and runs tree operations on. Paths are mostly ones that do not exist on the host, which
 * is what the policy sees for a write target too. */
#include <limits.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

#include "path_policy.h"

static int fails;

#define CHECK(cond)                                                    \
    do {                                                               \
        if (!(cond)) {                                                 \
            fprintf(stderr, "%s:%d: FAILED %s\n", __FILE__, __LINE__, #cond); \
            fails++;                                                   \
        }                                                              \
    } while (0)

int main(void) {
    /* clean paths */
    CHECK(path_is_clean("/data/a"));
    CHECK(!path_is_clean("data/a"));
    CHECK(!path_is_clean("/data/../system"));
    CHECK(!path_is_clean("/data/./a"));
    CHECK(!path_is_clean("/data//ps4upload/ava"));
    CHECK(!path_is_clean(NULL));

    /* the trust store: never read, written or listed, under either spelling */
    CHECK(path_in_protected("/data/ps4upload/ava"));
    CHECK(path_in_protected("/data/ps4upload/ava/identity"));
    CHECK(path_in_protected("/data/ps4upload/ava/tailnet/tailnet-state.json")); /* its Tailscale keys */
    CHECK(path_in_protected("/user/data/ps4upload/ava/peers"));
    CHECK(!path_in_protected("/data/ps4upload/avatar"));
    CHECK(!path_may_read("/data/ps4upload/ava/identity", 1));
    CHECK(!path_may_write("/data/ps4upload/ava/peers"));

    /* the PlayStation Network sign-in backup (account ids, the sign-in files), PS4Upload Play's
     * folder (its room key) and the saved network shares (their sealed passwords and the key that
     * opens them), under both spellings: never read, listed, written, renamed or uploaded into */
    {
        static const char *const keys[] = {
            "/data/ps4upload/np-backup",          "/data/ps4upload/np-backup/0x10000001.txt",
            "/user/data/ps4upload/np-backup",     "/user/data/ps4upload/np-backup/0x10000001.txt.restored",
            "/data/ps4upload-play",               "/data/ps4upload-play/room.txt",
            "/user/data/ps4upload-play/app_id",   "/data/ps4upload-play/resume.txt",
            "/data/ps4upload/smb",                "/data/ps4upload/smb/shares.key",
            "/data/ps4upload/smb/shares.json",    "/data/ps4upload/smb/shares.json.tmp",
            "/user/data/ps4upload/smb",           "/user/data/ps4upload/smb/shares.key",
            "/user/data/ps4upload/smb/shares.json",
        };
        size_t i;
        for (i = 0; i < sizeof keys / sizeof keys[0]; i++) {
            CHECK(path_in_protected(keys[i]));
            CHECK(!path_may_read(keys[i], 0));
            CHECK(!path_may_read(keys[i], 1));
            CHECK(!path_may_write(keys[i]));
            CHECK(path_tree_op_refused(keys[i]));
        }
    }
    /* a delete takes those three only as a whole; the trust store never */
    CHECK(path_whole_delete_ok("/data/ps4upload/np-backup"));
    CHECK(path_whole_delete_ok("/user/data/ps4upload-play"));
    CHECK(path_whole_delete_ok("/data/ps4upload/smb"));
    CHECK(path_whole_delete_ok("/user/data/ps4upload/smb"));
    CHECK(!path_whole_delete_ok("/data/ps4upload/smb/shares.key"));
    CHECK(!path_whole_delete_ok("/user/data/ps4upload/smb/shares.json"));
    CHECK(!path_whole_delete_ok("/data/ps4upload/np-backup/0x10000001.txt"));
    CHECK(!path_whole_delete_ok("/data/ps4upload-play/room.txt"));
    CHECK(!path_whole_delete_ok("/data/ps4upload/ava"));
    CHECK(!path_whole_delete_ok("/data/ps4upload"));
    CHECK(!path_whole_delete_ok("/data/games"));
    CHECK(!path_whole_delete_ok(NULL));
    /* names beside them stay as they were */
    CHECK(!path_in_protected("/data/ps4upload/np-backup2"));
    CHECK(!path_in_protected("/data/ps4upload-player"));
    CHECK(!path_in_protected("/data/ps4upload/smb2"));
    CHECK(!path_in_protected("/data/ps4upload/smbshare/x.pkg"));
    /* Minion's own folder is not a key folder: its queue, payloads and save backups are files like
     * any other (the saved shares left it for /data/ps4upload/smb) */
    CHECK(path_may_read("/data/ps4upload/minion/queue.json", 0));
    CHECK(path_may_write("/data/ps4upload/minion/payloads/a.elf"));
    CHECK(path_may_write("/data/ps4upload/avatar-stage/0x10000001/avatar.png"));
    CHECK(path_may_read("/data/ps4upload/stderr.log", 0));
    CHECK(path_may_write("/data/ps4upload/speedtest/ps4upload-speedtest.bin"));

    /* writes: inside a writable root, never the root itself */
    CHECK(path_may_write("/data/games/a.pkg"));
    CHECK(path_may_write("/user/data/x"));
    CHECK(path_may_write("/mnt/usb0/a"));
    CHECK(!path_may_write("/data"));
    CHECK(!path_may_write("/data/"));
    CHECK(!path_may_write("/mnt/usb0"));
    CHECK(!path_may_write("/system/x"));
    CHECK(!path_may_write("/mnt/usb9/x"));
    CHECK(!path_may_write("/dataX/a"));

    /* reads: the writable roots, anywhere else only with the unsafe flag */
    CHECK(path_may_read("/data/ps4upload/startup.log", 0));
    CHECK(!path_may_read("/system_data/priv/x", 0));
    CHECK(path_may_read("/system_data/priv/x", 1));

    /* tree operations: never the store, inside it, or a folder above it */
    CHECK(path_tree_op_refused("/"));
    CHECK(path_tree_op_refused("/data"));
    CHECK(path_tree_op_refused("/data/ps4upload"));
    CHECK(path_tree_op_refused("/data/ps4upload/"));
    CHECK(path_tree_op_refused("/data/ps4upload/ava/jobs"));

    /* Saves: only an existing /user/home/<8 hex>/savedata/<title> folder (none exists on a computer,
     * so every one of these is refused here), and the Files operations stay off saves. */
    CHECK(!path_save_target("/user/home/10c8cf6e/savedata/APOL00004"));
    CHECK(!path_save_target("/user/home/10c8cf6e/savedata"));
    CHECK(!path_save_target("/user/home/10C8CF6E/savedata/APOL00004"));
    CHECK(!path_save_target("/user/home/10c8cf6e/savedata/apol00004"));
    CHECK(!path_save_target("/user/home/10c8cf6e/savedata/APOL00004/a/b"));
    CHECK(!path_save_target("/user/home/10c8cf6e/savedata/APOL00004/"));
    CHECK(!path_save_target("/user/home/10c8cf6e/trophy/APOL00004"));
    CHECK(!path_save_target("/user/home/10c8cf6/savedata/APOL00004"));
    CHECK(!path_may_write("/user/home/10c8cf6e/savedata"));
    CHECK(!path_may_write("/user/home/10c8cf6e/username.dat"));
    CHECK(path_in_saves("/user/home/10c8cf6e/savedata/APOL00004/Settings.bin"));
    CHECK(path_in_saves("/user/home/10c8cf6e/savedata"));
    CHECK(!path_in_saves("/data/savedata"));
    CHECK(path_tree_op_refused("/user"));
    CHECK(!path_tree_op_refused("/data/games"));
    CHECK(!path_tree_op_refused("/data/ps4upload/debug"));

    /* captures in the PS4's own storage: deletable by name inside the three folders only */
    CHECK(path_capture_delete_ok("/user/av_contents/photo/CUSA00001/CUSA00001/1/20261212.jpg"));
    CHECK(path_capture_delete_ok("/user/av_contents/photo/CUSA00001/CUSA00001/1/20261212.dat"));
    CHECK(path_capture_delete_ok("/user/av_contents/thumbnails/photo/CUSA00001/CUSA00001/1/20261212.jpg.jpg"));
    CHECK(path_capture_delete_ok("/user/av_contents/video/CUSA00001/clip.mp4"));
    CHECK(!path_capture_delete_ok("/user/av_contents/photo"));
    CHECK(!path_capture_delete_ok("/user/av_contents/photo/"));
    CHECK(!path_capture_delete_ok("/user/av_contents/thumbnails"));
    CHECK(!path_capture_delete_ok("/user/av_contents"));
    CHECK(!path_capture_delete_ok("/user/av_contents/other/a.jpg"));
    CHECK(!path_capture_delete_ok("/user/av_contents/photo/../../system/a.jpg"));
    CHECK(!path_capture_delete_ok("/user/av_contents/photo/./a.jpg"));
    CHECK(!path_capture_delete_ok("/user/av_contents/photo//a.jpg"));
    CHECK(!path_capture_delete_ok("/user/av_contents/photos/a.jpg"));
    CHECK(!path_capture_delete_ok("/system_data/priv/mms/av_content_bg.db"));
    CHECK(!path_capture_delete_ok("/user/home/10c8cf6e/savedata/APOL00004/a.jpg"));
    CHECK(!path_capture_delete_ok("user/av_contents/photo/a.jpg"));
    CHECK(!path_capture_delete_ok(NULL));
    /* nothing else became writable with it */
    CHECK(!path_may_write("/user/av_contents/photo/a.jpg"));

    { /* Links: a write is judged where it really leads (a temporary folder stands for /data). */
        char tmpl[128], root[PATH_MAX], p[PATH_MAX + 64], cmd[PATH_MAX + 32];
        const char *tmp = getenv("TMPDIR"); /* /tmp can be a small RAM disk */
        snprintf(tmpl, sizeof tmpl, "%s/ps4upload-pp-XXXXXX", tmp && *tmp && strlen(tmp) < 100 ? tmp : "/tmp");
        if (!mkdtemp(tmpl) || !realpath(tmpl, root)) {
            perror("mkdtemp");
            return 2;
        }
        path_policy_test_root(root);
        snprintf(p, sizeof p, "%s/sub", root);
        CHECK(mkdir(p, 0700) == 0);
        snprintf(p, sizeof p, "%s/out", root);
        CHECK(symlink("/etc", p) == 0); /* a link out of the writable roots */
        snprintf(p, sizeof p, "%s/in", root);
        CHECK(symlink("sub", p) == 0); /* a link that stays inside */
        snprintf(p, sizeof p, "%s/dangling", root);
        CHECK(symlink("/nowhere-ps4upload-test/x", p) == 0);

        snprintf(p, sizeof p, "%s/sub/new.bin", root);
        CHECK(path_may_write(p));
        snprintf(p, sizeof p, "%s/new/deeper/x", root);
        CHECK(path_may_write(p));
        snprintf(p, sizeof p, "%s/in/new.bin", root);
        CHECK(path_may_write(p));
        snprintf(p, sizeof p, "%s/out/new.bin", root); /* a new name below a link out */
        CHECK(!path_may_write(p));
        snprintf(p, sizeof p, "%s/out/hosts", root); /* an existing file through it */
        CHECK(!path_may_write(p));
        snprintf(p, sizeof p, "%s/out", root);
        CHECK(!path_may_write(p));
        snprintf(p, sizeof p, "%s/dangling", root); /* a link to nothing */
        CHECK(!path_may_write(p));
        CHECK(path_tree_op_refused(p));
        snprintf(p, sizeof p, "%s/dangling/new/x.bin", root); /* a new name below a link to nothing */
        CHECK(!path_may_write(p));
        CHECK(path_tree_op_refused(p));
        snprintf(p, sizeof p, "%s/sub", root);
        CHECK(!path_tree_op_refused(p));
        /* a link that leads into a key folder: not read through, not written through */
        snprintf(p, sizeof p, "%s/keys", root);
        CHECK(symlink("/data/ps4upload/np-backup", p) == 0);
        snprintf(p, sizeof p, "%s/keys/0x10000001.txt", root);
        CHECK(!path_may_write(p));
        CHECK(path_tree_op_refused(p));
        snprintf(p, sizeof p, "%s/keys", root);
        CHECK(!path_whole_delete_ok(p));

        /* a capture delete through a link out of the capture folders: refused */
        snprintf(p, sizeof p, "%s/cap", root);
        CHECK(mkdir(p, 0700) == 0);
        snprintf(p, sizeof p, "%s/cap/g", root);
        CHECK(mkdir(p, 0700) == 0);
        snprintf(p, sizeof p, "%s/cap/g/a.jpg", root);
        CHECK(path_capture_delete_ok(p));
        snprintf(p, sizeof p, "%s/cap/out", root);
        CHECK(symlink("/etc", p) == 0);
        snprintf(p, sizeof p, "%s/cap/out/hosts", root);
        CHECK(!path_capture_delete_ok(p));
        snprintf(p, sizeof p, "%s/cap/up", root);
        CHECK(symlink("../sub", p) == 0); /* into the writable root, but out of the capture folder */
        snprintf(p, sizeof p, "%s/cap/up/x.jpg", root);
        CHECK(!path_capture_delete_ok(p));
        snprintf(p, sizeof p, "%s/cap/gone", root);
        CHECK(symlink("/nowhere-ps4upload-test/x", p) == 0);
        CHECK(!path_capture_delete_ok(p));

        snprintf(cmd, sizeof cmd, "rm -rf '%s'", root);
        if (system(cmd) != 0) fprintf(stderr, "cleanup failed: %s\n", root);
    }

    if (fails) {
        fprintf(stderr, "path_policy: %d check(s) failed\n", fails);
        return 1;
    }
    printf("path_policy: all checks passed\n");
    return 0;
}
