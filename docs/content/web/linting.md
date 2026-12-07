---
title: Linting, formatting and static checks
description: How the web workspace is linted and formatted (Oxlint + Oxfmt), which ESLint plugins run inside Oxlint and why, which rules are off on purpose, and the other static and runtime quality gates.
---

# Linting, formatting and static checks

One linter and one formatter for every web project (`app`, `admin`, `marketing`, `shared`): **Oxlint** and **Oxfmt**, both from the Oxc project, configured once in `apps/web`. ESLint plugins that Oxlint has no native port of run *inside* Oxlint through its JS plugin API; there is no ESLint CLI, no Prettier and no Biome (decision: [decisions/web](/decisions/web)).

| Tool | Version (catalog) | Config | Runs as |
|---|---|---|---|
| Oxlint | 1.96.0 | `apps/web/oxlint.config.ts` + `apps/web/lint/oxlint/*.ts` | `oxlint --type-aware --deny-warnings .` |
| oxlint-tsgolint (type-aware rules, TypeScript 7 native) | 7.0.2009 | same | pulled in by `--type-aware` |
| Oxfmt | 0.81.0 | `apps/web/.oxfmtrc.json` | `oxfmt --check .` / `oxfmt .` |
| `@oxlint/plugins` (project rules) | 1.96.0 | `apps/web/lint/plugin/aedst-plugin.ts` | loaded by Oxlint |
| TypeScript (strict, `tsc --noEmit`) | catalog | `apps/web/tsconfig.base.json` + one tsconfig per project, `shared/tsconfig.json`, `apps/web/tsconfig.json` (tooling) | `pnpm typecheck` |
| React Doctor | 0.9.23 | none (CLI flags) | `pnpm check:react` |
| knip | catalog | `<project>/knip.jsonc` | `pnpm knip` |

## Commands

From `apps/web` (all projects) or from one project directory (that project only):

| Command | What it does |
|---|---|
| `pnpm lint` | `oxfmt --check` then `oxlint --type-aware --deny-warnings`; a warning fails |
| `pnpm lint:fix` | `oxfmt` then `oxlint --type-aware --fix` |
| `pnpm format` | `oxfmt` only |
| `pnpm typecheck` | `tsc --noEmit` (root also runs every project and the tooling tsconfig) |
| `pnpm check:react` | React Doctor, offline: `--no-score --no-supply-chain --blocking error` |
| `pnpm --dir app check:selftest` | every gate must fail on its broken fixture in `shared/lint/fixtures` |
| `task web:lint`, `task web:format`, `task web:doctor` | the same through `task` from the repo root |

Type-aware rules need every imported type on disk: run `pnpm --dir app connect:generate` and `pnpm --dir app exec next typegen` (and the same `next typegen` in `marketing`) on a fresh checkout before `pnpm lint`, as CI does.

## Layout of the configuration

| File | Holds |
|---|---|
| `oxlint.config.ts` | native plugins, JS plugins, categories, settings, ignore patterns; composes the files below |
| `lint/oxlint/core-rules.ts` | ESLint core, TypeScript, unicorn, import, promise, node, jsdoc, oxc |
| `lint/oxlint/react-rules.ts` | react (+ hooks and React Compiler rules), jsx-a11y, nextjs, You Might Not Need an Effect, TanStack Query, better-tailwindcss; shared `settings` |
| `lint/oxlint/security-rules.ts` | security, no-unsanitized, no-secrets, regexp, sonarjs, compat, depend |
| `lint/oxlint/restricted-imports.ts` | "one library per concern" import bans (date-fns, zustand, posthog, Sentry, toast, Next in `shared/ui`) |
| `lint/oxlint/project-overrides.ts` | where each project rule applies (naming, raw elements, seams, runtime relaxations) |
| `lint/oxlint/test-overrides.ts` | vitest, testing-library, jest-dom, playwright, storybook; relaxations for tests and untyped `.mjs` |
| `lint/plugin/aedst-plugin.ts` | project rules ported from the former GritQL plugins (identical messages) |

Oxlint **replaces** a rule's options in an override instead of merging them, so an override that changes one entry of `no-restricted-imports` passes the full list minus its exception (`restrictedImports([...allowed])`).

## Categories and plugins

Every native category that finds bugs is on at `error`: `correctness`, `suspicious`, `perf`, `pedantic`. `style` and `restriction` are not enabled as a category; their useful rules are listed one by one. Native plugins: `eslint`, `typescript`, `unicorn`, `oxc`, `import`, `react` (includes react-hooks and the React Compiler diagnostics), `react-perf`, `jsx-a11y`, `nextjs`, `promise`, `node`, `jsdoc`, `vitest`.

