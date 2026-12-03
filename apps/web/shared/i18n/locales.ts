/**
 * The web locales, in the same codes every platform and the shared
 * translation files use (`packages/i18n/<module>/<locale>.json`). Each code
 * is also a valid BCP 47 language tag, so it goes as-is into `<html lang>`,
 * `hreflang`, `og:locale`, JSON-LD and `Intl`. Tajik is `tg` (ISO 639-1);
 * `tj` is Tajikistan's country code and only survives as a redirect of old
 * `/tj/...` URLs (`legacyLocaleRedirect`).
 */
export const locales = ["en", "ru", "tg", "uz", "ar"] as const;

export type Locale = (typeof locales)[number];

export const defaultLocale: Locale = "en";

export const localeNames: Record<Locale, string> = {
  en: "English",
  ru: "Русский",
  tg: "Тоҷикӣ",
  uz: "O'zbekcha",
  ar: "العربية",
};

/** Retired URL prefixes and the locale that replaced them. */
const LEGACY_LOCALES: Readonly<Record<string, Locale>> = { tj: "tg" };

/**
 * Where an old locale-prefixed path now lives (`/tj/tasks?x=1` ->
 * `/tg/tasks?x=1`), or null when the path does not start with a retired
 * prefix. Servers answer it with a permanent redirect so bookmarks and
 * indexed links keep working.
 */
export function legacyLocaleRedirect(pathWithQuery: string): string | null {
  const match = /^\/([a-z]{2})(?=[/?#]|$)/.exec(pathWithQuery);
  if (!match) {
    return null;
  }
  const replacement = LEGACY_LOCALES[match[1] ?? ""];
  return replacement
    ? `/${replacement}${pathWithQuery.slice(match[0].length)}`
    : null;
}

export const rtlLocales: readonly Locale[] = ["ar"];

export function getLocaleDirection(locale: Locale): "ltr" | "rtl" {
  return rtlLocales.includes(locale) ? "rtl" : "ltr";
}
