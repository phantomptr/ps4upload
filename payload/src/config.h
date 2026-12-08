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
#define PS4UPLOAD_EVENTS_LOG PS4UPLOAD_ROOT "/ava1_events.log"
#define PS4UPLOAD_STARTUP_LOG PS4UPLOAD_ROOT "/startup.log"
#define PS4UPLOAD_STDERR_LOG PS4UPLOAD_ROOT "/stderr.log" /* stdout + stderr: AVA1's own messages */
#define PS4UPLOAD_TAKEOVER_FLAG PS4UPLOAD_ROOT "/takeover"

/* AVA1 port: AVA1_DEFAULT_PORT (9120). The "still running" port: */
#define PS4UPLOAD_LIFE_PORT 9121

#endif