ESLint plugins run through `jsPlugins`:

| Plugin | Why it is here |
|---|---|
| `aedst` (project) | identifier case, raw elements, validation boundary, date and Intl seams, fetch in modules |
| `eslint-plugin-react-you-might-not-need-an-effect` | derived state, chained effects and event logic written as `useEffect` |
| `@tanstack/eslint-plugin-query`, `@tanstack/eslint-plugin-router` | stable query keys, exhaustive deps, route property order |
| `eslint-plugin-better-tailwindcss` | unknown, conflicting, duplicate, deprecated and non-canonical classes against the real `globals.css` |
| `eslint-plugin-security`, `eslint-plugin-no-unsanitized`, `eslint-plugin-no-secrets` | injection sinks, unsafe DOM writes, committed secrets (entropy 4.5) |
| `eslint-plugin-regexp` | wrong, slow (super-linear) and redundant regular expressions |
| `eslint-plugin-sonarjs` | bug and security picks, cognitive complexity 15 |
| `eslint-plugin-compat` | browser APIs against `apps/web/.browserslistrc` |
| `eslint-plugin-depend` | packages with a native or lighter replacement (e18e presets) |
| `eslint-plugin-testing-library`, `eslint-plugin-jest-dom`, `eslint-plugin-playwright`, `eslint-plugin-storybook` | test and story files only |

### Considered and not added

| Plugin | Why not |
|---|---|
| `@eslint-react/eslint-plugin` | needs the TypeScript JS API, which TypeScript 7 (native) does not ship; it fails to load. Native `react` + React Compiler rules cover it |
| `eslint-plugin-react-hooks`, `eslint-plugin-react`, `eslint-plugin-jsx-a11y`, `eslint-plugin-import(-x)`, `eslint-plugin-unicorn`, `eslint-plugin-promise`, `eslint-plugin-n`, `eslint-plugin-jsdoc`, `@vitest/eslint-plugin`, `@next/eslint-plugin-next`, typescript-eslint | ported natively into Oxlint (faster, same rule names); typescript-eslint's type-aware rules run through `oxlint-tsgolint` |
| `@stylistic`, `perfectionist`, `simple-import-sort`, `eslint-config-prettier` | formatting and ordering belong to Oxfmt (`sortImports`, `sortTailwindcss`, `sortPackageJson`) |
| `eslint-plugin-unused-imports` | `no-unused-vars` + knip |
| `eslint-plugin-check-file` | `unicorn/filename-case` + `aedst/identifier-case` + `scripts/check-naming.sh` |
| `eslint-plugin-boundaries` | `check-feature-boundaries.sh` and `import/no-cycle` already enforce the graph |
| `eslint-plugin-functional` | immutability-everywhere conflicts with React Hook Form, TanStack and the outbox; too many false positives for the value |
| `eslint-plugin-i18next` | strings are checked by `task check:i18n` (key parity) and code review; see "Known gaps" |
| `@microsoft/eslint-plugin-sdl` | its rules are a subset of security + no-unsanitized + native `no-eval`/`react/no-danger` |
| `eslint-plugin-jest`, `eslint-plugin-cypress` | the project uses Vitest and Playwright |
| `eslint-plugin-es-x` | `compat` + browserslist covers the target |
| `@html-eslint`, `@eslint/json`, `@eslint/markdown`, `@eslint/css`, `eslint-plugin-jsonc`, `eslint-plugin-yml`, `eslint-plugin-mdx` | Oxlint lints JS/TS only; JSON, YAML and Markdown are formatted by Oxfmt and checked by schema-aware tools (`task check`), CSS by Tailwind and `check:colors` |

## Rules that are off on purpose

A rule is turned off only with a reason in the config next to it. The main groups:

