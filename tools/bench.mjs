import fs from 'node:fs';
import os from 'node:os';
import { performance } from 'node:perf_hooks';
import { signMessage, verifyMessage } from '../src/crypto.mjs';
import { Chain } from '../src/chain.mjs';
import { encodeBlock, validateTx, validateBlock, genesis, outpoint } from '../src/consensus.mjs';
import { alice, aliceSeed, reg, temp, signedSpend, block } from '../test/helpers.mjs';

const results = [],
  before = process.memoryUsage().rss;
function measure(name, count, fn) {
  const start = performance.now();
  for (let i = 0; i < count; i++) {
    fn(i);
  }
  const ms = performance.now() - start;
  results.push({ name, count, milliseconds: ms, operationsPerSecond: (count * 1000) / ms });
}
const message = Buffer.from('Cairn validation benchmark'),
  sig = signMessage(aliceSeed, message),
  previous = Buffer.alloc(32, 7),
  transaction = signedSpend(previous, 5000000000n),
  utxo = new Map([
    [outpoint(previous, 0), { amount: 5000000000n, pub: alice, height: 1, coinbase: false }],
  ]);
measure('Ed25519 verify including canonical checks and key import', 2000, () => {
  if (!verifyMessage(alice, message, sig)) {
    throw new Error('verify');
  }
});
measure('one-input transaction validation', 2000, () => validateTx(reg, transaction, utxo, 10));
const chain = new Chain(temp('bench'), reg);
const g = genesis(reg),
  candidate = block(g);
measure('empty block consensus validation (no storage/mining)', 2000, () =>
  validateBlock(reg, candidate, [g], { utxo: new Map(), ids: new Set() }, candidate.header.time),
);
try {
  const start = performance.now();
  for (let i = 1; i <= 100; i++) {
    chain.add(encodeBlock(block(chain.tip.b, { time: reg.genesisTime + BigInt(i) * 10n })));
  }
  const ms = performance.now() - start;
  results.push({
    name: 'mine/validate/SQLite FULL commit empty block',
    count: 100,
    milliseconds: ms,
    operationsPerSecond: 100000 / ms,
    diskBytes: chain.store.bytes(),
    canonicalBlockBytes: chain.totalBytes,
  });
  measure('independent full chain replay 100 blocks', 10, () => chain.verify());
  measure('SQLite indexed block lookup', 10000, () =>
    chain.store.db.prepare('SELECT raw FROM blocks WHERE id=?').get(chain.tip.id),
  );
} finally {
  chain.close();
}
const report = {
  environment: {
    platform: process.platform,
    release: os.release(),
    arch: process.arch,
    cpu: os.cpus()[0].model,
    logicalCPUs: os.cpus().length,
    memoryBytes: os.totalmem(),
    versions: process.versions,
  },
  results,
  rssBeforeBytes: before,
  rssAfterBytes: process.memoryUsage().rss,
  scope:
    'Single local Windows host, warm runtime, small transactions, 100-block chain; PoW cost is included in block measurement. No global throughput or energy claim.',
};
fs.mkdirSync('evidence', { recursive: true });
fs.writeFileSync('evidence/bench.json', JSON.stringify(report, null, 2));
process.stdout.write(JSON.stringify(report, null, 2) + '\n');
