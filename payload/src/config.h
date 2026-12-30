/* PS4Upload helper: version, folders and ports. */
#ifndef PS4UPLOAD_CONFIG_H
#define PS4UPLOAD_CONFIG_H

#ifndef PS4UPLOAD_VERSION
#define PS4UPLOAD_VERSION "0.0.0-dev"
#endif

/* The banner `strings ps4upload.elf` finds, and the version every reply reports. */
#define PS4UPLOAD_HELPER_VERSION "PS4Upload helper " PS4UPLOAD_VERSION

#define PS4UPLOAD_ROOT "/data/ps4upload"
#define PS4UPLOAD_AVA1_DIR PS4UPLOAD_ROOT "/ava"            /* identity + trusted devices */
#define PS4UPLOAD_JOBS_DIR PS4UPLOAD_AVA1_DIR "/jobs"
#define PS4UPLOAD_MESH_DIR PS4UPLOAD_AVA1_DIR "/mesh"        /* the device list (mesh.c) */
#define PS4UPLOAD_NP_BACKUP_DIR PS4UPLOAD_ROOT "/np-backup" /* the PSN sign-in backup (np_signin.c) */
#define PS4UPLOAD_SMB_DIR PS4UPLOAD_ROOT "/smb"             /* saved network shares, their sealed passwords and the key (minion_smb.c) */
#define PS4UPLOAD_PLAY_DIR "/data/ps4upload-play"           /* PS4Upload Play's settings and room key */
#define PS4UPLOAD_EVENTS_LOG PS4UPLOAD_ROOT "/ava1_events.log"
#ifndef PS4UPLOAD_STARTUP_LOG /* (a host test has its own) */
#define PS4UPLOAD_STARTUP_LOG PS4UPLOAD_ROOT "/startup.log"
#endif
#define PS4UPLOAD_STDERR_LOG PS4UPLOAD_ROOT "/stderr.log" /* stdout + stderr: AVA1's own messages */
#ifndef PS4UPLOAD_TAKEOVER_DIR
#define PS4UPLOAD_TAKEOVER_DIR PS4UPLOAD_ROOT /* (a host test has its own) */
#endif
#define PS4UPLOAD_TAKEOVER_FLAG PS4UPLOAD_TAKEOVER_DIR "/takeover"
#define PS4UPLOAD_TAKEOVER_OWNER PS4UPLOAD_TAKEOVER_DIR "/takeover-owner" /* the helper that started last */

/* The helper's ports on the PS4: its own, not PS5Upload's (9130/9131), so the two apps' helpers
 * and engines never answer for each other. AVA1 server, and the "still running" port: */
#define PS4UPLOAD_AVA1_PORT 9130
#define PS4UPLOAD_LIFE_PORT 9131
/* PS4Upload Play's app API on this console (app_api.h): 127.0.0.1 only. */
#define PS4UPLOAD_APP_API_PORT 9132
/* Minion on the PS4 (minion_server.h): the pages the PS4's own browser opens, on every address
 * (other devices only with the owner's "lan" switch). */
#define PS4UPLOAD_MINION_PORT 9133
/* PS4Upload Minion, the app that shows these pages in its own window (apps/minion). */
#define MINION_APP_TITLE_ID "FAKE99266"
/* A package on a network share, served to the PS4's installer (minion_smb.h): 127.0.0.1 only. */
#define PS4UPLOAD_MINION_SERVE_PORT 9134
/* A package in parts, served to the PS4's installer as one (pkg_serve.h): 127.0.0.1 only, and only
 * while one installs. */
#ifndef PS4UPLOAD_PARTS_SERVE_PORT
#define PS4UPLOAD_PARTS_SERVE_PORT 9135
#endif

#endif
