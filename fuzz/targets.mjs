import { encodeUndo, decodeUndo } from '../src/undo.mjs';
import {
  decodeTx,
  encodeTx,
  decodeBlock,
  encodeBlock,
  validateTx,
  validateBlock,
  genesis,
  blockid,
  outpoint,
} from '../src/consensus.mjs';
import { Framer, frame } from '../src/p2p.mjs';
import { parseJSON } from '../src/util.mjs';
import { reg, alice, signedSpend, block } from '../test/helpers.mjs';

const g = genesis(reg),
  previous = Buffer.alloc(32, 7),
  utxo = new Map([
    [outpoint(previous, 0), { pub: alice, amount: 5000000000n, height: 1, coinbase: false }],
  ]);
export const seeds = {
  parsers: [
    encodeBlock(g),
    encodeUndo('11'.repeat(32), '22'.repeat(32), { removed: new Map(), added: new Map(), ids: [] }),
    encodeTx(signedSpend(previous, 5000000000n)),
    Buffer.from('{"t":"addr","addresses":[]}'),
  ],
  tx: [encodeTx(signedSpend(previous, 5000000000n))],
  block: [encodeBlock(block(g))],
  p2p: [
    frame({ t: 'inv', kind: 'b', ids: [] }),
    frame({ t: 'get', kind: 't', ids: ['07'.repeat(32)] }),
    frame({ t: 'sync', locator: [blockid(g).toString('hex')] }),
    frame({ t: 'addr', addresses: ['127.0.0.1:39371'] }),
    frame({
      t: 'hello',
      version: 1,
      network: 3,
      genesis: blockid(g).toString('hex'),
      listen: 39371,
      nonce: '01'.repeat(16),
    }),
    frame(null),
    Buffer.from('43524e3100000002' + '7b7d', 'hex'),
    Buffer.from('43524e31ffffffff', 'hex'),
  ],
};
export function parsers(raw) {
  try {
    const t = decodeTx(raw);
    if (!encodeTx(t).equals(raw)) {
      throw new Error('roundtrip-tx');
    }
  } catch (e) {
    expected(e);
  }
  try {
    const b = decodeBlock(raw);
    if (!encodeBlock(b).equals(raw)) {
      throw new Error('roundtrip-block');
    }
  } catch (e) {
    expected(e);
  }
  try {
    decodeUndo(raw, '11'.repeat(32), '22'.repeat(32));
  } catch (e) {
    expected(e);
  }
  try {
    parseJSON(raw);
  } catch (e) {
    expected(e);
  }
}
export function tx(raw) {
  const t = decodeTx(raw);
  validateTx(reg, t, utxo, 100);
}
export function blockTarget(raw) {
  const b = decodeBlock(raw);
  validateBlock(reg, b, [g], { utxo: new Map(), ids: new Set() }, (1n << 63n) - 1n);
}
export function p2p(raw, handler) {
  const parser = new Framer((v) => handler?.(v));
  // Exercise different packet fragmentation independently from object contents.
  for (let i = 0; i < raw.length; i += 7) {
    parser.feed(raw.subarray(i, i + 7));
  }
}
export function expected(e) {
  if (e.name !== 'RuleError' && !(e instanceof SyntaxError) && e.message !== 'unknown-message') {
    throw e;
  }
}
