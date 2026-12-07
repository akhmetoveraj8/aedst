import type { AbstractIntlMessages } from "next-intl";

import { i18nModules } from "@/app/config/i18n/modules";
import { type Locale, sharedLocale } from "@/shared/i18n/locales";

/**
 * Assembles the request-scoped `messages` object for a locale by merging:
 * - `common`: cross-cutting strings shared by every module (nav, actions, errors)
 * - one namespace per feature module, loaded from `apps/web/shared/i18n/catalogs/<module>/<locale>.json` (alias `@i18n`), generated from `packages/i18n`
 *
 * This keeps translations co-located with the module that owns them instead
 * of a single growing `messages/<locale>.json` file.
 *
 * `namespaces` limits the module catalogs (`common` is always included). The
 * request config loads everything for server components (`getTranslations`
 * reads it server-side and it never reaches the browser); what is *sent* to
 * client components is a subset per route, see `providers/route-messages.tsx`.
 */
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

async function importCatalog(
  namespace: string,
  locale: Locale,
): Promise<AbstractIntlMessages> {
  const catalog: unknown =
    // oxlint-disable-next-line no-unsanitized/method -- fixed `@i18n/` prefix; the variable parts are a namespace from the module registry and a closed Locale union, so the bundler resolves a closed set of catalogs at build time
    await import(`@i18n/${namespace}/${sharedLocale(locale)}.json`);
  return catalogOf(catalog);
}

export async function loadMessages(
  locale: Locale,
  namespaces: readonly string[] = i18nModules,
): Promise<AbstractIntlMessages & { common: AbstractIntlMessages }> {
  const requested = new Set(namespaces);
  const wanted = i18nModules.filter((namespace) => requested.has(namespace));
  const [common, ...moduleEntries] = await Promise.all([
    importCatalog("common", locale),
    ...wanted.map(
      async (namespace) =>
        [namespace, await importCatalog(namespace, locale)] as const,
    ),
  ]);

  return {
    common,
    ...Object.fromEntries(moduleEntries),
  };
}
