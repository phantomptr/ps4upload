/* Minion's words and assets inside the helper: the same strings the engine's Minion shows (every
 * `minion_*` key of client/src/i18n/locales, en.ts the source) and the same minion.css, minion.js
 * and icon.svg, generated into payload/gen/minion_strings.c and payload/gen/minion_assets.c by
 * scripts/build-minion-strings.mjs (CI runs it with --check). */
#ifndef PS4UPLOAD_MINION_TR_H
#define PS4UPLOAD_MINION_TR_H

#include <stddef.h>

/* ---- the generated tables ---- */
extern const unsigned minion_lang_count;              /* 21 */
extern const unsigned minion_key_count;
extern const char *const minion_lang_codes[];         /* "en", "zh-CN", ... (the app's order) */
extern const char *const minion_lang_names[];         /* each language by its own name */
extern const char *const minion_keys[];               /* sorted (strcmp) */
extern const char *const *const minion_texts[];       /* [lang][key], NULL when that locale lacks it */

extern const char minion_css[];
extern const unsigned minion_css_len;
extern const char minion_js[];
extern const unsigned minion_js_len;
extern const char minion_icon_svg[];
extern const unsigned minion_icon_svg_len;

/* ---- lookups (minion_tr.c) ---- */

/* The language `code` names ("de", "pt-br" in any case): its code as the table spells it, or NULL. */
const char *minion_lang_known(const char *code);
/* The best language for an Accept-Language header, in its order ("pt" is pt-BR, "zh" zh-CN unless
 * it names Taiwan, Hong Kong or Hant), or NULL. */
const char *minion_lang_from_accept(const char *header);
/* 1 for a language written right to left (ar, fa). */
int minion_lang_rtl(const char *lang);
/* The text of `key` in `lang`, else in English, else `fallback` (when not NULL), else the key. */
const char *minion_tr(const char *lang, const char *key, const char *fallback);

#endif
