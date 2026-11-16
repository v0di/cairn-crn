import { spawnSync } from 'node:child_process';
import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { resourceLimits, readResources, DEFAULT_RESOURCES } from '../src/resources.mjs';
import { Chain } from '../src/chain.mjs';
import { startNode } from '../src/node.mjs';
import { encodeBlock } from '../src/consensus.mjs';
import { block, reg, temp } from './helpers.mjs';
test('operator limits are strict local policy and exhaustion does not invalidate a valid block', async () => {
  assert.deepEqual(readResources('configs/resources.json'), DEFAULT_RESOURCES);
  for (const value of [0, -1, NaN, Infinity, 1.5, Number.MAX_SAFE_INTEGER]) {
    assert.throws(() => resourceLimits({ maxBlocks: value }), /resource-limit/);
  }
  const dir = temp('resources');
  let chain = new Chain(dir, reg, { maxBlocks: 2, maxUtxos: 1 });
  try {
    chain.add(encodeBlock(block(chain.tip.b)));
    const raw = encodeBlock(block(chain.tip.b));
    assert.throws(
      () => chain.add(raw),
      (error) => error.temporary && error.code === 'local-capacity',
    );
    assert.equal(chain.verify().supply, '5000000000');
    chain.close();
    chain = new Chain(dir, reg, { maxBlocks: 3, maxUtxos: 2 });
    chain.add(raw);
    assert.equal(chain.verify().supply, '10000000000');
    chain.close();
    assert.throws(
      () => new Chain(dir, reg, { maxBlocks: 2 }),
      (error) => error.temporary,
    );
    const node = await startNode(dir, reg, {
      port: 0,
      rpcPort: 0,
      allowLocal: true,
      maxBlocks: 3,
      maxUtxos: 2,
    });
    try {
      const status = await node.api.call('status', {});
      assert.equal(status.resources.limits.maxBlocks, 3);
      assert.equal(status.resources.used.blocks, 3);
    } finally {
      await node.stop();
    }
    const file = path.join(dir, 'policy.json');
    for (const limits of [{ unrecognised: 1 }, { maxBlocks: '100' }, { maxDbBytes: 10 }]) {
      fs.writeFileSync(file, JSON.stringify({ version: 1, limits }));
      assert.throws(() => readResources(file));
    }
    fs.writeFileSync(file, ' '.repeat(4097));
    assert.throws(() => readResources(file), /size/);
  } finally {
    chain.close();
  }
});

test('resource policy generator creates canonical checked files without overwriting', () => {
  const file = path.join(temp('policy-generator'), 'policy.json');
  const args = [
    'tools/resource-policy.mjs',
    '--out',
    file,
    '--max-blocks',
    '20000',
    '--max-db-bytes',
    '2147483648',
  ];
  const generated = spawnSync(process.execPath, args, { encoding: 'utf8', windowsHide: true });
  assert.equal(generated.status, 0, generated.stderr);
  const limits = readResources(file);
  assert.equal(limits.maxBlocks, 20000);
  assert.equal(limits.maxDbBytes, 2147483648);
  const second = spawnSync(process.execPath, args, { encoding: 'utf8', windowsHide: true });
  assert.notEqual(second.status, 0);
  assert.deepEqual(readResources(file), limits);
});

test('network services require the verified patched Node line', async () => {
  const { assertNetworkRuntime, NETWORK_NODE_VERSION } = await import('../src/runtime-policy.mjs');
  assert.equal(NETWORK_NODE_VERSION, fs.readFileSync('.node-version', 'utf8').trim());
  assert.doesNotThrow(() => assertNetworkRuntime(NETWORK_NODE_VERSION));
  for (const version of ['24.22.2', '26.13.0', '22.23.4', 'garbage']) {
    assert.throws(() => assertNetworkRuntime(version), /network-runtime-requires/);
  }
});

test('deep reorg mempool recovery limits block reads and owns transaction-sized bytes', async () => {
  const { EventEmitter } = await import('node:events');
  const { Mempool } = await import('../src/mempool.mjs');
  const { signedSpend, alice } = await import('./helpers.mjs');
  const previous = Buffer.alloc(32, 7),
    transaction = signedSpend(previous, 5000000000n);
  const chain = new EventEmitter();
  chain.net = reg;
  chain.tip = { id: 'winning', b: { header: { height: 1000 } } };
  chain.state = {
    utxo: new Map([
      [
        previous.toString('hex') + ':0',
        { pub: alice, amount: 5000000000n, height: 1, coinbase: false },
      ],
    ]),
    ids: new Set(),
  };
  let reads = 0;
  chain.branchDiff = () => ({
    disconnected: Array.from({ length: 1000 }, () => ({
      get b() {
        reads++;
        return { txs: [{}, transaction] };
      },
    })),
  });
  const pool = new Mempool(chain);
  chain.emit('tip', { previous: 'losing' });
  assert.equal(reads, 256);
  assert.equal(pool.txs.size, 1);
  assert(pool.bytes <= 8 * 1024 * 1024);
  transaction.inputs[0].pub = Buffer.alloc(32);
  assert.notEqual(pool.txs.values().next().value.t.inputs[0].pub[0], 0);
});
