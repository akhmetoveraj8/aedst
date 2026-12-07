import { useMemo } from "react";

import {
  fallbackMessages,
  pickFallbackLocale,
} from "@/app/config/i18n/fallback-messages";

/** Provider-free 404 for URLs the locale layout never handled. */
export function RootNotFound() {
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

  return (
    <main
      id="main-content"
      className="flex min-h-screen flex-col items-center justify-center gap-4 px-4 text-center font-sans"
    >
      <title>{messages.notFoundTitle}</title>
      <p className="text-sm font-medium text-muted-foreground">404</p>
      <h1 className="text-2xl font-semibold text-foreground">
        {messages.notFoundTitle}
      </h1>
      <p className="max-w-md text-sm text-muted-foreground">
        {messages.notFoundDescription}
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
