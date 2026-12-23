/* Minion on the PS4: the Install screen and network shares, after the engine's Minion (pages.rs:
 * install, browse, package, check_line, install_add, icon_pkg) but with what the PS4 itself has:
 *
 *   /install                     the sources: folders on this PS4 and its USB drives, saved network
 *                                shares, a link; a card for what only the computer has
 *   /install/browse?path=        a folder on the PS4 or a drive (folders and .pkg files only)
 *   /install/share?id=&path=     a folder on a saved share (minion_smb.h)
 *   /install/pkg?src=            a package: its header and param.sfo, the checks, Install
 *   /install/replace?src=        "Uninstall and install again" asks first; POST /install/add
 *   /icon/pkg?src=               the package's icon0.png
 *   /shares, /shares/edit, /shares/save, /shares/remove, /shares/find   the saved shares
 *
 * Every source is checked (minion_pkg.h): a path only under the roots offered here, a share only
 * when it is saved, a link only http(s); a link is read only for a page that carries this session's
 * token (the Install page's form), never for an address another site put in a link or an image. */
#include "minion_page.h"

#include <dirent.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <strings.h>
#ifdef __linux__
#include <sys/vfs.h> /* statfs on a Linux host (the engine's tests build this file) */
#else
#include <sys/mount.h>
#include <sys/param.h>
#endif
#include <sys/stat.h>
#include <time.h>

#include "minion_games.h"
#include "minion_pkg.h"
#include "minion_queue.h"
#include "minion_server.h"
#include "minion_smb.h"
#include "pkg_parts.h"

#define LIST_MAX 300
#define DIR_READ_MAX 2000
#define SMB_LIST_MAX 500
/* A password typed on "Find shares" waits this long for the share picked from the list. */
#define PENDING_MS (10 * 60 * 1000)

/* ---- shared with Collection ---- */

const char *mi_err(const mpg_t *pg, const char *tok) {
    static const struct {
        const char *tok, *key, *en;
    } W[] = {
        { "unreachable", "minion_share_err_unreachable", "The server does not answer. Check its address and that it is on." },
        { "auth", "minion_share_err_auth", "The server refused the user name or password." },
        { "no_share", "minion_share_err_no_share", "The server has no share with that name." },
        { "not_found", "minion_share_err_not_found", "It is not there any more." },
        { "not_a_folder", "minion_share_err_not_a_folder", "That is not a folder." },
        { "not_a_file", "minion_share_err_not_a_file", "That is not a file." },
        { "bad_path", "minion_share_err_bad_path", "That folder name can't be used." },
        { "timeout", "minion_share_err_timeout", "The server took too long to answer." },
        { "no_memory", "minion_share_err_no_memory", "The helper ran out of memory. Try again." },
        { "unknown_share", "minion_share_err_unknown", "That network share is not saved any more." },
        { "bad_source", "minion_install_bad_src", "Minion can't install this file." },
        { "https", "minion_install_https", "The PS4's installer downloads only http:// links. Use an http:// link to the package." },
        { "full", "minion_queue_full", "The queue is full. Clear finished items first." },
        { "too_big", "minion_link_whole_file", "The server sent the whole file instead of a part of it. Minion needs a server that sends parts of a file." },
        { "tls", "minion_link_tls", "The secure connection to the link failed." },
        { "later_part", "pkg_later_part_alone",
          "This file is a later part of a package and can't be installed on its own. Put all the parts in one folder and "
          "install the first one." },
    };
    size_t i;
    for (i = 0; i < sizeof W / sizeof W[0]; i++)
        if (!strcmp(tok, W[i].tok)) return mp_tr(pg, W[i].key, W[i].en);
    return tok;
}

int mi_mounted(const char *path) {
    struct stat a, parent;
    char up[64];
    if (!strcmp(path, "/data")) return stat(path, &a) == 0;
    snprintf(up, sizeof up, "%s/..", path);
    if (stat(path, &a) != 0 || stat(up, &parent) != 0) return 0;
    return a.st_dev != parent.st_dev;
}

const char *mi_root_label(const mpg_t *pg, const char *root) {
    if (!strcmp(root, "/data")) return mp_tr(pg, "minion_home_drive_internal", "Internal storage");
    if (!strcmp(root, "/mnt/ext0")) return mp_tr(pg, "minion_home_drive_extended", "Extended storage");
    return root;
}

/* The query's "t" is this session's token (a link is read only for the Install page's form). */
int mi_query_token_ok(const mpg_t *pg) {
    char t[40];
    unsigned d = 0;
    int i;
    if (pg->new_sid || mp_query(pg, "t", t, sizeof t) != 1 || strlen(t) != 32) return 0;
    for (i = 0; i < 32; i++) d |= (unsigned)(t[i] ^ pg->token[i]);
    return d == 0;
}

/* A folder's entries Minion shows: folders and .pkg files, folders first, then by name. */
static int by_entry(const void *x, const void *y) {
    const mi_entry_t *a = x, *b = y;
    if (a->is_dir != b->is_dir) return b->is_dir - a->is_dir;
    return strcasecmp(a->name, b->name);
}

/* Lists a local folder (checked by the caller): how many (at most max), -1 when it cannot be
 * opened; *more set when there were more. */
int mi_list_local(const char *path, mi_entry_t *out, int max, int *more) {
    DIR *d = opendir(path);
    struct dirent *e;
    int n = 0, seen = 0;
    *more = 0;
    if (!d) return -1;
    while ((e = readdir(d)) != NULL && seen < DIR_READ_MAX) {
        char child[MPK_SRC_CAP + 260];
        struct stat st;
        seen++;
        if (!mpk_name_ok(e->d_name) || strlen(e->d_name) >= sizeof out[0].name) continue;
        snprintf(child, sizeof child, "%s/%s", path, e->d_name);
        if (!mpk_local_ok(child, 0) || stat(child, &st) != 0) continue;
        if (!S_ISDIR(st.st_mode) && !(S_ISREG(st.st_mode) && (mpk_is_pkg_name(e->d_name) || pkg_parts_counted_first(e->d_name))))
            continue;
        if (n >= max) {
            *more = 1;
            continue;
        }
        snprintf(out[n].name, sizeof out[n].name, "%s", e->d_name);
        out[n].is_dir = S_ISDIR(st.st_mode);
        out[n].size = S_ISDIR(st.st_mode) ? 0 : (uint64_t)st.st_size;
        n++;
        if ((seen & 63) == 0) minion_extend_deadline(2000);
    }
    if (e) *more = 1;
    closedir(d);
    qsort(out, (size_t)n, sizeof *out, by_entry);
    return n;
}

