// Registry edits for `task new:module` (scripts/new-module.mjs). Every edit is a pair of pure functions
// text -> text: `add` inserts the module's line/block, `remove` deletes exactly what `add` inserted.
// Both are idempotent (add on an already-registered module and remove on an absent one return the text
// unchanged) and both throw when the anchor they need is missing, so a drifted registry fails loudly
// instead of silently skipping a platform.

const lines = (text) => text.split('\n');
const anchorError = (what) => new Error(`anchor not found: ${what}`);
const withoutLine = (text, line) => lines(text).filter((l) => l !== line).join('\n');

/** Insert `newLine` among the lines matching `lineRe`, keeping them sorted by `keyOf`. */
function sortedLine(lineRe, newLine, keyOf) {
  return {
    add(text) {
      const ls = lines(text);
      if (ls.includes(newLine)) return text;
      const idx = ls.map((l, i) => (lineRe.test(l) ? i : -1)).filter((i) => i >= 0);
      if (idx.length === 0) throw anchorError(String(lineRe));
      const key = keyOf(newLine);
      const before = idx.find((i) => keyOf(ls[i]) > key);
      ls.splice(before ?? idx[idx.length - 1] + 1, 0, newLine);
      return ls.join('\n');
    },
    remove: (text) => withoutLine(text, newLine),
  };
}

/** Insert `newLine` after the last line matching `lineRe`. */
function afterLastLine(lineRe, newLine) {
  return {
    add(text) {
      const ls = lines(text);
      if (ls.includes(newLine)) return text;
      let last = -1;
      ls.forEach((l, i) => {
        if (lineRe.test(l)) last = i;
      });
      if (last < 0) throw anchorError(String(lineRe));
      ls.splice(last + 1, 0, newLine);
      return ls.join('\n');
    },
    remove: (text) => withoutLine(text, newLine),
  };
}

/** Insert `newLine` before the first line matching `closeRe` that follows a line matching `openRe`. */
function beforeClose(openRe, closeRe, newLine) {
  const locate = (ls) => {
    const open = ls.findIndex((l) => openRe.test(l));
    if (open < 0) throw anchorError(String(openRe));
    const close = ls.findIndex((l, i) => i > open && closeRe.test(l));
    if (close < 0) throw anchorError(String(closeRe));
    return [open, close];
  };
  return {
    add(text) {
      const ls = lines(text);
      const [open, close] = locate(ls);
      if (ls.slice(open, close).includes(newLine)) return text;
      ls.splice(close, 0, newLine);
      return ls.join('\n');
    },
    remove(text) {
      const ls = lines(text);
      const [open, close] = locate(ls);
      const at = ls.findIndex((l, i) => i > open && i < close && l === newLine);
      if (at >= 0) ls.splice(at, 1);
      return ls.join('\n');
    },
  };
}

/**
 * Splits sqlc.yaml at its `sql:` key into the text before the blocks (`head`, ending with "sql:\n") and one entry
 * per `  - schema:` block: { name, text }. A block's text starts with the comment lines directly above it and ends
 * with its last line plus "\n" (blank separator lines are not part of any block). The name is the schema directory
 * (`- schema: migrations/<name>`, or the first `- migrations/<name>` item of a schema list).
 */
