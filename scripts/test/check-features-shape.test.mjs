// node --test scripts/test/check-features-shape.test.mjs
// Runs the shape checks of scripts/features/shape.mjs on the real tree with a mutated copy of features.yaml and
// proves each class of drift is reported (and that the committed declarations are clean).
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import path from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { checkShape, desktopClientBuild } from '../features/shape.mjs';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..');
const { parse } = createRequire(import.meta.url)('yaml');
const load = () => parse(readFileSync(path.join(root, 'features.yaml'), 'utf8'));
const known = JSON.parse(readFileSync(path.join(root, 'docs/contract/behavior/offline-outbox.json'), 'utf8')).knownTypes;
const errorsOf = (doc) => checkShape(root, doc, known).errors;

test('the committed features.yaml has no shape errors', () => {
  assert.deepEqual(errorsOf(load()), []);
});

test('a flagged declaration that differs from the clients is reported on every client', () => {
  const doc = load();
  doc.features.tasks.flagged = true;
  const errors = errorsOf(doc);
  for (const p of ['web', 'android', 'apple', 'desktop']) assert.ok(errors.some((e) => e.startsWith(`${p}: flagged set`)), p);
});

test('an outbox type missing from the declaration or from knownTypes is reported', () => {
  const doc = load();
  doc.features.tasks.outbox = ['task.create'];
  const errors = errorsOf(doc);
  assert.ok(errors.some((e) => e.startsWith('tasks on web: outbox types')));
  assert.ok(errors.some((e) => e.includes('knownTypes')));
});

test('a removed exception surfaces the real deviation', () => {
  const doc = load();
  doc.exceptions = doc.exceptions.filter((e) => !(e.feature === 'auth' && e.platform === 'desktop'));
  const errors = errorsOf(doc);
  assert.ok(errors.some((e) => e.startsWith('auth on desktop: data:')));
});

test('a stale exception, one without a reason and one naming no check are reported', () => {
  const doc = load();
  doc.exceptions.push({ feature: 'tasks', platform: 'web', skip: ['ui'], reason: 'tasks has a ui directory' });
  doc.exceptions.push({ feature: 'search', platform: 'apple', skip: ['tests'] });
  doc.exceptions.push({ feature: 'search', platform: 'apple', skip: ['nonsense'], reason: 'x' });
  const errors = errorsOf(doc);
  assert.ok(errors.some((e) => e.includes('tasks on web: exception for ui is stale')));
  assert.ok(errors.some((e) => e.includes('needs feature, platform, skip[] and reason')));
  assert.ok(errors.some((e) => e.includes('search/apple/nonsense matches no check')));
});

test('missing per-feature declarations and wrong web routes or namespace are reported', () => {
  const doc = load();
  delete doc.features.search.routes;
  doc.features.admin.routes = ['/nope'];
  doc.features.auth.i18n_namespace = 'other';
  const errors = errorsOf(doc);
  assert.ok(errors.some((e) => e.includes('feature search: missing declaration `routes`')));
  assert.ok(errors.some((e) => e.includes('feature admin: web manifest routes')));
  assert.ok(errors.some((e) => e.includes('feature auth: web manifest i18nNamespaces')));
});

test('a web namespace without shared catalogs or a typed import is reported', () => {
  const doc = load();
  doc.features.search.i18n_namespace = 'nope';
  const errors = errorsOf(doc);
  assert.ok(errors.some((e) => e.startsWith('search on web: i18n: missing locale catalog(s): packages/i18n/nope/en.json')));
  assert.ok(errors.some((e) => e.includes('apps/web/shared/i18n/catalogs/nope/tg.json')));
  assert.ok(errors.some((e) => e.startsWith('feature search: apps/web/app/src/app/config/i18n/messages.d.ts does not import')));
});

test('the desktop client build is read from the FEATURES table and an unreadable shape throws', () => {
  const real = readFileSync(path.join(root, 'apps/desktop/crates/aedst-desktop/src/features.rs'), 'utf8');
  const build = desktopClientBuild(real);
  assert.ok(build.features.has('auth') && build.features.has('tasks'));
  assert.deepEqual([...build.flagged], ['admin']);
  assert.throws(() => desktopClientBuild(real.replace('pub const FEATURES', 'pub const ROWS')), /no `const FEATURES/);
  assert.throws(() => desktopClientBuild(real.replace('flagged: true', 'flagged: ADMIN_FLAG')), /without a literal flagged/);
  assert.throws(() => desktopClientBuild(real.replace(/pub const FEATURES: \[FeatureSpec; \d+\]/, 'pub const FEATURES: [FeatureSpec; 9]')), /declares 9 entries/);
  assert.throws(() => desktopClientBuild(real.replace('pub fn client_build', 'pub fn build_info')), /no `pub fn client_build`/);
});
