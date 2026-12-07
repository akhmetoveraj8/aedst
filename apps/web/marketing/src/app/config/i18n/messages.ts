import type { AbstractIntlMessages } from "next-intl";

import {
  type I18nNamespace,
  i18nNamespaces,
} from "@/app/config/modules/registry";
import { type Locale, sharedLocale } from "@/shared/i18n/locales";

/**
 * Request-scoped `messages` for a locale: `common` (nav, footer, errors) plus
 * one namespace per module, from `apps/web/shared/i18n/catalogs/<module>/<locale>.json` (alias `@i18n`, generated from `packages/i18n`).
 * Read server-side only; client components get their few strings as props, so
 * no catalog is ever serialized into the page.
 *
 * One literal import path per module (not `${module}` in the path): Turbopack
 * resolves each of them statically at build time. The module list itself comes
 * from the registry: a registered module without a loader here fails `tsc`.
 */
const moduleCatalogs = {
  marketing: async (locale: Locale): Promise<unknown> =>
    // oxlint-disable-next-line no-unsanitized/method -- static specifier prefix; the only variable part is a closed Locale union, resolved at build time
    import(`@i18n/marketing/${sharedLocale(locale)}.json`),
  legal: async (locale: Locale): Promise<unknown> =>
    // oxlint-disable-next-line no-unsanitized/method -- static specifier prefix; the only variable part is a closed Locale union, resolved at build time
    import(`@i18n/legal/${sharedLocale(locale)}.json`),
} satisfies Record<I18nNamespace, (locale: Locale) => Promise<unknown>>;

function isMessages(value: unknown): value is AbstractIntlMessages {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

/** The JSON object of a dynamically imported catalog module. */
function catalogOf(mod: unknown): AbstractIntlMessages {
  if (
    typeof mod === "object" &&
    mod !== null &&
    "default" in mod &&
    isMessages(mod.default)
  ) {
    return mod.default;
  }
  throw new TypeError("i18n catalog is not a JSON object");
}

async function loadCommon(locale: Locale): Promise<unknown> {
  // oxlint-disable-next-line no-unsanitized/method -- static specifier prefix; the only variable part is a closed Locale union, resolved at build time
  return import(`@i18n/marketing-common/${sharedLocale(locale)}.json`);
}

export async function loadMessages(
  locale: Locale,
): Promise<AbstractIntlMessages> {
  const [common, ...entries] = await Promise.all([
    loadCommon(locale).then(catalogOf),
    ...i18nNamespaces.map(async (module) => {
      const messages = catalogOf(await moduleCatalogs[module](locale));
      return [module, messages] as const;
    }),
  ]);
  return { common, ...Object.fromEntries(entries) };
}
