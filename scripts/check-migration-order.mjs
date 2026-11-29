#!/usr/bin/env node
// Fails when a branch adds a server migration that is OLDER than a migration the base branch already
// has for the same module (apps/server/migrations/<module>/<version>_<name>.sql).
//
//   node scripts/check-migration-order.mjs                  compare with the merge base of origin/main (or main)
//   node scripts/check-migration-order.mjs --base <ref>     a different base
//
// Why: new migrations carry goose timestamp versions, so two branches can each add one and merge in the
// opposite order of their timestamps. Deployed databases run goose WITHOUT -allow-missing (the Helm
// migration Job), so such a file would fail the Job ("found missing migrations") after it was merged.
// This gate moves that failure to the pull request: rename the new file to a fresh timestamp
// (`date -u +%Y%m%d%H%M%S`) so it sorts after everything already on the base branch.
import { execFileSync } from 'node:child_process';
import { readdirSync, statSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const MIGRATIONS = 'apps/server/migrations';
const FILE = /^(\d+)_[^/]+\.sql$/;

/** "apps/server/migrations/<module>/<file>" paths -> Map(module -> [{ version, file }]). */
export function byModule(paths) {
  const out = new Map();
  for (const p of paths) {
    const rel = p.startsWith(`${MIGRATIONS}/`) ? p.slice(MIGRATIONS.length + 1) : p;
    const [module, file, ...rest] = rel.split('/');
    const m = rest.length === 0 && file ? FILE.exec(file) : null;
    if (!m) continue;
    if (!out.has(module)) out.set(module, []);
    out.get(module).push({ version: BigInt(m[1]), file });
  }
  return out;
}

/** Problems: a migration present now but not on the base whose version is not above the base's newest. */
export function outOfOrder(basePaths, headPaths) {
  const base = byModule(basePaths);
  const head = byModule(headPaths);
  const problems = [];
  for (const [module, files] of head) {
    const before = base.get(module) ?? [];
    if (before.length === 0) continue; // a new module starts its own history
    const known = new Set(before.map((f) => f.file));
    const newest = before.reduce((max, f) => (f.version > max.version ? f : max));
    for (const f of files) {
      if (known.has(f.file) || f.version > newest.version) continue;
      problems.push(`${MIGRATIONS}/${module}/${f.file} is older than ${newest.file}, already on the base branch: rename it to a new timestamp`);
    }
  }
  return problems;
}

const git = (...args) => execFileSync('git', args, { cwd: ROOT, encoding: 'utf8' }).split('\n').filter(Boolean);

function baseRef(explicit) {
  for (const candidate of explicit ? [explicit] : ['origin/main', 'main']) {
    try {
      git('rev-parse', '--verify', '--quiet', candidate);
      return git('merge-base', candidate, 'HEAD')[0];
    } catch {
      // try the next candidate
    }
  }
  return null;
}

function workingTree() {
  const dir = path.join(ROOT, MIGRATIONS);
  const out = [];
  for (const module of readdirSync(dir)) {
    if (!statSync(path.join(dir, module)).isDirectory()) continue;
    for (const file of readdirSync(path.join(dir, module))) out.push(`${MIGRATIONS}/${module}/${file}`);
  }
  return out;
}

function main(argv) {
  const at = argv.indexOf('--base');
  const ref = baseRef(at >= 0 ? argv[at + 1] : undefined);
  if (!ref) {
    console.log('check-migration-order: no base branch to compare with (fresh clone?); skipped');
    return 0;
  }
  const problems = outOfOrder(git('ls-tree', '-r', '--name-only', ref, '--', MIGRATIONS), workingTree());
  for (const p of problems) console.error(`FAIL: ${p}`);
  if (problems.length === 0) console.log('OK: every new migration sorts after the base branch');
  return problems.length ? 1 : 0;
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  process.exit(main(process.argv.slice(2)));
}
