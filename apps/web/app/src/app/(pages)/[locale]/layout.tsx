import type { Metadata } from "next";
import { hasLocale, NextIntlClientProvider } from "next-intl";
import { getTranslations, setRequestLocale } from "next-intl/server";
import { ThemeProvider } from "next-themes";
import { cookies, headers } from "next/headers";
import { notFound } from "next/navigation";
import { Toaster } from "sonner";

import "@app/styles/globals.css";
import { fontArabic, fontMono, fontSans } from "@/app/config/fonts";
import { loadMessages } from "@/app/config/i18n/messages";
import { JsonLd } from "@/app/config/json-ld";
import { publicI18nNamespaces } from "@/app/config/modules/registry";
import { buildVerification, siteConfig } from "@/app/config/seo";
import { graph, organization, webSite } from "@/app/config/structured-data";
import { ConsentLayer } from "@/app/providers/consent-layer";
import { PwaProvider } from "@/app/providers/pwa-provider";
import { WebVitals } from "@/app/providers/web-vitals";
import { OfflineBanner } from "@/app/shell/offline-banner";
import { getLocaleDirection, toLanguageTag } from "@/shared/i18n/locales";
import { requireLocale } from "@/shared/i18n/require-locale";
import { routing } from "@/shared/i18n/routing";
import { AuthProvider } from "@/shared/lib/auth/auth-provider";
import { getSessionRoles, getSessionUserId } from "@/shared/lib/auth/session";
import {
  CONSENT_COOKIE,
  isGlobalPrivacyControl,
  parseConsent,
} from "@/shared/lib/consent/consent-cookie";
import { ConsentProvider } from "@/shared/lib/consent/consent-provider";
import { appIcons } from "@/shared/lib/seo/app-icons";
import { DirectionProvider } from "@/shared/ui/direction";

export async function generateMetadata({
  params,
}: LayoutProps<"/[locale]">): Promise<Metadata> {
  const locale = requireLocale((await params).locale);
  const t = await getTranslations({ locale, namespace: "common" });

  return {
    metadataBase: siteConfig.url,
    title: {
      default: t("appName"),
      template: `%s · ${t("appName")}`,
    },
    description: t("appDescription"),
    applicationName: t("appName"),
    verification: buildVerification(),
    icons: appIcons,
    robots: {
      index: true,
      follow: true,
      googleBot: { index: true, follow: true },
    },
    openGraph: {
      type: "website",
      siteName: t("appName"),
      title: t("appName"),
      description: t("appDescription"),
      locale: toLanguageTag(locale),
      url: `/${locale}`,
    },
    twitter: {
      card: "summary_large_image",
      title: t("appName"),
      description: t("appDescription"),
    },
  };
}

export function generateStaticParams() {
  return routing.locales.map((locale) => ({ locale }));
}

export default async function RootLayout({
  children,
  params,
}: LayoutProps<"/[locale]">) {
  const { locale } = await params;

  if (!hasLocale(routing.locales, locale)) {
    notFound();
  }

  // oxlint-disable-next-line typescript/no-deprecated -- next-intl root-params migration is a separate change (docs/content/decisions/web.md)
  setRequestLocale(locale);

  const direction = getLocaleDirection(locale);
  const t = await getTranslations({ locale, namespace: "common" });
  // Reading request data is what opts the tree into dynamic rendering, which
  // the per-request CSP nonce (set by proxy.ts) requires. The nonce is
  // handed to next-themes' inline no-flash script so the strict CSP allows it.
  const requestHeaders = await headers();
  const nonce = requestHeaders.get("x-nonce") ?? undefined;
  const privacySignal = isGlobalPrivacyControl(requestHeaders);
  const userId = (await getSessionUserId()) ?? null;
  const roles = await getSessionRoles();
  const consent = parseConsent((await cookies()).get(CONSENT_COOKIE)?.value);

  return (
    <html
      lang={toLanguageTag(locale)}
      dir={direction}
      className={`${fontSans.variable} ${fontArabic.variable} ${fontMono.variable} h-full antialiased`}
      suppressHydrationWarning
    >
      <body className="flex min-h-full flex-col">
        <JsonLd
          data={graph(
            organization(),
            webSite({ inLanguage: toLanguageTag(locale) }),
          )}
        />
        <a
          href="#main-content"
          className="sr-only focus:not-sr-only focus:fixed focus:inset-s-4 focus:top-4 focus:z-50 focus:rounded-md focus:bg-background focus:px-4 focus:py-2 focus:font-medium focus:text-foreground focus:shadow-lg focus:ring-2 focus:ring-ring"
        >
          {t("a11y.skipToContent")}
        </a>

        <NextIntlClientProvider
          messages={await loadMessages(locale, publicI18nNamespaces)}
        >
          <DirectionProvider direction={direction}>
            <ThemeProvider
              attribute="class"
              defaultTheme="system"
              enableSystem
              disableTransitionOnChange
              {...(nonce === undefined ? {} : { nonce })}
            >
              <ConsentProvider initial={consent} privacySignal={privacySignal}>
                <PwaProvider>
                  <OfflineBanner />
                  {/* Query, URL-state and outbox providers live in the
                      (app) layout: the anonymous pages do not load them. */}
                  <AuthProvider initialUserId={userId} initialRoles={roles}>
                    {children}
                  </AuthProvider>
                </PwaProvider>

                <Toaster
                  richColors
                  dir={direction}
                  containerAriaLabel={t("a11y.notifications")}
                />
                <WebVitals />
                <ConsentLayer />
              </ConsentProvider>
            </ThemeProvider>
          </DirectionProvider>
        </NextIntlClientProvider>
      </body>
    </html>
  );
}
