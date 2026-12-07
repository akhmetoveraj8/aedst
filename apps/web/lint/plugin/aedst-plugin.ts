// Project rules of the web workspace as an Oxlint JS plugin (ESLint-compatible
// rule API). They replace the former Biome GritQL plugins one to one; the
// messages are unchanged so the self-test fixtures (shared/lint/fixtures) keep
// proving every rule fails on a broken file. Scoping (which files a rule
// applies to) lives in lint/oxlint/project-rules.ts, not here.
// Rule page: docs/content/web/linting.md
import { definePlugin, defineRule } from "@oxlint/plugins";
import type { ESTree, Rule } from "@oxlint/plugins";

type Node = ESTree.Node;

const message = {
  date: "Do not build a Date from a string or unknown value with new Date(x): use parseDateInputValue from @/shared/date/format-date.",
  fetch:
    "Raw fetch() is not allowed in feature modules: call the server through the generated Connect client (connect-query + TanStack Query, see docs/content/library-first/web.md).",
  resolvers:
    "Do not import @hookform/resolvers in feature code except standardSchemaResolver (@hookform/resolvers/standard-schema) for a client-only Zod form. A form that submits an API message uses protovalidateResolver (@/shared/lib/forms/protovalidate-resolver); see docs/content/web/validation.md.",
  rulesJsx:
    "No inline validation rules on form controls (rules=): the rules live in the .proto and run through protovalidateResolver (docs/content/web/validation.md).",
  rulesRegister:
    "No inline validation rules in register(): the rules live in the .proto and run through protovalidateResolver. register() takes the field name only (docs/content/web/validation.md).",
  intl: "Do not construct Intl formatters directly: use formatNumber / formatBytes / formatRelativeTime from @/shared/intl/format (dates: @/shared/date/format-date).",
  protovalidate:
    "Import @bufbuild/protovalidate only inside shared/lib/forms. Forms use protovalidateResolver from @/shared/lib/forms/protovalidate-resolver (docs/content/web/validation.md).",
  zod: "Do not import Zod in UI code: put the schema in the module's lib/ (or shared/env, shared/lib) and import it. A form that submits an API message takes its rules from the .proto via protovalidateResolver (docs/content/web/validation.md).",
} as const;

const ZOD_SOURCES = new Set([
  "zod",
  "zod/mini",
  "zod/v4",
  "zod/v4-mini",
  "zod/v3",
]);
const FORM_RULE_KEYS = new Set([
  "required",
  "minLength",
  "maxLength",
  "min",
  "max",
  "pattern",
  "validate",
  "deps",
  "setValueAs",
]);

/** Static import source, or the literal of `import("x")`; undefined otherwise. */
function importSource(node: Node): string | undefined {
  if (node.type === "ImportDeclaration") {
    return node.source.value;
  }
  if (node.type === "ImportExpression" && node.source.type === "Literal") {
    return typeof node.source.value === "string"
      ? node.source.value
      : undefined;
  }
  return undefined;
}

/** Builds a rule that reports every import whose source matches `test`. */
function importRule(test: (source: string) => boolean, text: string): Rule {
  return defineRule({
    create(context) {
      const check = (node: Node) => {
        const source = importSource(node);
        if (source !== undefined && test(source)) {
          context.report({ node, message: text });
        }
      };
      return { ImportDeclaration: check, ImportExpression: check };
    },
  });
}

const isIdent = (node: Node, name: string) =>
  node.type === "Identifier" && node.name === name;

