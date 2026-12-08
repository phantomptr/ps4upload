/* A system notification (the toast in the PS4's top-left corner). */
#ifndef PS4UPLOAD_NOTIFY_H
#define PS4UPLOAD_NOTIFY_H

void notify(const char *msg);
void notifyf(const char *fmt, ...) __attribute__((format(printf, 1, 2)));

#endif
