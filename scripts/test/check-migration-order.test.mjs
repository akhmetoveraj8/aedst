import assert from 'node:assert/strict';
import { test } from 'node:test';

import { byModule, outOfOrder } from '../check-migration-order.mjs';

const m = (module, file) => `apps/server/migrations/${module}/${file}`;

test('byModule reads legacy and timestamp versions and ignores other files', () => {
  const got = byModule([m('tasks', '00001_init.sql'), m('tasks', '20261129145333_add.sql'), m('tasks', 'README.md'), 'apps/server/migrations/notes.txt']);
  assert.deepEqual([...got.keys()], ['tasks']);
  assert.deepEqual(
    got.get('tasks').map((f) => f.version),
    [1n, 20261129145333n],
  );
});

test('a new migration newer than the base passes, an older one fails', () => {
  const base = [m('tasks', '00001_init.sql'), m('tasks', '20261201000000_b.sql')];
  assert.deepEqual(outOfOrder(base, [...base, m('tasks', '20261202000000_c.sql')]), []);
  const problems = outOfOrder(base, [...base, m('tasks', '20261130000000_a.sql')]);
  assert.equal(problems.length, 1);
  assert.match(problems[0], /20261130000000_a\.sql is older than 20261201000000_b\.sql/);
});

test('existing files and brand-new modules are never flagged', () => {
  const base = [m('tasks', '00001_init.sql'), m('tasks', '00002_more.sql')];
  assert.deepEqual(outOfOrder(base, base), []);
  assert.deepEqual(outOfOrder(base, [...base, m('zeta', '20200101000000_create_zeta_schema.sql')]), []);
});

test('a timestamp always sorts after the frozen five-digit versions', () => {
  const base = [m('tasks', '00004_last_legacy.sql')];
  assert.deepEqual(outOfOrder(base, [...base, m('tasks', '20261129145333_next.sql')]), []);
});
