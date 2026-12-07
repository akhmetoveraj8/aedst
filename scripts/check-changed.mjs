#!/usr/bin/env node
// `task check:changed`: the fast gate for one change. It runs only the checks whose area the
// changed files touch, scoped to those files where the check supports it, so an agent's loop
// costs seconds instead of the minutes `task check` takes on the whole tree, and another
// session's broken file elsewhere does not block this change.
//
//   node scripts/check-changed.mjs                    files changed against the merge base with
//                                                     main, plus uncommitted and untracked files
//   node scripts/check-changed.mjs --base origin/main a different base
//   node scripts/check-changed.mjs --files a b c      exactly these files (the Stop hook passes
//                                                     the files this session touched)
//   node scripts/check-changed.mjs --dry-run          print the plan, run nothing
//
// `task check` (whole tree) stays the CI and pre-merge gate; this is the inner loop.
import { execFileSync, spawnSync } from 'node:child_process';
import { existsSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const git = (...args) => execFileSync('git', args, { cwd: ROOT, encoding: 'utf8' }).split('\n').filter(Boolean);

export function changedFiles({ base } = {}) {
  let ref = base;
  if (!ref) {
    for (const candidate of ['origin/main', 'main']) {
      try {
        git('rev-parse', '--verify', '--quiet', candidate);
        ref = candidate;
        break;
      } catch {
        // try the next candidate
      }
    }
  }
  const files = new Set();
  if (ref) {
    try {
      const mergeBase = git('merge-base', ref, 'HEAD')[0];
      for (const f of git('diff', '--name-only', '--diff-filter=ACMR', mergeBase, 'HEAD')) files.add(f);
    } catch {
      // no common history (fresh clone of a template): fall back to the working tree only
    }
  }
  for (const f of git('diff', '--name-only', '--diff-filter=ACMR', 'HEAD')) files.add(f);
  for (const f of git('ls-files', '--others', '--exclude-standard')) files.add(f);
  return [...files].filter((f) => existsSync(path.join(ROOT, f)));
}

const has = (files, re) => files.some((f) => re.test(f));
const pick = (files, re) => files.filter((f) => re.test(f));
const WEB_PROJECTS = ['app', 'admin', 'marketing'];

/** The checks to run for a set of changed files: [{ name, cmd, args, cwd?, input? }]. */
export function plan(files) {
  const steps = [];
  const add = (name, cmd, args, extra = {}) => steps.push({ name, cmd, args, ...extra });
  if (files.length === 0) return steps;
  const list = `${files.join('\n')}\n`;

  add('naming', 'bash', ['scripts/check-naming.sh', '--stdin'], { input: list });
  add('file-size', 'bash', ['scripts/check-file-size.sh', '--stdin'], { input: list });
  add('dangerous-code', 'node', ['scripts/check-dangerous-code.mjs', '--files', ...files]);

  if (has(files, /^apps\/(web|android|apple|desktop)\//)) {
    add('colors', 'node', ['scripts/check-color-literals.mjs']);
    add('ui-kit-only', 'node', ['scripts/check-ui-kit-only.mjs']);
  }
  if (has(files, /^(ui-kit\.yaml|apps\/web\/shared\/ui\/|docs\/content\/ui-kit)/)) add('ui-kit', 'node', ['scripts/check-ui-kit.mjs']);
  if (has(files, /^(features\.yaml|apps\/server\/internal\/modules\/|apps\/web\/app\/src\/modules\/)/)) add('features', 'node', ['scripts/check-features.mjs']);
  if (has(files, /(^packages\/i18n\/|\/locales?\/|\/messages\/|\.strings$|strings\.xml$)/)) {
    add('i18n', 'node', ['scripts/check-i18n-parity.mjs']);
    add('i18n-untranslated', 'node', ['scripts/check-i18n-untranslated.mjs']);
    add('i18n-catalogs', 'node', ['packages/i18n/build.mjs', '--check']);
  }
  if (has(files, /\.(md|mdx)$|^scripts\/|^\.github\//)) add('docs', 'node', ['scripts/check-docs.mjs']);
  if (has(files, /^docs\/content\/decisions\//)) add('decisions-digest', 'node', ['scripts/decisions-digest.mjs', '--check']);
  if (has(files, /^(docs\/agent\/status\.json|CLAUDE\.md|AGENTS\.md|docs\/agent\/(rules|INDEX)\.md|docs\/content\/status\.md|\.claude\/hooks\/session-start\.sh)$/)) {
    add('status', 'node', ['scripts/status-sync.mjs', '--check']);
  }
  if (has(files, /^apps\/server\/migrations\//)) add('migration-order', 'node', ['scripts/check-migration-order.mjs']);
  if (has(files, /^\.claude\/hooks\//)) add('hooks', 'bash', ['scripts/check-hooks.sh']);

  // Server: vet and short tests of the touched packages; the architecture tests whenever Go code,
  // SQL or migrations changed (they load the whole package graph, ~1 minute).
  const goFiles = pick(files, /^apps\/server\/.*\.go$/);
  if (goFiles.length) {
    const pkgs = [...new Set(goFiles.map((f) => `./${path.posix.dirname(f.slice('apps/server/'.length))}`))];
    add('server-vet', 'go', ['vet', ...pkgs], { cwd: 'apps/server' });
    add('server-test', 'go', ['test', '-short', '-p', '2', ...pkgs], { cwd: 'apps/server' });
  }
  if (has(files, /^apps\/server\/(.*\.go|sql\/|migrations\/)/)) {
    add('server-arch', 'go', ['test', './architecturetest/...'], { cwd: 'apps/server' });
  }

  // Web: Oxfmt and Oxlint on the touched files, typecheck and boundaries of the touched projects (all three
  // when shared/ changed, since every project imports it).
  const webFiles = pick(files, /^apps\/web\/.*\.(ts|tsx|js|jsx|mjs|cjs|json|jsonc|css)$/).map((f) => f.slice('apps/web/'.length));
  if (webFiles.length && !existsSync(path.join(ROOT, 'apps/web/node_modules'))) {
    // Loud, not silent: a change that cannot be checked is reported as a failure.
    add('web-toolchain', 'node', ['-e', 'console.error("apps/web/node_modules is missing: run pnpm --dir apps/web install, or tell the user the web checks did not run"); process.exit(1)']);
  } else if (webFiles.length) {
    // Binaries are run through node, never through a shell: file names are arguments, not command text.
    add('web-oxfmt', 'node', ['node_modules/oxfmt/bin/oxfmt', '--check', '--no-error-on-unmatched-pattern', ...webFiles], { cwd: 'apps/web' });
    const lintFiles = webFiles.filter((f) => /\.(ts|tsx|js|jsx|mjs|cjs)$/.test(f));
    if (lintFiles.length) {
      add('web-oxlint', 'node', ['node_modules/oxlint/bin/oxlint', '--type-aware', '--deny-warnings', '--no-error-on-unmatched-pattern', ...lintFiles], { cwd: 'apps/web' });
    }
    const shared = webFiles.some((f) => f.startsWith('shared/') || !WEB_PROJECTS.some((p) => f.startsWith(`${p}/`)));
    for (const project of WEB_PROJECTS) {
      if (!shared && !webFiles.some((f) => f.startsWith(`${project}/`))) continue;
      if (!existsSync(path.join(ROOT, 'apps/web', project, 'src'))) continue;
      const tsc = `${project}/node_modules/typescript/bin/tsc`;
      add(`web-${project}-typecheck`, 'node', [tsc, '--noEmit', '-p', project], { cwd: 'apps/web' });
      if (existsSync(path.join(ROOT, 'apps/web', project, 'server/tsconfig.json'))) {
        add(`web-${project}-server-typecheck`, 'node', [tsc, '--noEmit', '-p', `${project}/server/tsconfig.json`], { cwd: 'apps/web' });
      }
      add(`web-${project}-boundaries`, 'bash', ['apps/web/shared/scripts/check-feature-boundaries.sh', `apps/web/${project}`]);
    }
  }
  return steps;
}

function main(argv) {
  const at = (flag) => argv.indexOf(flag);
  const files = at('--files') >= 0 ? argv.slice(at('--files') + 1).filter((f) => existsSync(path.join(ROOT, f))) : changedFiles({ base: at('--base') >= 0 ? argv[at('--base') + 1] : undefined });
  const steps = plan(files);
  console.log(`check:changed: ${files.length} changed file(s), ${steps.length} check(s)`);
  if (argv.includes('--dry-run')) {
    for (const s of steps) console.log(`  ${s.name}: ${s.cmd} ${s.args.slice(0, 6).join(' ')}${s.args.length > 6 ? ' ...' : ''}`);
    return 0;
  }
  const failed = [];
  for (const s of steps) {
    const started = Date.now();
    const r = spawnSync(s.cmd, s.args, { cwd: path.join(ROOT, s.cwd ?? ''), input: s.input, encoding: 'utf8', maxBuffer: 64 << 20 });
    const secs = ((Date.now() - started) / 1000).toFixed(1);
    if (r.status === 0) {
      console.log(`  ok    ${s.name} (${secs}s)`);
    } else {
      failed.push(s.name);
      console.log(`  FAIL  ${s.name} (${secs}s)`);
      const missing = r.error?.code === 'ENOENT' ? `toolchain missing: ${s.cmd} is not on PATH (install it, or tell the user this check did not run)` : '';
      const out = `${r.stdout ?? ''}${r.stderr ?? ''}${missing || (r.error ? String(r.error) : '')}`.trim();
      if (out) console.log(out.split('\n').slice(-40).map((l) => `        ${l}`).join('\n'));
    }
  }
  if (failed.length) {
    console.error(`check:changed: ${failed.length} failed: ${failed.join(', ')}`);
    return 1;
  }
  console.log('check:changed: OK');
  return 0;
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  process.exit(main(process.argv.slice(2)));
}
