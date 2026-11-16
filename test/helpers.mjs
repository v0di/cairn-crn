import fs from 'node:fs';
import path from 'node:path';
import { randomBytes } from 'node:crypto';
import {
  network,
  encodeBlock,
  decodeBlock,
  coinbase,
  merkle,
  asert,
  subsidy,
  blockid,
  encodeTx,
  decodeTx,
} from '../src/consensus.mjs';
import { publicFromSeed, signMessage } from '../src/crypto.mjs';
import { signatureMessage } from '../src/consensus.mjs';
import { solve } from '../src/mining.mjs';

export const reg = network('regtest');
export const aliceSeed = Buffer.from(
  '9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60',
  'hex',
);
export const bobSeed = Buffer.from(
  '4ccd089b28ff96da9db6c346ec114e0f5b8a319f35aba624da8cf6ed4fb8a6fb',
  'hex',
);
export const alice = publicFromSeed(aliceSeed),
  bob = publicFromSeed(bobSeed);
export function temp(label) {
  const p = path.resolve('var', 'test-' + label + '-' + randomBytes(6).toString('hex'));
  fs.mkdirSync(p, { recursive: true });
  return p;
}
export function clone(b) {
  return decodeBlock(encodeBlock(b));
}
export function cloneTx(t) {
  return decodeTx(encodeTx(t));
}
let extra = 0n;
export function block(
  parent,
  {
    time = parent.header.time + reg.interval,
    pub = alice,
    txs = [],
    reward = subsidy(parent.header.height + 1),
    net = reg,
  } = {},
) {
  const all = [coinbase(net, parent.header.height + 1, pub, reward, ++extra), ...txs];
  return solve({
    header: {
      version: 1,
      network: net.id,
      height: parent.header.height + 1,
      parent: blockid(parent),
      merkle: merkle(all),
      time,
      target: asert(net, parent.header.height, parent.header.time),
      nonce: 0n,
    },
    txs: all,
  });
}
export function signedSpend(
  id,
  amount,
  { seed = aliceSeed, pub = alice, destination = bob, index = 0, fee = 1000n } = {},
) {
  const t = {
    version: 1,
    network: 3,
    kind: 0,
    height: 0,
    extra: 0n,
    inputs: [{ txid: id, index, pub, sig: Buffer.alloc(64) }],
    outputs: [{ amount: amount - fee, pub: destination }],
  };
  t.inputs[0].sig = signMessage(seed, signatureMessage(t, 0));
  return t;
}
export function rng(seed = 123456789) {
  let x = seed >>> 0;
  return () => {
    x ^= x << 13;
    x ^= x >>> 17;
    x ^= x << 5;
    return x >>> 0;
  };
}
