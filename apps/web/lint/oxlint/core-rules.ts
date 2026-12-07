// Language-level rules for every web file: Oxlint's native ports of ESLint,
// typescript-eslint (type-aware through oxlint-tsgolint), unicorn, import,
// promise, node and oxc. Categories turn whole groups on; this file only
// lists deliberate choices. Every "off" says why, so nobody re-enables a rule
// that was tried and rejected. Rule page: docs/content/web/linting.md
import type { OxlintConfig } from "oxlint";

type Rules = NonNullable<OxlintConfig["rules"]>;

/** Rules that are wrong for this codebase or duplicate another gate. */
const rejected: Rules = {
  // Formatting and ordering belong to oxfmt (imports and Tailwind classes are sorted there).
  "eslint/sort-imports": "off",
  "eslint/sort-keys": "off",
  "eslint/capitalized-comments": "off",
  "eslint/no-inline-comments": "off",
  "eslint/no-warning-comments": "off", // TODOs are tracked in review, not blocked by lint
  // `null` is a real value (React, JSON, Protobuf, DOM APIs); banning it means `undefined` hacks.
  "unicorn/no-null": "off",
  // `undefined` is required by exactOptionalPropertyTypes (`?: T | undefined`, `foo(undefined)`).
  "unicorn/no-useless-undefined": "off",
  "eslint/no-undefined": "off",
  // Readability tools, not defect finders: for-each/reduce/ternaries are fine in moderation.
  "unicorn/no-array-reduce": "off",
  "unicorn/no-array-for-each": "off",
  "unicorn/no-nested-ternary": "off", // eslint/no-nested-ternary below is the one rule
  "unicorn/prefer-ternary": "off",
  "unicorn/no-negated-condition": "off",
  "eslint/no-negated-condition": "off",
  "unicorn/no-array-callback-reference": "off", // `items.map(toRow)` is idiomatic and typed
  "unicorn/prefer-top-level-await": "off", // Next/Vite entry points are not modules that may await
  "unicorn/no-static-only-class": "off",
  "unicorn/prefer-query-selector": "off", // getElementById is faster and clearer
  "unicorn/consistent-function-scoping": "off", // hooks and closures in components are intended
  "unicorn/no-immediate-mutation": "off",
  // Type-system noise under strict TS (the compiler already proves these).
  "typescript/prefer-readonly-parameter-types": "off",
  "typescript/explicit-function-return-type": "off",
  "typescript/explicit-module-boundary-types": "off",
  "typescript/strict-void-return": "off",
  "typescript/no-confusing-void-expression": "off",
  "typescript/prefer-enum-initializers": "off",
  "typescript/require-await": "off", // async is part of the contract of route/action handlers
  "eslint/require-await": "off",
  // JSDoc is optional here (CONVENTIONS.md): comments explain WHY, types are the contract.
  "jsdoc/require-param": "off",
  "jsdoc/require-param-description": "off",
  "jsdoc/require-param-name": "off",
  "jsdoc/require-param-type": "off",
  "jsdoc/require-returns": "off",
  "jsdoc/require-returns-description": "off",
  "jsdoc/require-returns-type": "off",
  "jsdoc/require-throws-type": "off",
  "jsdoc/require-yields-type": "off",
  // Sizes: file length is gated by check:file-size (300/500); functions by cognitive complexity.
  "eslint/max-lines-per-function": "off",
  "eslint/max-classes-per-file": "off",
  "eslint/max-nested-callbacks": "off",
  "import/max-dependencies": "off",
  // Next.js route files and Storybook need default exports and barrels (`public.ts`) are the module API.
  "import/no-default-export": "off",
  "oxc/no-barrel-file": "off",
  "eslint/no-await-in-loop": "off", // sequential awaits are deliberate (retries, ordered writes); perf is reviewed
  "eslint/no-plusplus": "off",
  "eslint/no-void": "off", // `void promise` marks an intended fire-and-forget (no-floating-promises ignoreVoid)
  "eslint/no-underscore-dangle": "off", // `_unused` parameters and framework fields (`__html`, `_def`)
  // A `u`/`v` flag on every regex is churn without a bug class here; regexp/* checks real regex defects.
  "eslint/require-unicode-regexp": "off",
  // Side-effect imports are intended: CSS, `server-only`, polyfills, jest-dom matchers.
  "import/no-unassigned-import": "off",
  // `window`/`self` say which runtime a line targets; globalThis would hide that.
  "unicorn/prefer-global-this": "off",
  // Table-driven tests branch on the case; the generic mock type is inferred from the implementation.
  "vitest/no-conditional-in-test": "off",
  "vitest/require-mock-type-parameters": "off",
  // React Compiler cannot compile tagged templates (react-hooks todo) and Next.js reads
  // proxy matchers statically: String.raw would break both.
  "unicorn/prefer-string-raw": "off",
};

