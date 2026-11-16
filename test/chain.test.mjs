import test from 'node:test';
import { createHash } from 'node:crypto';
import assert from 'node:assert/strict';
import { DatabaseSync } from 'node:sqlite';
import path from 'node:path';
import { Chain } from '../src/chain.mjs';
import { Store } from '../src/storage.mjs';
import { Mempool } from '../src/mempool.mjs';
import { encodeBlock, encodeTx, txid, merkle, asert, work } from '../src/consensus.mjs';
import { solve } from '../src/mining.mjs';
import { hex } from '../src/util.mjs';
import { block, reg, temp, alice, bob, bobSeed, signedSpend, clone, rng } from './helpers.mjs';

test('durable issuance, maturity, signed fee, no duplicate spend; restart replay equals independent balance oracle', () => {
  const dir = temp('ledger');
  let c = new Chain(dir, reg);
  const pool = new Mempool(c);
  try {
    for (let i = 0; i < 4; i++) {
      c.add(encodeBlock(block(c.tip.b)));
    }
    const source = c.path()[1].b.txs[0],
      t = signedSpend(txid(source), 5000000000n);
    const id = pool.add(t);
    assert.equal(pool.txs.size, 1);
    const competing = signedSpend(txid(source), 5000000000n, { fee: 2000n });
    assert.throws(() => pool.add(competing), /conflict/);
    c.add(encodeBlock(block(c.tip.b, { txs: [t], reward: 5000001000n })));
    assert.equal(pool.txs.size, 0);
    assert(c.state.ids.has(id));
    assert.throws(() => pool.add(t), /confirmed/);
    const summary = c.verify();
    assert.equal(summary.supply, String(5n * 5000000000n));
    assert.equal(
      [...c.state.utxo.values()]
        .filter((o) => o.pub.equals(bob))
        .reduce((n, o) => n + o.amount, 0n),
      4999999000n,
    );
    const before = Store.snapshot(c.state);
    c.close();
    c = new Chain(dir, reg);
    assert.deepEqual(Store.snapshot(c.state), before);
    assert.deepEqual(c.verify(), summary);
  } finally {
    c.close();
  }
});
test('shorter, harder valid fork wins; equal work retains incumbent; reorg equals replay from genesis', () => {
  const a = new Chain(temp('slow'), reg),
    b = new Chain(temp('fast'), reg);
  try {
    const g = reg.genesisTime;
    for (let i = 1; i <= 20; i++) {
      a.add(encodeBlock(block(a.tip.b, { time: g + 500n + BigInt(i) * 10n })));
    }
    for (let i = 1; i <= 8; i++) {
      b.add(encodeBlock(block(b.tip.b, { time: g + BigInt(i), pub: bob })));
    }
    assert.equal(a.tip.b.header.height, 20);
    assert(b.tip.work > a.tip.work);
    for (const e of b.path().slice(1)) {
      a.add(e.raw);
    }
    assert.equal(a.tip.id, b.tip.id);
    assert.equal(a.tip.b.header.height, 8);
    assert.deepEqual(Store.snapshot(a.state), Store.snapshot(b.replay()));
    const c = new Chain(temp('equal'), reg);
    try {
      const first = block(c.tip.b),
        other = block(c.tip.b, { pub: bob });
      c.add(encodeBlock(first));
      const before = c.tip.id;
      c.add(encodeBlock(other));
      assert.equal(c.tip.id, before);
    } finally {
      c.close();
    }
  } finally {
    a.close();
    b.close();
  }
});
test('reorg reconsiders disconnected transactions and removes conflicts; wallet history follows chain', () => {
  const a = new Chain(temp('reorg-a'), reg),
    b = new Chain(temp('reorg-b'), reg);
  const pool = new Mempool(a);
  try {
    for (let i = 0; i < 4; i++) {
      const raw = encodeBlock(block(a.tip.b));
      a.add(raw);
      b.add(raw);
    }
    const t = signedSpend(txid(a.path()[1].b.txs[0]), 5000000000n);
    const id = pool.add(t);
    a.add(encodeBlock(block(a.tip.b, { txs: [t], reward: 5000001000n })));
    assert(!pool.txs.has(id));
    for (let i = 0; i < 3; i++) {
      b.add(encodeBlock(block(b.tip.b, { pub: bob })));
    }
    for (const e of b.path().slice(5)) {
      a.add(e.raw);
    }
    assert(pool.txs.has(id));
    assert.equal(a.txHistory(bob).filter((x) => x.txid === id).length, 0);
    a.add(encodeBlock(block(a.tip.b, { txs: [t], reward: 5000001000n })));
    assert(!pool.txs.has(id));
    assert.equal(a.txHistory(bob).find((x) => x.txid === id).confirmations, 1);
  } finally {
    a.close();
    b.close();
  }
});
test('atomic failure, lock contention, corruption detection and reindex repair', () => {
  const dir = temp('atomic');
  let c = new Chain(dir, reg);
  assert.throws(() => new Chain(dir, reg), /locked/);
  const before = c.verify(),
    raw = encodeBlock(block(c.tip.b));
  process.env.CAIRN_FAULT = 'before-commit';
  try {
    assert.throws(() => c.add(raw), /injected/);
  } finally {
    delete process.env.CAIRN_FAULT;
  }
  assert.deepEqual(c.verify(), before);
  c.add(raw);
  c.close();
  const db = new DatabaseSync(path.join(dir, 'chain.sqlite'));
  db.exec("UPDATE utxo SET amount='7'");
  db.close();
  assert.throws(() => new Chain(dir, reg), /utxo-corrupt/);
  c = new Chain(dir, reg, { reindex: true });
  assert.equal(c.verify().supply, '5000000000');
  c.close();
  const corrupt = new DatabaseSync(path.join(dir, 'chain.sqlite'));
  corrupt.exec("UPDATE blocks SET work='999' WHERE height=1");
  corrupt.close();
  assert.throws(() => new Chain(dir, reg), /work-corrupt/);
  c = new Chain(dir, reg, { reindex: true });
  assert.equal(c.verify().supply, '5000000000');
  c.close();
});
test('temporary future/orphan retry, capacity is local; invalid block leaves state untouched', () => {
  const c = new Chain(temp('future'), reg);
  try {
    const clock = reg.genesisTime + 10000n;
    const b = block(c.tip.b, { time: clock + 121n });
    const raw = encodeBlock(b);
    assert.throws(
      () => c.add(raw, clock),
      (e) => e.temporary,
    );
    assert.equal(c.future.size, 1);
    c.reconsider(clock + 1n);
    assert.equal(c.tip.b.header.height, 1);
    assert.equal(c.future.size, 0);
    const parent = block(c.tip.b),
      child = block(parent);
    assert.throws(
      () => c.add(encodeBlock(child), child.header.time),
      (e) => e.code === 'orphan',
    );
    c.add(encodeBlock(parent), parent.header.time);
    c.reconsider(child.header.time);
    assert.equal(c.tip.b.header.height, 3);
    const bad = clone(block(c.tip.b));
    bad.txs[0].outputs[0].amount++;
    bad.header.merkle = merkle(bad.txs);
    solve(bad);
    const before = c.verify();
    assert.throws(() => c.add(encodeBlock(bad), bad.header.time), /reward/);
    assert.deepEqual(c.verify(), before);
    c.maxBlocks = c.entries.size;
    assert.throws(() => c.add(encodeBlock(block(c.tip.b)), c.tip.b.header.time + 10n), /capacity/);
  } finally {
    c.close();
  }
});
test('model generated fork sequences: conservation, determinism, rollback/replay equivalence', () => {
  const a = new Chain(temp('model-a'), reg),
    b = new Chain(temp('model-b'), reg),
    random = rng(5487);
  try {
    const all = [];
    let expectedCoins = 0n;
    for (let i = 0; i < 60; i++) {
      const parent =
        i % 5 === 0 && all.length ? a.entries.get(all[random() % all.length]).b : a.tip.b;
      const candidate = block(parent, {
        time: parent.header.time + BigInt(1 + (random() % 20)),
        pub: random() % 2 ? alice : bob,
      });
      const raw = encodeBlock(candidate);
      a.add(raw);
      b.add(raw);
      all.push(hex(blockidLocal(candidate)));
      assert.equal(a.tip.id, b.tip.id);
      assert.deepEqual(Store.snapshot(a.state), Store.snapshot(b.state));
      expectedCoins = BigInt(a.tip.b.header.height) * 5000000000n;
      assert.equal(a.verify().supply, String(expectedCoins));
      assert.deepEqual(Store.snapshot(a.state), Store.snapshot(a.replay()));
    }
  } finally {
    a.close();
    b.close();
  }
});
// Explicit helper avoids confusing transaction and block IDs in generated tests.
import { blockid as blockidLocal } from '../src/consensus.mjs';

