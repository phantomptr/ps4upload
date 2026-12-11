/* Host test: the Payloads screen's pure parts (src/minion_catalog.c): the catalog, a release's file
 * (payload_catalog.rs payload_files / newest), names, the "is this the helper" check and SHA-256. */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "minion_catalog.h"

static int fails;
#define CHECK(c)                                                         \
    do {                                                                 \
        if (!(c)) {                                                      \
            fprintf(stderr, "%s:%d: CHECK(%s)\n", __FILE__, __LINE__, #c); \
            fails++;                                                     \
        }                                                                \
    } while (0)

static int scan_in_pieces(const char *s, size_t n, size_t piece) {
    mpay_scan_t sc;
    size_t at;
    mpay_scan_init(&sc);
    for (at = 0; at < n; at += piece) mpay_scan_feed(&sc, (const uint8_t *)s + at, n - at < piece ? n - at : piece);
    return sc.found;
}

static void sha(const char *s, char out[65]) {
    mpay_sha256_t c;
    mpay_sha256_init(&c);
    mpay_sha256_feed(&c, (const uint8_t *)s, strlen(s));
    mpay_sha256_hex(&c, out);
}

int main(void) {
    char url[256], name[128], hex[65];
    mpay_asset_t a;
    int i;

    /* the catalog: the engine's seven, GoldHEN a page only, never a PS5 build */
    CHECK(MPAY_CATALOG == 7);
    CHECK(mpay_find("nexhen") && !strcmp(mpay_find("nexhen")->asset_hint, "nexhen-ps4.elf"));
    CHECK(mpay_find("goldhen") && !mpay_find("goldhen")->asset_hint[0]);
    CHECK(mpay_find("np-fake-signin") && !strcmp(mpay_find("np-fake-signin")->host, "git.etawen.dev"));
    CHECK(!mpay_find("ps4upload"));
    CHECK(!mpay_find(NULL));
    for (i = 0; i < MPAY_CATALOG; i++) CHECK(!strstr(mpay_catalog[i].asset_hint, "ps5"));
    CHECK(mpay_releases_url(mpay_find("elfldr"), url, sizeof url) &&
          !strcmp(url, "https://api.github.com/repos/ps4-payload-dev/elfldr/releases?per_page=20"));
    CHECK(mpay_releases_url(mpay_find("np-fake-signin"), url, sizeof url) &&
          !strcmp(url, "https://git.etawen.dev/api/v1/repos/earthonion/np-fake-signin/releases?limit=20"));
    CHECK(!mpay_releases_url(mpay_find("elfldr"), url, 10));

    /* a release's file: the hint's, never the PS5's; drafts skipped; a full release first */
    {
        const char *j =
            "[{\"tag_name\":\"v2.0\",\"draft\":true,\"prerelease\":false,\"assets\":[{\"name\":\"nexHEN-PS4.elf\","
            "\"size\":5,\"browser_download_url\":\"https://x/draft\"}]},"
            "{\"tag_name\":\"v1.1-rc\",\"prerelease\":true,\"body\":\"[not ] a \\\"list\\\"\",\"assets\":[{\"name\":\"nexHEN-PS4.elf\","
            "\"size\":7,\"browser_download_url\":\"https://x/rc\"}]},"
            "{\"tag_name\":\"v1.00\",\"draft\":false,\"prerelease\":false,\"assets\":["
            "{\"name\":\"nexHEN-PS5.elf\",\"size\":1,\"browser_download_url\":\"https://x/ps5\"},"
            "{\"name\":\"nexHEN-PS4.bin\",\"size\":2,\"browser_download_url\":\"https://x/bin\"},"
            "{\"name\":\"nexHEN-PS4.elf\",\"size\":3456,\"digest\":\"sha256:ABCDEF0123456789abcdef0123456789abcdef0123456789abcdef0123456789\","
            "\"browser_download_url\":\"https://github.com/ItsJokerZz/nexHEN/releases/download/v1.00/nexHEN-PS4.elf\"}]}]";
        CHECK(mpay_pick_release(j, strlen(j), "nexhen-ps4.elf", &a) == 1);
        CHECK(!strcmp(a.tag, "v1.00") && !strcmp(a.name, "nexHEN-PS4.elf") && a.size == 3456);
        CHECK(!strcmp(a.url, "https://github.com/ItsJokerZz/nexHEN/releases/download/v1.00/nexHEN-PS4.elf"));
        CHECK(!strcmp(a.sha256, "abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789"));
    }
    {
        /* only a pre-release has the file: it is taken */
        const char *j = "[{\"tag_name\":\"v2\",\"prerelease\":false,\"assets\":[]},"
                        "{\"tag_name\":\"v2-rc\",\"prerelease\":true,\"assets\":[{\"name\":\"elfldr.elf\",\"size\":9,"
                        "\"browser_download_url\":\"https://x/e\"}]}]";
        CHECK(mpay_pick_release(j, strlen(j), "elfldr.elf", &a) == 1 && !strcmp(a.tag, "v2-rc") && !a.sha256[0]);
    }
    {
        /* nanoDNS names its PS5 build plainly: the hint never takes it */
        const char *j = "[{\"tag_name\":\"0.4\",\"assets\":[{\"name\":\"nanodns.elf\",\"browser_download_url\":\"https://x/a\"}]}]";
        CHECK(mpay_pick_release(j, strlen(j), "nanodns-ps4.elf", &a) == 0);
        CHECK(mpay_pick_release("[]", 2, "x", &a) == 0);
        CHECK(mpay_pick_release("{\"message\":\"Not Found\"}", 23, "x", &a) == -1);
        CHECK(mpay_pick_release("[{\"tag_name\":", 13, "x", &a) == -1);
    }
    CHECK(mpay_names_ps5("ftpsrv-ps5.elf"));
    CHECK(!mpay_names_ps5("payload-ps4-ps5.elf"));
    CHECK(!mpay_names_ps5("elfldr.elf"));

    /* names */
    CHECK(mpay_name_ok("elfldr.elf"));
    CHECK(mpay_name_ok("my payload.BIN"));
    CHECK(!mpay_name_ok(".dl-elfldr.elf"));
    CHECK(!mpay_name_ok("../x.elf"));
    CHECK(!mpay_name_ok("a/b.elf"));
    CHECK(!mpay_name_ok("a\\b.elf"));
    CHECK(!mpay_name_ok("x.elf\n"));
    CHECK(!mpay_name_ok("x.txt"));
    CHECK(!mpay_name_ok(".elf"));
    CHECK(!mpay_name_ok(NULL));
    {
        char longname[200];
        memset(longname, 'a', 150);
        strcpy(longname + 150, ".elf");
        CHECK(!mpay_name_ok(longname));
    }
    CHECK(mpay_is_bin("x.BIN") && !mpay_is_bin("x.elf"));
    mpay_safe_name("..nex HEN/\xc3\xa9.elf", name, sizeof name);
    CHECK(!strcmp(name, "nex_HEN__.elf"));
    mpay_safe_name("...", name, sizeof name);
    CHECK(!name[0]);
    CHECK(mpay_is_elf((const uint8_t *)"\x7f" "ELF\x02", 5) && !mpay_is_elf((const uint8_t *)"\x7f" "EL", 3));

    /* the helper itself */
    CHECK(mpay_name_is_helper("ps4upload.elf") && mpay_name_is_helper("PS4Upload-0.0.16.elf"));
    CHECK(!mpay_name_is_helper("elfldr.elf"));
    {
        static const char *const yes[] = { "....PS4Upload helper 0.0.16....", "xxPS4UPLOAD_HELPER_VERSION=0.0.16;",
                                           "zzAVA1TRUSTzz" };
        static const char *const no[] = { "PS4Upload helper is already running", "PS4Upload helper ", "AVA1TRUS", "" };
        size_t piece;
        for (i = 0; i < 3; i++)
            for (piece = 1; piece <= 40; piece++) CHECK(scan_in_pieces(yes[i], strlen(yes[i]), piece));
        for (i = 0; i < 4; i++)
            for (piece = 1; piece <= 40; piece++) CHECK(!scan_in_pieces(no[i], strlen(no[i]), piece));
        /* a marker across two big pieces */
        {
            size_t n = 200000, at = 100000 - 5;
            char *big = calloc(1, n);
            CHECK(big != NULL);
            if (big) {
                memcpy(big + at, "AVA1TRUST", 9);
                CHECK(scan_in_pieces(big, n, 100000));
                CHECK(scan_in_pieces(big, n, 65536));
                free(big);
            }
        }
    }

    /* SHA-256 */
    sha("abc", hex);
    CHECK(!strcmp(hex, "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"));
    sha("", hex);
    CHECK(!strcmp(hex, "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"));
    sha("abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq", hex);
    CHECK(!strcmp(hex, "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"));
    {
        /* a million 'a's in pieces of 997 */
        mpay_sha256_t c;
        char buf[997];
        size_t left = 1000000;
        memset(buf, 'a', sizeof buf);
        mpay_sha256_init(&c);
        while (left) {
            size_t k = left < sizeof buf ? left : sizeof buf;
            mpay_sha256_feed(&c, (const uint8_t *)buf, k);
            left -= k;
        }
        mpay_sha256_hex(&c, hex);
        CHECK(!strcmp(hex, "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"));
    }

    if (fails) {
        fprintf(stderr, "minion_payloads_selftest: %d failed\n", fails);
        return 1;
    }
    printf("minion_payloads_selftest: ok\n");
    return 0;
}
