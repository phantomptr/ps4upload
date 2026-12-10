// PS4Upload Play - the console the words name: built twice, as the PS4 build (-DPLAY_PS4) and
// as the PS5 build (-DPLAY_PS5). "{console}" is the console the app runs on; a plain "PS4" is
// the host's console and stays.
// SPDX-License-Identifier: GPL-3.0-or-later
#include "../src/ui/i18n.hpp"
#include "../src/ui/strings.hpp"

#include <cstdio>
#include <cstring>

namespace
{
int failures = 0;
#define CHECK(cond)                                                                            \
    do                                                                                         \
    {                                                                                          \
        if (!(cond))                                                                           \
        {                                                                                      \
            std::fprintf(stderr, "%s:%d: CHECK failed: %s\n", __FILE__, __LINE__, #cond);      \
            ++failures;                                                                        \
        }                                                                                      \
    } while (0)

bool same(const char *a, const char *b)
{
    if (std::strcmp(a, b) == 0)
        return true;
    std::fprintf(stderr, "  got \"%s\"\n  not \"%s\"\n", a, b);
    return false;
}
} // namespace

int main()
{
    using namespace play::ui;
#if defined(PLAY_PS4)
    const char *const want = "PS4";
    CHECK(same(tr(S::home_host), "Host from this PS4"));
    CHECK(same(tr(S::hs_err_busy_other), "PS4Upload on %s is streaming another PS4. Stop that stream first."));
    CHECK(same(tr(S::host_wake_note), "To wake this PS4 from rest, use PS4Upload › Settings › This PS4."));
#elif defined(PLAY_PS5)
    const char *const want = "PS5";
    CHECK(same(tr(S::home_host), "Host from this PS5"));
    CHECK(same(tr(S::hs_same_user), "%s is playing on this PS5. If Remote Play signs in as the same user, using a "
                                    "controller here ends the stream (the PS5's own rule). Pick another user for "
                                    "Remote Play above."));
    // the host's console and PS4Upload's own screens stay PS4
    CHECK(same(tr(S::hs_err_busy_other), "PS4Upload on %s is streaming another PS4. Stop that stream first."));
    CHECK(same(tr(S::host_wake_note), "To wake this PS5 from rest, use PS4Upload › Settings › This PS4."));
#else
#error "build with -DPLAY_PS4 or -DPLAY_PS5"
#endif
    CHECK(same(console_name(), want));
    CHECK(same(tr(S::ov_host_link), "Host's PS4"));
    CHECK(same(tr(S::app_name), "PS4Upload Play"));
    CHECK(tr(S::home_host) == tr(S::home_host)); // kept, not rebuilt each time

    char b[16];
    CHECK(with_console("{console}/{console}", "PS5", b, sizeof b) == 7 && same(b, "PS5/PS5"));
    CHECK(with_console("a {console} b", "PS4", b, 5) == 7 && same(b, "a PS")); // cut, still ended
    CHECK(with_console("no token", "PS5", nullptr, 0) == 8);
    CHECK(with_console("{console", "PS5", b, sizeof b) == 8 && same(b, "{console"));

    std::printf("test_words (%s): %s\n", want, failures ? "FAILED" : "ok");
    return failures ? 1 : 0;
}
