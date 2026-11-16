import test from 'node:test';
import assert from 'node:assert/strict';
import { observedComponents, queryBatch } from '../apps/mobile/tools/native-exposure.mjs';
const component = { group: 'example', name: 'library', version: '1.0' };
const inventory = {
  format: 1,
  completed: true,
  buildFailed: false,
  pendingResolutions: 0,
  requestedTasks: [
    ':app:assembleDebug',
    ':app:bundleRelease',
    ':app:testDebugUnitTest',
    ':app:lintRelease',
    ':app:assembleDebugAndroidTest',
  ],
  configurations: [
    { configuration: ':app:releaseRuntimeClasspath', components: [component], unresolvedCount: 0 },
    { configuration: ':app:lintClassPath', components: [component], unresolvedCount: 0 },
  ],
};
test('native audit rejects incomplete/missing task/resolution evidence before interpreting absence', () => {
  for (const change of [
    { completed: false },
    { buildFailed: true },
    { pendingResolutions: 1 },
    { requestedTasks: [] },
    { configurations: [] },
    { configurations: [{ ...inventory.configurations[0], unresolvedCount: 1 }] },
  ]) {
    assert.throws(() => observedComponents({ ...inventory, ...change }));
  }
  const selected = observedComponents(inventory);
  assert.deepEqual(selected.get('example:library:1.0').scopes, ['release-runtime', 'lint']);
  assert.equal(selected.size, 1);
});
test('OSV pagination keeps query identity and deduplicates findings across pages', async () => {
  let calls = 0;
  const records = await queryBatch([component, { ...component, version: '2.0' }], async (body) => {
    calls++;
    if (calls === 1) {
      assert.equal(body.queries.length, 2);
      return { results: [{ vulns: [{ id: 'GHSA-first' }], next_page_token: 'next' }, {}] };
    }
    assert.equal(body.queries.length, 1);
    assert.equal(body.queries[0].version, '1.0');
    assert.equal(body.queries[0].page_token, 'next');
    return { results: [{ vulns: [{ id: 'GHSA-first' }, { id: 'GHSA-second' }] }] };
  });
  assert.equal(calls, 2);
  assert.deepEqual(
    records.map((values) => values.map((value) => value.id)),
    [['GHSA-first', 'GHSA-second'], []],
  );
});
test('malformed/truncated/repeating OSV responses fail rather than becoming zero findings', async () => {
  for (const response of [
    {},
    { results: [] },
    { results: [null] },
    { results: [{ vulns: {} }] },
    { results: [{ vulns: [{}] }] },
    { results: [{ next_page_token: '' }] },
  ]) {
    await assert.rejects(queryBatch([component], async () => response));
  }
  await assert.rejects(
    queryBatch([component], async () => ({ results: [{ next_page_token: 'repeat' }] })),
    /pagination token/,
  );
  await assert.rejects(
    queryBatch([component], async () => {
      throw new Error('offline');
    }),
    /offline/,
  );
});
