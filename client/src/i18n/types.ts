/** Shape of a single locale's translation dictionary. Loose (string-keyed): a key missing from a
 *  locale falls back to English at run time, and src/i18n.test.ts holds every locale to the same
 *  keys as en.ts. */
export type Translations = Record<string, string>;