| Rule(s) | Why off |
|---|---|
| `unicorn/no-null`, `unicorn/no-useless-undefined`, `no-undefined` | React, the DOM, JSON and protobuf use `null` and `undefined` with different meanings |
| `unicorn/no-array-reduce`, `no-array-for-each`, `no-nested-ternary` (unicorn), `no-negated-condition`, `prefer-ternary` | style preferences that make some code worse; `eslint/no-nested-ternary` stays on |
| `unicorn/prefer-top-level-await`, `consistent-function-scoping` | wrong for Next.js modules and React components |
| `unicorn/prefer-string-raw` | `String.raw` makes React Compiler skip the component and Next reads `proxy.ts` matchers statically |
| `typescript/prefer-readonly-parameter-types`, `explicit-function-return-type`, `explicit-module-boundary-types` | inference is the house style; huge noise for no bug class |
| `typescript/strict-void-return`, `no-confusing-void-expression`, `require-await` | conflict with event handlers and async framework callbacks |
| `jsdoc/require-*` | comments explain why, not every parameter |
| `max-lines-per-function`, `max-statements` | `max-lines` (500), `complexity` (20) and `sonarjs/cognitive-complexity` (15) cover size |
| `import/no-default-export` | Next.js pages, layouts and configs require default exports |
| `oxc/no-barrel-file` | each module's `public.ts` is a deliberate entry |
| `no-await-in-loop` | the outbox drains in order on purpose |
| `react-perf/*` | React Compiler memoizes; the rules flag code the compiler already handles |
| `react/jsx-no-literals` | punctuation and symbols are not copy; see "Known gaps" |
| `jsx-a11y/prefer-tag-over-role` | `role="status"` is not an `<output>` |
| `security/detect-object-injection`, `security/detect-unsafe-regex` | false positives on every typed index; `regexp` checks super-linear patterns precisely |
| `sonarjs/no-duplicate-string`, `todo-tag`, `fixme-tag` | noise; i18n keys repeat by design |
| `better-tailwindcss/enforce-logical-properties` | `check:source` already bans physical utilities and the rule rewrites `h-*`/`w-*` |

Notable rules that are **on** beyond the categories: `eqeqeq` (null ignored), `curly`, `no-console`, `no-param-reassign`, `max-params` (4), `max-depth` (4), `typescript/no-explicit-any`, `no-non-null-assertion`, `consistent-type-imports`, `no-floating-promises`, `no-misused-promises`, `switch-exhaustiveness-check`, `no-unnecessary-condition`, `strict-boolean-expressions` (strings allowed, numbers not), `import/no-cycle`, `node/no-process-env`, `jsx-a11y/no-autofocus`.

## Suppressions

`// oxlint-disable-next-line <rule> -- <reason>`; a disable without a reason is not accepted in review, and an unused one fails (`reportUnusedDisableDirectives: "error"`). Prefer a scoped override in `project-overrides.ts` with a comment when a whole file legitimately needs an exception.

Security waivers are different: `dangerouslySetInnerHTML` and the other sinks of the dangerous-code gate (`task check:dangerous`, [ai-safe-code](/engineering/ai-safe-code)) are waived only with the gate's own syntax, which a human adds. Agents never add a waiver.

## Formatting (Oxfmt)

`.oxfmtrc.json`: print width 80, double quotes, semicolons, trailing commas everywhere, LF. Imports are sorted (`@/`, `@app/`, `@i18n/` are internal), Tailwind classes are sorted against `app/src/app/styles/globals.css` (also inside `cn()` and `cva()`), and `package.json` keys are sorted (scripts keep their order).

## Other quality gates

| Concern | Tool | Where |
|---|---|---|
| Unused files, exports, dependencies | knip | `<project>/knip.jsonc`, `pnpm knip` |
| Accessibility (static) | `jsx-a11y` (native) | `pnpm lint` |
| Accessibility (rendered) | `@axe-core/playwright` in `e2e/accessibility.spec.ts`; Storybook a11y addon | `pnpm test:e2e`, `pnpm test:stories` |
| Performance, SEO, best practices per URL | Lighthouse CI (`lighthouserc.json`, strict budgets) | `task app:lighthouse`, `task marketing:lighthouse` |
| Performance, SEO, a11y across every route | Unlighthouse (`apps/web/unlighthouse.config.ts`, whole-site floor) | `pnpm lighthouse:site --site <url of a running build>` |
| Bundle composition | `next analyze --output` (app, marketing; Turbopack-native, writes `.next/diagnostics/analyze`), `vite-bundle-analyzer` (admin, `dist/bundle-report.html`) | `pnpm analyze` in the project |
| Bundle size | budget ratchet | `pnpm check:bundle` |
| React anti-patterns | React Doctor (offline flags) | `pnpm check:react` |

`@next/bundle-analyzer` is not used: it hooks webpack, and both Next.js projects build with Turbopack, where Next's own `next analyze` is the supported analyzer. Unlighthouse never downloads a browser (the `puppeteer` install script is denied in `pnpm-workspace.yaml`); it uses the system Chrome or `CHROME_PATH`.

## Known gaps

- No rule flags hard-coded user-facing strings in JSX (`react/jsx-no-literals` is off, `eslint-plugin-i18next` is not added). `task check:i18n` checks locale parity, not untranslated literals.
- The project hooks under `.claude/hooks/` and `lefthook.yml` are human-maintained; until they are updated the post-edit hook still calls Biome (proposed patch in `.claude/proposed/`).
