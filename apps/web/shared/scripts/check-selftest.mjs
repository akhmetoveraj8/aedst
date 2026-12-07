#!/usr/bin/env node
// Negative self-test of the web enforcement gates. Run with:
//
//   pnpm check:selftest
//
// Every "mandatory library per concern" rule (Oxlint rules and the project plugin lint/plugin,
// check-feature-boundaries.sh, the bundle budget ratchet, check-color-literals, check-source-bans, check-forms, check-validation,
// check-naming.sh) is run against a deliberately broken fixture and MUST
// fail with the expected message; the `control-*` fixtures are clean and MUST
// pass, which proves the harness is not just failing everything.
//
// Fixtures: ../lint/fixtures/*.fixture (apps/web/shared/lint). Header lines (`//// run: <kind>`,
// `//// expect: <text | pass>`) then one or more `//// file: <path>` sections
// whose bodies are written into a temp tree, with the workspace's real
// oxlint.config.ts and lint/ (node_modules linked, type-aware rules off) and
// these scripts. Nothing under src is
// touched. Uses only node built-ins.
import { spawnSync } from "node:child_process";
import {
  cpSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  rmSync,
  symlinkSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";

// This file lives in apps/web/shared/scripts: the gates are its siblings.
const scriptsDir = import.meta.dirname;
const sharedDir = dirname(scriptsDir);
const webDir = dirname(sharedDir);
const repoRoot = dirname(dirname(webDir));
const fixturesDir = join(sharedDir, "lint", "fixtures");
const oxlintBin = join(webDir, "node_modules", "oxlint", "bin", "oxlint");

function parseFixture(name) {
  const text = readFileSync(join(fixturesDir, name), "utf8");
  const fixture = { name, run: "", expect: "", files: [] };
  let current = null;
  for (const line of text.split(/\r?\n/)) {
    const header = /^\/\/\/\/ (run|expect|file): ?(.*)$/.exec(line);
    if (header) {
      if (header[1] === "file") {
        current = { path: header[2].trim(), lines: [] };
        fixture.files.push(current);
      } else {
        fixture[header[1]] = header[2].trim();
        current = null;
      }
    } else if (current) {
      current.lines.push(line);
    }
  }
  return fixture;
}

function makeTree(fixture, withApp) {
  // Mirrors the workspace: <base>/app is the project (the dir returned), the
  // source-only kit is its sibling <base>/shared, the Oxlint config is <base>.
  const base = mkdtempSync(join(tmpdir(), "aedst-selftest-"));
  const dir = join(base, "app");
  mkdirSync(join(base, "shared"), { recursive: true });
  mkdirSync(join(dir, "src"), { recursive: true });
  for (const file of fixture.files) {
    const target = file.path.startsWith("src/shared/")
      ? join(base, "shared", file.path.slice("src/shared/".length))
      : join(dir, file.path);
    mkdirSync(dirname(target), { recursive: true });
    writeFileSync(target, `${file.lines.join("\n").trimEnd()}\n`);
  }
  if (withApp) {
    cpSync(join(webDir, "oxlint.config.ts"), join(base, "oxlint.config.ts"));
    cpSync(join(webDir, "lint"), join(base, "lint"), { recursive: true });
    cpSync(join(webDir, ".browserslistrc"), join(base, ".browserslistrc"));
    writeFileSync(
      join(base, "package.json"),
      `{ "type": "module" }
`,
    );
    // A junction needs no admin rights on Windows and is a plain symlink elsewhere.
    symlinkSync(
      join(webDir, "node_modules"),
      join(base, "node_modules"),
      "junction",
    );
  }
  return dir;
}

const sh = (command, args, options) =>
  spawnSync(command, args, { encoding: "utf8", ...options });

// Inside a git hook (lefthook) GIT_DIR, GIT_INDEX_FILE and friends point at the
// repository being committed; a fixture tree needs its own repository.
const isolatedGitEnv = Object.fromEntries(
  Object.entries(process.env).filter(([key]) => !key.startsWith("GIT_")),
);

const runners = {
  lint: (dir) =>
    sh(process.execPath, [oxlintBin, "--deny-warnings", "app", "shared"], {
      cwd: dirname(dir),
    }),
  boundaries: (dir) =>
    sh("bash", [join(scriptsDir, "check-feature-boundaries.sh")], {
      env: { ...process.env, AEDST_WEB_ROOT: dir },
    }),
  ratchet: (dir) =>
    sh(
      process.execPath,
      [
        join(scriptsDir, "bundle-ratchet.mjs"),
        join(dir, "base-budget.json"),
        join(dir, "bundle-budget.json"),
      ],
      { cwd: dir },
    ),
  colors: (dir) =>
    sh(process.execPath, [join(scriptsDir, "check-color-literals.mjs")], {
      env: { ...process.env, AEDST_WEB_ROOT: dir },
    }),
  source: (dir) =>
    sh(process.execPath, [join(scriptsDir, "check-source-bans.mjs")], {
      env: { ...process.env, AEDST_WEB_ROOT: dir },
    }),
  forms: (dir) =>
    sh(process.execPath, [join(scriptsDir, "check-forms.mjs")], {
      env: { ...process.env, AEDST_WEB_ROOT: dir },
    }),
  validation: (dir) =>
    sh(process.execPath, [join(scriptsDir, "check-validation.mjs")], {
      env: { ...process.env, AEDST_WEB_ROOT: dir },
    }),
  rootcolors: (dir) => {
    sh("git", ["init", "-q"], { cwd: dir, env: isolatedGitEnv });
    return sh(
      process.execPath,
      [join(repoRoot, "scripts", "check-color-literals.mjs")],
      {
        env: { ...isolatedGitEnv, AEDST_COLOR_ROOT: dir },
      },
    );
  },
  naming: (dir, fixture) =>
    sh("bash", [join(repoRoot, "scripts", "check-naming.sh"), "--stdin"], {
      cwd: dir,
      input: fixture.files.map((file) => file.path).join("\n"),
    }),
};

const rows = [];
for (const name of readdirSync(fixturesDir)
  .filter((n) => n.endsWith(".fixture"))
  .toSorted()) {
  const fixture = parseFixture(name);
  const runner = runners[fixture.run];
  if (!runner || !fixture.expect || fixture.files.length === 0) {
    rows.push({ name, ok: false, why: "malformed fixture (run/expect/file)" });
    continue;
  }
  const dir = makeTree(fixture, fixture.run === "lint");
  try {
    const result = runner(dir, fixture);
    const output = `${result.stdout ?? ""}${result.stderr ?? ""}`;
    const failed = result.status !== 0;
    if (fixture.expect === "pass") {
      rows.push({
        name,
        ok: !failed,
        why: failed ? `control fixture failed:\n${output.slice(0, 1500)}` : "",
      });
    } else if (!failed) {
      rows.push({
        name,
        ok: false,
        why: "gate PASSED a broken fixture (the rule is not enforced)",
      });
    } else if (!output.includes(fixture.expect)) {
      rows.push({
        name,
        ok: false,
        why: `failed, but without "${fixture.expect}":\n${output.slice(0, 1500)}`,
      });
    } else {
      rows.push({ name, ok: true, why: "" });
    }
  } finally {
    // Unlink the node_modules junction first so the recursive delete can never follow it.
    rmSync(join(dirname(dir), "node_modules"), { force: true });
    rmSync(dirname(dir), { recursive: true, force: true });
  }
}

for (const row of rows) {
  console.log(
    `${row.ok ? "ok  " : "FAIL"} ${row.name}${row.why ? `  ${row.why}` : ""}`,
  );
}
const failures = rows.filter((row) => !row.ok).length;
if (failures > 0) {
  console.error(`\n${failures} of ${rows.length} self-test case(s) failed.`);
  process.exit(1);
}
console.log(`\nSelf-test OK: ${rows.length} fixtures behave as expected.`);
