// Where each project rule applies. Ported one to one from the former Biome
// overrides and GritQL plugin `includes`; the self-test fixtures in
// shared/lint/fixtures prove every scoped rule still fails on a broken file.
// Globs are relative to apps/web. Later overrides win (Oxlint replaces a
// rule's options per override, it does not merge them).
import type { OxlintOverride } from "oxlint";

import { restrictedImports } from "./restricted-imports.ts";

// Tests, plus the Node tooling that lives in shared (gate scripts, the e2e mock
// of apps/server): the source rules below are about code the projects ship.
const TESTS = [
  "**/*.test.ts",
  "**/*.test.tsx",
  "**/src/test/**",
  "shared/e2e/**",
  "shared/scripts/**",
];
const SOURCES = ["*/src/**", "shared/**"];

// Native elements feature code must take from the UI kit (AGENTS.md, "UI: kit components only").
const FORBIDDEN_ELEMENTS: Record<string, string> = {
  button:
    'Use <Button> from @/shared/ui/button (icon-only: size="icon" plus an aria-label).',
  input:
    "Use <Input> from @/shared/ui/input (checkbox: ui/checkbox, switch: ui/switch, radio: ui/radio-group, OTP: ui/input-otp).",
  select:
    "Use <Select> from @/shared/ui/select or <NativeSelect> from @/shared/ui/native-select.",
  textarea: "Use <Textarea> from @/shared/ui/textarea.",
  label:
    "Use <FieldLabel> inside <Field> (@/shared/ui/field) or <Label> from @/shared/ui/label.",
  form: "Use <Form> from @/shared/ui/form with React Hook Form (docs/content/library-first/web.md).",
  fieldset: "Use <Field> from @/shared/ui/field.",
  table:
    "Use <Table> from @/shared/ui/table or <DataTable> from @/shared/ui/data-table.",
  dialog: "Use <Dialog>, <AlertDialog>, <Sheet> or <Drawer> from @/shared/ui.",
  progress: "Use <Progress> from @/shared/ui/progress.",
  hr: "Use <Separator> from @/shared/ui/separator.",
  kbd: "Use <Kbd> from @/shared/ui/kbd.",
};

/** The former GritQL plugins, now rules of lint/plugin/aedst-plugin.ts. */
const projectRules: OxlintOverride[] = [
  {
    files: ["*/src/**", "shared/**"],
    excludeFiles: ["shared/date/**", ...TESTS],
    rules: { "aedst/no-date-from-string": "error" },
  },
  {
    files: ["*/src/**", "shared/**"],
    excludeFiles: ["shared/intl/**", ...TESTS],
    rules: { "aedst/no-intl-constructors": "error" },
  },
  {
    files: ["*/src/**", "shared/**"],
    excludeFiles: ["shared/lib/forms/**", ...TESTS],
    rules: {
      "aedst/no-protovalidate-outside-forms": "error",
      "aedst/no-hookform-resolvers-subpath": "error",
    },
  },
  {
    files: ["*/src/**", "shared/**"],
    excludeFiles: TESTS,
    rules: {
      "aedst/no-inline-form-rules": "error",
      "aedst/no-inline-form-rules-jsx": "error",
    },
  },
  {
    files: ["*/src/modules/**"],
    excludeFiles: TESTS,
    rules: { "aedst/no-fetch-in-modules": "error" },
  },
  {
    files: ["*/src/modules/**/ui/**", "*/src/app/**/*.tsx", "shared/ui/**"],
    excludeFiles: [...TESTS, "**/*.stories.tsx"],
    rules: { "aedst/no-zod-in-ui": "error" },
  },
];

/** "One library per concern" seams: each is allowed only in its own directory. */
const seams: OxlintOverride[] = [
  {
    files: ["shared/date/**"],
    rules: { "eslint/no-restricted-imports": restrictedImports(["date"]) },
  },
  {
    files: [
      "shared/lib/stores/**",
      "*/src/modules/*/lib/*-store.ts",
      "*/src/modules/*/features/*/lib/*-store.ts",
    ],
    rules: { "eslint/no-restricted-imports": restrictedImports(["zustand"]) },
  },
  {
    files: ["shared/lib/analytics/**"],
    rules: { "eslint/no-restricted-imports": restrictedImports(["posthog"]) },
  },
  {
    files: [
      "*/src/app/config/**",
      "*/src/instrumentation*.ts",
      "shared/lib/errors/**",
      ...TESTS,
    ],
    rules: { "eslint/no-restricted-imports": restrictedImports(["sentry"]) },
  },
  // shared/ui is the kit: framework-neutral (no next/*, no next-intl) and the one place raw elements live.
  {
    files: ["shared/ui/**"],
    excludeFiles: ["shared/ui/**/*.test.tsx", "shared/ui/**/*.stories.tsx"],
    rules: { "eslint/no-restricted-imports": restrictedImports([], true) },
  },
  {
    files: ["shared/ui/**/*.test.tsx", "shared/ui/**/*.stories.tsx"],
    rules: { "eslint/no-restricted-imports": "off" },
  },
];

