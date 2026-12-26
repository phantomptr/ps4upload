/* Minion on the PS4: a package read from where it is (minion_pkg.h, msrc_*): a file on the PS4 or a
 * USB drive, a saved network share (minion_smb.h: the first MPK_HEAD bytes in one sign-in, the rest
 * asked as needed), or an http(s) link (net_fetch.h: byte ranges). */
#include "minion_pkg.h"

#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

#include "minion_smb.h"
#include "net_fetch.h"
#include "pkg_parts.h"

static void set_err(char *err, size_t ecap, const char *t) {
    if (err && ecap) snprintf(err, ecap, "%s", t);
}

int msrc_share(const char *id, msmb_share_t *out) {
    int rc;
    memset(out, 0, sizeof *out);
    rc = msmb_share_get(id, out);
    /* Found: the share with that id came back (whatever the call's count style). */
    return rc >= 0 && !strcmp(out->id, id);
}

/* A link's bytes [off, off+len): exactly len into buf, else -1 (err set). */
static int link_range(msrc_t *s, uint64_t off, uint8_t *buf, size_t len, size_t *got, char *err, size_t ecap) {
    char hdr[96];
    char *body = NULL;
    size_t n = 0;
    net_fetch_opts_t o;
    memset(&o, 0, sizeof o);
    snprintf(hdr, sizeof hdr, "Range: bytes=%llu-%llu\r\n", (unsigned long long)off,
             (unsigned long long)(off + len - 1));
    o.headers = hdr;
    o.timeout_ms = 30000;
    o.cancelled = s->cancelled;
    o.arg = s->cancel_arg;
    if (net_fetch_mem(s->url, len, &body, &n, &o, err, ecap) != 0) {
        free(body);
        return -1;
    }
    if (n > len) n = len;
    memcpy(buf, body, n);
    free(body);
    *got = n;
    return 0;
}

/* A file on the PS4 that is shorter than its own header says: the first of its parts, read as one
 * from here on when they are whole. */
static void open_parts(msrc_t *s, const char *src) {
    uint8_t h[PKG_HEADER_NEED];
    pkg_info_t info;
    const char *why = NULL;
    char name[PKG_PARTS_NAME_MAX] = "";
    if (pread(s->fd, h, sizeof h, 0) != (ssize_t)sizeof h || pkg_header_parse(h, sizeof h, &info) != 0 ||
        info.size <= s->size)
        return;
    s->set = pkg_parts_find(src, &why);
    if (!s->set) return;
    s->parts = pkg_parts_count(s->set);
    why = pkg_parts_check(s->set, name, sizeof name);
    if (why) snprintf(s->part_err, sizeof s->part_err, "%s: %s", why, name);
    if (why || s->parts < 2) {
        pkg_parts_free(s->set);
        s->set = NULL;
        return;
    }
    s->size = pkg_parts_total(s->set);
}

/* What was read of the package `info` ends before its header says (a download that still runs, a copy
 * that broke off), and no parts of it are there: said like a missing part, before anything starts. */
void msrc_note_cut(msrc_t *s, const mpk_info_t *info) {
    if (!s->part_err[0] && s->size && info->h.size > s->size) snprintf(s->part_err, sizeof s->part_err, "cut_short");
}

