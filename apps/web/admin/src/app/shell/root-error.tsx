import type { ErrorComponentProps } from "@tanstack/react-router";
import { useEffect, useMemo } from "react";

import {
  fallbackMessages,
  pickFallbackLocale,
} from "@/app/config/i18n/fallback-messages";
import { getLocaleDirection, toLanguageTag } from "@/shared/i18n/locales";
import { reportError } from "@/shared/lib/errors/report-error";

/**
 * The final fallback: errors thrown outside the locale layout (a failed
 * session probe, a broken provider). Nothing above it can be trusted, so it
 * uses the provider-free `fallbackMessages` and picks the locale itself.
 */
export function RootError({ error }: ErrorComponentProps) {
  // Picked once on mount, like the rest of this provider-free screen.
  const locale = useMemo(
    () =>
      pickFallbackLocale({
        pathname: window.location.pathname,
        languages: navigator.languages,
      }),
    [],
  );
  const messages = fallbackMessages[locale];

  useEffect(() => {
    reportError(error, { source: "route" });
  }, [error]);

  useEffect(() => {
    document.documentElement.lang = toLanguageTag(locale);
    document.documentElement.dir = getLocaleDirection(locale);
  }, [locale]);

  return (
    <main
      id="main-content"
      className="flex min-h-screen flex-col items-center justify-center gap-4 px-4 text-center font-sans"
    >
      <title>{messages.errorTitle}</title>
      <p className="text-sm font-medium text-muted-foreground">
        {messages.errorLabel}
      </p>
      <h1 className="text-2xl font-semibold text-foreground">
        {messages.errorTitle}
      </h1>
      <p className="max-w-md text-sm text-muted-foreground">
        {messages.errorDescription}
      </p>
      <a
        href="/"
        className="text-sm font-medium text-foreground underline underline-offset-4"
      >
        {messages.goHome}
      </a>
    </main>
  );
}
