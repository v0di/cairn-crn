import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
import net from 'node:net';
import assert from 'node:assert/strict';
import { parseArgs } from 'node:util';
import { randomBytes, createHash } from 'node:crypto';
import { Cluster, waitFor } from '../test/harness.mjs';
import {
  network,
  decodeBlock,
  encodeBlock,
  encodeTx,
  txid,
  signatureMessage,
} from '../src/consensus.mjs';
import { address, publicFromSeed, signMessage } from '../src/crypto.mjs';
import { solve } from '../src/mining.mjs';
import { Chain } from '../src/chain.mjs';
import { hex, unhex, sleep } from '../src/util.mjs';

function sourceHash() {
  const digest = createHash('sha256');
  for (const file of [
    ...fs.readdirSync('src').map((name) => 'src/' + name),
    'test/harness.mjs',
    'tools/rich-soak.mjs',
  ].sort()) {
    digest.update(file + '\0');
    digest.update(fs.readFileSync(file));
  }
  return digest.digest('hex');
}
const sourceAtStart = sourceHash();
const { values } = parseArgs({
  options: {
    seconds: { type: 'string', default: '600' },
    width: { type: 'string', default: '16' },
  },
});
const seconds = Number(values.seconds),
  width = Number(values.width);
assert(Number.isInteger(seconds) && seconds >= 1 && seconds <= 3600);
assert(Number.isInteger(width) && width >= 2 && width <= 64);
const root = fs.mkdtempSync(path.resolve('var/m15-rich-soak-'));
const cluster = new Cluster(root),
  chainNetwork = network('regtest');
const seeds = Array.from({ length: 4 }, () => randomBytes(32)),
  pubs = seeds.map(publicFromSeed);
const addresses = pubs.map((pub) => address(chainNetwork, pub));
// Separately written ledger oracle: never calls production validation, subsidy,
// fees, apply, undo, selection or balance calculation. This bounded run ends before
// the first halving; expected permitted issuance is exactly 50 CRN per block.
const coins = new Map(),
  spent = new Set(),
  ids = new Set();
const reward = 5000000000n,
  fee = 1000n,
  donation = 10000n;
const started = performance.now(),
  samples = [],
  relayMs = [];
let height = 0,
  transfers = 0,
  crashes = 0,
  malformed = 0,
  maximumRssBytes = 0,
  maximumQueueBytes = 0;
let status = 'running',
  failure = null,
  finalTip = null,
  freshSyncMs = null,
  replayMs = null;
