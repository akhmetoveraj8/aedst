// node --test scripts/new-module.test.mjs   (task test:scaffold)
// Copies the files new:module touches into a temp git repo, stamps a module there, and runs the cheap checks
// that need no toolchain (i18n parity, features.yaml, naming) against the copy. The real tree is never written.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { after, before, describe, it } from 'node:test';
import { PLATFORMS, forms, scaffold, validateName } from './new-module.mjs';
import { registryEdits, sqlcBlocks } from './new-module-registries.mjs';

const REAL = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const quiet = () => {};
let tmp;

const git = (...args) => execFileSync('git', args, { cwd: tmp, encoding: 'utf8' });
const node = (script, ...args) => execFileSync('node', [script, ...args], { cwd: tmp, encoding: 'utf8', stdio: 'pipe' });

/**
 * features.yaml check on the copy: the behaviour evidence files are not copied and the client builds / shape checks
 * (scripts/features/shape.mjs) need the whole tree, so only feature-directory drift counts.
 */
function featureDrift() {
  try {
    node('scripts/check-features.mjs');
    return [];
  } catch (err) {
    return String(err.stderr)
      .split('\n')
      .filter((l) => /^\s*\w+: (undeclared feature directory|features\.yaml declares)/.test(l));
  }
}

/** Copy the registry files and the existing `tasks` module trees (the checks compare against them). */
function seed() {
  const paths = new Set(['features.yaml', 'scripts/check-i18n-parity.mjs', 'scripts/check-features.mjs', 'scripts/features/shape.mjs', 'docs/contract/behavior/offline-outbox.json', 'scripts/check-naming.sh', 'scripts/package.json']);
  for (const e of registryEdits(forms('probe'))) paths.add(e.file);
  paths.add('apps/server/internal/modules');
  paths.add('apps/web/app/src/modules');
  paths.add('apps/web/shared/i18n/catalogs');
  paths.add('packages/i18n');
  paths.add('apps/web/admin/src/modules');
  paths.add('apps/web/admin/src/app/config/i18n/common');
  paths.add('apps/web/marketing/src/modules');
  paths.add('apps/web/marketing/src/app/config/i18n/common');
  paths.add('apps/apple/scripts');
  paths.add('apps/android/feature');
  paths.add('apps/apple/Features');
  for (const p of paths) {
    const src = path.join(REAL, p);
    if (!existsSync(src)) continue;
    cpSync(src, path.join(tmp, p), { recursive: true, filter: (f) => !/[\\/](build|node_modules|\.gradle|\.next)([\\/]|$)/.test(f) });
  }
  cpSync(path.join(REAL, 'scripts/node_modules'), path.join(tmp, 'scripts/node_modules'), { recursive: true });
  cpSync(path.join(REAL, 'scripts/behavior'), path.join(tmp, 'scripts/behavior'), { recursive: true });
}

describe('validateName', () => {
  it('accepts one lowercase word and rejects the rest', () => {
    assert.equal(validateName('sample', REAL), null);
    for (const bad of ['', 'Sample', 'my-module', 'my_module', '1abc', 'a', 'tasks', 'platform', 'x'.repeat(30)]) {
      assert.notEqual(validateName(bad, REAL), null, bad);
    }
  });
});

