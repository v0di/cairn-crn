import { parentPort, workerData } from 'node:worker_threads';
import { decodeBlock, encodeBlock } from './consensus.mjs';
import { solve } from './mining.mjs';
parentPort.postMessage(
  encodeBlock(solve(decodeBlock(Buffer.from(workerData.raw)), workerData.maxHashes)),
);
