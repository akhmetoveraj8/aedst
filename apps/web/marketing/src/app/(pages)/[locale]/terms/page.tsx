import type { Metadata } from "next";
import { getTranslations, setRequestLocale } from "next-intl/server";

import { JsonLd } from "@/app/config/json-ld";
import { buildAlternates, buildOpenGraph } from "@/app/config/seo";
import { breadcrumbList, graph } from "@/app/config/structured-data";
import { LegalDocument } from "@/modules/legal/entries/legal-document";
import { requireLocale } from "@/shared/i18n/require-locale";

export async function generateMetadata({
  params,
}: PageProps<"/[locale]/terms">): Promise<Metadata> {
  const locale = requireLocale((await params).locale);
  const [t, tCommon] = await Promise.all([
    getTranslations({ locale, namespace: "legal.terms" }),
    getTranslations({ locale, namespace: "common" }),
  ]);

  return {
    title: t("title"),
    description: t("intro"),
    alternates: buildAlternates("terms", locale),
    openGraph: buildOpenGraph("terms", locale, {
      siteName: tCommon("appName"),
      title: t("title"),
      description: t("intro"),
    }),
  };
}

export default async function TermsPage({
  params,
}: PageProps<"/[locale]/terms">) {
  const locale = requireLocale((await params).locale);
  // oxlint-disable-next-line typescript/no-deprecated -- next-intl root-params migration is a separate change (docs/content/decisions/web.md)
  setRequestLocale(locale);
  const [t, tCommon] = await Promise.all([
    getTranslations({ locale, namespace: "legal.terms" }),
    getTranslations({ locale, namespace: "common" }),
  ]);

  return (
    <>
      <JsonLd
        data={graph(
          breadcrumbList([
            { name: tCommon("appName"), path: `/${locale}` },
            { name: t("title"), path: `/${locale}/terms` },
          ]),
        )}
      />
      <LegalDocument locale={locale} document="terms" />
    </>
  );
}
