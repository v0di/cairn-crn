import { randomBytes } from 'node:crypto';
import { Worker } from 'node:worker_threads';
import {
  coinbase,
  subsidy,
  merkle,
  asert,
  blockid,
  encodeBlock,
  decodeBlock,
  pow,
} from './consensus.mjs';
import { now, need } from './util.mjs';

export function template(chain, pool, pub, timestamp = now()) {
  const parent = chain.tip.header;
  const times = chain
    .headerAncestry(chain.tip.id)
    .map((x) => x.header.time)
    .sort((a, b) => (a < b ? -1 : a > b ? 1 : 0));
  const minimum = times[times.length >> 1] + 1n;
  if (timestamp < minimum) {
    timestamp = minimum;
  }
  const chosen = pool.templateTxs(),
    fees = chosen.reduce((v, x) => v + x.fee, 0n);
  const txs = [
    coinbase(
      chain.net,
      parent.height + 1,
      pub,
      subsidy(parent.height + 1) + fees,
      randomBytes(8).readBigUInt64BE(),
    ),
    ...chosen.map((x) => x.t),
  ];
  return {
    header: {
      version: 1,
      network: chain.net.id,
      height: parent.height + 1,
      parent: blockid(chain.tip.b),
      merkle: merkle(txs),
      time: timestamp,
      target: asert(chain.net, parent.height, parent.time),
      nonce: 0n,
    },
    txs,
  };
}
export function solve(b, maxHashes = 5000000) {
  for (let i = 0; i < maxHashes; i++) {
    if (pow(b)) {
      return b;
    }
    need(b.header.nonce < (1n << 64n) - 1n, 'nonce-exhausted');
    b.header.nonce++;
  }
  throw new Error('hash-budget-exhausted');
}
export function mineAsync(b, maxHashes = 5000000, signal) {
  return new Promise((resolve, reject) => {
    if (signal?.aborted) {
      reject(new Error('mining-cancelled'));
      return;
    }
    const worker = new Worker(new URL('./miner-worker.mjs', import.meta.url), {
      // Parent/test-runner flags may be invalid for worker isolates. No worker
      // behaviour depends on process-specific CLI flags.
      execArgv: [],
      workerData: { raw: encodeBlock(b), maxHashes },
    });
    worker.once('message', (raw) => resolve(decodeBlock(Buffer.from(raw))));
    worker.once('error', reject);
    const abort = () => {
      worker.terminate();
      reject(new Error('mining-cancelled'));
    };
    signal?.addEventListener('abort', abort, { once: true });
    worker.once('exit', (code) => {
      signal?.removeEventListener('abort', abort);
      if (code) {
        reject(new Error('miner-exit-' + code));
      }
    });
  });
}
