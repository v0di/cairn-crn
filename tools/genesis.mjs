import fs from 'node:fs';
import { NETWORKS, genesis, blockid, encodeBlock, asert } from '../src/consensus.mjs';
import { hex } from '../src/util.mjs';
const vectors = { genesis: {}, asert: [] };
for (const net of Object.values(NETWORKS)) {
  const b = genesis(net);
  vectors.genesis[net.name] = {
    id: hex(blockid(b)),
    nonce: String(b.header.nonce),
    raw: hex(encodeBlock(b)),
  };
}
const reg = NETWORKS.regtest;
for (const [height, delta] of [
  [0, 0],
  [6, 0],
  [6, 60],
  [6, -60],
  [6, 30],
  [6, -30],
  [1, 1],
  [1, -1],
  [0, 1000000],
  [1000000, 0],
]) {
  const time = reg.genesisTime + reg.interval * BigInt(height) + BigInt(delta);
  vectors.asert.push({ height, time: String(time), target: asert(reg, height, time).toString(16) });
}
const text = JSON.stringify(vectors, null, 2) + '\n';
if (process.argv.includes('--write')) {
  fs.writeFileSync('test/vectors.json', text);
} else {
  process.stdout.write(text);
}
