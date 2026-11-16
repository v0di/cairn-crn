import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import { createHash } from 'node:crypto';
import { Writer, Reader } from '../src/codec.mjs';
import {
  NETWORKS,
  genesis,
  blockid,
  encodeBlock,
  decodeBlock,
  encodeTx,
  decodeTx,
  signatureMessage,
  txid,
  merkle,
  asert,
  work,
  subsidy,
  MAX_MONEY,
  validateTx,
  applyTx,
  validateBlock,
  outpoint,
} from '../src/consensus.mjs';
import {
  hash,
  rawSHA256,
  signMessage,
  verifyMessage,
  address,
  decodeAddress,
  canonicalPoint,
} from '../src/crypto.mjs';
import { hex, stable, parseJSON } from '../src/util.mjs';
import { aliceSeed, alice, bob, reg, block, signedSpend, cloneTx, rng } from './helpers.mjs';

test('RFC8032 Ed25519 vector 1, canonical signatures, SHA256 known answer', () => {
  assert.equal(hex(alice), 'd75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a');
  const sig = signMessage(aliceSeed, Buffer.alloc(0));
  assert.equal(
    hex(sig),
    'e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e065224901555fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b',
  );
  assert(verifyMessage(alice, Buffer.alloc(0), sig));
  sig[63] |= 128;
  assert(!verifyMessage(alice, Buffer.alloc(0), sig));
  assert(!canonicalPoint(Buffer.alloc(32)));
  assert(!verifyMessage(Buffer.alloc(32), Buffer.alloc(0), Buffer.alloc(64)));
  assert.equal(
    hex(rawSHA256(Buffer.from('abc'))),
    'ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad',
  );
});
test('codec integer boundaries, truncation, noncanonical and unsupported encodings', () => {
  const b = new Writer()
    .int(65535, 2)
    .int((1n << 64n) - 1n, 8)
    .done();
  const r = new Reader(b);
  assert.equal(r.int(2), 65535n);
  assert.equal(r.int(8), (1n << 64n) - 1n);
  r.end();
  assert.throws(() => new Writer().int(-1n, 8));
  assert.throws(() => new Writer().int(256, 1));
  assert.throws(() => r.bytes(1));
  const raw = encodeBlock(genesis(reg));
  for (let i = 0; i < raw.length; i++) {
    assert.throws(() => decodeBlock(raw.subarray(0, i)));
  }
  assert.throws(() => decodeBlock(Buffer.concat([raw, Buffer.from([0])])));
  const unknown = Buffer.from(raw);
  unknown[1] = 2;
  assert.throws(() => decodeBlock(unknown));
  assert.throws(() => decodeBlock(Buffer.alloc(1048577)));
  const count = Buffer.from(raw);
  count.writeUInt16BE(1025, 122);
  assert.throws(() => decodeBlock(count));
  assert.throws(() => parseJSON(Buffer.from('{"a":1,"a":1}')));
  assert.throws(() => parseJSON(Buffer.from('[[[[[[[[[0]]]]]]]]]')));
  assert.throws(() => parseJSON(Buffer.from('{ "a":1}')));
  assert.throws(() => parseJSON(Buffer.from([34, 255, 34])), /invalid-utf8/);
});
test('committed genesis identities, addresses and ASERT vectors', () => {
  const vectors = JSON.parse(fs.readFileSync('test/vectors.json'));
  for (const net of Object.values(NETWORKS)) {
    const g = genesis(net),
      v = vectors.genesis[net.name];
    assert.equal(hex(blockid(g)), v.id);
    assert.equal(String(g.header.nonce), v.nonce);
    assert.equal(hex(encodeBlock(g)), v.raw);
    assert.equal(g.txs.length, 0);
    assert(decodeAddress(net, address(net, alice)).equals(alice));
    assert.throws(() => decodeAddress(net, address(net, alice).toUpperCase()));
    for (const other of Object.values(NETWORKS).filter((n) => n !== net)) {
      assert.throws(() => decodeAddress(other, address(net, alice)));
    }
  }
  for (const v of vectors.asert) {
    assert.equal(asert(reg, v.height, BigInt(v.time)).toString(16), v.target);
  }
  assert.equal(work((1n << 252n) - 1n), 16n);
  assert.equal(work((1n << 255n) - 1n), 2n);
  assert.throws(() => work(0n));
});
test('independent emission oracle and all halving boundaries', () => {
  let supply = 0n,
    reward = 5000000000n;
  for (let era = 0; era < 33; era++) {
    supply += reward * 210000n;
    assert.equal(subsidy(era * 210000 + 1), reward);
    assert.equal(subsidy((era + 1) * 210000), reward);
    reward /= 2n;
  }
  assert.equal(supply, MAX_MONEY);
  assert.equal(supply, 2099999997690000n);
  assert.equal(subsidy(0), 0n);
  assert.equal(subsidy(6930001), 0n);
  assert.equal(subsidy(0xffffffff), 0n);
});
test('independent unsigned transaction bytes and signature authorisation', () => {
  const t = signedSpend(Buffer.alloc(32, 9), 5000000000n);
  // Separately encoded fixture: explicit sizes and offsets, not the production Writer.
  const raw = Buffer.alloc(23 + 132 + 40);
  let at = 0;
  raw.writeUInt16BE(1, at);
  at += 2;
  raw.writeUInt32BE(3, at);
  at += 4;
  raw[at++] = 0;
  raw.writeUInt32BE(0, at);
  at += 4;
  raw.writeBigUInt64BE(0n, at);
  at += 8;
  raw.writeUInt16BE(1, at);
  at += 2;
  Buffer.alloc(32, 9).copy(raw, at);
  at += 32;
  raw.writeUInt32BE(0, at);
  at += 4;
  alice.copy(raw, at);
  at += 32;
  at += 64;
  raw.writeUInt16BE(1, at);
  at += 2;
  raw.writeBigUInt64BE(4999999000n, at);
  at += 8;
  bob.copy(raw, at);
  assert(encodeTx(t, true).equals(raw));
  const reference = createHash('sha256')
    .update(Buffer.from('CAIRN/1/signature\0'))
    .update(raw)
    .update(Buffer.alloc(4))
    .digest();
  assert(signatureMessage(t, 0).equals(reference));
  assert(verifyMessage(alice, reference, t.inputs[0].sig));
  for (const mutate of [
    (x) => x.network++,
    (x) => x.outputs[0].amount--,
    (x) => x.inputs[0].index++,
    (x) => (x.outputs[0].pub = alice),
    (x) => x.extra++,
    (x) => x.version++,
  ]) {
    const copy = cloneTx(t);
    mutate(copy);
    assert(!verifyMessage(alice, signatureMessage(copy, 0), copy.inputs[0].sig));
  }
});
test('Merkle commits count, tree shape, order and domain', () => {
  const a = signedSpend(Buffer.alloc(32, 1), 12345n),
    b = signedSpend(Buffer.alloc(32, 2), 12345n);
  assert(!merkle([a, b]).equals(merkle([b, a])));
  assert(!merkle([a, b]).equals(merkle([a, b, b])));
  const emptyCount = Buffer.alloc(4);
  assert(merkle([]).equals(hash('merkle', Buffer.concat([emptyCount, hash('empty')]))));
  assert(!hash('tx', Buffer.from('x')).equals(hash('block', Buffer.from('x'))));
});
test('property: canonical roundtrip, monetary conservation and authorised spending against map oracle', () => {
  const random = rng();
  for (let k = 0; k < 300; k++) {
    const amount = BigInt(10000 + random()),
      fee = BigInt(1 + (random() % 1000)),
      previous = rawSHA256(Buffer.from(String(k)));
    const t = signedSpend(previous, amount, { fee });
    const raw = encodeTx(t);
    assert(encodeTx(decodeTx(raw)).equals(raw));
    assert(txid(t).equals(txid(decodeTx(raw))));
    const utxo = new Map([
      [outpoint(previous, 0), { amount, pub: alice, height: 1, coinbase: false }],
    ]);
    const original = [...utxo].map(([point, o]) => [point, { ...o }]);
    assert.equal(validateTx(reg, t, utxo, 10).fee, fee);
    applyTx(t, utxo, 10);
    assert.equal(
      [...utxo.values()].reduce((n, x) => n + x.amount, 0n),
      amount - fee,
    );
    assert(!utxo.has(outpoint(previous, 0)));
    assert.equal(utxo.size, 1);
    assert.throws(() => validateTx(reg, t, utxo, 10));
    // Independently reverse this one-input transition, then compare exact state.
    utxo.delete(outpoint(txid(t), 0));
    utxo.set(original[0][0], original[0][1]);
    assert.deepEqual([...utxo], original);
  }
});
test('invalid signatures, ownership, duplicate/missing/immature inputs, overflow, targets and reward', () => {
  const previous = Buffer.alloc(32, 1),
    base = signedSpend(previous, 10000n);
  const state = new Map([
    [outpoint(previous, 0), { amount: 10000n, pub: alice, height: 1, coinbase: true }],
  ]);
  assert.throws(() => validateTx(reg, base, state, 3), /immature/);
  assert.equal(validateTx(reg, base, state, 4).fee, 1000n);
  for (const mutate of [
    (t) => t.inputs.push(t.inputs[0]),
    (t) => (t.inputs[0].sig[0] ^= 1),
    (t) => (t.inputs[0].pub = bob),
    (t) => (t.outputs[0].amount = MAX_MONEY + 1n),
    (t) => (t.outputs[0].amount = 10001n),
    (t) => (t.outputs[0].amount = 0n),
    (t) => (t.height = 1),
  ]) {
    const t = cloneTx(base);
    mutate(t);
    assert.throws(() => validateTx(reg, t, state, 4));
  }
  const g = genesis(reg),
    empty = { utxo: new Map(), ids: new Set() };
  const valid = block(g);
  assert.equal(validateBlock(reg, valid, [g], empty, valid.header.time).utxo.size, 1);
  const badReward = block(g, { reward: 5000000001n });
  assert.throws(() => validateBlock(reg, badReward, [g], empty, badReward.header.time), /reward/);
  const wrong = block(g);
  wrong.header.target++;
  assert.throws(() => validateBlock(reg, wrong, [g], empty, wrong.header.time), /difficulty/);
  assert.throws(
    () => validateBlock(reg, valid, [g], empty, g.header.time - 121n),
    (e) => e.temporary && e.code === 'future',
  );
  assert.equal(stable({ z: 1, a: 2 }), '{"a":2,"z":1}');
});
