/* Forced in front of the helper's C (cc -include) when ps4upload-ctest builds it for this computer.
 *
 * The helper keeps its trust store, jobs and logs under /data/ps4upload. Here that folder is
 * "ps4upload-root" relative to the test process's working folder, which the harness (src/lib.rs)
 * sets to a fresh temporary folder before the helper starts. config.h's other paths are spelled
 * from PS4UPLOAD_ROOT and expand where they are used, so redefining the root moves them all.
 *
 * path_policy.c is built without this file: its rules keep naming the console's real store
 * (/data/ps4upload/ava), which is what the tests check them against. */
#ifndef PS4UPLOAD_CTEST_HOST_CONFIG_H
#define PS4UPLOAD_CTEST_HOST_CONFIG_H

#include "config.h"

#undef PS4UPLOAD_ROOT
#define PS4UPLOAD_ROOT "ps4upload-root"

#endif