/* ---- pieces ---- */

static void open_row(mb_t *b, const mpg_t *pg, const char *name, const char *sub, const char *href, const char *key,
                     const char *en) {
    mb_put(b, "<div class=\"row\"><div class=\"grow\"><div class=\"name\">");
    mb_esc(b, name);
    mb_put(b, "</div>");
    if (sub && sub[0]) {
        mb_put(b, "<div class=\"muted\">");
        mb_esc(b, sub);
        mb_put(b, "</div>");
    }
    mb_put(b, "</div>");
    mp_link_button(b, href, mp_tr(pg, key, en), "");
    mb_put(b, "</div>");
}

static void href_of(mb_t *h, const char *path, const char *k1, const char *v1, const char *k2, const char *v2) {
    mb_put(h, path);
    mb_put(h, "?");
    mb_put(h, k1);
    mb_put(h, "=");
    mb_enc(h, v1);
    if (k2) {
        mb_put(h, "&");
        mb_put(h, k2);
        mb_put(h, "=");
        mb_enc(h, v2);
    }
}

static void bad(mpg_t *pg, const char *key, const char *en, const char *back) {
    mb_t t;
    mb_init(&t);
    mp_t(&t, pg, key, en);
    mp_result(pg, NAV_INSTALL, "bad", mb_str(&t), back);
    mb_free(&t);
}

/* ---- /install ---- */

static void install(mpg_t *pg) {
    mb_t b;
    char engine[520];
    msmb_share_t *sh = calloc(MSMB_MAX_SHARES, sizeof *sh);
    int i, n;
    mb_init(&b);
    mb_put(&b, "<p>");
    mp_t(&b, pg, "minion_install_intro_ps4",
         "Pick a package on this PS4, on a USB drive, on a network share, or at a link. The PS4 installs it in the "
         "background.");
    mb_put(&b, "</p>");

    /* On this PS4. */
    mb_put(&b, "<h2>");
    mp_t(&b, pg, "minion_install_on_ps4", "On this PS4 and its drives");
    mb_put(&b, "</h2>");
    for (i = 0; i < mpk_n_roots; i++) {
        mb_t h;
        if (!mi_mounted(mpk_roots[i])) continue;
        mb_init(&h);
        href_of(&h, "/install/browse", "path", mpk_roots[i], NULL, NULL);
        open_row(&b, pg, mi_root_label(pg, mpk_roots[i]), mpk_roots[i], mb_str(&h), "minion_install_open", "Open");
        mb_free(&h);
    }

    /* Network shares. */
    mb_put(&b, "<h2>");
    mp_t(&b, pg, "minion_install_shares", "Network shares");
    mb_put(&b, "</h2>");
    n = sh ? msmb_shares(sh, MSMB_MAX_SHARES) : 0;
    if (n <= 0) {
        mb_put(&b, "<p class=\"muted\">");
        mp_t(&b, pg, "minion_install_no_shares", "No network share is saved yet.");
        mb_put(&b, "</p>");
    }
    for (i = 0; i < n; i++) {
        mb_t h;
        char where[260];
        snprintf(where, sizeof where, "smb://%s/%s", sh[i].host, sh[i].share);
        mb_init(&h);
        href_of(&h, "/install/share", "id", sh[i].id, "path", sh[i].start);
        open_row(&b, pg, sh[i].name[0] ? sh[i].name : sh[i].share, where, mb_str(&h), "minion_install_open", "Open");
        mb_free(&h);
    }
    mp_link_button(&b, "/shares", mp_tr(pg, "minion_shares_manage", "Network shares: add or change"), "alt");
    free(sh);

    /* A link. */
    mb_put(&b, "<h2>");
    mp_t(&b, pg, "minion_install_link", "Install from a link");
    mb_put(&b, "</h2><div class=\"card\"><p class=\"muted\">");
    mp_t(&b, pg, "minion_install_link_hint_ps4", "A direct http:// link to a .pkg file. The PS4 downloads it from there itself.");
    mb_put(&b, "</p><form class=\"block\" method=\"get\" action=\"/install/pkg\">");
    mp_token_field(&b, pg);
    mb_put(&b, "<label>");
    mp_t(&b, pg, "minion_install_link_label", "Link to the package");
    mb_put(&b, "<input type=\"url\" name=\"src\" placeholder=\"http://\"></label><button type=\"submit\">");
    mp_t(&b, pg, "minion_install_link_go", "Check this link");
    mb_put(&b, "</button></form></div>");

    /* What only the computer has. */
    mb_put(&b, "<h2>");
    mp_t(&b, pg, "minion_home_computer_title", "On your computer");
    mb_put(&b, "</h2><div class=\"card\"><p class=\"muted\">");
    if (minion_engine_url(engine, sizeof engine)) {
        mp_t(&b, pg, "minion_install_computer_text",
             "Game folders on your computer and packages made there are in the Minion pages of the PS4Upload app on "
             "that computer, while it runs.");
        mb_put(&b, "</p>");
        mp_computer_button(&b, pg, engine, mp_tr(pg, "minion_home_computer_open", "Open the computer's pages"));
    } else {
        mp_t(&b, pg, "minion_install_computer_none",
             "Game folders on a computer and packages made there need the PS4Upload app running on that computer.");
        mb_put(&b, "</p>");
    }
    mb_put(&b, "</div>");
    mp_page(pg, NAV_INSTALL, mp_tr(pg, "minion_nav_install", "Install"), &b, NULL);
    mb_free(&b);
}

/* ---- folders ---- */

