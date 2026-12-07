// Tests, end-to-end specs and stories: Vitest (native), Testing Library,
// jest-dom, Playwright and Storybook (JS plugins). Production-only rules that
// fight test code are relaxed here and nowhere else.
// Rule page: docs/content/web/linting.md
import type { OxlintOverride } from "oxlint";

const UNIT = [
  "**/*.test.ts",
  "**/*.test.tsx",
  "**/src/test/**",
  "**/vitest.setup*.ts",
];

const vitest: OxlintOverride = {
  files: UNIT,
  rules: {
    "vitest/no-focused-tests": "error",
    "vitest/no-disabled-tests": "error",
    "vitest/no-identical-title": "error",
    "vitest/no-duplicate-hooks": "error",
    "vitest/no-standalone-expect": "error",
    // Vitest accepts a failure message: expect(value, "why").
    "vitest/valid-expect": ["error", { maxArgs: 2 }],
    "vitest/no-conditional-expect": "error",
    "vitest/valid-title": "error",
    "vitest/consistent-test-it": ["error", { fn: "it", withinDescribe: "it" }],
    "vitest/prefer-to-be": "error",
    "vitest/prefer-to-have-length": "error",
    "vitest/prefer-to-contain": "error",
    "vitest/prefer-hooks-on-top": "error",
    "vitest/prefer-spy-on": "error",
    "vitest/require-to-throw-message": "error",
    "vitest/no-import-node-test": "error",
    // Testing Library (DOM tests).
    "testing-library/await-async-queries": "error",
    "testing-library/await-async-utils": "error",
    "testing-library/await-async-events": "error",
    "testing-library/no-await-sync-queries": "error",
    "testing-library/no-await-sync-events": "error",
    "testing-library/no-container": "error",
    "testing-library/no-debugging-utils": "error",
    "testing-library/no-dom-import": "error",
    "testing-library/no-promise-in-fire-event": "error",
    "testing-library/no-render-in-lifecycle": "error",
    "testing-library/no-unnecessary-act": "error",
    "testing-library/no-wait-for-multiple-assertions": "error",
    "testing-library/no-wait-for-side-effects": "error",
    "testing-library/no-wait-for-snapshot": "error",
    "testing-library/prefer-find-by": "error",
    "testing-library/prefer-presence-queries": "error",
    "testing-library/prefer-query-by-disappearance": "error",
    "testing-library/prefer-screen-queries": "error",
    "testing-library/prefer-user-event": "error",
    // jest-dom matchers: precise failure messages.
    "jest-dom/prefer-checked": "error",
    "jest-dom/prefer-empty": "error",
    "jest-dom/prefer-enabled-disabled": "error",
    "jest-dom/prefer-focus": "error",
    "jest-dom/prefer-in-document": "error",
    "jest-dom/prefer-required": "error",
    "jest-dom/prefer-to-have-attribute": "error",
    "jest-dom/prefer-to-have-class": "error",
    "jest-dom/prefer-to-have-style": "error",
    "jest-dom/prefer-to-have-text-content": "error",
    "jest-dom/prefer-to-have-value": "error",
  },
};

const playwright: OxlintOverride = {
  files: ["*/e2e/**/*.ts"],
  rules: {
    "playwright/missing-playwright-await": "error",
    "playwright/no-focused-test": "error",
    "playwright/no-skipped-test": ["error", { allowConditional: true }],
    "playwright/no-page-pause": "error",
    "playwright/no-wait-for-timeout": "error",
    "playwright/no-wait-for-selector": "error",
    "playwright/no-wait-for-navigation": "error",
    "playwright/no-networkidle": "error",
    "playwright/no-element-handle": "error",
    "playwright/no-eval": "error",
    "playwright/no-force-option": "error",
    "playwright/no-useless-await": "error",
    "playwright/no-useless-not": "error",
    "playwright/no-unsafe-references": "error",
    "playwright/no-standalone-expect": "error",
    "playwright/no-conditional-expect": "error",
    "playwright/prefer-web-first-assertions": "error",
    "playwright/prefer-to-have-count": "error",
    "playwright/prefer-to-have-length": "error",
    "playwright/prefer-locator": "error",
    "playwright/prefer-native-locators": "error",
    "playwright/valid-expect": "error",
    "playwright/valid-title": "error",
    // Playwright fixtures call `use()`, which is not React's hook.
    "react-hooks/rules-of-hooks": "off",
  },
};

const storybook: OxlintOverride = {
  files: ["**/*.stories.tsx"],
  rules: {
    "storybook/await-interactions": "error",
    "storybook/context-in-play-function": "error",
    "storybook/default-exports": "error",
    "storybook/hierarchy-separator": "error",
    "storybook/no-redundant-story-name": "error",
    "storybook/no-renderer-packages": "error",
    "storybook/prefer-pascal-case": "error",
    "storybook/story-exports": "error",
    "storybook/use-storybook-expect": "error",
    "storybook/use-storybook-testing-library": "error",
    "import/no-anonymous-default-export": "off", // CSF meta is an anonymous default export by design
  },
};

/** What production code must not do but tests legitimately do. */
const relaxed: OxlintOverride = {
  files: [...UNIT, "*/e2e/**", "*/.storybook/**", "**/*.stories.tsx"],
  rules: {
    "typescript/no-non-null-assertion": "off",
    "typescript/no-unsafe-type-assertion": "off",
    "typescript/strict-boolean-expressions": "off",
    "typescript/no-unsafe-member-access": "off",
    "typescript/no-unsafe-assignment": "off",
    "typescript/no-unsafe-call": "off",
    "typescript/no-unsafe-argument": "off",
    "typescript/no-unsafe-return": "off",
    "typescript/unbound-method": "off", // expect(obj.method).toHaveBeenCalled()
    "sonarjs/no-identical-functions": "off",
    "sonarjs/no-nested-functions": "off",
    "sonarjs/no-hardcoded-passwords": "off", // fixtures
    "sonarjs/no-hardcoded-ip": "off",
    "sonarjs/pseudo-random": "off",
    "no-secrets/no-secrets": "off",
    "eslint/max-lines": "off",
    "eslint/max-params": "off",
    "react/button-has-type": "off",
    "compat/compat": "off",
  },
};

/** Plain JavaScript (build scripts, the e2e mock API) has no types: type-aware rules would only see `any`. */
const untyped: OxlintOverride = {
  files: ["**/*.mjs", "**/*.js", "**/*.cjs"],
  rules: {
    "typescript/no-unsafe-assignment": "off",
    "typescript/no-unsafe-member-access": "off",
    "typescript/no-unsafe-call": "off",
    "typescript/no-unsafe-argument": "off",
    "typescript/no-unsafe-return": "off",
    "typescript/no-unsafe-type-assertion": "off",
    "typescript/strict-boolean-expressions": "off",
    "typescript/no-unnecessary-condition": "off",
    "typescript/no-redundant-type-constituents": "off",
    "typescript/restrict-template-expressions": "off",
    "typescript/restrict-plus-operands": "off",
    "typescript/prefer-nullish-coalescing": "off", // without types every `||` looks replaceable
  },
};

export const testOverrides: OxlintOverride[] = [
  vitest,
  playwright,
  storybook,
  relaxed,
  untyped,
];
