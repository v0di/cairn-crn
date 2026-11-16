import { forkState } from './state.mjs';
import { Writer, Reader } from './codec.mjs';
import { hash, canonicalPoint, verifyMessage } from './crypto.mjs';
import { need, hex, RuleError } from './util.mjs';

export const COIN = 100000000n;
export const MAX_MONEY = 2099999997690000n;
export const MAX_TX = 32768,
  MAX_BLOCK = 1048576;
export const ZERO = Buffer.alloc(32);
const parameters = [
  ['mainnet', 'crn', 19371, 19372, 120n, 172800n, 240n, 244n, 100],
  ['testnet', 'tcrn', 29371, 29372, 120n, 172800n, 248n, 252n, 100],
  ['regtest', 'rcrn', 39371, 39372, 10n, 60n, 252n, 255n, 3],
];
export const NETWORKS = Object.fromEntries(
  parameters.map((p, i) => [
    p[0],
    Object.freeze({
      name: p[0],
      id: i + 1,
      prefix: p[1],
      port: p[2],
      rpc: p[3],
      interval: p[4],
      halfLife: p[5],
      initial: (1n << p[6]) - 1n,
      limit: (1n << p[7]) - 1n,
      maturity: p[8],
      genesisTime: 1794614400n,
    }),
  ]),
);
export function network(name) {
  need(Object.hasOwn(NETWORKS, name), 'network');
  return NETWORKS[name];
}
export function encodeTx(t, unsigned = false) {
  const w = new Writer()
    .int(t.version, 2)
    .int(t.network, 4)
    .int(t.kind, 1)
    .int(t.height, 4)
    .int(t.extra, 8)
    .int(t.inputs.length, 2);
  need(t.inputs.length <= 128 && t.outputs.length <= 128, 'tx-count');
  for (const i of t.inputs) {
    w.bytes(i.txid, 32)
      .int(i.index, 4)
      .bytes(i.pub, 32)
      .bytes(unsigned ? Buffer.alloc(64) : i.sig, 64);
  }
  w.int(t.outputs.length, 2);
  for (const o of t.outputs) {
    w.int(o.amount, 8).bytes(o.pub, 32);
  }
  const b = w.done();
  need(b.length <= MAX_TX, 'tx-size');
  return b;
}
export function decodeTx(b) {
  const r = new Reader(b, MAX_TX);
  const t = {
    version: Number(r.int(2)),
    network: Number(r.int(4)),
    kind: Number(r.int(1)),
    height: Number(r.int(4)),
    extra: r.int(8),
    inputs: [],
    outputs: [],
  };
  need(t.version === 1 && (t.kind === 0 || t.kind === 1), 'tx-version-kind');
  const ni = r.count(2, 128);
  for (let i = 0; i < ni; i++) {
    t.inputs.push({
      txid: r.bytes(32),
      index: Number(r.int(4)),
      pub: r.bytes(32),
      sig: r.bytes(64),
    });
  }
  const no = r.count(2, 128);
  for (let i = 0; i < no; i++) {
    t.outputs.push({ amount: r.int(8), pub: r.bytes(32) });
  }
  r.end();
  return t;
}
export const txid = (t) => hash('tx', encodeTx(t));
export const signatureMessage = (t, i) =>
  hash('signature', Buffer.concat([encodeTx(t, true), new Writer().int(i, 4).done()]));
