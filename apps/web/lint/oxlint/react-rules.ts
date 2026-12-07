// React, React Compiler, accessibility, Next.js, render performance, TanStack
// and Tailwind rules. The React Compiler rules (purity, refs, immutability,
// set-state-in-render, static-components, ...) are native in Oxlint's `react`
// plugin, so eslint-plugin-react-hooks is not loaded. Rule page:
// docs/content/web/linting.md
import { fileURLToPath } from "node:url";

import type { OxlintConfig } from "oxlint";

type Rules = NonNullable<OxlintConfig["rules"]>;

const react: Rules = {
  "react/rules-of-hooks": "error",
  "react/exhaustive-deps": "error",
  "react/jsx-no-useless-fragment": ["error", { allowExpressions: true }],
  "react/jsx-boolean-value": "error",
  "react/jsx-curly-brace-presence": [
    "error",
    { props: "never", children: "never" },
  ],
  "react/jsx-fragments": ["error", "syntax"],
  "react/jsx-pascal-case": "error",
  "react/self-closing-comp": "error",
  // Off: `const [client] = useState(() => new QueryClient())` is React's and
  // TanStack's stable-instance pattern; a setter-less state is not a bug.
  "react/hook-use-state": "off",
  "react/button-has-type": "error",
  "react/no-danger": "error", // allowed only in the JSON-LD and code-block seams (project-overrides.ts)
  "react/no-unknown-property": "error",
  "react/iframe-missing-sandbox": "error",
  "react/jsx-no-script-url": "error",
  "react/no-unstable-nested-components": "error",
  "react/jsx-no-target-blank": "error",
  "react/no-array-index-key": "error",
  "react/jsx-no-constructed-context-values": "error",
  "react/no-object-type-as-default-prop": "error",
  "react/no-deriving-state-in-effects": "error",
  // Wrong for React 19 + the new JSX transform + TypeScript.
  "react/react-in-jsx-scope": "off",
  "react/display-name": "off",
  "react/jsx-filename-extension": "off",
  "react/jsx-props-no-spreading": "off", // the shadcn kit forwards props by design
  "react/jsx-no-literals": "off", // untranslated text is gated by check:i18n-literals
  "react/no-multi-comp": "off",
  "react/only-export-components": "off", // enabled for the Vite admin only (project-overrides.ts)
  // Render performance: the React Compiler memoises components (babel-plugin-react-compiler),
  // so a fresh object/function per render is not a re-render bug here.
  "react_perf/jsx-no-new-object-as-prop": "off",
  "react_perf/jsx-no-new-array-as-prop": "off",
  "react_perf/jsx-no-new-function-as-prop": "off",
  "react_perf/jsx-no-jsx-as-prop": "off",
};

const accessibility: Rules = {
  // jsx-a11y correctness rules come from the category; these are the extra picks.
  "jsx-a11y/anchor-ambiguous-text": "error",
  "jsx-a11y/no-autofocus": ["error", { ignoreNonDOM: true }],
  // Off: it asks for <output> instead of role="status" live regions, which is a different element.
  "jsx-a11y/prefer-tag-over-role": "off",
  "jsx-a11y/control-has-associated-label": "off", // kit controls get their label from <Field>; axe covers it at runtime
};

const next: Rules = {
  "nextjs/no-html-link-for-pages": "off", // App Router, no pages/ directory
};

/** eslint-plugin-react-you-might-not-need-an-effect: effects that should be render logic or handlers. */
const effects: Rules = {
  "react-you-might-not-need-an-effect/no-derived-state": "error",
  "react-you-might-not-need-an-effect/no-chain-state-updates": "error",
  "react-you-might-not-need-an-effect/no-event-handler": "error",
  "react-you-might-not-need-an-effect/no-adjust-state-on-prop-change": "error",
  "react-you-might-not-need-an-effect/no-reset-all-state-on-prop-change":
    "error",
  "react-you-might-not-need-an-effect/no-pass-live-state-to-parent": "error",
  "react-you-might-not-need-an-effect/no-pass-data-to-parent": "error",
  "react-you-might-not-need-an-effect/no-initialize-state": "error",
  "react-you-might-not-need-an-effect/no-external-store-subscription": "error",
};

/** @tanstack/eslint-plugin-query (no-void-query-fn needs the TS JS API, which TypeScript 7 does not ship). */
const query: Rules = {
  "@tanstack/query/exhaustive-deps": "error",
  "@tanstack/query/stable-query-client": "error",
  "@tanstack/query/no-rest-destructuring": "error",
  "@tanstack/query/no-unstable-deps": "error",
  "@tanstack/query/infinite-query-property-order": "error",
  "@tanstack/query/mutation-property-order": "error",
};

/** eslint-plugin-better-tailwindcss: class order itself is oxfmt's `sortTailwindcss`. */
const tailwind: Rules = {
  "better-tailwindcss/no-unknown-classes": "error",
  "better-tailwindcss/no-duplicate-classes": "error",
  "better-tailwindcss/no-conflicting-classes": "error",
  "better-tailwindcss/no-deprecated-classes": "error",
  "better-tailwindcss/enforce-canonical-classes": "error",
  "better-tailwindcss/enforce-shorthand-classes": "error",
  // Off: check:source already bans physical left/right classes for RTL; this one also rewrites h-*/w-*.
  "better-tailwindcss/enforce-logical-properties": "off",
  "better-tailwindcss/no-unnecessary-whitespace": "error",
};

export const reactRules: Rules = {
  ...react,
  ...accessibility,
  ...next,
  ...effects,
  ...query,
  ...tailwind,
};

export const reactSettings: NonNullable<OxlintConfig["settings"]> = {
  react: { version: "19.3" },
  next: { rootDir: ["app", "marketing"] },
  "jsx-a11y": {
    // Kit components render these native elements, so the a11y rules check them too.
    components: {
      Button: "button",
      Input: "input",
      Textarea: "textarea",
      Label: "label",
      Link: "a",
    },
  },
  "better-tailwindcss": {
    // Absolute: lint also runs from inside a project directory (`pnpm lint` in admin/).
    entryPoint: fileURLToPath(
      new URL("../../app/src/app/styles/globals.css", import.meta.url),
    ),
    callees: ["cn", "cva"],
  },
};
