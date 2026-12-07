// "One library per concern" import bans (docs/content/library-first/web.md).
// Each seam is allowed exactly where it lives: an override calls
// restrictedImports() with the keys its files may import. Oxlint replaces a
// rule's options per override (no merging), so every override passes the full
// list minus its exceptions instead of patching one entry.
const DATE =
  "Use the seam in src/shared/date/format-date.ts, the only file that may import date-fns.";
const ZUSTAND =
  "Zustand is for UI state only and lives in src/shared/lib/stores/** or src/modules/<m>/lib/<name>-store.ts. Server data belongs in TanStack Query.";
const POSTHOG =
  "Use track() / useFeatureFlag from src/shared/lib/analytics (PostHog loads only after consent).";
const SENTRY =
  "Use reportError / ErrorBoundary / addBreadcrumb from src/shared/lib/errors (one Sentry path). Sentry init lives in src/app/config/sentry and src/instrumentation*.ts.";
const FRAMEWORK_NEUTRAL =
  "shared/ui must stay framework-neutral so a Vite project can use it: take a callback, an href or a slot prop; navigation and i18n are wired by the host project (use-intl, not next-intl).";

const SEAMS = {
  date: { "date-fns": DATE, "date-fns/locale": DATE },
  zustand: {
    zustand: ZUSTAND,
    "zustand/middleware": ZUSTAND,
    "zustand/react/shallow": `${ZUSTAND} Wrap the selector in a hook inside the store file.`,
  },
  posthog: { "posthog-js": POSTHOG, "posthog-js/react": POSTHOG },
  sentry: { "@sentry/nextjs": SENTRY, "@sentry/react": SENTRY },
  toast: {
    "@/shared/ui/toast":
      'Sonner is the only toast: import { toast } from "sonner".',
  },
  next: {
    "next-intl": FRAMEWORK_NEUTRAL,
    "next/navigation": FRAMEWORK_NEUTRAL,
    "next/link": FRAMEWORK_NEUTRAL,
    "next/image": FRAMEWORK_NEUTRAL,
    "next/dynamic": `${FRAMEWORK_NEUTRAL} Use React.lazy.`,
  },
} as const;

export type Seam = keyof typeof SEAMS;

type RuleEntry = ["error", { paths: Array<{ name: string; message: string }> }];

/**
 * `no-restricted-imports` options for every seam except `allowed`. `next` is
 * only banned inside shared/ui, so it is opt-in through `withFramework`.
 */
export function restrictedImports(
  allowed: readonly Seam[] = [],
  withFramework = false,
): RuleEntry {
  const seams: Array<[Seam, Record<string, string>]> = [
    ["date", SEAMS.date],
    ["zustand", SEAMS.zustand],
    ["posthog", SEAMS.posthog],
    ["sentry", SEAMS.sentry],
    ["toast", SEAMS.toast],
    ["next", SEAMS.next],
  ];
  const paths = seams
    .filter(
      ([seam]) => !allowed.includes(seam) && (withFramework || seam !== "next"),
    )
    .flatMap(([, entries]) =>
      Object.entries(entries).map(([name, message]) => ({ name, message })),
    );
  return ["error", { paths }];
}