test('ASERT independently expressed integer oracle including negative truncation and clamps', () => {
  function oracle(height, seconds) {
    const numerator = (seconds - reg.genesisTime - BigInt(height) * 10n) * 65536n;
    const exp = numerator < 0n ? -(-numerator / 60n) : numerator / 60n;
    let whole = exp / 65536n;
    if (exp < 0n && exp % 65536n !== 0n) {
      whole--;
    }
    const fraction = exp - whole * 65536n;
    const polynomial =
      ((5127n * fraction + 971821376n) * fraction + 195766423245049n) * fraction + 140737488355328n;
    let result = reg.initial * (65536n + polynomial / 281474976710656n);
    if (whole < 0n) {
      result /= 2n ** -whole;
    } else {
      result *= 2n ** whole;
    }
    result /= 65536n;
    return result < 1n ? 1n : result > reg.limit ? reg.limit : result;
  }
  const random = rng(1981);
  for (let i = 0; i < 2000; i++) {
    const h = random() % 1000,
      t = reg.genesisTime + BigInt(random() % 20000);
    assert.equal(asert(reg, h, t), oracle(h, t));
  }
  assert.equal(asert(reg, 6, reg.genesisTime + 120n), reg.initial * 2n);
  assert.equal(asert(reg, 6, reg.genesisTime), reg.initial / 2n);
  assert.equal(work(asert(reg, 6, reg.genesisTime)), 32n);
});

