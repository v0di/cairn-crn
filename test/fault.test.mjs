import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { Chain } from '../src/chain.mjs';
import { encodeBlock } from '../src/consensus.mjs';
import { atomicWrite } from '../src/util.mjs';
import { Cluster, cli } from './harness.mjs';
import { temp, reg, block, alice } from './helpers.mjs';
import { address } from '../src/crypto.mjs';

test('real SQLite SQLITE_FULL rollback preserves exact chain state and restart', () => {
  const dir = temp('full');
  let c = new Chain(dir, reg);
  try {
    const before = c.verify();
    // Actual SQLite page quota, not a simulated successful disk write.
    const pages = c.store.db.prepare('PRAGMA page_count').get().page_count;
    c.store.db.exec('PRAGMA max_page_count=' + pages);
    const large = Buffer.alloc(70000, 0x41);
    assert.throws(
      () =>
        c.store.db
          .prepare('INSERT INTO blocks VALUES (?,?,?,?,?)')
          .run('fault', 'fault', 1, '0', large),
      /full/,
    );
    assert.deepEqual(c.verify(), before);
    c.store.db.exec('PRAGMA max_page_count=131072');
    c.add(encodeBlock(block(c.tip.b)));
    c.close();
    c = new Chain(dir, reg);
    assert.equal(c.verify().supply, '5000000000');
  } finally {
    c.close();
  }
});
test('corrupted and truncated database fails closed; validated block export/import restores state', async () => {
  const dir = temp('corrupt'),
    blocks = path.join(dir, 'blocks');
  let c = new Chain(path.join(dir, 'node'), reg);
  for (let i = 0; i < 6; i++) {
    c.add(encodeBlock(block(c.tip.b)));
  }
  const before = c.verify();
  c.close();
  await cli([
    'chain',
    'export',
    '--network',
    'regtest',
    '--dir',
    path.join(dir, 'node'),
    '--out',
    blocks,
  ]);
  const raw = fs.readFileSync(path.join(dir, 'node', 'chain.sqlite'));
  raw.fill(0, 0, 100);
  fs.writeFileSync(path.join(dir, 'node', 'chain.sqlite'), raw);
  assert.throws(() => new Chain(path.join(dir, 'node'), reg));
  const restoreDir = path.join(dir, 'recovered');
  const result = await cli([
    'chain',
    'import',
    '--network',
    'regtest',
    '--dir',
    restoreDir,
    '--file',
    blocks,
  ]);
  assert.equal(result.value.tip, before.tip);
  assert.equal(result.value.supply, before.supply);
  const truncatedDir = temp('truncated');
  fs.writeFileSync(path.join(truncatedDir, 'chain.sqlite'), Buffer.from('SQLite format 3\0broken'));
  assert.throws(() => new Chain(truncatedDir, reg));
});
test('interrupted atomic file leaves no partial target; destination not overwritten; stale lock visible', () => {
  const dir = temp('write'),
    file = path.join(dir, 'secret');
  atomicWrite(file, 'original', false);
  assert.throws(() => atomicWrite(file, 'replacement', false), /already-exists/);
  assert.equal(fs.readFileSync(file, 'utf8'), 'original');
  fs.mkdirSync(file + '.write-lock');
  assert.throws(() => atomicWrite(file, 'replacement'));
  assert.equal(fs.readFileSync(file, 'utf8'), 'original');
  fs.rmdirSync(file + '.write-lock');
  atomicWrite(file, 'updated');
  assert.equal(fs.readFileSync(file, 'utf8'), 'updated');
});
test('kill independent process during commits; lock released, replay valid and further mining works', async () => {
  const cluster = new Cluster(temp('crash'));
  try {
    await cluster.start(0);
    const pending = cluster
      .call(0, 'mine', {
        address: address(reg, alice),
        count: 100,
        time: String(reg.genesisTime + 10n),
      })
      .catch(() => null);
    await new Promise((resolve) => {
      setTimeout(resolve, 150);
    });
    await cluster.stop(0, true);
    await pending;
    await cluster.start(0);
    const before = await cluster.call(0, 'verify');
    assert.equal(before.supply, String(BigInt(before.height) * 5000000000n));
    await cluster.call(0, 'mine', { address: address(reg, alice), count: 1 });
    const after = await cluster.call(0, 'verify');
    assert.equal(after.height, before.height + 1);
  } finally {
    await cluster.close();
  }
});
