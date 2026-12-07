// The one lint configuration of the web workspace (shared, app, admin,
// marketing). Oxlint runs the native rules in Rust and the ESLint plugins it
// has no native port for as JS plugins; type-aware rules go through
// oxlint-tsgolint (`--type-aware`). Formatting is oxfmt (.oxfmtrc.json).
// Rule page and the reasoning behind every choice: docs/content/web/linting.md
import { defineConfig } from "oxlint";

import { coreRules } from "./lint/oxlint/core-rules.ts";
import { projectOverrides } from "./lint/oxlint/project-overrides.ts";
import { reactRules, reactSettings } from "./lint/oxlint/react-rules.ts";
import { restrictedImports } from "./lint/oxlint/restricted-imports.ts";
import { securityRules } from "./lint/oxlint/security-rules.ts";
import { testOverrides } from "./lint/oxlint/test-overrides.ts";

export default defineConfig({
  plugins: [
    "eslint",
    "typescript",
    "unicorn",
    "oxc",
    "import",
    "react",
    "react-perf",
    "jsx-a11y",
    "nextjs",
    "promise",
    "node",
    "jsdoc",
    "vitest",
  ],
  jsPlugins: [
    "./lint/plugin/aedst-plugin.ts",
    "eslint-plugin-react-you-might-not-need-an-effect",
    { name: "@tanstack/query", specifier: "@tanstack/eslint-plugin-query" },
    { name: "@tanstack/router", specifier: "@tanstack/eslint-plugin-router" },
    "eslint-plugin-better-tailwindcss",
    "eslint-plugin-security",
    "eslint-plugin-no-unsanitized",
    "eslint-plugin-no-secrets",
    "eslint-plugin-regexp",
    "eslint-plugin-sonarjs",
    "eslint-plugin-compat",
    "eslint-plugin-depend",
    "eslint-plugin-testing-library",
    { name: "jest-dom", specifier: "eslint-plugin-jest-dom" },
    { name: "playwright", specifier: "eslint-plugin-playwright" },
    { name: "storybook", specifier: "eslint-plugin-storybook" },
  ],
  categories: {
    correctness: "error",
    suspicious: "error",
    perf: "error",
    pedantic: "error",
  },
  env: { browser: true, es2026: true },
  // Type-aware rules run when the CLI passes --type-aware (every lint script does).
  options: { reportUnusedDisableDirectives: "error" },
  settings: reactSettings,
  rules: {
    ...coreRules,
    ...reactRules,
    ...securityRules,
    "eslint/no-restricted-imports": restrictedImports(),
  },
  overrides: [...projectOverrides, ...testOverrides],
  ignorePatterns: [
    "**/node_modules/**",
    "**/.next/**",
    "**/dist/**",
    "**/dist-server/**",
    "**/build/**",
    "**/out/**",
    "**/coverage/**",
    "**/playwright-report/**",
    "**/test-results/**",
    "**/.lighthouseci*/**",
    "**/.unlighthouse/**",
    "**/deployments/**",
    "**/routeTree.gen.ts",
    "**/next-env.d.ts",
    "marketing/headers/**",
    "shared/lint/fixtures/**",
    "shared/api/connect/generated/**",
  ],
});