test('validated branch undo/reapply agrees with a separate monetary/outpoint model across restart', () => {
  const dir = temp('m14-undo-model');
  let chain = new Chain(dir, reg);
  const models = new Map([[chain.tip.id, { utxo: new Map(), ids: new Set() }]]);
  const choose = rng(0x4d3134);
  const referenceID = (transaction) =>
    createHash('sha256')
      .update('CAIRN/1/tx\0', 'ascii')
      .update(encodeTx(transaction))
      .digest('hex');
  const snapshot = (state) =>
    [...state.utxo]
      .map(([point, value]) => [
        point,
        value.pub.toString('hex'),
        String(value.amount),
        value.height,
        value.coinbase,
      ])
      .sort((a, b) => a[0].localeCompare(b[0]));
  try {
    for (let n = 0; n < 160; n++) {
      const entries = [...chain.entries.values()];
      const parent = n % 3 ? chain.tip : entries[choose() % entries.length];
      const before = models.get(parent.id);
      const height = parent.b.header.height + 1;
      const source = [...before.utxo].find(
        ([, value]) => value.pub.equals(alice) && height - value.height >= reg.maturity,
      );
      const txs =
        n % 4 === 0 && source
          ? [
              signedSpend(Buffer.from(source[0].split(':')[0], 'hex'), source[1].amount, {
                index: Number(source[0].split(':')[1]),
              }),
            ]
          : [];
      const candidate = block(parent.b, {
        time: reg.genesisTime + 500n + BigInt(height) * reg.interval,
        txs,
        reward: 5000000000n + BigInt(txs.length) * 1000n,
      });
      const model = { utxo: new Map(before.utxo), ids: new Set(before.ids) };
      let fees = 0n;
      for (const transaction of candidate.txs.slice(1)) {
        let incoming = 0n;
        for (const input of transaction.inputs) {
          const point = input.txid.toString('hex') + ':' + input.index;
          assert(model.utxo.has(point));
          incoming += model.utxo.get(point).amount;
          model.utxo.delete(point);
        }
        fees += incoming - transaction.outputs.reduce((sum, value) => sum + value.amount, 0n);
      }
      assert.equal(candidate.txs[0].outputs[0].amount, 5000000000n + fees);
      for (const transaction of candidate.txs) {
        const id = referenceID(transaction);
        assert(!model.ids.has(id));
        model.ids.add(id);
        transaction.outputs.forEach((value, index) => {
          if (value.amount) {
            model.utxo.set(id + ':' + index, {
              ...value,
              height,
              coinbase: transaction.kind === 1,
            });
          }
        });
      }
      const accepted = chain.add(encodeBlock(candidate));
      models.set(accepted.id, model);
      assert.deepEqual(snapshot(chain.stateAt(accepted.id)), snapshot(model));
      assert.deepEqual([...chain.stateAt(accepted.id).ids].sort(), [...model.ids].sort());
      assert.deepEqual(snapshot(chain.state), snapshot(models.get(chain.tip.id)));
      assert.equal(
        [...model.utxo.values()].reduce((sum, value) => sum + value.amount, 0n),
        BigInt(height) * 5000000000n,
      );
    }
    const tip = chain.tip.id;
    chain.close();
    chain = new Chain(dir, reg);
    assert.equal(chain.tip.id, tip);
    for (const [id, model] of models) {
      assert.deepEqual(snapshot(chain.stateAt(id)), snapshot(model));
      assert.deepEqual([...chain.stateAt(id).ids].sort(), [...model.ids].sort());
    }
    assert.equal(chain.verify().height, chain.tip.b.header.height);
  } finally {
    chain.close();
  }
});

