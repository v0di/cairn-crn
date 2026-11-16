import fs from 'node:fs';
import { performance } from 'node:perf_hooks';
import { Chain } from '../src/chain.mjs';
import { encodeBlock } from '../src/consensus.mjs';
import { block, reg, temp } from '../test/helpers.mjs';
import { need } from '../src/util.mjs';

const count = Number(process.argv[2] || 400);
need(Number.isInteger(count) && count >= 1 && count <= 5000, 'scale-count');
const dir = temp('m14-scale');
let chain = new Chain(dir, reg);
try {
  const start = performance.now();
  for (let height = 1; height <= count; height++) {
    chain.add(
      encodeBlock(
        block(chain.tip.b, { time: reg.genesisTime + 500n + BigInt(height) * reg.interval }),
      ),
    );
  }
  const appendMs = performance.now() - start;
  const diskBytes = chain.store.bytes();
  const tip = chain.tip.id;
  chain.close();
  const restart = performance.now();
  chain = new Chain(dir, reg);
  const restartMs = performance.now() - restart;
  const verify = chain.verify();
  need(
    verify.tip === tip &&
      verify.height === count &&
      verify.supply === String(BigInt(count) * 5000000000n),
    'scale-replay',
  );
  const result = {
    runtime: process.version,
    platform: process.platform,
    blocks: count,
    appendMs,
    restartMs,
    diskBytes,
    rssBytes: process.memoryUsage().rss,
    replaySupply: verify.supply,
  };
  fs.mkdirSync('evidence/m14', { recursive: true });
  fs.writeFileSync('evidence/m14/scale-' + count + '.json', JSON.stringify(result, null, 2) + '\n');
  console.log(JSON.stringify(result));
} finally {
  chain.close();
}
