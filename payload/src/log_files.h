/* Keeping the helper's logs small and useful while it runs. No Sony call: host-tested. */
#ifndef PS4UPLOAD_LOG_FILES_H
#define PS4UPLOAD_LOG_FILES_H

/* stderr.log, with its .old, at most this big each. */
#define LOG_STDERR_MAX (512 * 1024)

/* When this process's stderr is the file at `path` and it has grown past `max`: it becomes path.old
 * and stdout and stderr go on in a new one. 1 when that was done. */
int log_stderr_guard(const char *path, long long max);

/* A line anybody on the network can cause: at most `per_minute` of them a minute. 1 to write it;
 * *missed is how many were left out since the last one written. Any thread. */
typedef struct {
    long long since_ms; /* __atomic, all of it */
    int n, missed;
} log_gate_t;
int log_gate(log_gate_t *g, int per_minute, int *missed);
/* [log_gate] with the clock (monotonic ms, > 0) given. */
int log_gate_at(log_gate_t *g, int per_minute, long long now_ms, int *missed);

#endif
