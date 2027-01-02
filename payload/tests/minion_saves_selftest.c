/* Host test for minion_saves.c: the name and path rules, and a backup and put-back on folders laid
 * out as a PS4's under MS_HOME / MS_BACKUPS (folders of the build). */
#include <dirent.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

#include "dir_next.h"
#include "minion_saves.h"
#include "path_hold.h"

static int fails;
int dir_next_test_after = -1;
#define CHECK(c)                                                                                                       \
    do {                                                                                                               \
        if (!(c)) {                                                                                                    \
            fprintf(stderr, "FAIL %s:%d: %s\n", __FILE__, __LINE__, #c);                                               \
            fails++;                                                                                                   \
        }                                                                                                              \
    } while (0)

#define TID "CUSA01234"
#define UA "1a2b3c4d"
#define UB "0000beef"
#define UC "cccccccc"

static void mkdirs(const char *path) {
    char p[1024];
    size_t i;
    snprintf(p, sizeof p, "%s", path);
    for (i = 1; p[i]; i++) {
        if (p[i] != '/') continue;
        p[i] = 0;
        (void)mkdir(p, 0777);
        p[i] = '/';
    }
    (void)mkdir(p, 0777);
}

static void put(const char *dir, const char *name, const char *text) {
    char p[1024];
    FILE *f;
    snprintf(p, sizeof p, "%s/%s", dir, name);
    if (!(f = fopen(p, "wb"))) {
        perror(p);
        exit(2);
    }
    fputs(text, f);
    fclose(f);
}

static int has(const char *dir, const char *name, const char *text) {
    char p[1024], got[256];
    FILE *f;
    size_t n;
    snprintf(p, sizeof p, "%s/%s", dir, name);
    if (!(f = fopen(p, "rb"))) return 0;
    n = fread(got, 1, sizeof got - 1, f);
    fclose(f);
    got[n] = 0;
    return !text || !strcmp(got, text);
}

/* The names in dir starting with prefix: how many. */
static int count_prefix(const char *dir, const char *prefix) {
    DIR *d = opendir(dir);
    struct dirent *e;
    int n = 0;
    if (!d) return 0;
    while ((e = readdir(d)) != NULL)
        if (!strncmp(e->d_name, prefix, strlen(prefix))) n++;
    closedir(d);
    return n;
}

/* Folders that can't be read to their end, at every place: a backup, and a put-back, is whole or it
 * failed, never one without some of the files or users. */
static void test_torn(void) {
    static const char ta[] = MS_HOME "/" UA "/savedata/" TID;
    static const char tb[] = MS_HOME "/" UB "/savedata/" TID;
    ms_result_t r, w;
    char p[1024];
    int i, whole = 0, rc, want;
    mkdirs(ta);
    mkdirs(tb);
    put(ta, "sdimg_T", "t");
    put(ta, "T.bin", "t");
    put(tb, "sdimg_T", "t");
    put(tb, "T.bin", "t");
    CHECK(ms_backup(TID, NULL, &w) == MS_OK && w.users == 2);
    want = w.files;
    for (i = 0; i < 60; i++) {
        dir_next_test_after = i;
        rc = ms_backup(TID, NULL, &r);
        dir_next_test_after = -1;
        if (rc == MS_OK) whole++;
        CHECK(rc == MS_OK ? r.files == want && r.users == 2 : rc == MS_ERR && r.why[0]);
        if (rc == MS_OK) {
            ms_result_t d;
            CHECK(ms_delete(TID, r.at, r.stamp, &d) == MS_OK);
        }
    }
    CHECK(whole > 0 && whole < 60);
    for (i = 0; i < 4; i++) { /* the backup's own folder: nothing is put back */
        dir_next_test_after = i;
        CHECK(ms_restore(TID, w.at, w.stamp, &r) == MS_ERR && r.files == 0);
    }
    dir_next_test_after = -1;
    i = path_hold(MS_BACKUPS, HOLD_TAKE); /* its drive is being ejected */
    CHECK(i > 0 && ms_backup(TID, NULL, &r) == MS_ERR && ms_restore(TID, w.at, w.stamp, &r) == MS_ERR && r.files == 0);
    path_let_go(i);
    CHECK(ms_restore(TID, w.at, w.stamp, &r) == MS_OK && !path_hold_taken(MS_BACKUPS));
    i = path_hold(MS_BACKUPS, HOLD_TAKE); /* nothing of it is held any more */
    CHECK(i > 0);
    path_let_go(i);
    snprintf(p, sizeof p, "rm -rf '%s' '%s'", MS_BACKUPS, tb);
    if (system(p) != 0) fails++;
}

static void test_rules(void) {
    char w[40];
    CHECK(ms_user_ok("1a2b3c4d"));
    CHECK(!ms_user_ok("1A2B3C4D"));
    CHECK(!ms_user_ok("1a2b3c4"));
    CHECK(!ms_user_ok("1a2b3c4d5"));
    CHECK(!ms_user_ok("../../.."));
    CHECK(!ms_user_ok(NULL));
    CHECK(ms_stamp_ok("20261208-140359"));
    CHECK(ms_stamp_ok("20261208-140359" MS_BEFORE));
    CHECK(!ms_stamp_ok("20261208-140359-x"));
    CHECK(!ms_stamp_ok("2026120-8140359"));
    CHECK(!ms_stamp_ok("20261208-14035"));
    CHECK(!ms_stamp_ok("../20261208-140359"));
    ms_stamp_words("20261208-140359", w, sizeof w);
    CHECK(!strcmp(w, "2026-12-08 14:03:59"));
    ms_stamp_words("20261208-140359" MS_BEFORE, w, sizeof w);
    CHECK(!strcmp(w, "2026-12-08 14:03:59"));
    CHECK(ms_save_file_ok("sdimg_SAVEDATA00"));
    CHECK(ms_save_file_ok("SAVEDATA00.bin"));
    CHECK(ms_save_file_ok("sdimg_my save"));
    CHECK(!ms_save_file_ok("sdimg_"));
    CHECK(!ms_save_file_ok("sdimg_SAVEDATA00.ava-part"));
    CHECK(!ms_save_file_ok(".bin"));
    CHECK(!ms_save_file_ok("sdimg_a/b"));
    CHECK(!ms_save_file_ok("sdimg_a."));
    CHECK(!ms_save_file_ok("sdimg_.."));
    CHECK(!ms_save_file_ok("param.sfo"));
    CHECK(!ms_save_file_ok(".minion-put-image"));
    CHECK(!ms_save_file_ok("sdimg_a\nb"));
}

/* Names, numbers, the USB drives and delete (#157). */
static void test_places_names_delete(void) {
    char p[1024], ua[1024], root[1024];
    ms_result_t r;
    ms_entry_t e[8];
    int n;
    snprintf(p, sizeof p, "rm -rf '%s' '%s' '%s'", MS_BACKUPS, MS_USB_ROOT, MS_WHERE_FILE);
    if (system(p) != 0) fails++;
    snprintf(ua, sizeof ua, MS_HOME "/" UA "/savedata/" TID);
    mkdirs(ua);
    put(ua, "sdimg_SAVE0", "image-1");
    put(ua, "SAVE0.bin", "key-1");

    CHECK(ms_label_ok("") && ms_label_ok("Chapter 1 \xc3\xa9") && !ms_label_ok("a\"b") && !ms_label_ok("a\\b"));
    CHECK(!ms_label_ok("a\nb"));
    {
        char big[MS_LABEL_MAX + 2];
        memset(big, 'a', sizeof big - 1);
        big[sizeof big - 1] = 0;
        CHECK(!ms_label_ok(big));
        big[MS_LABEL_MAX] = 0;
        CHECK(ms_label_ok(big));
    }
    CHECK(ms_backup(TID, "bad\"name", &r) == MS_ERR);

    /* no USB drive yet: only this PS4 */
    CHECK(ms_where() == 0 && ms_root(1, root, sizeof root) == 0 && ms_set_where(1) == -1);
    CHECK(ms_root(0, root, sizeof root) == 1 && !strcmp(root, MS_BACKUPS));
    CHECK(ms_root(-1, root, sizeof root) == 0 && ms_root(MS_AT_MAX, root, sizeof root) == 0);

    CHECK(ms_backup(TID, "Chapter 1", &r) == MS_OK && r.at == 0);
    /* the clock went back: the newer backup has the older name, its number still says newer */
    snprintf(p, sizeof p, "mv '" MS_BACKUPS "/" TID "/%s' '" MS_BACKUPS "/" TID "/20990101-000000'", r.stamp);
    if (system(p) != 0) fails++;

    /* a USB drive: chosen, the next backup goes there */
    snprintf(p, sizeof p, MS_USB_FMT, 0);
    mkdirs(p);
    CHECK(ms_root(1, root, sizeof root) == 1 && strstr(root, MS_USB_DIR) != NULL);
    CHECK(ms_set_where(1) == 0 && ms_where() == 1);
    CHECK(ms_backup(TID, "Chapter 2", &r) == MS_OK && r.at == 1);
    CHECK((size_t)snprintf(p, sizeof p, "%s/" TID "/%s/" UA, root, r.stamp) < sizeof p);
    CHECK(has(p, "sdimg_SAVE0", "image-1"));

    n = ms_list(TID, e, 8, NULL);
    CHECK(n == 2);
    CHECK(n == 2 && !strcmp(e[0].label, "Chapter 2") && e[0].at == 1 && e[0].seq == 2);
    CHECK(n == 2 && !strcmp(e[1].label, "Chapter 1") && e[1].at == 0 && e[1].seq == 1);

    /* a put-back from the USB drive keeps what the PS4 had, on the PS4 */
    put(ua, "sdimg_SAVE0", "image-2");
    sleep(1);
    CHECK(ms_restore(TID, 1, e[0].stamp, &r) == MS_OK && has(ua, "sdimg_SAVE0", "image-1"));
    n = ms_list(TID, e, 8, NULL);
    CHECK(n == 3 && e[0].at == 0 && strlen(e[0].stamp) > 15 && e[0].seq == 3);

    /* delete: only a backup that is there */
    CHECK(ms_delete(TID, 0, "../x", &r) == MS_ERR);
    CHECK(ms_delete(TID, 2, e[0].stamp, &r) == MS_ERR);
    CHECK(ms_delete(TID, 1, e[0].stamp, &r) == MS_ERR); /* not on that drive */
    CHECK(ms_delete(TID, 0, e[0].stamp, &r) == MS_OK);
    CHECK(ms_list(TID, e, 8, NULL) == 2);

    /* the drive is gone: back to this PS4, its backups are not listed */
    snprintf(p, sizeof p, "rm -rf '%s'", MS_USB_ROOT);
    if (system(p) != 0) fails++;
    CHECK(ms_where() == 0 && ms_list(TID, e, 8, NULL) == 1 && e[0].at == 0);
}

/* A backup that was cut off is neither listed nor put back, and the next one sweeps it; a folder
 * without backup.json and without the mark is left alone. */
static void test_cut_off(void) {
    static const char CUT[] = "20200102-000000", OLD[] = "20200103-000000";
    char p[1024], ua[1024], tdir[1024];
    ms_result_t r;
    ms_entry_t e[8];
    struct stat st;
    int i, rc = MS_ERR;
    snprintf(p, sizeof p, "rm -rf '%s'", MS_BACKUPS);
    if (system(p) != 0) fails++;
    snprintf(ua, sizeof ua, MS_HOME "/" UA "/savedata/" TID);
    mkdirs(ua);
    put(ua, "sdimg_SAVE0", "image-now");
    put(ua, "SAVE0.bin", "key-now");
    snprintf(p, sizeof p, MS_BACKUPS "/" TID "/%s/" UA, CUT);
    mkdirs(p);
    put(p, "sdimg_SAVE0", "ima");
    snprintf(p, sizeof p, MS_BACKUPS "/" TID "/%s", CUT);
    put(p, "partial.tmp", "");
    put(p, "backup.json", "{\"title_id\":\"" TID "\",\"us"); /* cut off in its last step */
    snprintf(p, sizeof p, MS_BACKUPS "/" TID "/%s/" UA, OLD);
    mkdirs(p);
    put(p, "sdimg_SAVE0", "old");
    CHECK(ms_list(TID, e, 8, NULL) == 0);
    CHECK(ms_restore(TID, 0, CUT, &r) == MS_ERR && strstr(r.why, "cut off"));
    CHECK(ms_restore(TID, 0, OLD, &r) == MS_ERR && strstr(r.why, "cut off"));
    CHECK(has(ua, "sdimg_SAVE0", "image-now") && has(ua, "SAVE0.bin", "key-now"));
    CHECK(ms_backup(TID, NULL, &r) == MS_OK && !ms_busy());
    snprintf(p, sizeof p, MS_BACKUPS "/" TID "/%s", CUT);
    CHECK(stat(p, &st) != 0);
    snprintf(p, sizeof p, MS_BACKUPS "/" TID "/%s", OLD);
    CHECK(stat(p, &st) == 0);
    CHECK(ms_list(TID, e, 8, NULL) == 1 && !strcmp(e[0].stamp, r.stamp));
    snprintf(p, sizeof p, MS_BACKUPS "/" TID "/%s", r.stamp);
    CHECK(has(p, "backup.json", NULL) && !has(p, "partial.tmp", NULL));
    /* a whole one that still has the mark (cut off before it went) is whole */
    put(p, "partial.tmp", "");
    sleep(1);
    CHECK(ms_backup(TID, NULL, &r) == MS_OK && ms_list(TID, e, 8, NULL) == 2);

    /* The helper stops at each point of a put-back in turn: a save is all old or all new. */
    put(ua, "sdimg_SAVE1", "image-now");
    put(ua, "SAVE1.bin", "key-now");
    sleep(1);
    CHECK(ms_backup(TID, NULL, &r) == MS_OK);
    snprintf(tdir, sizeof tdir, "%s", r.stamp);
    for (i = 0; i < 60 && rc != MS_OK; i++) {
        int k, was;
        for (k = 0; k < 2; k++) {
            put(ua, k ? "sdimg_SAVE1" : "sdimg_SAVE0", "image-new");
            put(ua, k ? "SAVE1.bin" : "SAVE0.bin", "key-new");
        }
        snprintf(p, sizeof p, "rm -rf '" MS_BACKUPS "/" TID "/'*" MS_BEFORE); /* its second is free again */
        if (system(p) != 0) fails++;
        ms_test_stop_after = i;
        rc = ms_restore(TID, 0, tdir, &r);
        ms_test_stop_after = -1;
        for (k = 0; k < 2; k++) {
            was = has(ua, k ? "sdimg_SAVE1" : "sdimg_SAVE0", "image-new");
            CHECK(has(ua, k ? "SAVE1.bin" : "SAVE0.bin", was ? "key-new" : "key-now"));
            CHECK(was || has(ua, k ? "sdimg_SAVE1" : "sdimg_SAVE0", "image-now"));
        }
        CHECK(count_prefix(ua, ".minion-") == 0 && !ms_busy());
    }
    CHECK(rc == MS_OK && i > 10 && r.files == 4);
    /* a stopped backup leaves nothing */
    i = ms_list(TID, e, 8, NULL);
    ms_test_stop_after = 3;
    CHECK(ms_backup(TID, NULL, &r) == MS_ERR && strstr(r.why, "stopping"));
    ms_test_stop_after = -1;
    CHECK(ms_list(TID, e, 8, NULL) == i);
    snprintf(tdir, sizeof tdir, MS_BACKUPS "/" TID);
    CHECK(count_prefix(tdir, "2") == i + 1); /* and the unmarked folder */
    (void)unlink(MS_HOME "/" UA "/savedata/" TID "/sdimg_SAVE1");
    (void)unlink(MS_HOME "/" UA "/savedata/" TID "/SAVE1.bin");
}

/* A param.sfo with one text field, MAINTITLE = title, as a save's .sfo in savedata_meta. */
static void put_sfo(const char *dir, const char *name, const char *title) {
    unsigned char b[256];
    char p[1024];
    size_t tl = strlen(title) + 1, data = 20 + 16 + 12; /* "MAINTITLE\0" padded to 12 */
    FILE *f;
    memset(b, 0, sizeof b);
    memcpy(b, "\0PSF", 4);
    b[4] = 1, b[5] = 1;
    b[8] = 36;           /* keys */
    b[12] = (unsigned char)data;
    b[16] = 1;           /* one field */
    b[20 + 2] = 0x04, b[20 + 3] = 0x02;
    b[20 + 4] = (unsigned char)tl;
    b[20 + 8] = 128;
    memcpy(b + 36, "MAINTITLE", 10);
    memcpy(b + data, title, tl);
    snprintf(p, sizeof p, "%s/%s", dir, name);
    if (!(f = fopen(p, "wb"))) {
        perror(p);
        exit(2);
    }
    fwrite(b, 1, data + 128, f);
    fclose(f);
}

/* #164: a game that is not installed is named and pictured from its saves' own details. */
static void test_save_title(void) {
    char meta[1024], out[256];
    snprintf(meta, sizeof meta, MS_HOME "/" UB "/savedata_meta/user/CUSA09999");
    mkdirs(meta);
    CHECK(ms_save_title("CUSA09999", out, sizeof out) == 0 && out[0] == 0);
    CHECK(ms_save_icon("CUSA09999", out, sizeof out) == 0 && out[0] == 0);
    put(meta, "notes.txt", "x");
    put_sfo(meta, "sce_bu_SAVE1.sfo", "Old Game");
    put(meta, "SAVE1_icon0.png", "png");
    CHECK(ms_save_title("CUSA09999", out, sizeof out) == 1 && !strcmp(out, "Old Game"));
    CHECK(ms_save_icon("CUSA09999", out, sizeof out) == 1 && strstr(out, "/CUSA09999/SAVE1_icon0.png"));
    CHECK(ms_save_title("CUSA0999", out, sizeof out) == 0);
    CHECK(ms_save_title("../09999", out, sizeof out) == 0);
    CHECK(ms_save_title("CUSA08888", out, sizeof out) == 0);
    /* a .sfo without a title names nothing */
    snprintf(meta, sizeof meta, MS_HOME "/" UB "/savedata_meta/user/CUSA07777");
    mkdirs(meta);
    put(meta, "x.sfo", "not an sfo");
    CHECK(ms_save_title("CUSA07777", out, sizeof out) == 0 && out[0] == 0);
}

/* 30 backups of one game on two drives: all of them are listed, or the newest and how many there are. */
static void test_many(void) {
    char p[1024];
    ms_entry_t e[40];
    int i, n, total = -1, usb = 0;
    snprintf(p, sizeof p, "rm -rf '%s' '%s'", MS_BACKUPS, MS_USB_ROOT);
    if (system(p) != 0) fails++;
    for (i = 0; i < 30; i++) {
        char dir[1024], js[64];
        if (i % 4 == 3) snprintf(dir, sizeof dir, MS_USB_FMT MS_USB_DIR "/" TID "/202612%02d-120000", 0, i + 1);
        else snprintf(dir, sizeof dir, MS_BACKUPS "/" TID "/202612%02d-120000", i + 1);
        mkdirs(dir);
        snprintf(js, sizeof js, "{\"seq\":%d,\"files\":2}", i + 1);
        put(dir, "backup.json", js);
    }
    mkdirs(MS_BACKUPS "/" TID "/20261231-120000"); /* cut off: neither listed nor counted */
    n = ms_list(TID, e, 40, &total);
    CHECK(n == 30 && total == 30);
    for (i = 0; i < n; i++) {
        CHECK(e[i].seq == 30 - i);
        usb += e[i].at == 1;
    }
    CHECK(usb == 7);
    CHECK(ms_list(TID, e, 8, &total) == 8 && total == 30 && e[0].seq == 30 && e[7].seq == 23);
    CHECK(ms_list(TID, e, 1, &total) == 1 && total == 30 && e[0].seq == 30);
    CHECK(ms_list("CUSA99999", e, 8, &total) == 0 && total == 0);
}

static void title(ms_title_t *t, const char *tid, const char *name, uint64_t size, const char *last, int pinned) {
    memset(t, 0, sizeof *t);
    snprintf(t->tid, sizeof t->tid, "%s", tid);
    snprintf(t->name, sizeof t->name, "%s", name);
    snprintf(t->last.stamp, sizeof t->last.stamp, "%s", last);
    t->size = size;
    t->pinned = pinned;
}

/* The title ids' last digits in the order `sort` gives. */
static const char *order(int sort, int pin4) {
    static char out[8];
    ms_title_t t[5];
    int i;
    title(&t[0], "CUSA00001", "Zelos", 5, "20261203-100000", 0);
    title(&t[1], "CUSA00002", "astro", 9, "", 0);
    title(&t[2], "CUSA00003", "Moss", 7, "20261203-090000" MS_BEFORE, 0);
    title(&t[3], "CUSA00004", "Nioh", 1, "20250101-000000", pin4);
    title(&t[4], "CUSA00005", "Bound", 9, "", pin4);
    ms_sort(t, 5, sort);
    for (i = 0; i < 5; i++) out[i] = t[i].tid[8];
    out[5] = 0;
    return out;
}

static void test_order_and_pins(void) {
    char text[MS_PINS_TEXT], tid[10], longer[600] = "";
    ms_pins_t p;
    int i;
    CHECK(!strcmp(order(MS_SORT_LAST, 0), "13425"));
    CHECK(!strcmp(order(MS_SORT_NAME, 0), "25341"));
    CHECK(!strcmp(order(MS_SORT_ID, 0), "12345"));
    CHECK(!strcmp(order(MS_SORT_SIZE, 0), "25314"));
    /* the pinned ones on top, in the same order among themselves */
    CHECK(!strcmp(order(MS_SORT_LAST, 1), "45132"));
    CHECK(!strcmp(order(MS_SORT_NAME, 1), "54231"));
    CHECK(!strcmp(order(MS_SORT_ID, 1), "45123"));
    CHECK(!strcmp(order(MS_SORT_SIZE, 1), "54231"));

    /* what a browser sends is not trusted */
    ms_pins_read("CUSA00001.../../x.CUSA0000.CUSA000022.cusa00003.CUSA00001..CUSA00004", &p);
    ms_pins_text(&p, text);
    CHECK(p.n == 2 && !strcmp(text, "CUSA00001.CUSA00004"));
    CHECK(ms_pinned(&p, "CUSA00004") && !ms_pinned(&p, "CUSA00002"));
    CHECK(ms_pin(&p, "CUSA00001", 0) == 0 && ms_pin(&p, "CUSA00001", 0) == 0 && ms_pin(&p, "x\r\ny", 1) == -1);
    ms_pins_text(&p, text);
    CHECK(!strcmp(text, "CUSA00004"));
    ms_pins_read("", &p);
    ms_pins_text(&p, text);
    CHECK(p.n == 0 && !text[0]);
    /* the most there can be: the text is exactly full, one more is refused, a longer list is cut */
    for (i = 0; i < MS_PINS_MAX; i++) {
        snprintf(tid, sizeof tid, "CUSA%05d", i);
        CHECK(ms_pin(&p, tid, 1) == 0);
    }
    CHECK(ms_pin(&p, "CUSA99999", 1) == -1 && ms_pin(&p, "CUSA00000", 1) == 0 && p.n == MS_PINS_MAX);
    ms_pins_text(&p, text);
    CHECK(strlen(text) == MS_PINS_TEXT - 1);
    for (i = 0; i < 50; i++) snprintf(longer + i * 10, sizeof longer - (size_t)i * 10, "CUSA%05d.", i);
    ms_pins_read(longer, &p);
    CHECK(p.n == MS_PINS_MAX);
}

int main(void) {
    char p[1024], ua[1024], ub[1024], dir[1024];
    ms_result_t r;
    int rc;
    test_rules();
    snprintf(p, sizeof p, "rm -rf '%s' '%s'", MS_HOME, MS_BACKUPS);
    if (system(p) != 0) return 2;
    snprintf(ua, sizeof ua, MS_HOME "/" UA "/savedata/" TID);
    snprintf(ub, sizeof ub, MS_HOME "/" UB "/savedata/" TID);
    mkdirs(ua);
    mkdirs(ub);
    put(ua, "sdimg_SAVE0", "image-1");
    put(ua, "SAVE0.bin", "key-1");
    put(ua, "notes.txt", "not a save");
    CHECK((size_t)snprintf(p, sizeof p, "%s/sdimg_LINK", ua) < sizeof p);
    CHECK(symlink("/etc/hosts", p) == 0); /* a link is never a save file */

    /* the save folder rule */
    CHECK(ms_save_dir(UA, TID, dir, sizeof dir) == 1 && !strcmp(dir, ua));
    CHECK(ms_save_dir(UA, "CUSA99999", dir, sizeof dir) == 0 && dir[0] == 0);
    CHECK(ms_save_dir("..", TID, dir, sizeof dir) == 0);
    CHECK(ms_save_dir(UA, "../x", dir, sizeof dir) == 0);
    {
        /* a save folder that is a link to elsewhere: refused */
        char ld[1024];
        snprintf(ld, sizeof ld, MS_HOME "/dddddddd/savedata");
        mkdirs(ld);
        snprintf(ld, sizeof ld, MS_HOME "/dddddddd/savedata/" TID);
        CHECK(symlink(ua, ld) == 0);
        CHECK(ms_save_dir("dddddddd", TID, dir, sizeof dir) == 0);
        snprintf(p, sizeof p, "rm -rf '" MS_HOME "/dddddddd'");
        if (system(p) != 0) fails++;
    }

    /* nothing to back up for a title without saves; a bad title id */
    CHECK(ms_backup("CUSA99999", NULL, &r) == MS_NOTHING);
    CHECK(ms_backup("../etc", NULL, &r) == MS_ERR);

    /* a backup: only the save pair, only users that have one */
    rc = ms_backup(TID, NULL, &r);
    CHECK(rc == MS_OK);
    CHECK(r.files == 2 && r.users == 1 && r.bytes == 12 && ms_stamp_ok(r.stamp) && strlen(r.stamp) == 15);
    snprintf(dir, sizeof dir, MS_BACKUPS "/" TID "/%s/" UA, r.stamp);
    CHECK(has(dir, "sdimg_SAVE0", "image-1") && has(dir, "SAVE0.bin", "key-1"));
    CHECK(!has(dir, "notes.txt", NULL) && !has(dir, "sdimg_LINK", NULL));
    snprintf(p, sizeof p, MS_BACKUPS "/" TID "/%s", r.stamp);
    CHECK(has(p, "backup.json", NULL));
    snprintf(p, sizeof p, MS_BACKUPS "/" TID "/%s/" UB, r.stamp);
    {
        struct stat st;
        CHECK(stat(p, &st) != 0); /* user b has no saves: no folder */
    }
    {
        char stamp[32];
        snprintf(stamp, sizeof stamp, "%s", r.stamp);

        /* the game changes its save; a user in the backup has no save folder on this PS4 */
        put(ua, "sdimg_SAVE0", "image-2");
        put(ua, "SAVE0.bin", "key-2");
        snprintf(p, sizeof p, MS_BACKUPS "/" TID "/%s/" UC, stamp);
        mkdirs(p);
        put(p, "sdimg_X", "x");

        /* refused while a game runs: nothing written */
        ms_test_running = 1;
        CHECK(ms_restore(TID, 0, stamp, &r) == MS_RUNNING);
        CHECK(has(ua, "sdimg_SAVE0", "image-2"));
        /* opened while the saves of now are copied: nothing written either */
        ms_test_running = 2;
        CHECK(ms_restore(TID, 0, stamp, &r) == MS_RUNNING && ms_test_running == 1);
        CHECK(has(ua, "sdimg_SAVE0", "image-2"));
        ms_test_running = 0;

        CHECK(ms_restore(TID, 0, "20000101-000000", &r) == MS_ERR);
        CHECK(ms_restore(TID, 0, "../../x", &r) == MS_ERR);
        CHECK(ms_restore("CUSA99999", 0, stamp, &r) == MS_ERR);

        sleep(1); /* the copy kept first gets a stamp of its own */
        rc = ms_restore(TID, 0, stamp, &r);
        CHECK(rc == MS_OK);
        CHECK(r.files == 2 && r.failed == 0 && r.users == 1 && r.skipped == 1);
        CHECK(has(ua, "sdimg_SAVE0", "image-1") && has(ua, "SAVE0.bin", "key-1"));
        CHECK(has(ua, "notes.txt", "not a save")); /* other files stay */
        CHECK(count_prefix(ua, ".minion-") == 0);  /* no temporary file left */
        /* what the PS4 had is kept first */
        CHECK(strlen(r.stamp) > 15 && ms_stamp_ok(r.stamp));
        snprintf(p, sizeof p, MS_BACKUPS "/" TID "/%s/" UA, r.stamp);
        CHECK(has(p, "sdimg_SAVE0", "image-2") && has(p, "SAVE0.bin", "key-2"));
        /* the user without a save folder on the PS4 got none */
        {
            struct stat st;
            CHECK(stat(MS_HOME "/" UC, &st) != 0);
        }

        /* a backup whose users have no save folder here: nothing to put back */
        snprintf(p, sizeof p, MS_BACKUPS "/" TID "/20200101-000000/" UC);
        mkdirs(p);
        put(p, "sdimg_X", "x");
        put(MS_BACKUPS "/" TID "/20200101-000000", "backup.json", "{\"files\":1}");
        CHECK(ms_restore(TID, 0, "20200101-000000", &r) == MS_NOTHING);
    }
    /* many saves of one game: all of them, or no backup at all */
    {
        int i;
        char nm[32];
        for (i = 0; i < 300; i++) {
            snprintf(nm, sizeof nm, "sdimg_M%04d", i);
            put(ua, nm, "m");
            snprintf(nm, sizeof nm, "M%04d.bin", i);
            put(ua, nm, "k");
        }
        CHECK(ms_backup(TID, NULL, &r) == MS_OK && r.files == 602);
        for (; i < 600; i++) {
            snprintf(nm, sizeof nm, "sdimg_M%04d", i);
            put(ua, nm, "m");
            snprintf(nm, sizeof nm, "M%04d.bin", i);
            put(ua, nm, "k");
        }
        /* the words begin with the folder: a long checkout path cuts them off */
        CHECK(ms_backup(TID, NULL, &r) == MS_ERR && (strstr(r.why, "more than") || strlen(r.why) == sizeof r.why - 1));
        for (i = 0; i < 600; i++) {
            if ((size_t)snprintf(p, sizeof p, "%s/sdimg_M%04d", ua, i) < sizeof p) (void)unlink(p);
            if ((size_t)snprintf(p, sizeof p, "%s/M%04d.bin", ua, i) < sizeof p) (void)unlink(p);
        }
        snprintf(p, sizeof p, "rm -rf '%s'", MS_BACKUPS);
        if (system(p) != 0) fails++;
    }
    test_cut_off();
    test_torn();
    test_places_names_delete();
    test_save_title();
    test_many();
    test_order_and_pins();
    snprintf(p, sizeof p, "rm -rf '%s' '%s' '%s' '%s'", MS_HOME, MS_BACKUPS, MS_USB_ROOT, MS_WHERE_FILE);
    if (system(p) != 0) fails++;
    if (fails) {
        fprintf(stderr, "minion_saves_selftest: %d failed\n", fails);
        return 1;
    }
    printf("minion_saves_selftest: ok\n");
    return 0;
}
