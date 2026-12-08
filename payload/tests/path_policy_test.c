/* Host test of src/path_policy.c (`make -C payload host-test`): which paths the helper reads,
 * writes and runs tree operations on. Paths are mostly ones that do not exist on the host, which
 * is what the policy sees for a write target too. */
#include <stdio.h>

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
    CHECK(path_in_protected("/user/data/ps4upload/ava/peers"));
    CHECK(!path_in_protected("/data/ps4upload/avatar"));
    CHECK(!path_may_read("/data/ps4upload/ava/identity", 1));
    CHECK(!path_may_write("/data/ps4upload/ava/peers"));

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
    CHECK(path_tree_op_refused("/user"));
    CHECK(!path_tree_op_refused("/data/games"));
    CHECK(!path_tree_op_refused("/data/ps4upload/debug"));

    if (fails) {
        fprintf(stderr, "path_policy: %d check(s) failed\n", fails);
        return 1;
    }
    printf("path_policy: all checks passed\n");
    return 0;
}
