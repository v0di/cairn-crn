import fs from 'node:fs';
import path from 'node:path';
import assert from 'node:assert/strict';
import net from 'node:net';
import { randomBytes } from 'node:crypto';
import { parseArgs } from 'node:util';
import { Cluster, cli, waitFor } from '../test/harness.mjs';
import { sleep } from '../src/util.mjs';

const { values } = parseArgs({ options: { seconds: { type: 'string', default: '60' } } });
const seconds = Number(values.seconds);
assert(seconds >= 1 && seconds <= 3600);
const root = path.resolve('var', 'workload-' + Date.now()),
  cluster = new Cluster(root),
  password = randomBytes(24),
  samples = [],
  relayMs = [];
const wallet = path.join(root, 'miner.wallet'),
  receiver = path.join(root, 'receiver.wallet');
let minerAddress,
  receiverAddress,
  height = 0,
  transfers = 0;
const started = performance.now();
try {
  minerAddress = (
    await cli(
      ['wallet', 'create', '--network', 'regtest', '--wallet', wallet, '--password-stdin'],
      { password },
    )
  ).value.address;
  receiverAddress = (
    await cli(
      ['wallet', 'create', '--network', 'regtest', '--wallet', receiver, '--password-stdin'],
      { password },
    )
  ).value.address;
  await cluster.start(0);
  for (let i = 1; i < 5; i++) {
    await cluster.start(i, [0]);
  }
  const workloadStart = performance.now();
  while (performance.now() - workloadStart < seconds * 1000 || height < 100) {
    const begin = performance.now();
    if (height >= 4 && height % 10 === 0) {
      const start = performance.now();
      const tx = (
        await cli(
          [
            'tx',
            'transfer',
            '--network',
            'regtest',
            '--dir',
            cluster.dir(0),
            '--wallet',
            wallet,
            '--address',
            receiverAddress,
            '--amount',
            '100000',
            '--password-stdin',
            '--yes',
          ],
          { password },
        )
      ).value;
      await waitFor(
        async () => (await cluster.call(3, 'transaction', { txid: tx.txid })).state === 'mempool',
      );
      relayMs.push(performance.now() - start);
      transfers++;
      const bad = net.createConnection({ host: '127.0.0.1', port: cluster.ports.get(2) });
      bad.on('error', () => {});
      bad.on('data', () => {});
      bad.on('connect', () => bad.end(Buffer.from('43524e31ffffffff', 'hex')));
    }
    await cluster.call(0, 'mine', { address: minerAddress, count: 1 });
    height++;
    if (height % 25 === 0) {
      await cluster.stop(4, true);
      await cluster.start(4, [1]);
    }
    const stats = await Promise.all([0, 1, 2, 3, 4].map((i) => cluster.call(i, 'status')));
    samples.push({
      elapsedMs: performance.now() - workloadStart,
      height,
      rss: stats.map((x) => x.rssBytes),
      disk: stats.map((x) => x.diskBytes),
      heights: stats.map((x) => x.height),
    });
    await sleep(Math.max(1, 600 - (performance.now() - begin)));
  }
  const convergenceStart = performance.now();
  await cluster.converge();
  const convergenceMs = performance.now() - convergenceStart;
  for (let i = 0; i < 5; i++) {
    assert.equal((await cluster.call(i, 'verify')).supply, String(BigInt(height) * 5000000000n));
  }
  const balance = await cluster.call(0, 'balance', { address: receiverAddress });
  assert.equal(balance.confirmed, String(transfers * 100000));
  const peers = await Promise.all([0, 1, 2, 3, 4].map((i) => cluster.call(i, 'peers')));
  const maximumRssBytes = Math.max(...samples.flatMap((x) => x.rss));
  assert(maximumRssBytes < 256 * 1024 * 1024);
  const report = {
    root,
    actualSeconds: (performance.now() - started) / 1000,
    workloadSecondsRequested: seconds,
    height,
    transfers,
    convergenceMs,
    maximumRssBytes,
    relayMs,
    maximumQueueBytes: Math.max(...peers.map((p) => p.metrics.highWaterBytes)),
    peerMetrics: peers.map((p) => p.metrics),
    samples,
    limitations:
      'One Windows host on loopback, small blocks, deliberate churn/malformed traffic; not a public network or long-duration soak.',
  };
  fs.mkdirSync('evidence', { recursive: true });
  fs.writeFileSync('evidence/workload.json', JSON.stringify(report, null, 2));
  console.log(JSON.stringify({ ...report, samples: samples.length, peerMetrics: undefined }));
} finally {
  await cluster.close();
  password.fill(0);
}
