/* See text_name.h. */
#include "text_name.h"

#include <dirent.h>
#include <limits.h>
#include <string.h>
#include <sys/stat.h>

int text_utf8_ok(const char *s, size_t n) {
    const unsigned char *p = (const unsigned char *)s;
    size_t i = 0, k, more;
    while (i < n) {
        unsigned char c = p[i], lo = 0x80, hi = 0xbf;
        if (c < 0x80) more = 0;
        else if (c >= 0xc2 && c <= 0xdf) more = 1;
        else if (c >= 0xe0 && c <= 0xef) more = 2;
        else if (c >= 0xf0 && c <= 0xf4) more = 3;
        else return 0;
        if (c == 0xe0) lo = 0xa0;
        if (c == 0xed) hi = 0x9f;
        if (c == 0xf0) lo = 0x90;
        if (c == 0xf4) hi = 0x8f;
        if (more >= n - i) return 0;
        for (k = 1; k <= more; k++, lo = 0x80, hi = 0xbf)
            if (p[i + k] < lo || p[i + k] > hi) return 0;
        i += more + 1;
    }
    return 1;
}

size_t text_shown_name(const char *name, char *out, size_t cap) {
    size_t n = strlen(name), i;
    int whole;
    if (n >= cap) n = cap - 1;
    memcpy(out, name, n);
    out[n] = 0;
    whole = text_utf8_ok(out, n);
    for (i = 0; i < n; i++)
        if ((unsigned char)out[i] < 0x20 || (!whole && (unsigned char)out[i] >= 0x80)) out[i] = '?';
    return n;
}

int text_name_only_shown(const char *path) {
    const char *slash = strrchr(path, '/');
    char dir[PATH_MAX], shown[260];
    struct stat st;
    struct dirent *e;
    size_t n;
    DIR *d;
    int found = 0;
    if (!slash || !strchr(slash, '?') || lstat(path, &st) == 0) return 0;
    n = slash == path ? 1 : (size_t)(slash - path);
    if (n >= sizeof dir) return 0;
    memcpy(dir, path, n);
    dir[n] = 0;
    if (!(d = opendir(dir))) return 0;
    while (!found && (e = readdir(d)) != NULL) {
        (void)text_shown_name(e->d_name, shown, sizeof shown);
        found = strcmp(shown, slash + 1) == 0;
    }
    closedir(d);
    return found;
}
