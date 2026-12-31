/* The helper's logs stay off the drive around rest mode.
 *
 * On a PS5 the drive refused writes while the console fell asleep and woke, and one owner's console
 * sometimes died on waking with a helper that logged then (5 of 46 wakes; 0 of 61 without one). The
 * cause is not proven, and nothing like it was measured on a PS4. The helper has no need to write
 * then, so its log lines wait in memory: from the moment rest is asked for through it until
 * REST_QUIET_AFTER_S after the wake. A rest begun on the PS4 itself is only noticed at the wake, so
 * for that one only the time after it is quiet. Lines still waiting are lost if the PS4 goes down.
 * The list of devices waits the same way when it only says who was seen again (mesh_hold_saves).
 * Nothing else does: a copy or an upload that is running goes on. Not tested on a PS4 yet. */
#ifndef PS4UPLOAD_REST_QUIET_H
#define PS4UPLOAD_REST_QUIET_H

#include <stdint.h>

#define REST_QUIET_AFTER_S 30
/* startup.log's waiting lines; what does not fit is counted. */
#define REST_QUIET_HOLD_BYTES (16 * 1024)

/* The thread that watches the clocks runs: without it nothing would end the quiet, so none begins. */
void rest_quiet_watched(int on);
/* Told 1 when the quiet begins and 0 when it ends. Set before the first begin. */
void rest_quiet_tell(void (*fn)(int on));
/* Rest was asked for (after wake_note_rest). Any thread. */
void rest_quiet_begin(void);
/* The console woke: quiet for REST_QUIET_AFTER_S from now (monotonic seconds). */
void rest_quiet_woke(int64_t mono_s);
/* About once a second from the thread that watches the clocks, after its look at them. `falling`:
 * wake_falling_asleep(). Writes what waited once the quiet is over. */
void rest_quiet_tick(int64_t mono_s, int falling);
/* Ends it at once and writes what waited (the helper stops). */
void rest_quiet_end(void);
/* Whether the logs wait now. Any thread. */
int rest_quiet(void);

#endif