static void entry_rows(mb_t *b, const mpg_t *pg, const mi_entry_t *e, int n, int more, const char *dir_path,
                       const char *dir_base, const char *pkg_base, const char *share_id) {
    int i, shown = 0;
    for (i = 0; i < n && shown < LIST_MAX; i++) {
        mb_t h;
        char child[MPK_SRC_CAP + 260], size[32];
        snprintf(child, sizeof child, "%s%s%s", dir_base, dir_base[0] && dir_base[strlen(dir_base) - 1] != '/' ? "/" : "",
                 e[i].name);
        if (strlen(child) >= MPK_SRC_CAP) continue;
        mb_init(&h);
        if (e[i].is_dir) {
            char nm[260];
            if (share_id) href_of(&h, dir_path, "id", share_id, "path", child + strlen(pkg_base));
            else href_of(&h, dir_path, "path", child, NULL, NULL);
            snprintf(nm, sizeof nm, "%s/", e[i].name);
            open_row(b, pg, nm, "", mb_str(&h), "minion_install_open", "Open");
        } else {
            mh_size_text(e[i].size, size);
            if (!share_id && pkg_parts_is_later(child)) { /* it installs with its first part */
                mb_put(b, "<div class=\"row\"><div class=\"grow\"><div class=\"name\">");
                mb_esc(b, e[i].name);
                mb_put(b, "</div><div class=\"muted\">");
                mb_esc(b, size);
                mb_put(b, " \xc2\xb7 ");
                mp_t(b, pg, "pkg_part_later", "Part of a split package: it installs with its first part");
                mb_put(b, "</div></div></div>");
            } else {
                href_of(&h, "/install/pkg", "src", child, NULL, NULL);
                open_row(b, pg, e[i].name, size, mb_str(&h), "minion_install_details", "Details");
            }
        }
        mb_free(&h);
        shown++;
    }
    if (!n) {
        mb_put(b, "<p class=\"muted\">");
        mp_t(b, pg, "minion_install_empty", "No packages or folders here.");
        mb_put(b, "</p>");
    }
    if (more || n > shown) {
        char c[16];
        const char *vars[] = { "count", c, NULL };
        mb_t t;
        snprintf(c, sizeof c, "%d", shown);
        mb_init(&t);
        mp_tf(&t, pg, "minion_install_truncated", "Only the first {count} are shown.", vars);
        mp_note(b, "warn", mb_str(&t));
        mb_free(&t);
    }
}

static void browse(mpg_t *pg) {
    char path[MPK_SRC_CAP], up[MPK_SRC_CAP], title[256];
    mi_entry_t *e;
    int n, more = 0, i, is_root = 0;
    mb_t b, h;
    if (mp_query(pg, "path", path, sizeof path) != 1 || !mpk_local_ok(path, 1)) {
        bad(pg, "minion_install_bad_folder", "Minion can't open this folder.", "/install");
        return;
    }
    e = malloc(LIST_MAX * sizeof *e + sizeof *e);
    if (!e) {
        mp_fail(pg, NAV_INSTALL, "no memory", "/install");
        return;
    }
    n = mi_list_local(path, e, LIST_MAX, &more);
    if (n < 0) {
        free(e);
        mp_fail(pg, NAV_INSTALL, mi_err(pg, "not_found"), "/install");
        return;
    }
    for (i = 0; i < mpk_n_roots; i++)
        if (!strcmp(path, mpk_roots[i])) is_root = 1;
    snprintf(up, sizeof up, "%s", path);
    if (strrchr(up, '/')) *strrchr(up, '/') = 0;
    mb_init(&b);
    mb_init(&h);
    mb_put(&b, "<p class=\"muted\">");
    mb_esc(&b, path);
    mb_put(&b, "</p>");
    if (is_root) mb_put(&h, "/install");
    else href_of(&h, "/install/browse", "path", up, NULL, NULL);
    mp_link_button(&b, mb_str(&h), mp_tr(pg, "minion_install_up", "Up one folder"), "alt");
    entry_rows(&b, pg, e, n, more, "/install/browse", path, "", NULL);
    mpk_file_name(path, title, sizeof title);
    mp_page(pg, NAV_INSTALL, is_root ? mi_root_label(pg, path) : title, &b, NULL);
    mb_free(&h);
    mb_free(&b);
    free(e);
}

static void share_browse(mpg_t *pg) {
    char id[16], rel[MPK_SRC_CAP], src[MPK_SRC_CAP + 16], sid[9], r2[MPK_SRC_CAP], err[64], base[MPK_SRC_CAP + 16],
        title[300];
    msmb_share_t sh;
    msmb_entry_t *ent;
    mi_entry_t *e;
    int n, more = 0, i, k = 0;
    mb_t b, h;
    if (mp_query(pg, "id", id, sizeof id) != 1) id[0] = 0;
    if (mp_query(pg, "path", rel, sizeof rel) != 1) rel[0] = 0;
    while (rel[0] == '/') memmove(rel, rel + 1, strlen(rel));
    while (rel[0] && rel[strlen(rel) - 1] == '/') rel[strlen(rel) - 1] = 0;
    snprintf(src, sizeof src, "smb://%s/%s", id, rel);
    if (strlen(id) != 8 || !mpk_smb_ok(src, 1, sid, r2, sizeof r2) || !msrc_share(sid, &sh)) {
        bad(pg, "minion_install_bad_folder", "Minion can't open this folder.", "/install");
        return;
    }
    ent = malloc(SMB_LIST_MAX * sizeof *ent);
    e = malloc(SMB_LIST_MAX * sizeof *e);
    if (!ent || !e) {
        free(ent);
        free(e);
        mp_fail(pg, NAV_INSTALL, "no memory", "/install");
        return;
    }
    minion_extend_deadline(30000);
    n = msmb_list(sid, r2, ent, SMB_LIST_MAX, &more, err, sizeof err);
    if (n < 0) {
        free(ent);
        free(e);
        mp_fail(pg, NAV_INSTALL, mi_err(pg, err), "/install");
        return;
    }
    for (i = 0; i < n; i++) {
        if (!mpk_name_ok(ent[i].name)) continue;
        if (!ent[i].is_dir && !mpk_is_pkg_name(ent[i].name)) continue;
        snprintf(e[k].name, sizeof e[k].name, "%s", ent[i].name);
        e[k].is_dir = ent[i].is_dir;
        e[k].size = ent[i].size;
        k++;
    }
    free(ent);
    mb_init(&b);
    mb_init(&h);
    mb_put(&b, "<p class=\"muted\">");
    {
        char where[700];
        snprintf(where, sizeof where, "smb://%s/%s/%s", sh.host, sh.share, r2);
        mb_esc(&b, where);
    }
    mb_put(&b, "</p>");
    if (!r2[0]) {
        mb_put(&h, "/install");
    } else {
        char up[MPK_SRC_CAP];
        snprintf(up, sizeof up, "%s", r2);
        if (strrchr(up, '/')) *strrchr(up, '/') = 0;
        else up[0] = 0;
        href_of(&h, "/install/share", "id", sid, "path", up);
    }
    mp_link_button(&b, mb_str(&h), mp_tr(pg, "minion_install_up", "Up one folder"), "alt");
    /* Children: "smb://<id>/<rel>/<name>"; a folder's link carries the part after "smb://<id>/". */
    snprintf(base, sizeof base, "smb://%s/%s", sid, r2);
    {
        char pre[24];
        snprintf(pre, sizeof pre, "smb://%s/", sid);
        entry_rows(&b, pg, e, k, more, "/install/share", base, pre, sid);
    }
    snprintf(title, sizeof title, "%s%s%s", sh.name[0] ? sh.name : sh.share, r2[0] ? " / " : "", r2);
    mp_page(pg, NAV_INSTALL, title, &b, NULL);
    mb_free(&h);
    mb_free(&b);
    free(e);
}