int msrc_open(msrc_t *s, const char *src, char *err, size_t ecap) {
    memset(s, 0, sizeof *s);
    s->fd = -1;
    s->kind = mpk_src_kind(src);
    switch (s->kind) {
    case MPK_SRC_LOCAL: {
        struct stat st;
        s->fd = open(src, O_RDONLY | O_NONBLOCK); /* a FIFO there must not hold the call */
        if (s->fd < 0) {
            set_err(err, ecap, "not_found");
            return -1;
        }
        if (fstat(s->fd, &st) != 0 || !S_ISREG(st.st_mode)) {
            close(s->fd);
            s->fd = -1;
            set_err(err, ecap, "not_found");
            return -1;
        }
        s->size = (uint64_t)st.st_size;
        open_parts(s, src);
        return 0;
    }
    case MPK_SRC_SMB: {
        msmb_share_t sh;
        msmb_entry_t e;
        long n;
        if (!mpk_smb_ok(src, 0, s->id, s->rel, sizeof s->rel)) break;
        if (!msrc_share(s->id, &sh)) {
            set_err(err, ecap, "unknown_share");
            return -1;
        }
        if (msmb_stat(s->id, s->rel, &e, err, ecap) != 0) return -1;
        if (e.is_dir) {
            set_err(err, ecap, "not_found");
            return -1;
        }
        s->size = e.size;
        s->head = malloc(MPK_HEAD);
        if (!s->head) {
            set_err(err, ecap, "no_memory");
            return -1;
        }
        n = msmb_read(s->id, s->rel, 0, s->head, MPK_HEAD, err, ecap);
        if (n < 0) {
            msrc_close(s);
            return -1;
        }
        s->head_len = (size_t)n;
        return 0;
    }
    case MPK_SRC_LINK: {
        s->url = src;
        s->head = malloc(MPK_HEAD);
        if (!s->head) {
            set_err(err, ecap, "no_memory");
            return -1;
        }
        if (link_range(s, 0, s->head, MPK_HEAD, &s->head_len, err, ecap) != 0) {
            msrc_close(s);
            return -1;
        }
        return 0;
    }
    default: break;
    }
    set_err(err, ecap, "bad_source");
    return -1;
}

int msrc_read(void *arg, uint64_t off, void *buf, size_t len) {
    msrc_t *s = arg;
    char err[64];
    if (!len) return 0;
    if (s->size && (off > s->size || len > s->size - off)) return -1;
    if (s->head && off + len <= s->head_len) {
        memcpy(buf, s->head + off, len);
        return 0;
    }
    switch (s->kind) {
    case MPK_SRC_LOCAL: {
        size_t got = 0;
        if (s->set) return pkg_parts_read(s->set, off, buf, len);
        while (got < len) {
            ssize_t r = pread(s->fd, (uint8_t *)buf + got, len - got, (off_t)(off + got));
            if (r < 0 && errno == EINTR) continue;
            if (r <= 0) return -1;
            got += (size_t)r;
        }
        return 0;
    }
    case MPK_SRC_SMB: {
        size_t got = 0;
        while (got < len) {
            long r = msmb_read(s->id, s->rel, off + got, (uint8_t *)buf + got, len - got, err, sizeof err);
            if (r <= 0) return -1;
            got += (size_t)r;
        }
        return 0;
    }
    case MPK_SRC_LINK: {
        size_t got = 0;
        if (link_range(s, off, buf, len, &got, err, sizeof err) != 0 || got != len) return -1;
        return 0;
    }
    default: return -1;
    }
}

void msrc_close(msrc_t *s) {
    if (s->fd >= 0) close(s->fd);
    s->fd = -1;
    pkg_parts_free(s->set);
    s->set = NULL;
    free(s->head);
    s->head = NULL;
    s->head_len = 0;
}

int msrc_info(const char *src, mpk_info_t *info, uint64_t *size, char *err, size_t ecap) {
    msrc_t s;
    const char *why = "";
    int rc;
    if (msrc_open(&s, src, err, ecap) != 0) return -1;
    rc = mpk_read_info(msrc_read, &s, s.size, info, &why);
    if (size) *size = s.size ? s.size : info->h.size;
    if (rc == 0) msrc_note_cut(&s, info);
    info->parts = s.parts;
    memcpy(info->part_err, s.part_err, sizeof info->part_err);
    msrc_close(&s);
    if (rc != 0) set_err(err, ecap, mpk_src_kind(src) == MPK_SRC_LOCAL && pkg_parts_bare_later(src) ? "later_part" : why);
    return rc;
}

int msrc_icon(const char *src, uint8_t **png, size_t *len) {
    msrc_t s;
    mpk_info_t info;
    char err[64];
    uint8_t *b;
    *png = NULL;
    *len = 0;
    if (msrc_open(&s, src, err, sizeof err) != 0) return -1;
    if (mpk_read_info(msrc_read, &s, s.size, &info, NULL) != 0 || !info.icon_len || !(b = malloc(info.icon_len))) {
        msrc_close(&s);
        return -1;
    }
    if (msrc_read(&s, info.icon_off, b, info.icon_len) != 0 || info.icon_len < 8 ||
        memcmp(b, "\x89PNG\r\n\x1a\n", 8) != 0) {
        free(b);
        msrc_close(&s);
        return -1;
    }
    msrc_close(&s);
    *png = b;
    *len = info.icon_len;
    return 0;
}
