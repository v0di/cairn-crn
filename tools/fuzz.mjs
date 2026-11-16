import { PeerSendQueue } from '../src/peer-send.mjs';
import fs from 'node:fs';
import path from 'node:path';
import { performance } from 'node:perf_hooks';
import { parseArgs } from 'node:util';
import { parsers, tx, blockTarget, p2p, seeds, expected } from '../fuzz/targets.mjs';
import { Chain } from '../src/chain.mjs';
import { Mempool } from '../src/mempool.mjs';
import { P2P } from '../src/p2p.mjs';
import { reg, temp, rng } from '../test/helpers.mjs';
import { rawSHA256 } from '../src/crypto.mjs';

const { values } = parseArgs({
  options: {
    seconds: { type: 'string', default: '30' },
    target: { type: 'string' },
    seed: { type: 'string', default: '19781' },
  },
});
const seconds = Number(values.seconds);
if (!(seconds > 0 && seconds <= 3600)) {
  throw new Error('seconds 1..3600');
}
const random = rng(Number(values.seed)),
  chain = new Chain(temp('fuzz'), reg),
  pool = new Mempool(chain),
  peer = new P2P(chain, pool, { allowLocal: true });
const socket = {
  destroyed: false,
  writableLength: 0,
  on() {},
  write() {
    return true;
  },
  destroy() {
    this.destroyed = true;
  },
};
const targets = {
  parsers,
  tx,
  block: blockTarget,
  p2p: (raw) =>
    p2p(raw, (value) =>
      peer.handle(
        {
          ready: Boolean(random() % 2),
          socket,
          ip: '127.0.0.1',
          pending: new Map(),
          responses: [],
          txAnnouncements: new Set(),
          delivery: new PeerSendQueue(socket),
        },
        value,
      ),
    ),
};
const names = values.target ? [values.target] : Object.keys(targets);
if (names.some((n) => !targets[n])) {
  throw new Error('unknown target');
}
fs.mkdirSync('fuzz/corpus', { recursive: true });
fs.mkdirSync('evidence', { recursive: true });
for (const n of names) {
  for (const raw of seeds[n]) {
    fs.writeFileSync(
      path.join('fuzz/corpus', n + '-' + rawSHA256(raw).toString('hex').slice(0, 12) + '.bin'),
      raw,
    );
  }
}
const counts = Object.fromEntries(names.map((n) => [n, 0])),
  findings = [],
  start = performance.now();
let executions = 0;
try {
  while (performance.now() - start < seconds * 1000) {
    const name = names[executions % names.length],
      corpus = seeds[name];
    let raw = Buffer.from(corpus[random() % corpus.length]);
    const mode = random() % 6;
    if (mode === 0) {
      raw = raw.subarray(0, random() % (raw.length + 1));
    } else if (mode === 1) {
      raw = Buffer.concat([raw, Buffer.alloc(random() % 128, random() % 256)]);
    } else if (mode === 2) {
      raw = Buffer.alloc(random() % 512, random() % 256);
    } else {
      for (let i = 0, count = 1 + (random() % 5); i < count && raw.length; i++) {
        raw[random() % raw.length] ^= 1 << (random() % 8);
      }
    }
    try {
      targets[name](raw);
    } catch (e) {
      try {
        expected(e);
      } catch {
        const file = path.join('fuzz/corpus', 'failure-' + name + '-' + executions + '.bin');
        fs.writeFileSync(file, raw);
        findings.push({ name, file, error: e.stack });
        throw e;
      }
    }
    counts[name]++;
    executions++;
  }
} finally {
  chain.close();
  const report = {
    seed: values.seed,
    secondsRequested: seconds,
    actualSeconds: (performance.now() - start) / 1000,
    executions,
    counts,
    findings,
    mode: 'deterministic mutation, no coverage guidance or sanitizer',
    limitations: 'Short local campaign; cannot establish parser or consensus safety.',
  };
  fs.writeFileSync('evidence/fuzz.json', JSON.stringify(report, null, 2));
  process.stdout.write(JSON.stringify(report) + '\n');
}