/* ---- a package ---- */

static const char *kind_key(int kind) {
    switch (kind) {
    case MPK_GAME: return "minion_pkg_kind_game";
    case MPK_UPDATE: return "minion_pkg_kind_update";
    case MPK_ADDON: return "minion_pkg_kind_addon";
    default: return "minion_pkg_kind_other";
    }
}

/* mg_version_cmp, unknown when either side has no digits. */
static int ver_cmp(const char *a, const char *b) {
    if (mpk_ver_cmp(a, b) == MPK_VER_UNKNOWN) return MPK_VER_UNKNOWN;
    return mg_version_cmp(a, b);
}

/* One line of the checks: state 1 ok, 0 look at this, -1 could not check. */
static void check_line(mb_t *b, const mpg_t *pg, int state, const char *key, const char *en, const char *detail) {
    mb_printf(b, "<li><span class=\"%s\">", state > 0 ? "state-ok" : state == 0 ? "state-warn" : "state-unknown");
    if (state > 0) mp_t(b, pg, "minion_check_ok", "OK");
    else if (state == 0) mp_t(b, pg, "minion_check_warn", "Look at this");
    else mp_t(b, pg, "minion_check_unknown", "Could not check");
    mb_put(b, "</span>: ");
    mp_t(b, pg, key, en);
    if (detail && detail[0]) {
        mb_put(b, " (");
        mb_put(b, detail);
        mb_put(b, ")");
    }
    mb_put(b, "</li>");
}

/* The source in the query or form, checked; a link only with this session's token. 0 ok. */
static int src_checked(mpg_t *pg, int form, char *src, size_t cap) {
    int k;
    if ((form ? mp_form(pg, "src", src, cap) : mp_query(pg, "src", src, cap)) != 1) return -1;
    k = mpk_src_kind(src);
    if (k == MPK_SRC_BAD) return -1;
    if (k == MPK_SRC_SMB) {
        char id[9], rel[MPK_SRC_CAP];
        msmb_share_t sh;
        if (!mpk_smb_ok(src, 0, id, rel, sizeof rel) || !msrc_share(id, &sh)) return -1;
    }
    if (k == MPK_SRC_LINK && !form && !mi_query_token_ok(pg)) return -2;
    return 0;
}

static void src_refused(mpg_t *pg, int rc) {
    if (rc == -2) {
        bad(pg, "minion_stale", "This page is out of date. Go back, reload the page and try again.", "/install");
        return;
    }
    bad(pg, "minion_install_bad_src", "Minion can't install this file.", "/install");
}

