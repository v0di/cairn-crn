import path from 'node:path';
import fs from 'node:fs';
import { startNode } from '../../src/node.mjs';
import { network } from '../../src/consensus.mjs';
import { startAccess } from '../server.mjs';
const root = path.resolve('var', 'wallet-app-demo'),
  dir = path.join(root, 'node');
fs.mkdirSync(root, { recursive: true });
const node = await startNode(dir, network('regtest'), { port: 0, rpcPort: 0, allowLocal: true });
const access = await startAccess({ dir, port: 39480 });
console.log(
  JSON.stringify({
    url: access.urls[0],
    nodeDirectory: dir,
    pairingFile: access.pairingFile,
    mode: 'isolated regtest — no public network',
  }),
);
const stop = async () => {
  await access.stop();
  await node.stop();
};
process.once('SIGINT', stop);
process.once('SIGTERM', stop);