const naming: OxlintOverride[] = [
  {
    files: SOURCES,
    rules: {
      "aedst/identifier-case": "error",
      "unicorn/filename-case": ["error", { case: "kebabCase" }],
    },
  },
  // TanStack Router file routes ($locale, __root) and the kit's third-party-shaped names.
  { files: ["*/src/app/routes/**"], rules: { "unicorn/filename-case": "off" } },
  { files: ["shared/ui/**"], rules: { "aedst/identifier-case": "off" } },
];

const uiKitOnly: OxlintOverride[] = [
  {
    files: ["*/src/modules/**", "*/src/app/**"],
    excludeFiles: TESTS,
    rules: {
      "aedst/no-raw-elements": ["error", { elements: FORBIDDEN_ELEMENTS }],
    },
  },
  {
    // The kit wraps native elements and third-party widgets on purpose.
    files: ["shared/ui/**"],
    rules: {
      "jsx-a11y/prefer-tag-over-role": "off",
      "react/no-array-index-key": "off",
      "react/no-danger": "off",
      "unicorn/no-document-cookie": "off",
    },
  },
];

const runtime: OxlintOverride[] = [
  {
    // Reviewed raw-HTML sinks. The waiver comment above each sink is the
    // `check:dangerous` gate's own (scripts/dangerous-code, human-maintained).
    files: [
      "*/src/app/config/json-ld.tsx",
      "marketing/src/app/providers/theme-script.tsx",
    ],
    rules: { "react/no-danger": "off" },
  },
  {
    // Environment variables are read and validated in one place per project.
    files: [
      "shared/env/**",
      "*/next.config.ts",
      "*/playwright.config.ts",
      "*/vitest*.ts",
      "*/vitest*.mts",
      "marketing/src/env.ts",
      "admin/src/app/config/env.ts",
      "admin/server/**",
      "*/src/instrumentation*.ts",
      "*/src/app/config/sentry/**",
      "*/src/test/**",
      "*/e2e/**",
      "*/scripts/**",
      "shared/scripts/**",
      "lint/**",
      "*.config.ts",
    ],
    rules: { "node/no-process-env": "off" },
  },
  {
    files: [
      "*/scripts/**",
      "shared/scripts/**",
      "*/src/instrumentation*.ts",
      "*/e2e/mock-api/**",
      "admin/server/*.mjs",
      // The BFF's process entry: graceful shutdown must end the process.
      "admin/server/start.ts",
    ],
    rules: { "eslint/no-console": "off", "unicorn/no-process-exit": "off" },
  },
  {
    // `export {}` is what makes a declaration file a module, so its
    // `declare global` applies; the autofix of this rule silently drops it.
    files: ["**/*.d.ts"],
    rules: { "unicorn/require-module-specifiers": "off" },
  },
  {
    // Build scripts and the BFF run on Node only: browser compat does not apply.
    files: [
      "*/scripts/**",
      "shared/scripts/**",
      "admin/server/**",
      "*.config.ts",
      "*/*.config.ts",
      "*/*.config.mts",
      "lint/**",
    ],
    env: { node: true, browser: false },
    rules: { "compat/compat": "off" },
  },
  {
    // The Vite admin uses React Fast Refresh: a module must export components only.
    files: ["admin/src/**/*.tsx"],
    excludeFiles: ["admin/src/app/routes/**", ...TESTS, "**/*.stories.tsx"],
    rules: {
      "react/only-export-components": ["error", { allowConstantExport: true }],
    },
  },
  {
    files: ["admin/src/app/routes/**"],
    rules: { "@tanstack/router/create-route-property-order": "error" },
  },
];

export const projectOverrides: OxlintOverride[] = [
  ...projectRules,
  ...seams,
  ...naming,
  ...uiKitOnly,
  ...runtime,
];