static void package(mpg_t *pg) {
    char src[MPK_SRC_CAP], err[96], file[256], sz[32], free_t[32];
    mpk_info_t info;
    mg_game_t g;
    uint64_t size = 0;
    int rc, found, same = 0, https = 0, link, warn = 0;
    mb_t b, h, d, facts;
    if ((rc = src_checked(pg, 0, src, sizeof src)) != 0) {
        src_refused(pg, rc);
        return;
    }
    link = mpk_src_kind(src) == MPK_SRC_LINK;
    if (link) (void)mpk_link_ok(src, &https);
    minion_extend_deadline(45000);
    if (msrc_info(src, &info, &size, err, sizeof err) != 0) {
        mp_fail(pg, NAV_INSTALL, mi_err(pg, err), "/install");
        return;
    }
    found = mg_find(info.h.title_id, &g) == 1;
    if (found && info.kind == MPK_GAME) same = !info.version[0] || ver_cmp(g.version, info.version) == 0;
    if (found && info.kind == MPK_UPDATE) same = ver_cmp(g.version, info.version) == 0;
    mpk_file_name(src, file, sizeof file);
    mb_init(&b);
    mb_init(&h);
    mb_init(&d);
    mb_init(&facts);

    mb_put(&b, "<div class=\"row\">");
    if (info.icon_len) {
        href_of(&h, "/icon/pkg", "src", src, link ? "t" : NULL, pg->token);
        mb_put(&b, "<img class=\"icon\" alt=\"\" src=\"");
        mb_esc(&b, mb_str(&h));
        mb_put(&b, "\">");
    }
    /* Kind · version · size */
    mp_t(&facts, pg, kind_key(info.kind), mpk_kind_word(info.kind));
    if (info.version[0]) {
        const char *vars[] = { "version", info.version, NULL };
        mb_put(&facts, " \xc2\xb7 ");
        mp_tf(&facts, pg, "minion_pkg_version", "Version {version}", vars);
    }
    mh_size_text(size, sz);
    {
        const char *vars[] = { "size", sz, NULL };
        mb_put(&facts, " \xc2\xb7 ");
        mp_tf(&facts, pg, "minion_pkg_size", "Size {size}", vars);
    }
    mb_put(&b, "<div class=\"grow\"><div class=\"name\">");
    mb_esc(&b, info.title[0] ? info.title : file);
    mb_put(&b, "</div><div class=\"muted\">");
    mb_esc(&b, info.h.title_id);
    mb_put(&b, " \xc2\xb7 ");
    mb_put(&b, mb_str(&facts));
    mb_put(&b, "</div><div class=\"muted\">");
    mb_esc(&b, file);
    mb_put(&b, "</div><div class=\"muted\">");
    if (found) {
        const char *vars[] = { "version", g.version, NULL };
        mp_tf(&b, pg, "minion_pkg_installed", "On the PS4: version {version}", vars);
    } else {
        mp_t(&b, pg, "minion_pkg_not_installed", "Not installed on the PS4");
    }
    mb_put(&b, "</div></div></div>");

    /* The checks, as the engine's preflight shows them. */
    mb_put(&b, "<h2>");
    mp_t(&b, pg, "minion_preflight", "Before installing");
    mb_put(&b, "</h2><div class=\"card\"><ul class=\"list\">");
    if (info.part_err[0]) {
        char why[400];
        mb_t w;
        mb_init(&w);
        if (!mq_part_text(pg, info.part_err, why, sizeof why)) snprintf(why, sizeof why, "%s", info.part_err);
        mb_esc(&w, why);
        check_line(&b, pg, 0, "minion_check_package", "The package", mb_str(&w));
        mb_free(&w);
        warn = 1;
    } else if (info.h.bgft_type) {
        check_line(&b, pg, 1, "minion_check_package", "The package", "");
    } else {
        const char *vars[] = { "why", "this kind of package cannot be installed", NULL };
        mp_tf(&d, pg, "minion_check_bad_package", "It can't be installed: {why}", vars);
        check_line(&b, pg, 0, "minion_check_package", "The package", mb_str(&d));
        warn = 1;
    }
    d.len = 0;
    if (d.p) d.p[0] = 0;
    if (info.kind == MPK_GAME) {
        if (found) {
            const char *vars[] = { "version", g.version, NULL };
            mp_tf(&d, pg, "minion_check_installed_line", "Version {version} is on the PS4", vars);
            warn = 1;
        }
        check_line(&b, pg, found ? 0 : 1, "minion_check_installed", "Already installed", mb_str(&d));
    } else if (info.kind == MPK_UPDATE || info.kind == MPK_ADDON) {
        if (!found) {
            mp_t(&d, pg, "minion_check_base_missing", "Install the game first");
            warn = 1;
        }
        check_line(&b, pg, found ? 1 : 0, "minion_check_base_game", "Its game", mb_str(&d));
        if (found && info.kind == MPK_UPDATE) {
            int c = ver_cmp(g.version, info.version);
            d.len = 0;
            if (d.p) d.p[0] = 0;
            if (c != MPK_VER_UNKNOWN && c >= 0) {
                const char *vars[] = { "version", g.version, NULL };
                mp_tf(&d, pg, "minion_check_installed_line", "Version {version} is on the PS4", vars);
                warn = 1;
            }
            check_line(&b, pg, c == MPK_VER_UNKNOWN ? -1 : c >= 0 ? 0 : 1, "minion_check_installed", "Already installed",
                       mb_str(&d));
        }
    }
    {
        struct statfs st;
        d.len = 0;
        if (d.p) d.p[0] = 0;
        if (statfs("/user", &st) == 0) {
            /* (below zero on a drive filled into its reserve) */
            uint64_t avail = (int64_t)st.f_bavail > 0 ? (uint64_t)st.f_bavail * (uint64_t)st.f_bsize : 0;
            const char *vars[] = { "need", sz, "free", free_t, NULL };
            mh_size_text(avail, free_t);
            mp_tf(&d, pg, "minion_check_space_line", "Needs {need}, {free} free", vars);
            if (avail <= size) warn = 1;
            check_line(&b, pg, avail > size ? 1 : 0, "minion_check_space", "Free space", mb_str(&d));
        } else {
            check_line(&b, pg, -1, "minion_check_space", "Free space", "");
        }
    }
    mb_put(&b, "</ul></div>");
    if (warn && !info.part_err[0]) {
        d.len = 0;
        if (d.p) d.p[0] = 0;
        mp_t(&d, pg, "minion_preflight_warn", "Something above needs a look. You can still try to install it.");
        mp_note(&b, "warn", mb_str(&d));
    }

    if (info.parts > 1 && !info.part_err[0]) {
        char n[16];
        const char *vars[] = { "n", n, NULL };
        snprintf(n, sizeof n, "%u", info.parts);
        d.len = 0;
        if (d.p) d.p[0] = 0;
        mp_tf(&d, pg, "pkg_parts_note",
              "This package is in {n} parts. They install as one package, straight from where they are. The parts are "
              "only read and are not deleted.",
              vars);
        mp_note(&b, "", mb_str(&d));
    }
    if (info.part_err[0]) {
        /* Nothing to install until its parts are there. */
    } else if (https) {
        d.len = 0;
        if (d.p) d.p[0] = 0;
        mp_t(&d, pg, "minion_install_https",
             "The PS4's installer downloads only http:// links. Use an http:// link to the package.");
        mp_note(&b, "warn", mb_str(&d));
    } else if (info.h.bgft_type) {
        const char *f[] = { "src", src, "name", info.title[0] ? info.title : file, NULL };
        mp_post_button(&b, pg, "/install/add", f,
                       same ? mp_tr(pg, "minion_pkg_reinstall", "Reinstall")
                            : mp_tr(pg, "minion_install_button", "Install on the PS4"),
                       "");
        if (found && (info.kind == MPK_GAME || info.kind == MPK_UPDATE)) {
            h.len = 0;
            if (h.p) h.p[0] = 0;
            href_of(&h, "/install/replace", "src", src, link ? "t" : NULL, pg->token);
            mp_link_button(&b, mb_str(&h), mp_tr(pg, "minion_queue_reinstall", "Uninstall and install again"), "bad");
        }
    }
    mp_link_button(&b, "/install", mp_tr(pg, "minion_back", "Back"), "alt");
    mp_page(pg, NAV_INSTALL, info.title[0] ? info.title : file, &b, NULL);
    mb_free(&facts);
    mb_free(&d);
    mb_free(&h);
    mb_free(&b);
}

static void replace_ask(mpg_t *pg) {
    char src[MPK_SRC_CAP], err[96], file[256];
    mpk_info_t info;
    uint64_t size;
    int rc;
    mb_t b, t, back;
    if ((rc = src_checked(pg, 0, src, sizeof src)) != 0) {
        src_refused(pg, rc);
        return;
    }
    minion_extend_deadline(45000);
    if (msrc_info(src, &info, &size, err, sizeof err) != 0) {
        mp_fail(pg, NAV_INSTALL, mi_err(pg, err), "/install");
        return;
    }
    mpk_file_name(src, file, sizeof file);
    mb_init(&b);
    mb_init(&t);
    mb_init(&back);
    {
        const char *vars[] = { "name", info.title[0] ? info.title : file, NULL };
        mp_tf(&t, pg, "minion_reinstall_confirm",
              "Uninstall {name} from the PS4 and install this package again? Its save data stays.", vars);
    }
    mp_note(&b, "warn", mb_str(&t));
    {
        const char *f[] = { "src", src, "name", info.title[0] ? info.title : file, "replace", "1", NULL };
        mp_post_button(&b, pg, "/install/add", f, mp_tr(pg, "minion_yes", "Yes, do it"), "bad");
    }
    href_of(&back, "/install/pkg", "src", src, mpk_src_kind(src) == MPK_SRC_LINK ? "t" : NULL, pg->token);
    mp_link_button(&b, mb_str(&back), mp_tr(pg, "minion_no", "No, go back"), "alt");
    mp_page(pg, NAV_INSTALL, info.title[0] ? info.title : file, &b, NULL);
    mb_free(&back);
    mb_free(&t);
    mb_free(&b);
}