const noDateFromString = defineRule({
  create(context) {
    return {
      NewExpression(node) {
        if (!isIdent(node.callee, "Date") || node.arguments.length !== 1) {
          return;
        }
        const [arg] = node.arguments;
        if (arg === undefined) {
          return;
        }
        const text = context.sourceCode.getText(arg);
        // Numbers (epoch ms), unary/parenthesised arithmetic and Date.now()
        // expressions are fine; anything that starts like a string, template,
        // identifier, member access or call is not.
        if (!/^["'`A-Za-z_$]/.test(text) || text.startsWith("Date.now(")) {
          return;
        }
        context.report({ node, message: message.date });
      },
    };
  },
});

const noFetchInModules = defineRule({
  create(context) {
    return {
      CallExpression(node) {
        const callee = node.callee;
        const raw =
          isIdent(callee, "fetch") ||
          (callee.type === "MemberExpression" &&
            !callee.computed &&
            isIdent(callee.property, "fetch") &&
            (isIdent(callee.object, "window") ||
              isIdent(callee.object, "globalThis")));
        if (raw) {
          context.report({ node, message: message.fetch });
        }
      },
    };
  },
});

const noInlineFormRules = defineRule({
  create(context) {
    return {
      CallExpression(node) {
        const callee = node.callee;
        const isRegister =
          isIdent(callee, "register") ||
          (callee.type === "MemberExpression" &&
            isIdent(callee.property, "register"));
        const options = node.arguments[1];
        if (!isRegister || options?.type !== "ObjectExpression") {
          return;
        }
        const hasRule = options.properties.some(
          (prop) =>
            prop.type === "Property" &&
            prop.key.type === "Identifier" &&
            FORM_RULE_KEYS.has(prop.key.name),
        );
        if (hasRule) {
          context.report({ node, message: message.rulesRegister });
        }
      },
    };
  },
});

const noInlineFormRulesJsx = defineRule({
  create(context) {
    return {
      JSXAttribute(node) {
        if (node.name.type === "JSXIdentifier" && node.name.name === "rules") {
          context.report({ node, message: message.rulesJsx });
        }
      },
    };
  },
});

const noIntlConstructors = defineRule({
  create(context) {
    return {
      NewExpression(node) {
        const callee = node.callee;
        if (
          callee.type === "MemberExpression" &&
          isIdent(callee.object, "Intl")
        ) {
          context.report({ node, message: message.intl });
        }
      },
    };
  },
});

// camelCase, PascalCase or CONSTANT_CASE, with optional leading underscores.
const IDENTIFIER_CASE =
  /^_*(?:[a-z][a-zA-Z0-9]*|[A-Z][a-zA-Z0-9]*|[A-Z][A-Z0-9]*(?:_[A-Z0-9]+)*)$/;

const identifierCase = defineRule({
  create(context) {
    const check = (id: Node | null | undefined) => {
      if (id?.type === "Identifier" && !IDENTIFIER_CASE.test(id.name)) {
        context.report({
          node: id,
          message: `Identifier "${id.name}" must be camelCase, PascalCase or CONSTANT_CASE (CONVENTIONS.md, naming).`,
        });
      }
    };
    return {
      VariableDeclarator: (node) => check(node.id),
      FunctionDeclaration: (node) => check(node.id),
      ClassDeclaration: (node) => check(node.id),
      TSTypeAliasDeclaration: (node) => check(node.id),
      TSInterfaceDeclaration: (node) => check(node.id),
      TSEnumDeclaration: (node) => check(node.id),
    };
  },
});

/**
 * Raw form and layout elements outside the UI kit. Options: `{ elements: { tag: message } }`.
 * Case-sensitive on purpose: `<button>` is refused, the kit's `<Button>` is the fix.
 */
const noRawElements = defineRule({
  meta: {
    schema: [
      {
        type: "object",
        properties: {
          elements: {
            type: "object",
            additionalProperties: { type: "string" },
          },
        },
        additionalProperties: false,
      },
    ],
  },
  create(context) {
    const elements = new Map<string, string>();
    const [options] = context.options;
    const configured =
      typeof options === "object" && options !== null && !Array.isArray(options)
        ? options["elements"]
        : undefined;
    if (
      typeof configured === "object" &&
      configured !== null &&
      !Array.isArray(configured)
    ) {
      for (const [tag, hint] of Object.entries(configured)) {
        if (typeof hint === "string") {
          elements.set(tag, hint);
        }
      }
    }
    return {
      JSXOpeningElement(node) {
        if (node.name.type !== "JSXIdentifier") {
          return;
        }
        const hint = elements.get(node.name.name);
        if (hint !== undefined) {
          context.report({
            node,
            message: `<${node.name.name}> is not allowed here: ${hint}`,
          });
        }
      },
    };
  },
});

const plugin = definePlugin({
  meta: { name: "aedst" },
  rules: {
    "identifier-case": identifierCase,
    "no-date-from-string": noDateFromString,
    "no-fetch-in-modules": noFetchInModules,
    "no-hookform-resolvers-subpath": importRule(
      (s) =>
        s.includes("@hookform/resolvers") &&
        !s.includes("@hookform/resolvers/standard-schema"),
      message.resolvers,
    ),
    "no-inline-form-rules": noInlineFormRules,
    "no-inline-form-rules-jsx": noInlineFormRulesJsx,
    "no-intl-constructors": noIntlConstructors,
    "no-raw-elements": noRawElements,
    "no-protovalidate-outside-forms": importRule(
      (s) => s === "@bufbuild/protovalidate",
      message.protovalidate,
    ),
    "no-zod-in-ui": importRule((s) => ZOD_SOURCES.has(s), message.zod),
  },
});

export default plugin;
