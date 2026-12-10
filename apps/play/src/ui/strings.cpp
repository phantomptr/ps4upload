// PS4Upload Play - the strings table.
// SPDX-License-Identifier: GPL-3.0-or-later
#include "strings.hpp"

#include "i18n.hpp"

#include <cstdlib>
#include <cstring>

namespace play::ui
{
namespace
{
const char *const kEnglish[] = {
#define PLAY_STR_TEXT(id, text) text,
    PLAY_STRINGS(PLAY_STR_TEXT)
#undef PLAY_STR_TEXT
};
static_assert(sizeof kEnglish / sizeof kEnglish[0] == static_cast<int>(S::count_));

constexpr char kToken[] = "{console}";
constexpr std::size_t kTokenLen = sizeof kToken - 1;

// String i with {console} filled in, kept per source text (a language change rebuilds it).
const char *filled(int i, const char *src) noexcept
{
    static const char *from[static_cast<int>(S::count_)];
    static char *made[static_cast<int>(S::count_)];
    if (from[i] == src && made[i])
        return made[i];
    const std::size_t cap = with_console(src, console_name(), nullptr, 0) + 1;
    char *t = static_cast<char *>(std::malloc(cap));
    if (!t)
        return src;
    with_console(src, console_name(), t, cap);
    std::free(made[i]);
    made[i] = t;
    from[i] = src;
    return t;
}
} // namespace

const char *console_name() noexcept
{
#ifdef PLAY_PS4
    return "PS4";
#else
    return "PS5";
#endif
}

std::size_t with_console(const char *text, const char *name, char *out, std::size_t cap) noexcept
{
    const std::size_t name_len = std::strlen(name);
    std::size_t n = 0;
    auto put = [&](const char *s, std::size_t len) {
        for (std::size_t k = 0; k < len; ++k, ++n)
            if (out && n + 1 < cap)
                out[n] = s[k];
    };
    for (const char *p = text; *p;)
    {
        const char *hit = std::strstr(p, kToken);
        if (!hit)
        {
            put(p, std::strlen(p));
            break;
        }
        put(p, static_cast<std::size_t>(hit - p));
        put(name, name_len);
        p = hit + kTokenLen;
    }
    if (out && cap)
        out[n < cap ? n : cap - 1] = '\0';
    return n;
}

const char *tr(S id) noexcept
{
    const int i = static_cast<int>(id);
    if (i < 0 || i >= static_cast<int>(S::count_))
        return "";
    const char *t = i18n::text(i);
    if (!t)
        t = kEnglish[i];
    if (std::strstr(t, kToken))
        return filled(i, t);
    return t;
}
} // namespace play::ui