test('intra-block spends roll back completely and an interrupted winning reorg is atomic', () => {
  const dir = temp('m14-intrablock-reorg');
  let chain = new Chain(dir, reg);
  try {
    for (let i = 0; i < 4; i++) {
      chain.add(encodeBlock(block(chain.tip.b)));
    }
    const forkPoint = chain.tip;
    const before = Store.snapshot(chain.state);
    const parent = signedSpend(txid(chain.path()[1].b.txs[0]), 5000000000n);
    const child = signedSpend(txid(parent), 4999999000n, {
      seed: bobSeed,
      pub: bob,
      destination: alice,
      fee: 2000n,
    });
    const oldTip = chain.add(
      encodeBlock(block(chain.tip.b, { txs: [parent, child], reward: 5000003000n })),
    ).id;
    assert.deepEqual(Store.snapshot(chain.stateAt(forkPoint.id)), before);
    const other = block(forkPoint.b, { pub: bob });
    chain.add(encodeBlock(other));
    const winning = block(other, { pub: bob });
    const snapshot = Store.snapshot(chain.state);
    const previousFault = process.env.CAIRN_FAULT;
    try {
      process.env.CAIRN_FAULT = 'before-commit';
      assert.throws(() => chain.add(encodeBlock(winning)), /injected-before-commit/);
    } finally {
      if (previousFault === undefined) {
        delete process.env.CAIRN_FAULT;
      } else {
        process.env.CAIRN_FAULT = previousFault;
      }
    }
    assert.equal(chain.tip.id, oldTip);
    assert.equal(chain.store.meta('tip'), oldTip);
    assert.deepEqual(Store.snapshot(chain.state), snapshot);
    chain.close();
    chain = new Chain(dir, reg);
    assert.equal(chain.tip.id, oldTip);
    chain.add(encodeBlock(winning));
    assert(!chain.state.ids.has(hex(txid(parent))));
    assert(!chain.state.ids.has(hex(txid(child))));
    assert.deepEqual(Store.snapshot(chain.stateAt(oldTip)), snapshot);
    assert.deepEqual(Store.snapshot(chain.state), Store.snapshot(chain.replay()));
    assert.equal(chain.verify().supply, '30000000000');
  } finally {
    chain.close();
  }
});
