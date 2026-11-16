import test from 'node:test';
import assert from 'node:assert/strict';
import { Chain } from '../src/chain.mjs';
import {
  encodeBlock,
  genesis,
  validateBlock,
  txid,
  coinbase,
  validateTx,
  applyTx,
  pow,
} from '../src/consensus.mjs';
import { temp, reg, alice, bob, bobSeed, block, signedSpend } from './helpers.mjs';

test('ordered intra-block spends, duplicate transactions, zero coinbase and caller rollback', () => {
  const g = genesis(reg),
    ancestors = [g];
  let state = { utxo: new Map(), ids: new Set() };
  for (let i = 0; i < 4; i++) {
    const b = block(ancestors.at(-1));
    state = validateBlock(reg, b, ancestors, state, b.header.time);
    ancestors.push(b);
  }
  const parentSpend = signedSpend(txid(ancestors[1].txs[0]), 5000000000n);
  const childSpend = signedSpend(txid(parentSpend), 4999999000n, {
    pub: bob,
    seed: bobSeed,
    destination: alice,
  });
  const valid = block(ancestors.at(-1), { txs: [parentSpend, childSpend], reward: 5000002000n });
  const accepted = validateBlock(reg, valid, ancestors, state, valid.header.time);
  assert.equal(
    [...accepted.utxo.values()].reduce((n, o) => n + o.amount, 0n),
    25000000000n,
  );
  const reversed = block(ancestors.at(-1), { txs: [childSpend, parentSpend], reward: 5000002000n });
  assert.throws(
    () => validateBlock(reg, reversed, ancestors, state, reversed.header.time),
    /missing-input/,
  );
  const duplicate = block(ancestors.at(-1), {
    txs: [parentSpend, parentSpend],
    reward: 5000002000n,
  });
  assert.throws(
    () => validateBlock(reg, duplicate, ancestors, state, duplicate.header.time),
    /duplicate-tx/,
  );
  const zero = coinbase(reg, 6930001, alice, 0n);
  const empty = new Map();
  validateTx(reg, zero, empty, 6930001, true);
  applyTx(zero, empty, 6930001);
  assert.equal(empty.size, 0);
  assert.equal(state.utxo.size, 4);
});

test('invalid side-fork PoW fails before state replay; admitted bytes are owned and stored corruption detected', () => {
  const c = new Chain(temp('cheap-header'), reg);
  try {
    const g = c.tip.b,
      raw = encodeBlock(block(g));
    c.add(raw);
    raw.fill(0);
    assert.equal(c.verify().height, 1);
    const invalid = block(g, { pub: bob });
    while (pow(invalid)) {
      invalid.header.nonce++;
    }
    const replay = c.replay;
    c.replay = () => {
      throw new Error('expensive-replay-must-not-run');
    };
    assert.throws(() => c.add(encodeBlock(invalid)), /pow/);
    c.replay = replay;
    c.store.db.exec("UPDATE blocks SET work='0' WHERE height=1");
    assert.throws(() => c.verify(), /index-corrupt/);
  } finally {
    c.close();
  }
});
test('failed reorganisation transaction retains incumbent across restart and succeeds on retry', () => {
  const dir = temp('reorg-fault');
  let c = new Chain(dir, reg);
  const other = new Chain(temp('reorg-fault-other'), reg);
  try {
    c.add(encodeBlock(block(c.tip.b, { pub: alice })));
    other.add(encodeBlock(block(other.tip.b, { pub: bob })));
    c.add(other.tip.raw);
    const winning = block(other.tip.b, { pub: bob }),
      raw = encodeBlock(winning),
      previous = c.verify();
    process.env.CAIRN_FAULT = 'before-commit';
    try {
      assert.throws(() => c.add(raw), /injected/);
    } finally {
      delete process.env.CAIRN_FAULT;
    }
    assert.deepEqual(c.verify(), previous);
    c.close();
    c = new Chain(dir, reg);
    assert.deepEqual(c.verify(), previous);
    c.add(raw);
    assert.equal(c.tip.b.header.height, 2);
    assert.equal(c.verify().supply, '10000000000');
  } finally {
    c.close();
    other.close();
  }
});