export function merkle(txs) {
  function tree(ids) {
    if (ids.length === 0) {
      return hash('empty');
    }
    if (ids.length === 1) {
      return hash('leaf', ids[0]);
    }
    let split = 1;
    while (split * 2 < ids.length) {
      split *= 2;
    }
    return hash('branch', Buffer.concat([tree(ids.slice(0, split)), tree(ids.slice(split))]));
  }
  return hash(
    'merkle',
    Buffer.concat([new Writer().int(txs.length, 4).done(), tree(txs.map(txid))]),
  );
}
export function targetBytes(x) {
  return new Writer().int(x, 32).done();
}
export function encodeHeader(h) {
  return new Writer()
    .int(h.version, 2)
    .int(h.network, 4)
    .int(h.height, 4)
    .bytes(h.parent, 32)
    .bytes(h.merkle, 32)
    .int(h.time, 8)
    .bytes(targetBytes(h.target), 32)
    .int(h.nonce, 8)
    .done();
}
function readHeader(r) {
  return {
    version: Number(r.int(2)),
    network: Number(r.int(4)),
    height: Number(r.int(4)),
    parent: r.bytes(32),
    merkle: r.bytes(32),
    time: r.int(8),
    target: r.int(32),
    nonce: r.int(8),
  };
}
export const blockid = (b) => hash('block', encodeHeader(b.header));
export function encodeBlock(b) {
  need(b.txs.length <= 1024, 'block-count');
  const w = new Writer().bytes(encodeHeader(b.header)).int(b.txs.length, 2);
  for (const t of b.txs) {
    const raw = encodeTx(t);
    w.int(raw.length, 4).bytes(raw);
  }
  const raw = w.done();
  need(raw.length <= MAX_BLOCK, 'block-size');
  return raw;
}
export function decodeBlock(raw) {
  const r = new Reader(raw, MAX_BLOCK),
    b = { header: readHeader(r), txs: [] };
  need(b.header.version === 1, 'block-version');
  const count = r.count(2, 1024);
  for (let i = 0; i < count; i++) {
    b.txs.push(decodeTx(r.bytes(r.count(4, MAX_TX))));
  }
  r.end();
  return b;
}
export function subsidy(height) {
  need(Number.isInteger(height) && height >= 0 && height <= 0xffffffff, 'height');
  if (!height) {
    return 0n;
  }
  const shift = (BigInt(height) - 1n) / 210000n;
  return shift >= 33n ? 0n : 5000000000n >> shift;
}
export function asert(net, height, time) {
  const e = ((time - net.genesisTime - net.interval * BigInt(height)) * 65536n) / net.halfLife;
  const s = e >> 16n,
    f = e - s * 65536n;
  if (s > 256n) {
    return net.limit;
  }
  if (s < -512n) {
    return 1n;
  }
  const factor =
    65536n + ((195766423245049n * f + 971821376n * f * f + 5127n * f * f * f + (1n << 47n)) >> 48n);
  let x = net.initial * factor;
  x = s < 0n ? x >> -s : x << s;
  x >>= 16n;
  return x < 1n ? 1n : x > net.limit ? net.limit : x;
}
export const work = (t) => {
  need(t >= 1n && t < 1n << 256n, 'target-range');
  return (1n << 256n) / (t + 1n);
};
export const pow = (b) => BigInt('0x' + hex(blockid(b))) <= b.header.target;
const genesisCache = new Map();
export function genesis(net) {
  if (genesisCache.has(net.id)) {
    return decodeBlock(genesisCache.get(net.id));
  }
  const b = {
    header: {
      version: 1,
      network: net.id,
      height: 0,
      parent: ZERO,
      merkle: merkle([]),
      time: net.genesisTime,
      target: net.initial,
      nonce: 0n,
    },
    txs: [],
  };
  while (!pow(b)) {
    b.header.nonce++;
  }
  genesisCache.set(net.id, encodeBlock(b));
  return b;
}
export function coinbase(net, height, pub, amount, extra = 0n) {
  return {
    version: 1,
    network: net.id,
    kind: 1,
    height,
    extra,
    inputs: [],
    outputs: [{ amount, pub }],
  };
}
export const outpoint = (id, index) => `${hex(id)}:${index}`;
export function validateTx(net, t, utxo, height, coin = false) {
  encodeTx(t);
  need(t.version === 1 && t.network === net.id && t.kind === (coin ? 1 : 0), 'tx-identity');
  need(t.outputs.length > 0 && t.outputs.length <= 128, 'outputs');
  let output = 0n;
  for (const o of t.outputs) {
    need(
      (o.amount > 0n || (coin && o.amount === 0n)) &&
        o.amount <= MAX_MONEY &&
        canonicalPoint(o.pub),
      'output',
    );
    output += o.amount;
    need(output <= MAX_MONEY, 'output-overflow');
  }
  if (coin) {
    need(t.height === height && t.inputs.length === 0 && t.outputs.length === 1, 'coinbase');
    return { fee: 0n, output };
  }
  need(t.height === 0 && t.extra === 0n && t.inputs.length > 0 && t.inputs.length <= 128, 'inputs');
  const seen = new Set();
  let input = 0n;
  for (let i = 0; i < t.inputs.length; i++) {
    const v = t.inputs[i],
      key = outpoint(v.txid, v.index);
    need(!seen.has(key), 'duplicate-input');
    seen.add(key);
    const o = utxo.get(key);
    need(o, 'missing-input');
    need(!o.coinbase || height - o.height >= net.maturity, 'immature');
    need(v.pub.equals(o.pub) && verifyMessage(v.pub, signatureMessage(t, i), v.sig), 'signature');
    input += o.amount;
    need(input <= MAX_MONEY, 'input-overflow');
  }
  need(input >= output, 'overspend');
  return { fee: input - output, output };
}
export function applyTx(t, utxo, height) {
  for (const i of t.inputs) {
    utxo.delete(outpoint(i.txid, i.index));
  }
  const id = txid(t);
  t.outputs.forEach((o, i) => {
    if (o.amount > 0n) {
      utxo.set(outpoint(id, i), { ...o, pub: Buffer.from(o.pub), height, coinbase: t.kind === 1 });
    }
  });
}
export function validateHeader(net, b, ancestors, clock) {
  encodeBlock(b);
  const h = b.header,
    parent = ancestors.at(-1).header;
  need(h.version === 1 && h.network === net.id, 'block-identity');
  need(
    h.height === parent.height + 1 && h.parent.equals(blockid(ancestors.at(-1))),
    'parent-height',
  );
  need(h.target === asert(net, parent.height, parent.time), 'difficulty');
  need(pow(b), 'pow');
  const times = ancestors
    .slice(-11)
    .map((x) => x.header.time)
    .sort((a, z) => (a < z ? -1 : a > z ? 1 : 0));
  need(h.time > times[times.length >> 1] && h.time <= (1n << 63n) - 1n, 'timestamp');
  if (h.time > clock + 120n) {
    throw new RuleError('future', true);
  }
  need(b.txs.length >= 1 && h.merkle.equals(merkle(b.txs)), 'merkle-count');
}
export function validateBlock(net, b, ancestors, state, clock) {
  validateHeader(net, b, ancestors, clock);
  const h = b.header;
  const { utxo, ids } = forkState(state);
  let fees = 0n;
  for (let i = 0; i < b.txs.length; i++) {
    const t = b.txs[i],
      id = hex(txid(t));
    need(!ids.has(id), 'duplicate-tx');
    ids.add(id);
    const result = validateTx(net, t, utxo, h.height, i === 0);
    if (i > 0) {
      fees += result.fee;
      need(fees <= MAX_MONEY, 'fees-overflow');
    }
    applyTx(t, utxo, h.height);
  }
  need(b.txs[0].outputs[0].amount <= subsidy(h.height) + fees, 'reward');
  return { utxo, ids };
}