static void install_add(mpg_t *pg) {
    char src[MPK_SRC_CAP], name[256], rep[4], err[64];
    int rc;
    if (!mp_check(pg)) return;
    if ((rc = src_checked(pg, 1, src, sizeof src)) != 0) {
        src_refused(pg, rc);
        return;
    }
    if (mp_form(pg, "name", name, sizeof name) != 1) name[0] = 0;
    name[200] = 0;
    if (mp_form(pg, "replace", rep, sizeof rep) != 1) rep[0] = 0;
    if (!mq_add(src, name, rep[0] == '1', err, sizeof err)) {
        mp_fail(pg, NAV_INSTALL, mi_err(pg, err), "/install");
        return;
    }
    mp_redirect(pg, "/queue");
}

static void icon_pkg(mpg_t *pg) {
    char src[MPK_SRC_CAP];
    uint8_t *png;
    size_t n;
    if (src_checked(pg, 0, src, sizeof src) != 0) {
        mp_not_found(pg);
        return;
    }
    minion_extend_deadline(30000);
    if (msrc_icon(src, &png, &n) != 0) {
        mp_not_found(pg);
        return;
    }
    mp_send(pg, 200, "image/png", png, n, "Cache-Control: private, max-age=600\r\n");
    free(png);
}

/* ---- network shares ---- */

/* The password typed on "Find shares", kept for the share picked from its list (this session only,
 * a few minutes): it is never put into a page. */
static struct {
    pthread_mutex_t mu;
    char sid[33];
    char host[128];
    char user[64];
    char pass[128];
    int64_t at;
} g_pend = { PTHREAD_MUTEX_INITIALIZER, "", "", "", "", 0 };

static int64_t mono_ms(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (int64_t)ts.tv_sec * 1000 + ts.tv_nsec / 1000000;
}

static void wipe(char *p, size_t n) {
    volatile char *v = p;
    while (n--) *v++ = 0;
}

static void shares(mpg_t *pg) {
    mb_t b;
    msmb_share_t *sh = calloc(MSMB_MAX_SHARES, sizeof *sh);
    int n, i;
    mb_init(&b);
    mb_put(&b, "<p class=\"muted\">");
    mp_t(&b, pg, "minion_shares_intro",
         "Folders shared by a computer or a storage box on your network. Minion only reads from them.");
    mb_put(&b, "</p>");
    n = sh ? msmb_shares(sh, MSMB_MAX_SHARES) : 0;
    if (n <= 0) {
        mb_put(&b, "<p class=\"muted\">");
        mp_t(&b, pg, "minion_install_no_shares", "No network share is saved yet.");
        mb_put(&b, "</p>");
    }
    for (i = 0; i < n; i++) {
        mb_t h;
        char where[260];
        snprintf(where, sizeof where, "smb://%s/%s", sh[i].host, sh[i].share);
        mb_init(&h);
        mb_put(&b, "<div class=\"row\"><div class=\"grow\"><div class=\"name\">");
        mb_esc(&b, sh[i].name[0] ? sh[i].name : sh[i].share);
        mb_put(&b, "</div><div class=\"muted\">");
        mb_esc(&b, where);
        mb_put(&b, "</div></div>");
        href_of(&h, "/install/share", "id", sh[i].id, "path", sh[i].start);
        mp_link_button(&b, mb_str(&h), mp_tr(pg, "minion_install_open", "Open"), "");
        h.len = 0;
        h.p[0] = 0;
        href_of(&h, "/shares/edit", "id", sh[i].id, NULL, NULL);
        mp_link_button(&b, mb_str(&h), mp_tr(pg, "minion_shares_edit", "Change"), "alt");
        h.len = 0;
        h.p[0] = 0;
        href_of(&h, "/shares/remove", "id", sh[i].id, NULL, NULL);
        mp_link_button(&b, mb_str(&h), mp_tr(pg, "minion_queue_remove", "Remove"), "bad");
        mb_put(&b, "</div>");
        mb_free(&h);
    }
    free(sh);
    if (n < MSMB_MAX_SHARES) {
        mp_link_button(&b, "/shares/edit", mp_tr(pg, "minion_shares_add", "Add a share"), "");
        mp_link_button(&b, "/shares/find", mp_tr(pg, "minion_shares_find", "Find the shares on a server"), "alt");
    }
    mp_link_button(&b, "/install", mp_tr(pg, "minion_back", "Back"), "alt");
    mp_page(pg, NAV_INSTALL, mp_tr(pg, "minion_install_shares", "Network shares"), &b, NULL);
    mb_free(&b);
}

static void field(mb_t *b, const mpg_t *pg, const char *key, const char *en, const char *name, const char *type,
                  const char *value) {
    mb_put(b, "<label>");
    mp_t(b, pg, key, en);
    mb_printf(b, "<input type=\"%s\" name=\"%s\" value=\"", type, name);
    mb_esc(b, value ? value : "");
    mb_put(b, "\"></label>");
}

