import { defineRouting } from "next-intl/routing";

import { defaultLocale, locales } from "@/shared/i18n/locales";

export const routing = defineRouting({
  locales,
  defaultLocale,
  localePrefix: "always",
  localeDetection: true,
  // hreflang is emitted by page metadata (with x-default and absolute
  // URLs); next-intl's own `Link` header would only repeat it.
  alternateLinks: false,
});
