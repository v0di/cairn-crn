import test from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';

test('five real nodes relay repeated signed batches without banning honest peers and agree with the independent ledger', () => {
  const result = spawnSync(
    process.execPath,
    ['tools/rich-soak.mjs', '--seconds', '1', '--width', '16'],
    { encoding: 'utf8', windowsHide: true, timeout: 180000, maxBuffer: 1024 * 1024 },
  );
  assert.equal(result.status, 0, result.stdout + result.stderr + (result.error?.message || ''));
  const report = JSON.parse(result.stdout.trim().split(/\r?\n/).at(-1));
  assert.equal(report.status, 'passed');
  assert(report.transfers >= 161);
  assert.equal(report.oracleSupplyGrains, String(BigInt(report.blocks) * 5000000000n));
  assert(report.freshSyncMs !== null && report.replayMs !== null);
  assert(report.maximumRssBytes < 256 * 1024 * 1024);
});
