// Security, regular-expression safety, code-quality heuristics (SonarJS),
// browser compatibility and dependency hygiene, through ESLint plugins loaded
// as Oxlint JS plugins. Only rules with a low false-positive rate are on: a
// rule that cries wolf gets suppressed by habit and then protects nothing.
// Rule page: docs/content/web/linting.md
import type { OxlintConfig } from "oxlint";

type Rules = NonNullable<OxlintConfig["rules"]>;

/** eslint-plugin-security: the injection and crypto checks; object-injection is rejected (see below). */
const security: Rules = {
  "security/detect-eval-with-expression": "error",
  "security/detect-child-process": "error",
  "security/detect-non-literal-require": "error",
  "security/detect-new-buffer": "error",
  "security/detect-buffer-noassert": "error",
  "security/detect-pseudoRandomBytes": "error",
  "security/detect-bidi-characters": "error",
  "security/detect-invisible-characters": "error",
  "security/detect-disable-mustache-escape": "error",
  // Rejected: flags every `obj[key]`, i.e. half of all TypeScript; noUncheckedIndexedAccess already types it.
  "security/detect-object-injection": "off",
  // Rejected: duplicates regexp/no-super-linear-backtracking with a much cruder heuristic.
  "security/detect-unsafe-regex": "off",
};

/** eslint-plugin-no-unsanitized (Mozilla): DOM XSS sinks. React's dangerouslySetInnerHTML is react/no-danger. */
const unsanitized: Rules = {
  "no-unsanitized/method": "error",
  "no-unsanitized/property": "error",
};

/** eslint-plugin-no-secrets: high-entropy strings that look like keys; gitleaks runs on the whole repo too. */
const secrets: Rules = {
  "no-secrets/no-secrets": ["error", { tolerance: 4.5 }],
};

/** eslint-plugin-regexp: ReDoS and silent regex bugs. */
const regexp: Rules = {
  "regexp/no-super-linear-backtracking": "error",
  "regexp/no-super-linear-move": "error",
  "regexp/no-misleading-capturing-group": "error",
  "regexp/no-misleading-unicode-character": "error",
  "regexp/no-contradiction-with-assertion": "error",
  "regexp/no-dupe-disjunctions": "error",
  "regexp/no-dupe-characters-character-class": "error",
  "regexp/no-empty-alternative": "error",
  "regexp/no-empty-capturing-group": "error",
  "regexp/no-empty-group": "error",
  "regexp/no-empty-lookarounds-assertion": "error",
  "regexp/no-lazy-ends": "error",
  "regexp/no-missing-g-flag": "error",
  "regexp/no-obscure-range": "error",
  "regexp/no-optional-assertion": "error",
  "regexp/no-potentially-useless-backreference": "error",
  "regexp/no-useless-assertions": "error",
  "regexp/no-useless-backreference": "error",
  "regexp/no-useless-dollar-replacements": "error",
  "regexp/no-useless-flag": "error",
  "regexp/no-useless-lazy": "error",
  "regexp/no-useless-quantifier": "error",
  "regexp/no-zero-quantifier": "error",
  "regexp/optimal-quantifier-concatenation": "error",
  "regexp/prefer-d": "error",
  "regexp/prefer-w": "error",
  "regexp/strict": "error",
};

/** eslint-plugin-sonarjs: bug patterns and maintainability, the parts Oxlint has no native rule for. */
const sonar: Rules = {
  "sonarjs/cognitive-complexity": ["error", 15],
  "sonarjs/no-identical-functions": "error",
  "sonarjs/no-identical-conditions": "error",
  "sonarjs/no-identical-expressions": "error",
  "sonarjs/no-duplicated-branches": "error",
  "sonarjs/no-collapsible-if": "error",
  "sonarjs/no-inverted-boolean-check": "error",
  "sonarjs/no-redundant-boolean": "error",
  "sonarjs/prefer-single-boolean-return": "error",
  "sonarjs/prefer-immediate-return": "error",
  "sonarjs/no-gratuitous-expressions": "error",
  "sonarjs/no-dead-store": "error",
  "sonarjs/no-ignored-return": "error",
  "sonarjs/no-nested-conditional": "off", // eslint/no-nested-ternary is the one rule
  "sonarjs/no-nested-functions": ["error", { threshold: 4 }],
  "sonarjs/no-small-switch": "error",
  "sonarjs/no-alphabetical-sort": "error",
  "sonarjs/no-incorrect-string-concat": "error",
  "sonarjs/different-types-comparison": "error",
  "sonarjs/no-invariant-returns": "error",
  "sonarjs/no-commented-code": "error",
  "sonarjs/no-hardcoded-passwords": "error",
  "sonarjs/no-hardcoded-ip": "error",
  "sonarjs/insecure-cookie": "error",
  "sonarjs/cookie-no-httponly": "error",
  "sonarjs/post-message": "error",
  "sonarjs/pseudo-random": "error",
  "sonarjs/file-uploads": "error",
  "sonarjs/sql-queries": "error",
  "sonarjs/web-sql-database": "error",
  "sonarjs/xml-parser-xxe": "error",
  "sonarjs/code-eval": "error",
  // Rejected: duplicate-string flags i18n keys and CSS classes; todo/fixme tags are allowed in comments.
  "sonarjs/no-duplicate-string": "off",
  "sonarjs/todo-tag": "off",
  "sonarjs/fixme-tag": "off",
};

/** eslint-plugin-compat (browserslist in app/package.json) and eslint-plugin-depend. */
const platform: Rules = {
  "compat/compat": "error",
  "depend/ban-dependencies": [
    "error",
    { presets: ["native", "microutilities", "preferred"] },
  ],
};

export const securityRules: Rules = {
  ...security,
  ...unsanitized,
  ...secrets,
  ...regexp,
  ...sonar,
  ...platform,
};
