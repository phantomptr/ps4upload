/* File names as text. A name on a drive is bytes; what the apps see is UTF-8, so a name that is not
 * (an old program's, another country's code page) is listed with '?' in place of what cannot be
 * shown, and what comes back is not the name on the drive. No Sony call: host-tested. */
#ifndef PS4UPLOAD_TEXT_NAME_H
#define PS4UPLOAD_TEXT_NAME_H

#include <stddef.h>

/* 1 when the n bytes are well-formed UTF-8 (no overlong form, no surrogate, nothing past U+10FFFF). */
int text_utf8_ok(const char *s, size_t n);
/* `name` as fs.list shows it, into out (cap > 0, cut to fit): its length. */
size_t text_shown_name(const char *name, char *out, size_t cap);
/* 1 when `path` is not there, but its folder holds a file that is only shown under that name. */
int text_name_only_shown(const char *path);

#endif