describe('sqlc.yaml block order', () => {
  const real = readFileSync(path.join(REAL, 'apps/server/sqlc.yaml'), 'utf8').replaceAll('\r\n', '\n');
  const edit = (name) => registryEdits(forms(name)).find((e) => e.file === 'apps/server/sqlc.yaml');

  it('the shipped file is sorted, so an insert lands between its neighbours', () => {
    const names = sqlcBlocks(real).blocks.map((b) => b.name);
    assert.ok(names.length >= 8, names.join(' '));
    assert.deepEqual(names, [...names].sort());
  });

  it('inserts mid-file, keeps the comment above the list-form platform block, and removes exactly', () => {
    const added = edit('mail').add(real);
    const names = sqlcBlocks(added).blocks.map((b) => b.name);
    assert.deepEqual(names.slice(names.indexOf('integrity'), names.indexOf('integrity') + 3), ['integrity', 'mail', 'media']);
    assert.match(added, /\n\n {2}- schema: migrations\/mail\n[\s\S]*?update-needs-where\n\n {2}- schema: migrations\/media\n/);
    assert.match(added, /# Shared platform tables[^\n]*\n[^\n]*\n {2}- schema:\n {6}- migrations\/platform\n/);
    assert.equal(edit('mail').add(added), added);
    assert.equal(edit('mail').remove(added), real);
    assert.equal(edit('mail').remove(real), real);
  });
});

describe('scaffold in a temp copy', () => {
  before(() => {
    tmp = mkdtempSync(path.join(tmpdir(), 'aedst-newmodule-'));
    seed();
    git('init', '-q');
    git('add', '-A');
  });
  after(() => rmSync(tmp, { recursive: true, force: true }));

  it('dry-run writes nothing', () => {
    const before = git('status', '--porcelain');
    scaffold({ name: 'zeta', root: tmp, dryRun: true, log: quiet });
    assert.equal(git('status', '--porcelain'), before);
  });

  it('stamps every platform, registers it once, and the cheap checks pass', () => {
    const first = scaffold({ name: 'zeta', root: tmp, codegen: false, timestamp: '20261129120000', log: quiet });
    assert.ok(first.files.length > 40);
    for (const p of PLATFORMS) assert.ok(first.files.some((f) => f.startsWith(`apps/${p}/`)), p);
    assert.match(readFileSync(path.join(tmp, 'apps/server/cmd/server/modules.go'), 'utf8'), /modules\/zeta\/module"/);
    // sqlc.yaml: the block lands in its alphabetical position (the 'sqlc.yaml block order' suite covers the middle).
    const { blocks } = sqlcBlocks(readFileSync(path.join(tmp, 'apps/server/sqlc.yaml'), 'utf8').replaceAll('\r\n', '\n'));
    const names = blocks.map((b) => b.name);
    assert.ok(names.includes('zeta'));
    assert.deepEqual(names, [...names].sort());
    // Derived lists: the generator no longer edits them.
    for (const derived of ['apps/server/Taskfile.yml', 'apps/server/scripts/lint-migrations.sh', 'apps/server/deployments/helm/aedst-server/values.yaml', 'apps/server/architecturetest/layers_test.go']) {
      assert.equal(first.registry.includes(derived), false, derived);
    }
    // The first migration carries a goose timestamp version (UTC YYYYMMDDHHMMSS), never 00001, and its list
    // index has the keyset columns in one direction.
    const migrations = first.files.filter((f) => f.startsWith('apps/server/migrations/zeta/'));
    assert.equal(migrations.length, 1);
    assert.match(migrations[0], /^apps\/server\/migrations\/zeta\/\d{14}_create_zeta_schema\.sql$/);
    assert.match(readFileSync(path.join(tmp, migrations[0]), 'utf8'), /\(owner_id, created_at DESC, id DESC\)/);
    // Server: module, then feature. The use cases live in the first feature, the module keeps api/, domain/ and module/.
    const server = first.files.filter((f) => f.startsWith('apps/server/internal/modules/zeta/')).map((f) => f.slice('apps/server/internal/modules/zeta/'.length));
    assert.deepEqual([...new Set(server.map((f) => f.split('/')[0]))].sort(), ['api', 'domain', 'features', 'module']);
    for (const f of server.filter((p) => p.startsWith('features/'))) {
      assert.match(f, /^features\/entries\/(application|domain|infrastructure|transport)\//, f);
    }
    const moduleGo = readFileSync(path.join(tmp, 'apps/server/internal/modules/zeta/module/module.go'), 'utf8');
    assert.match(moduleGo, /modules\/zeta\/features\/entries\/application"/);
    assert.doesNotMatch(readFileSync(path.join(tmp, 'apps/server/internal/modules/zeta/api/api.go'), 'utf8'), /modules\/zeta\/features\//);
    git('add', '-A');
    node('scripts/check-i18n-parity.mjs');
    assert.deepEqual(featureDrift(), []);
    execFileSync('bash', ['scripts/check-naming.sh'], { cwd: tmp, stdio: 'pipe' });
  });

  it('refuses to overwrite and keeps registries idempotent', () => {
    assert.throws(() => scaffold({ name: 'zeta', root: tmp, codegen: false, log: quiet }), /already exists|refusing to overwrite/);
    const regs = registryEdits(forms('zeta'));
    for (const e of regs) {
      const text = readFileSync(path.join(tmp, e.file), 'utf8').replaceAll('\r\n', '\n'); // registry edits work on LF text
      assert.equal(e.add(text), text, `${e.file} add is not idempotent`);
    }
  });

  it('--remove undoes every file and registry line', () => {
    git('add', '-A');
    const staged = git('diff', '--cached', '--name-only', '--', 'apps/server/internal/modules/zeta');
    assert.ok(staged.includes('zeta')); // tracked in the throwaway repo, so removal needs --force
    assert.throws(() => scaffold({ name: 'zeta', root: tmp, remove: true, log: quiet }), /refusing to remove/);
    // Removal runs at another time than the stamp: it finds the migration by its shape, not by today's timestamp.
    scaffold({ name: 'zeta', root: tmp, remove: true, force: true, log: quiet });
    for (const dir of ['apps/server/internal/modules/zeta', 'apps/server/migrations/zeta', 'apps/web/app/src/modules/zeta', 'apps/android/feature/zeta', 'apps/apple/Features/Zeta']) {
      assert.equal(existsSync(path.join(tmp, dir)), false, dir);
    }
    git('add', '-A');
    assert.deepEqual(featureDrift(), []);
    assert.equal(readFileSync(path.join(tmp, 'features.yaml'), 'utf8').includes('zeta'), false);
    // The sorted block insert is undone exactly: the file is byte-identical to the real one again.
    assert.equal(readFileSync(path.join(tmp, 'apps/server/sqlc.yaml'), 'utf8'), readFileSync(path.join(REAL, 'apps/server/sqlc.yaml'), 'utf8'));
  });

  it('a partial platform set leaves features.yaml alone', () => {
    const result = scaffold({ name: 'omega', platforms: ['web'], root: tmp, codegen: false, log: quiet });
    assert.equal(result.registry.includes('features.yaml'), false);
    // Web owns its app tree and the module's shared translations (packages/i18n/<module>/<locale>.json).
    const outside = result.files.filter((f) => !f.startsWith('apps/web/') && !f.startsWith('packages/i18n/omega/'));
    assert.deepEqual(outside, []);
    mkdirSync(tmp, { recursive: true });
  });
});