export function sqlcBlocks(text) {
  const ls = lines(text);
  const sql = ls.indexOf('sql:');
  if (sql < 0) throw anchorError('sqlc.yaml `sql:` key');
  const starts = [];
  for (let i = sql + 1; i < ls.length; i++) {
    if (!/^ {2}- schema:/.test(ls[i])) continue;
    let from = i;
    while (from - 1 > sql && /^\s*#/.test(ls[from - 1])) from--;
    const name = (/^ {2}- schema: migrations\/([a-z0-9_]+)\s*$/.exec(ls[i]) ?? /^\s+- migrations\/([a-z0-9_]+)\s*$/.exec(ls[i + 1] ?? ''))?.[1];
    if (!name) throw anchorError(`schema name of the sqlc block at line ${i + 1}`);
    starts.push({ from, name });
  }
  if (starts.length === 0) throw anchorError('sqlc.yaml `- schema:` blocks');
  const blocks = starts.map((s, k) => {
    let to = (starts[k + 1]?.from ?? ls.length) - 1;
    while (to > s.from && ls[to].trim() === '') to--;
    return { name: s.name, text: `${ls.slice(s.from, to + 1).join('\n')}\n` };
  });
  return { head: `${ls.slice(0, sql + 1).join('\n')}\n`, blocks };
}

/**
 * Insert `block` (schema `name`) among the sqlc.yaml blocks in alphabetical position: before the first block whose
 * name sorts after it, else after the last one. Two branches that add different modules then edit different places
 * of the file, instead of both appending at its end.
 */
function sqlcBlock(name, block) {
  return {
    add(text) {
      const { head, blocks } = sqlcBlocks(text);
      if (blocks.some((b) => b.name === name)) return text;
      const at = blocks.findIndex((b) => b.name > name);
      const next = [...blocks];
      next.splice(at < 0 ? blocks.length : at, 0, { name, text: block });
      return `${head}${next.map((b) => b.text).join('\n')}`;
    },
    remove(text) {
      const { head, blocks } = sqlcBlocks(text);
      if (!blocks.some((b) => b.name === name && b.text === block)) return text;
      return `${head}${blocks.filter((b) => !(b.name === name && b.text === block)).map((b) => b.text).join('\n')}`;
    },
  };
}

/** Append a block at the end of the file (preceded by a blank line). */
function appendBlock(block) {
  return {
    add: (text) => (text.includes(block) ? text : `${text.replace(/\n*$/, '\n')}\n${block}`),
    remove: (text) => (text.includes(`\n${block}`) ? text.replace(`\n${block}`, '') : text.replace(block, '')),
  };
}

/** Builds every registry edit for module `c` ({ name, Name }). */
export function registryEdits(c) {
  const { name, Name } = c;
  const keyOf = (re) => (l) => re.exec(l)?.[1] ?? l;
  const sortedBy = (re, line) => sortedLine(re, line, keyOf(re));

  const goImport = /^\t_ "github\.com\/aedst\/server\/internal\/modules\/([a-z0-9]+)\/module"$/;
  const mgrImport = /^import \{ manifest as ([a-z0-9]+) \} from "@\/modules\/[a-z0-9]+\/manifest";$/;
  const dtsImport = /^import type ([a-z0-9]+) from "@i18n\/[a-z0-9]+\/en\.json";$/;
  const renderImport = /^import ([a-z0-9]+)Messages from "@i18n\/[a-z0-9]+\/en\.json";$/;
  const kotlinImport = /^import com\.aedst\.feature\.([a-z0-9]+)\.navigation\./;
  const featureYaml = /^ {2}([a-z0-9]+): +\{ server: /;
  const cell = (s) => `${s},`.padEnd(14);
  const featureLine = `  ${`${name}:`.padEnd(15)}{ server: ${cell(name)}web: ${cell(name)}android: ${cell(name)}apple: ${cell(Name)}desktop: ~, flagged: false, outbox: [], i18n_namespace: ${name}, routes: [/${name}] }`;
  const budget = `    "${name}": {\n      "routePrefix": "/[locale]/${name}",\n      "firstLoadGzipKB": 410\n    }`;

  return [
    // --- server ---
    // Only two shared server files: everything else that once listed modules (the Taskfile migrate lists,
    // lint-migrations.sh, the Helm migration list, architecturetest's expected modules) is derived from the
    // migrations/ and internal/modules/ directories. Both edits put the module in its sorted place, one line or
    // one block of its own, so branches that add different modules rarely touch the same lines.
    { platform: 'server', file: 'apps/server/cmd/server/modules.go', ...sortedBy(goImport, `\t_ "github.com/aedst/server/internal/modules/${name}/module"`) },
    {
      platform: 'server',
      file: 'apps/server/sqlc.yaml',
      ...sqlcBlock(name, `  - schema: migrations/${name}
    queries: sql/${name}
    engine: postgresql
    gen:
      go:
        package: ${name}db
        out: gen/db/${name}
        sql_package: pgx/v5
        emit_json_tags: true
        emit_interface: true
    rules:
      - delete-needs-where
      - update-needs-where
`),
    },
    // --- parity matrix ---
    { platform: 'all', file: 'features.yaml', ...sortedBy(featureYaml, featureLine) },
    // --- web ---
    { platform: 'web', file: 'apps/web/app/src/app/config/modules/registry.ts', ...sortedBy(mgrImport, `import { manifest as ${name} } from "@/modules/${name}/manifest";`) },
    { platform: 'web', file: 'apps/web/app/src/app/config/modules/registry.ts', ...beforeClose(/^export const manifests: /, /^\];$/, `  ${name},`) },
    { platform: 'web', file: 'apps/web/app/src/app/config/i18n/messages.d.ts', ...sortedBy(dtsImport, `import type ${name} from "@i18n/${name}/en.json";`) },
    { platform: 'web', file: 'apps/web/app/src/app/config/i18n/messages.d.ts', ...beforeClose(/^type Messages = \{/, /^\};$/, `  ${name}: typeof ${name};`) },
    { platform: 'web', file: 'apps/web/app/src/test/render.tsx', ...sortedBy(renderImport, `import ${name}Messages from "@i18n/${name}/en.json";`) },
    { platform: 'web', file: 'apps/web/app/src/test/render.tsx', ...beforeClose(/^export const messages = \{/, /^\};$/, `  ${name}: ${name}Messages,`) },
    {
      platform: 'web',
      file: 'apps/web/app/bundle-budget.json',
      add(text) {
        if (text.includes(`"${name}": {`)) return text;
        const re = /(\n {4}\})(\n {2}\},\n {2}"shell": \{)/;
        if (!re.test(text)) throw anchorError('bundle-budget.json modules/shell boundary');
        return text.replace(re, `$1,\n${budget}$2`);
      },
      remove: (text) => text.replace(`,\n${budget}`, ''),
    },
    // --- android ---
    // The Android module and its Kotlin Multiplatform domain module (docs/content/android/kmp.md), in that order.
    { platform: 'android', file: 'apps/android/settings.gradle.kts', ...afterLastLine(/^include\(":feature:/, `include(":feature:${name}")`) },
    { platform: 'android', file: 'apps/android/settings.gradle.kts', ...afterLastLine(/^include\(":feature:/, `include(":feature:${name}:domain")`) },
    { platform: 'android', file: 'apps/android/app/build.gradle.kts', ...afterLastLine(/^ {4}implementation\(project\(":feature:/, `    implementation(project(":feature:${name}"))`) },
    { platform: 'android', file: 'apps/android/app/src/main/kotlin/com/aedst/android/navigation/AppNavHost.kt', ...sortedBy(kotlinImport, `import com.aedst.feature.${name}.navigation.${Name}NavGraph`) },
    { platform: 'android', file: 'apps/android/app/src/main/kotlin/com/aedst/android/navigation/AppNavHost.kt', ...beforeClose(/^private val featureGraphs: /, /^\)$/, `    ${Name}NavGraph(),`) },
    {
      platform: 'android',
      file: 'apps/android/core/navigation/src/main/kotlin/com/aedst/core/navigation/AedstKey.kt',
      ...appendBlock(`@Serializable\ndata object ${Name}Key : AedstKey {\n    override val screenName: String get() = "${name}"\n}\n`),
    },
    // --- apple ---
    { platform: 'apple', file: 'apps/apple/App/Shared/Package.swift', ...afterLastLine(/^ {8}\.package\(path: "\.\.\/\.\.\/Features\//, `        .package(path: "../../Features/${Name}"),`) },
    // The composition root (AedstAppCore) links the shared layers; the UI targets (<Name>UIiOS, <Name>UIMac) are wired
    // by hand in Project.swift and the app targets' FeatureDestinations (docs/agent/new-module.md).
    ...['Domain', 'Data', 'Presentation'].map((layer) => ({
      platform: 'apple',
      file: 'apps/apple/App/Shared/Package.swift',
      ...beforeClose(/^ {8}\.target\($/, /^ {12}\],$/, `                .product(name: "${Name}${layer}", package: "${Name}"),`),
    })),
    { platform: 'apple', file: 'apps/apple/Tuist/Package.swift', ...afterLastLine(/^ {8}\.package\(path: "\.\.\/Features\//, `        .package(path: "../Features/${Name}"),`) },
  ];
}