static void share_edit(mpg_t *pg) {
    msmb_share_t s;
    char id[16], found[4], port[8] = "";
    int have = 0, pending = 0;
    mb_t b;
    memset(&s, 0, sizeof s);
    if (mp_query(pg, "id", id, sizeof id) == 1 && id[0]) {
        if (strlen(id) != 8 || !msrc_share(id, &s)) {
            bad(pg, "minion_share_err_unknown", "That network share is not saved any more.", "/shares");
            return;
        }
        have = 1;
    } else {
        /* A share picked from "Find shares": its server, name and user come along. */
        if (mp_query(pg, "host", s.host, sizeof s.host) != 1) s.host[0] = 0;
        if (mp_query(pg, "share", s.share, sizeof s.share) != 1) s.share[0] = 0;
        if (mp_query(pg, "user", s.user, sizeof s.user) != 1) s.user[0] = 0;
        if (mp_query(pg, "domain", s.domain, sizeof s.domain) != 1) s.domain[0] = 0;
        if (mp_query(pg, "port", port, sizeof port) != 1) port[0] = 0;
        snprintf(s.name, sizeof s.name, "%s", s.share);
        pending = mp_query(pg, "found", found, sizeof found) == 1 && found[0] == '1';
    }
    if (have && s.port && s.port != 445) snprintf(port, sizeof port, "%u", (unsigned)s.port);
    mb_init(&b);
    mb_put(&b, "<div class=\"card\"><form class=\"block\" method=\"post\" action=\"/shares/save\">");
    mp_token_field(&b, pg);
    mb_put(&b, "<input type=\"hidden\" name=\"id\" value=\"");
    mb_esc(&b, have ? s.id : "");
    mb_put(&b, "\">");
    if (pending) mb_put(&b, "<input type=\"hidden\" name=\"found\" value=\"1\">");
    field(&b, pg, "minion_shares_name", "Name (for you)", "name", "text", s.name);
    field(&b, pg, "minion_shares_host", "Server (name or address)", "host", "text", s.host);
    field(&b, pg, "minion_shares_share", "Share", "share", "text", s.share);
    field(&b, pg, "minion_shares_user", "User name (empty for a guest)", "user", "text", s.user);
    /* The password is never shown back. */
    field(&b, pg, "minion_shares_password", "Password", "password", "password", "");
    mb_put(&b, "<p class=\"muted\">");
    if (pending) mp_t(&b, pg, "minion_shares_password_found", "Leave it empty to use the password you typed to find the shares.");
    else if (have && s.has_password) mp_t(&b, pg, "minion_shares_password_keep", "Leave it empty to keep the saved password.");
    mb_put(&b, "</p>");
    field(&b, pg, "minion_shares_domain", "Domain (most homes leave this empty)", "domain", "text", s.domain);
    field(&b, pg, "minion_shares_start", "Folder to open first (empty for the top)", "start", "text", s.start);
    field(&b, pg, "minion_shares_port", "Port (empty for 445)", "port", "text", port);
    mb_put(&b, "<button type=\"submit\">");
    mp_t(&b, pg, "minion_shares_save", "Save and check");
    mb_put(&b, "</button></form></div>");
    mp_link_button(&b, "/shares", mp_tr(pg, "minion_back", "Back"), "alt");
    mp_page(pg, NAV_INSTALL, have ? (s.name[0] ? s.name : s.share) : mp_tr(pg, "minion_shares_add", "Add a share"), &b,
            NULL);
    mb_free(&b);
}

/* A text field of the form, at most cap-1 bytes, without control bytes: 1 ok (absent is ""). */
static int text_field(mpg_t *pg, const char *key, char *out, size_t cap) {
    int r = mp_form(pg, key, out, cap);
    const char *p;
    if (r == 0) {
        out[0] = 0;
        return 1;
    }
    if (r != 1) return 0;
    for (p = out; *p; p++)
        if ((unsigned char)*p < 0x20 || *p == 0x7f) return 0;
    return 1;
}

static void share_save(mpg_t *pg) {
    msmb_share_t s;
    char id[16], port[8], pass[128], found[4], err[64], check[MPK_SRC_CAP + 16], cid[9], crel[MPK_SRC_CAP];
    const char *pw = NULL;
    unsigned long pn = 0;
    if (!mp_check(pg)) return;
    memset(&s, 0, sizeof s);
    if (!text_field(pg, "id", id, sizeof id) || !text_field(pg, "name", s.name, sizeof s.name) ||
        !text_field(pg, "host", s.host, sizeof s.host) || !text_field(pg, "share", s.share, sizeof s.share) ||
        !text_field(pg, "user", s.user, sizeof s.user) || !text_field(pg, "domain", s.domain, sizeof s.domain) ||
        !text_field(pg, "start", s.start, sizeof s.start) || !text_field(pg, "port", port, sizeof port) ||
        !text_field(pg, "password", pass, sizeof pass)) {
        bad(pg, "minion_shares_bad", "Something in the form is too long or not valid.", "/shares");
        return;
    }
    /* The start folder: a path inside the share, no "..". */
    while (s.start[0] == '/') memmove(s.start, s.start + 1, strlen(s.start));
    while (s.start[0] && s.start[strlen(s.start) - 1] == '/') s.start[strlen(s.start) - 1] = 0;
    snprintf(check, sizeof check, "smb://00000000/%s", s.start);
    if (id[0] && strlen(id) != 8) id[0] = 0;
    if (port[0]) {
        char *end;
        pn = strtoul(port, &end, 10);
        if (*end || !pn || pn > 65535) pn = 0, port[0] = 'x';
    }
    if (!s.host[0] || !s.share[0] || port[0] == 'x' || !mpk_smb_ok(check, 1, cid, crel, sizeof crel) ||
        strchr(s.share, '/') || strchr(s.share, '\\') || strchr(s.host, '/')) {
        wipe(pass, sizeof pass);
        bad(pg, "minion_shares_bad", "Something in the form is too long or not valid.", "/shares");
        return;
    }
    s.port = (uint16_t)pn;
    snprintf(s.id, sizeof s.id, "%s", id);
    if (pass[0]) {
        pw = pass;
    } else if (text_field(pg, "found", found, sizeof found) && found[0] == '1') {
        pthread_mutex_lock(&g_pend.mu);
        if (!strcmp(g_pend.sid, pg->sid) && !strcmp(g_pend.host, s.host) && !strcmp(g_pend.user, s.user) &&
            mono_ms() - g_pend.at < PENDING_MS) {
            snprintf(pass, sizeof pass, "%s", g_pend.pass);
            pw = pass;
        }
        pthread_mutex_unlock(&g_pend.mu);
    }
    minion_extend_deadline(30000);
    if (msmb_share_save(&s, pw, err, sizeof err) != 0) {
        wipe(pass, sizeof pass);
        mp_fail(pg, NAV_INSTALL, mi_err(pg, err), "/shares");
        return;
    }
    wipe(pass, sizeof pass);
    if (pw) {
        pthread_mutex_lock(&g_pend.mu);
        wipe(g_pend.pass, sizeof g_pend.pass);
        g_pend.sid[0] = 0;
        pthread_mutex_unlock(&g_pend.mu);
    }
    mp_redirect(pg, "/shares");
}