/** Senior picks outside the enabled categories (style, restriction, nursery). */
const chosen: Rules = {
  // Correctness and intent.
  "eslint/eqeqeq": ["error", "always", { null: "ignore" }],
  "eslint/curly": ["error", "all"],
  "eslint/no-var": "error",
  "eslint/prefer-const": "error",
  "eslint/no-param-reassign": ["error", { props: false }],
  "eslint/no-nested-ternary": "error",
  "eslint/no-console": "error",
  "eslint/no-alert": "error",
  "eslint/no-empty": ["error", { allowEmptyCatch: false }],
  "eslint/no-sequences": "error",
  "eslint/no-proto": "error",
  "eslint/default-case-last": "error",
  "eslint/default-param-last": "error",
  "eslint/no-useless-computed-key": "error",
  "eslint/object-shorthand": "error",
  "eslint/prefer-template": "error",
  "eslint/prefer-object-has-own": "error",
  "eslint/prefer-object-spread": "error",
  "eslint/prefer-exponentiation-operator": "error",
  "eslint/logical-assignment-operators": [
    "error",
    "always",
    { enforceForIfStatements: true },
  ],
  "eslint/no-implicit-coercion": ["error", { allow: ["!!"] }],
  "eslint/no-lonely-if": "error",
  "eslint/no-else-return": ["error", { allowElseIf: false }],
  "eslint/no-useless-return": "error",
  "eslint/max-params": ["error", { max: 4 }], // more than four: take an options object
  "eslint/max-depth": ["error", { max: 4 }],
  "eslint/complexity": ["error", { max: 20 }],
  "eslint/max-lines": [
    "error",
    { max: 500, skipBlankLines: false, skipComments: false },
  ],

  // TypeScript (type-aware rules run through oxlint-tsgolint, `--type-aware`).
  "typescript/no-explicit-any": "error",
  "typescript/no-non-null-assertion": "error",
  "typescript/consistent-type-imports": [
    "error",
    { fixStyle: "inline-type-imports" },
  ],
  "typescript/consistent-type-exports": "error",
  "typescript/no-import-type-side-effects": "error",
  "typescript/array-type": ["error", { default: "array-simple" }],
  "typescript/consistent-indexed-object-style": "error",
  "typescript/consistent-generic-constructors": "error",
  "typescript/prefer-for-of": "error",
  "typescript/prefer-function-type": "error",
  "typescript/prefer-find": "error",
  "typescript/prefer-regexp-exec": "error",
  "typescript/prefer-string-starts-ends-with": "error",
  "typescript/prefer-optional-chain": "error",
  "typescript/no-unnecessary-condition": "error",
  "typescript/no-dynamic-delete": "error",
  "typescript/no-empty-object-type": "error",
  "typescript/no-invalid-void-type": "error",
  "typescript/no-namespace": "error",
  "typescript/use-unknown-in-catch-callback-variable": "error",
  "typescript/promise-function-async": "off", // returning a promise without `async` is fine and cheaper
  "typescript/switch-exhaustiveness-check": [
    "error",
    {
      considerDefaultExhaustiveForUnions: true,
      requireDefaultForNonUnion: false,
    },
  ],
  "typescript/strict-boolean-expressions": [
    "error",
    // Numbers in conditions are the classic `{count && <List />}` leak that renders "0"; strings render nothing.
    {
      allowString: true,
      allowNumber: false,
      allowNullableString: true,
      allowNullableObject: true,
      allowNullableBoolean: true,
    },
  ],
  "typescript/no-floating-promises": ["error", { ignoreVoid: true }],
  "typescript/no-misused-promises": [
    "error",
    { checksVoidReturn: { attributes: false } },
  ],
  "typescript/return-await": ["error", "in-try-catch"],
  "typescript/restrict-template-expressions": ["error", { allowNumber: true }],

  // Modern platform and runtime APIs.
  "unicorn/prefer-node-protocol": "error",
  "unicorn/prefer-structured-clone": "error",
  "unicorn/prefer-modern-dom-apis": "error",
  "unicorn/prefer-dom-node-text-content": "error",
  "unicorn/prefer-keyboard-event-key": "error",
  "unicorn/prefer-response-static-json": "error",
  "unicorn/prefer-number-properties": "error",
  "unicorn/prefer-modern-math-apis": "error",
  "unicorn/prefer-export-from": ["error", { checkUsedVariables: false }],
  "unicorn/prefer-optional-catch-binding": "error",
  "unicorn/prefer-object-from-entries": "error",
  "unicorn/prefer-includes": "error",
  "unicorn/prefer-negative-index": "error",
  "unicorn/prefer-classlist-toggle": "error",
  "unicorn/throw-new-error": "error",
  "unicorn/error-message": "error",
  "unicorn/no-zero-fractions": "error",
  "unicorn/text-encoding-identifier-case": "error",
  "unicorn/relative-url-style": "error",
  "unicorn/require-array-join-separator": "error",
  "unicorn/no-document-cookie": "error",
  "unicorn/no-process-exit": "error",
  "unicorn/no-abusive-eslint-disable": "error",
  "unicorn/no-length-as-slice-end": "error",

  // Imports: cycles replace Biome noImportCycles; ordering is oxfmt's.
  "import/no-cycle": ["error", { maxDepth: 10 }],
  "import/no-duplicates": "error",
  "import/first": "error",
  "import/no-mutable-exports": "error",
  "import/no-named-default": "error",
  "import/no-anonymous-default-export": "error",
  "import/no-self-import": "error",
  "import/no-empty-named-blocks": "error",

  // Promises.
  "promise/param-names": "error",
  "promise/no-nesting": "error",
  "promise/no-return-wrap": "error",
  "promise/prefer-catch": "error",

  // Node (scripts and the admin BFF); `process.env` is scoped in project-overrides.ts.
  "node/no-process-env": "error",
  "node/no-path-concat": "error",
  "node/no-new-require": "error",
};

export const coreRules: Rules = { ...rejected, ...chosen };
