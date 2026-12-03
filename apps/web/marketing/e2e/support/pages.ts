/**
 * Every public page of the marketing, per locale. Kept as literals on purpose:
 * the specs must fail when `config/public-routes.ts` or the locale list
 * changes without the rendered HTML being re-checked.
 */
/** URL locales; each is also the BCP 47 tag of `hreflang` and `<html lang>`. */
export const LOCALES = ["en", "ru", "tg", "uz", "ar"] as const;

export const SITE_WIDE_TYPES = ["Organization", "WebSite"];

export const PAGES = [
  { pathname: "", jsonLdTypes: ["SoftwareApplication", "FAQPage"] },
  { pathname: "privacy", jsonLdTypes: ["BreadcrumbList"] },
  { pathname: "terms", jsonLdTypes: ["BreadcrumbList"] },
] as const;

export function pagePath(locale: string, pathname: string): string {
  return pathname ? `/${locale}/${pathname}` : `/${locale}`;
}