static void share_remove_ask(mpg_t *pg) {
    msmb_share_t s;
    char id[16];
    mb_t b, t;
    if (mp_query(pg, "id", id, sizeof id) != 1 || strlen(id) != 8 || !msrc_share(id, &s)) {
        mp_redirect(pg, "/shares");
        return;
    }
    mb_init(&b);
    mb_init(&t);
    {
        const char *vars[] = { "name", s.name[0] ? s.name : s.share, NULL };
        mp_tf(&t, pg, "minion_shares_remove_confirm",
              "Forget the network share {name}? Nothing on the server is changed.", vars);
    }
    mp_note(&b, "warn", mb_str(&t));
    {
        const char *f[] = { "id", s.id, NULL };
        mp_post_button(&b, pg, "/shares/remove", f, mp_tr(pg, "minion_yes", "Yes, do it"), "bad");
    }
    mp_link_button(&b, "/shares", mp_tr(pg, "minion_no", "No, go back"), "alt");
    mp_page(pg, NAV_INSTALL, s.name[0] ? s.name : s.share, &b, NULL);
    mb_free(&t);
    mb_free(&b);
}

static void share_remove(mpg_t *pg) {
    char id[16];
    msmb_share_t s;
    if (!mp_check(pg)) return;
    if (mp_form(pg, "id", id, sizeof id) == 1 && strlen(id) == 8 && msrc_share(id, &s)) (void)msmb_share_remove(id);
    mp_redirect(pg, "/shares");
}

static void share_find(mpg_t *pg) {
    mb_t b;
    mb_init(&b);
    mb_put(&b, "<p class=\"muted\">");
    mp_t(&b, pg, "minion_shares_find_intro", "Type the server's name or address and how to sign in: Minion lists its shares.");
    mb_put(&b, "</p><div class=\"card\"><form class=\"block\" method=\"post\" action=\"/shares/find\">");
    mp_token_field(&b, pg);
    field(&b, pg, "minion_shares_host", "Server (name or address)", "host", "text", "");
    field(&b, pg, "minion_shares_user", "User name (empty for a guest)", "user", "text", "");
    field(&b, pg, "minion_shares_password", "Password", "password", "password", "");
    field(&b, pg, "minion_shares_domain", "Domain (most homes leave this empty)", "domain", "text", "");
    field(&b, pg, "minion_shares_port", "Port (empty for 445)", "port", "text", "");
    mb_put(&b, "<button type=\"submit\">");
    mp_t(&b, pg, "minion_shares_find_go", "Find shares");
    mb_put(&b, "</button></form></div>");
    mp_link_button(&b, "/shares", mp_tr(pg, "minion_back", "Back"), "alt");
    mp_page(pg, NAV_INSTALL, mp_tr(pg, "minion_shares_find", "Find the shares on a server"), &b, NULL);
    mb_free(&b);
}

static void share_find_post(mpg_t *pg) {
    char host[128], user[64], pass[128], domain[64], port[8], err[64];
    char (*names)[96];
    unsigned long pn = 0;
    int n, i;
    mb_t b;
    if (!mp_check(pg)) return;
    if (!text_field(pg, "host", host, sizeof host) || !text_field(pg, "user", user, sizeof user) ||
        !text_field(pg, "password", pass, sizeof pass) || !text_field(pg, "domain", domain, sizeof domain) ||
        !text_field(pg, "port", port, sizeof port) || !host[0] || strchr(host, '/')) {
        wipe(pass, sizeof pass);
        bad(pg, "minion_shares_bad", "Something in the form is too long or not valid.", "/shares/find");
        return;
    }
    if (port[0]) {
        char *end;
        pn = strtoul(port, &end, 10);
        if (*end || pn > 65535) pn = 0;
    }
    names = malloc(64 * sizeof *names);
    if (!names) {
        wipe(pass, sizeof pass);
        mp_fail(pg, NAV_INSTALL, "no memory", "/shares");
        return;
    }
    minion_extend_deadline(30000);
    n = msmb_discover(host, (uint16_t)pn, user, pass, domain, names, 64, err, sizeof err);
    if (n < 0) {
        wipe(pass, sizeof pass);
        free(names);
        mp_fail(pg, NAV_INSTALL, mi_err(pg, err), "/shares/find");
        return;
    }
    pthread_mutex_lock(&g_pend.mu);
    snprintf(g_pend.sid, sizeof g_pend.sid, "%s", pg->sid);
    snprintf(g_pend.host, sizeof g_pend.host, "%s", host);
    snprintf(g_pend.user, sizeof g_pend.user, "%s", user);
    snprintf(g_pend.pass, sizeof g_pend.pass, "%s", pass);
    g_pend.at = mono_ms();
    pthread_mutex_unlock(&g_pend.mu);
    wipe(pass, sizeof pass);
    mb_init(&b);
    if (!n) {
        mb_put(&b, "<p class=\"muted\">");
        mp_t(&b, pg, "minion_shares_none_found", "This server offers no shares to this user.");
        mb_put(&b, "</p>");
    }
    for (i = 0; i < n; i++) {
        mb_t h;
        names[i][95] = 0;
        if (!mpk_name_ok(names[i])) continue;
        mb_init(&h);
        mb_put(&h, "/shares/edit?found=1&host=");
        mb_enc(&h, host);
        mb_put(&h, "&share=");
        mb_enc(&h, names[i]);
        mb_put(&h, "&user=");
        mb_enc(&h, user);
        mb_put(&h, "&domain=");
        mb_enc(&h, domain);
        if (pn) mb_printf(&h, "&port=%lu", pn);
        open_row(&b, pg, names[i], host, mb_str(&h), "minion_shares_use", "Use this share");
        mb_free(&h);
    }
    free(names);
    mp_link_button(&b, "/shares", mp_tr(pg, "minion_back", "Back"), "alt");
    mp_page(pg, NAV_INSTALL, host, &b, NULL);
    mb_free(&b);
}

const mroute_t minion_routes_install[] = {
    { MR_GET, "/install", install },
    { MR_GET, "/install/browse", browse },
    { MR_GET, "/install/share", share_browse },
    { MR_GET, "/install/pkg", package },
    { MR_GET, "/install/replace", replace_ask },
    { MR_POST, "/install/add", install_add },
    { MR_GET, "/icon/pkg", icon_pkg },
    { MR_GET, "/shares", shares },
    { MR_GET, "/shares/edit", share_edit },
    { MR_POST, "/shares/save", share_save },
    { MR_GET, "/shares/remove", share_remove_ask },
    { MR_POST, "/shares/remove", share_remove },
    { MR_GET, "/shares/find", share_find },
    { MR_POST, "/shares/find", share_find_post },
    { 0, "", NULL },
};