const file = path.join(root, 'result.json');
function observe(block) {
  assert.equal(block.header.height, height + 1);
  let fees = 0n;
  for (const tx of block.txs.slice(1)) {
    assert.equal(tx.kind, 0);
    let input = 0n,
      output = 0n;
    for (const item of tx.inputs) {
      const point = hex(item.txid) + ':' + item.index,
        previous = coins.get(point);
      assert(previous && !spent.has(point), 'oracle duplicate or missing input');
      assert.equal(previous.pub, hex(item.pub));
      assert(!previous.coinbase || block.header.height - previous.height >= 3);
      input += previous.amount;
      coins.delete(point);
      spent.add(point);
    }
    for (const item of tx.outputs) {
      assert(item.amount > 0n);
      output += item.amount;
    }
    assert(input >= output);
    fees += input - output;
  }
  assert.equal(
    block.txs[0].outputs.reduce((sum, item) => sum + item.amount, 0n),
    reward + fees,
  );
  assert.equal(block.txs[0].kind, 1);
  for (const tx of block.txs) {
    const id = hex(txid(tx));
    assert(!ids.has(id));
    ids.add(id);
    tx.outputs.forEach((output, index) =>
      coins.set(id + ':' + index, {
        amount: output.amount,
        pub: hex(output.pub),
        height: block.header.height,
        coinbase: tx.kind === 1,
      }),
    );
  }
  height++;
  assert.equal(
    [...coins.values()].reduce((sum, item) => sum + item.amount, 0n),
    BigInt(height) * reward,
  );
}
async function commit(expected) {
  const result = await cluster.call(0, 'template', {
    address: addresses[0],
    time: String(chainNetwork.genesisTime + 10000n + BigInt(height + 1) * 10n),
  });
  const block = decodeBlock(unhex(result.raw));
  assert.equal(block.txs.length, expected + 1, 'all relayed transactions must be included');
  solve(block);
  await cluster.call(0, 'submit-block', { raw: hex(encodeBlock(block)) });
  observe(block);
  const begin = performance.now();
  await cluster.converge();
  assert(performance.now() - begin < 15000, 'convergence target exceeded');
  return block;
}
function spend(point, destination, split = false) {
  const coin = coins.get(point),
    owner = pubs.findIndex((pub) => hex(pub) === coin.pub);
  assert(owner >= 0);
  const at = point.lastIndexOf(':'),
    outputs = [];
  if (split) {
    const each = (coin.amount - fee) / BigInt(width),
      remainder = (coin.amount - fee) % BigInt(width);
    for (let index = 0; index < width; index++) {
      outputs.push({ amount: each + (index === 0 ? remainder : 0n), pub: pubs[index % 4] });
    }
  } else {
    assert(coin.amount > fee + donation + 1000n);
    outputs.push(
      { amount: coin.amount - fee - donation, pub: pubs[destination] },
      { amount: donation, pub: pubs[(destination + 1) % 4] },
    );
  }
  const tx = {
    version: 1,
    network: 3,
    kind: 0,
    height: 0,
    extra: 0n,
    inputs: [
      {
        txid: unhex(point.slice(0, at)),
        index: Number(point.slice(at + 1)),
        pub: pubs[owner],
        sig: Buffer.alloc(64),
      },
    ],
    outputs,
  };
  tx.inputs[0].sig = signMessage(seeds[owner], signatureMessage(tx, 0));
  return tx;
}
async function submit(tx, node) {
  const id = hex(txid(tx));
  assert.equal((await cluster.call(node, 'submit-tx', { raw: hex(encodeTx(tx)) })).txid, id);
  return id;
}
function snapshot() {
  return {
    format: 1,
    status,
    failure,
    sourceSha256: sourceAtStart,
    network: 'regtest',
    publicConnections: 0,
    secondsRequested: seconds,
    width,
    actualSeconds: (performance.now() - started) / 1000,
    blocks: height,
    transfers,
    crashes,
    malformedConnections: malformed,
    maximumRssBytes,
    maximumQueueBytes,
    freshSyncMs,
    replayMs,
    tip: finalTip,
    oracleSupplyGrains: String(BigInt(height) * reward),
    oracleUtxos: coins.size,
    ownerBalancesGrains: pubs.map((pub) =>
      String(
        [...coins.values()]
          .filter((coin) => coin.pub === hex(pub))
          .reduce((sum, coin) => sum + coin.amount, 0n),
      ),
    ),
    relayMs,
    samples,
    environment: {
      node: process.version,
      platform: process.platform,
      cpu: os.cpus()[0].model,
      logicalCpus: os.cpus().length,
    },
    limitations:
      'Single Windows host/loopback, explicit easy Regtest rules, ephemeral test keys. No Internet/multi-day/native-device/independent audit or global throughput claim.',
  };
}
try {
  for (let index = 0; index < 5; index++) {
    await cluster.start(index, index ? [0] : []);
  }
  for (let index = 0; index < 4; index++) {
    await commit(0);
  }
  const mature = [...coins].find(([, coin]) => coin.coinbase && coin.height === 1)[0];
  const fanout = spend(mature, 0, true);
  await submit(fanout, 0);
  await commit(1);
  transfers++;
  let lanes = fanout.outputs.map((_, index) => hex(txid(fanout)) + ':' + index),
    round = 0;
  const workloadStart = performance.now();
  while (performance.now() - workloadStart < seconds * 1000 || round < 10) {
    assert(height < 9000, 'bounded qualification capacity');
    const begin = performance.now(),
      txs = lanes.map((point, index) => spend(point, (index + round + 1) % 4));
    for (let index = 0; index < txs.length; index += 4) {
      await Promise.all(
        txs.slice(index, index + 4).map((tx, offset) => submit(tx, (index + offset) % 5)),
      );
    }
    await waitFor(
      async () => {
        const all = await Promise.all(
          [0, 1, 2, 3, 4].map((index) => cluster.call(index, 'status')),
        );
        return all.every((value) => value.mempool === width);
      },
      15000,
      'rich transaction relay',
    );
    relayMs.push(performance.now() - begin);
    await commit(width);
    transfers += width;
    round++;
    lanes = txs.map((tx) => hex(txid(tx)) + ':0');
    if (round % 60 === 0) {
      await cluster.stop(4, true);
      await cluster.start(4, [1]);
      await cluster.converge();
      crashes++;
    }
    if (round % 20 === 0) {
      const socket = net.createConnection({ host: '127.0.0.1', port: cluster.ports.get(2) });
      socket.on('error', () => {});
      socket.on('data', () => {});
      socket.setTimeout(1000, () => socket.destroy());
      socket.on('connect', () => socket.end(Buffer.from('43524e31ffffffff', 'hex')));
      malformed++;
    }
    const all = await Promise.all([0, 1, 2, 3, 4].map((index) => cluster.call(index, 'status')));
    const peers = await Promise.all([0, 1, 2, 3, 4].map((index) => cluster.call(index, 'peers')));
    maximumRssBytes = Math.max(maximumRssBytes, ...all.map((value) => value.rssBytes));
    maximumQueueBytes = Math.max(
      maximumQueueBytes,
      ...peers.map((value) => value.metrics.highWaterBytes),
    );
    assert(maximumRssBytes < 256 * 1024 * 1024, 'RSS target exceeded');
    assert(maximumQueueBytes <= 2 * 1024 * 1024, 'queue bound exceeded');
    for (const value of all) {
      assert.equal(value.storageError, null);
      assert.equal(value.mempool, 0);
    }
    samples.push({
      round,
      height,
      elapsedMs: performance.now() - workloadStart,
      rss: all.map((value) => value.rssBytes),
      disk: all.map((value) => value.diskBytes),
      utxos: coins.size,
    });
    if (round % 20 === 0) {
      fs.writeFileSync(file, JSON.stringify(snapshot(), null, 2) + '\n');
      console.log(
        JSON.stringify({
          round,
          height,
          transfers,
          utxos: coins.size,
          maximumRssBytes,
          elapsedSeconds: (performance.now() - workloadStart) / 1000,
        }),
      );
    }
    await sleep(Math.max(1, 1000 - (performance.now() - begin)));
  }
  const syncStart = performance.now();
  await cluster.start(5, [0]);
  await cluster.converge([0, 1, 2, 3, 4, 5], 15000 + Math.ceil(height / 48) * 10000);
  freshSyncMs = performance.now() - syncStart;
  for (let index = 0; index < 6; index++) {
    const verified = await cluster.call(index, 'verify');
    assert.equal(verified.supply, String(BigInt(height) * reward));
    finalTip = verified.tip;
    for (let owner = 0; owner < 4; owner++) {
      const expected = [...coins.values()]
        .filter((coin) => coin.pub === hex(pubs[owner]))
        .reduce((sum, coin) => sum + coin.amount, 0n);
      assert.equal(
        (await cluster.call(index, 'balance', { address: addresses[owner] })).confirmed,
        String(expected),
      );
    }
  }
  await cluster.close();
  const replayStart = performance.now();
  for (let index = 0; index < 6; index++) {
    const chain = new Chain(cluster.dir(index), chainNetwork);
    try {
      assert.equal(chain.verify().tip, finalTip);
      assert.equal(chain.state.utxo.size, coins.size);
      for (const [point, coin] of coins) {
        const actual = chain.state.utxo.get(point);
        assert(actual);
        assert.equal(actual.amount, coin.amount);
        assert.equal(hex(actual.pub), coin.pub);
        assert.equal(actual.height, coin.height);
        assert.equal(actual.coinbase, coin.coinbase);
      }
    } finally {
      chain.close();
    }
  }
  replayMs = performance.now() - replayStart;
  assert.equal(sourceHash(), sourceAtStart, 'runtime source changed during qualification');
  status = 'passed';
} catch (error) {
  status = 'failed';
  failure = error.code || error.message;
  throw error;
} finally {
  await cluster.close();
  seeds.forEach((seed) => seed.fill(0));
  const report = snapshot();
  fs.writeFileSync(file, JSON.stringify(report, null, 2) + '\n');
  fs.mkdirSync('evidence/m15', { recursive: true });
  fs.writeFileSync(
    'evidence/m15/rich-soak-' + path.basename(root) + '.json',
    JSON.stringify(report, null, 2) + '\n',
  );
  console.log(JSON.stringify({ ...report, samples: samples.length, relayMs: relayMs.length }));
}
