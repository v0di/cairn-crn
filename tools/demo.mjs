import fs from 'node:fs';
import path from 'node:path';
import assert from 'node:assert/strict';
import { randomBytes } from 'node:crypto';
import { Cluster, cli, waitFor } from '../test/harness.mjs';
import {
  network,
  decodeTx,
  encodeTx,
  decodeBlock,
  encodeBlock,
  merkle,
} from '../src/consensus.mjs';
import { unlockWallet } from '../src/wallet.mjs';
import { solve } from '../src/mining.mjs';
import { hex, unhex } from '../src/util.mjs';

const root = path.resolve('var', 'demo-' + Date.now()),
  cluster = new Cluster(root),
  password = randomBytes(24);
const wallets = ['alice', 'bob', 'carol'].map((n) => path.join(root, n + '.wallet'));
const addresses = [],
  events = [];
const net = network('regtest'),
  g = net.genesisTime;
function event(name, detail = {}) {
  const e = { name, ...detail };
  events.push(e);
  process.stdout.write(JSON.stringify(e) + '\n');
}
async function mine(i, address, count, time) {
  return cluster.call(i, 'mine', { address, count, time: String(time) });
}
async function transfer(i, w, to, amount) {
  return (
    await cli(
      [
        'tx',
        'transfer',
        '--network',
        'regtest',
        '--dir',
        cluster.dir(i),
        '--wallet',
        wallets[w],
        '--address',
        addresses[to],
        '--amount',
        amount,
        '--yes',
        '--password-stdin',
      ],
      { password },
    )
  ).value;
}
try {
  for (const wallet of wallets) {
    addresses.push(
      (
        await cli(
          ['wallet', 'create', '--network', 'regtest', '--wallet', wallet, '--password-stdin'],
          { password },
        )
      ).value.address,
    );
  }
  await cluster.start(0);
  for (let i = 1; i < 5; i++) {
    await cluster.start(i, [0]);
  }
  await waitFor(
    async () => (await cluster.call(4, 'peers')).addresses.length >= 2,
    15000,
    'discovery',
  );
  await mine(0, addresses[0], 4, g + 10n);
  await cluster.converge();
  assert.equal(
    (await cluster.call(3, 'balance', { address: addresses[0] })).spendable,
    '10000000000',
  );
  event('five-process-discovery-sync-maturity');
  const first = await transfer(0, 0, 1, '100000000');
  await waitFor(
    async () => (await cluster.call(4, 'transaction', { txid: first.txid })).state === 'mempool',
  );
  const badSig = decodeTx(unhex(first.raw));
  badSig.inputs[0].sig[0] ^= 1;
  await assert.rejects(cluster.call(2, 'submit-tx', { raw: hex(encodeTx(badSig)) }), /signature/);
  const conflicting = decodeTx(unhex(first.raw));
  conflicting.outputs[0].amount--;
  const session = unlockWallet(wallets[0], net, password);
  try {
    session.sign(conflicting);
  } finally {
    session.lock();
  }
  await assert.rejects(
    cluster.call(2, 'submit-tx', { raw: hex(encodeTx(conflicting)) }),
    /conflict/,
  );
  const tmpl = await cluster.call(0, 'template', { address: addresses[0], time: String(g + 50n) });
  const invalid = decodeBlock(unhex(tmpl.raw));
  invalid.txs[0].outputs[0].amount++;
  invalid.header.merkle = merkle(invalid.txs);
  solve(invalid);
  await assert.rejects(
    cluster.call(0, 'submit-block', { raw: hex(encodeBlock(invalid)) }),
    /reward/,
  );
  invalid.header.target++;
  await assert.rejects(
    cluster.call(0, 'submit-block', { raw: hex(encodeBlock(invalid)) }),
    /difficulty/,
  );
  await mine(0, addresses[0], 1, g + 50n);
  await cluster.converge();
  assert.equal(
    (await cluster.call(4, 'balance', { address: addresses[1] })).confirmed,
    '100000000',
  );
  event('signed-change-fee-relay-confirmation-invalid-rejections');
  // End bootstrap process. Existing independent peers keep relaying and syncing.
  await cluster.stop(0);
  // A completely empty node must obtain and validate history with the original
  // bootstrap process absent, using an independently configured surviving peer.
  await cluster.start(6, [1]);
  await cluster.converge([1, 2, 3, 4, 6]);
  assert.equal((await cluster.call(6, 'verify')).supply, '25000000000');
  await cluster.stop(6);
  await waitFor(async () =>
    (await cluster.call(4, 'peers')).connections.some(
      (x) => x.ready && !x.address.endsWith(':' + cluster.ports.get(0)),
    ),
  );
  await cluster.stop(4, true);
  await cluster.start(4, [1]);
  await cluster.converge([1, 2, 3, 4]);
  event('bootstrap-loss-crash-restart-recovery');
  // Real process partition via restrictive peer allowlists, with identical starting history.
  for (const i of [1, 2, 3, 4]) {
    await cluster.stop(i);
  }
  await cluster.start(0, [1, 2], true);
  await cluster.start(1, [0, 2], true);
  await cluster.start(2, [0, 1], true);
  await cluster.start(3, [4], true);
  await cluster.start(4, [3], true);
  const reorgTx = await transfer(0, 1, 0, '20000000');
  await mine(0, addresses[0], 8, g + 600n);
  await cluster.converge([0, 1, 2]);
  await mine(3, addresses[2], 4, g + 51n);
  await cluster.converge([3, 4]);
  const slow = await cluster.call(0, 'status'),
    hard = await cluster.call(3, 'status');
  assert(slow.height > hard.height && BigInt(hard.work) > BigInt(slow.work));
  assert.equal((await cluster.call(0, 'transaction', { txid: reorgTx.txid })).state, 'confirmed');
  for (const i of [0, 1, 2, 3, 4]) {
    await cluster.stop(i);
  }
  const reconnectStart = performance.now();
  await cluster.start(0, [1, 3]);
  for (const i of [1, 2, 3, 4]) {
    await cluster.start(i, [0]);
  }
  await cluster.converge();
  assert.equal((await cluster.call(0, 'status')).tip, hard.tip);
  await waitFor(
    async () => (await cluster.call(4, 'transaction', { txid: reorgTx.txid })).state === 'mempool',
  );
  assert.equal(
    (await cluster.call(0, 'balance', { address: addresses[1] })).confirmed,
    '100000000',
  );
  event('shorter-higher-work-reorg-mempool-wallet-updates', {
    discardedHeight: slow.height,
    selectedHeight: hard.height,
    discardedWork: slow.work,
    selectedWork: hard.work,
    convergenceMs: Math.round(performance.now() - reconnectStart),
  });
  // A different peer seeing the recovered payment does not imply that this
  // miner has received it yet. Wait for its actual mempool before confirming it.
  await waitFor(
    async () => (await cluster.call(3, 'transaction', { txid: reorgTx.txid })).state === 'mempool',
    15000,
    'recovered-payment-at-miner',
  );
  await mine(3, addresses[2], 1, g + 91n);
  await cluster.converge();
  const freshSyncStart = performance.now();
  await cluster.start(5, [2]);
  await cluster.converge();
  const freshSyncMs = performance.now() - freshSyncStart;
  const balanceAlice = await cluster.call(1, 'balance', { address: addresses[0] }),
    balanceBob = await cluster.call(1, 'balance', { address: addresses[1] }),
    balanceCarol = await cluster.call(1, 'balance', { address: addresses[2] });
  assert.equal(balanceAlice.confirmed, '24920000000');
  assert.equal(balanceBob.confirmed, '79999000');
  assert.equal(balanceCarol.confirmed, '25000001000');
  const total = [balanceAlice, balanceBob, balanceCarol].reduce(
    (n, x) => n + BigInt(x.confirmed),
    0n,
  );
  assert.equal(total, 50000000000n);
  for (let i = 0; i < 6; i++) {
    assert.equal((await cluster.call(i, 'verify')).supply, String(total));
  }
  const backup = path.join(root, 'bob-backup.wallet'),
    restored = path.join(root, 'bob-restored.wallet');
  await cli(['wallet', 'backup', '--network', 'regtest', '--wallet', wallets[1], '--out', backup]);
  const restore = await cli(
    [
      'wallet',
      'restore',
      '--network',
      'regtest',
      '--wallet',
      restored,
      '--file',
      backup,
      '--password-stdin',
    ],
    { password },
  );
  assert.equal(restore.value.address, addresses[1]);
  const rescan = await cli([
    'wallet',
    'rescan',
    '--network',
    'regtest',
    '--dir',
    cluster.dir(5),
    '--wallet',
    restored,
  ]);
  assert(rescan.value.transactions.length >= 2);
  const recoveredBalance = await cli([
    'wallet',
    'balance',
    '--network',
    'regtest',
    '--dir',
    cluster.dir(5),
    '--wallet',
    restored,
  ]);
  assert.equal(recoveredBalance.value.confirmed, balanceBob.confirmed);
  event('fresh-genesis-sync-full-replay-supply-wallet-backup-restore-rescan', {
    supplyGrains: String(total),
    freshSyncIncludingStartupMs: freshSyncMs,
    balances: [balanceAlice.confirmed, balanceBob.confirmed, balanceCarol.confirmed],
  });
  const stats = await Promise.all([0, 1, 2, 3, 4, 5].map((i) => cluster.call(i, 'status')));
  event('complete', {
    root,
    nodes: 6,
    maximumRssBytes: Math.max(...stats.map((x) => x.rssBytes)),
    totalDiskBytes: stats.reduce((n, x) => n + x.diskBytes, 0),
  });
} catch (e) {
  event('failed', { error: e.stack });
  process.exitCode = 1;
} finally {
  await cluster.close();
  password.fill(0);
  fs.mkdirSync('evidence', { recursive: true });
  fs.writeFileSync('evidence/demo.json', JSON.stringify({ root, events }, null, 2));
}
