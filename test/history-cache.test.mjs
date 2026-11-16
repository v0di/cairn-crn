import path from 'node:path';
import { DatabaseSync } from 'node:sqlite';
import { Chain } from '../src/chain.mjs';
import { Store } from '../src/storage.mjs';
import { encodeBlock, MAX_BLOCK } from '../src/consensus.mjs';
import { block, reg, temp, bob } from './helpers.mjs';
import test from 'node:test';
import assert from 'node:assert/strict';
import { ByteCache } from '../src/cache.mjs';
import { encodeUndo, decodeUndo, MAX_UNDO } from '../src/undo.mjs';
import { stable } from '../src/util.mjs';
import { alice } from './helpers.mjs';

test('history cache enforces byte and entry limits with LRU eviction and oversized bypass', () => {
  const cache = new ByteCache(2, 10);
  assert(cache.set('a', 'first', 4));
  assert(cache.set('b', 'second', 4));
  assert.equal(cache.get('a'), 'first');
  cache.set('c', 'third', 4);
  assert.equal(cache.get('b'), undefined);
  assert.equal(cache.stats().encodedBytes, 8);
  assert.equal(cache.set('huge', 'not cached', 11), false);
  assert.equal(cache.stats().entries, 2);
  cache.set('a', 'replacement', 9);
  assert.equal(cache.get('c'), undefined);
  assert.equal(cache.get('a'), 'replacement');
  assert.throws(() => cache.set('bad', '', -1), /cache-size/);
  cache.clear();
  assert.equal(cache.stats().encodedBytes, 0);
});

test('storage undo is canonical, ancestry-bound and strictly bounded', () => {
  const id = '11'.repeat(32),
    parent = '22'.repeat(32);
  const delta = {
    removed: new Map([[parent + ':0', { pub: alice, amount: 5000n, height: 4, coinbase: true }]]),
    added: new Map([[id + ':1', { pub: alice, amount: 4000n, height: 7, coinbase: false }]]),
    ids: [id],
  };
  const raw = encodeUndo(id, parent, delta);
  const restored = decodeUndo(raw, id, parent);
  assert.deepEqual(restored, delta);
  assert(encodeUndo(id, parent, restored).equals(raw));
  assert.throws(() => decodeUndo(raw, parent, id), /undo-identity/);
  assert.throws(() => decodeUndo(raw.subarray(0, raw.length - 1), id, parent));
  assert.throws(() => decodeUndo(Buffer.alloc(MAX_UNDO + 1), id, parent), /json-size/);
  for (const mutate of [
    (value) => {
      value.format = 2;
    },
    (value) => {
      value.ids = [id, id];
    },
    (value) => {
      value.added[0][2] = '-1';
    },
    (value) => {
      value.added.push(value.added[0]);
    },
    (value) => {
      value.removed = value.added;
    },
    (value) => {
      value.extra = 1;
    },
  ]) {
    const value = JSON.parse(raw);
    mutate(value);
    assert.throws(() => decodeUndo(Buffer.from(stable(value)), id, parent));
  }
});

const tiny = { cacheEntries: 2, bodyCacheBytes: 1, undoCacheBytes: 1 };
test('uncached deep reorg/restart/replay preserve independent supply and locator ancestry', () => {
  const dir = temp('uncached');
  let slow = new Chain(dir, reg, tiny);
  const fast = new Chain(temp('uncached-fork'), reg, tiny);
  try {
    for (let height = 1; height <= 24; height++) {
      slow.add(
        encodeBlock(block(slow.tip.b, { time: reg.genesisTime + 500n + BigInt(height) * 10n })),
      );
    }
    for (let height = 1; height <= 9; height++) {
      fast.add(
        encodeBlock(block(fast.tip.b, { time: reg.genesisTime + BigInt(height), pub: bob })),
      );
    }
    assert(fast.tip.work > slow.tip.work);
    for (const entry of fast.path().slice(1)) {
      slow.add(entry.raw);
    }
    assert.equal(slow.tip.id, fast.tip.id);
    assert.equal(slow.verify().supply, String(9n * 5000000000n));
    assert.deepEqual(Store.snapshot(slow.state), Store.snapshot(fast.state));
    assert.equal(slow.mainPath.length, 10);
    assert.deepEqual(
      slow.after([fast.mainPath[4].id]),
      fast.mainPath.slice(5).map((e) => e.id),
    );
    assert.equal(slow.bodyCache.stats().encodedBytes, 0);
    assert.equal(slow.undoCache.stats().encodedBytes, 0);
    const tip = slow.tip.id;
    slow.close();
    slow = new Chain(dir, reg, tiny);
    assert.equal(slow.tip.id, tip);
    assert.equal(slow.verify().supply, String(9n * 5000000000n));
  } finally {
    slow.close();
    fast.close();
  }
});

test('format1 migration resumes after partial undo population and format2 fails closed on missing/corrupt undo', () => {
  const dir = temp('undo-migration');
  let chain = new Chain(dir, reg, tiny);
  try {
    for (let i = 0; i < 6; i++) {
      chain.add(encodeBlock(block(chain.tip.b)));
    }
    const expected = chain.verify(),
      original = Store.snapshot(chain.state);
    chain.close();
    let db = new DatabaseSync(path.join(dir, 'chain.sqlite'));
    db.exec(
      "UPDATE meta SET value='1' WHERE key='format'; DELETE FROM undo WHERE id IN (SELECT id FROM blocks WHERE height>2)",
    );
    db.close();
    chain = new Chain(dir, reg, tiny);
    assert.equal(chain.store.meta('format'), '2');
    assert.deepEqual(chain.verify(), expected);
    assert.deepEqual(Store.snapshot(chain.state), original);
    chain.close();
    db = new DatabaseSync(path.join(dir, 'chain.sqlite'));
    db.exec('DELETE FROM undo WHERE id IN (SELECT id FROM blocks WHERE height=3)');
    db.close();
    assert.throws(() => new Chain(dir, reg, tiny), /stored-undo-corrupt/);
    chain = new Chain(dir, reg, { ...tiny, reindex: true });
    assert.deepEqual(chain.verify(), expected);
    chain.close();
    db = new DatabaseSync(path.join(dir, 'chain.sqlite'));
    db.exec("UPDATE undo SET raw=x'7b7d' WHERE id IN (SELECT id FROM blocks WHERE height=2)");
    db.close();
    assert.throws(() => new Chain(dir, reg, tiny), /stored-undo-corrupt/);
    chain = new Chain(dir, reg, { ...tiny, reindex: true });
    assert.deepEqual(chain.verify(), expected);
  } finally {
    chain.close();
  }
});

test('runtime disk corruption is a local error, blocks admission, and oversized BLOBs are not returned', () => {
  for (const kind of ['body', 'undo']) {
    const chain = new Chain(temp('runtime-' + kind), reg, tiny);
    try {
      for (let i = 0; i < 4; i++) {
        chain.add(encodeBlock(block(chain.tip.b)));
      }
      const next = encodeBlock(block(chain.tip.b)),
        entry = chain.mainPath[1];
      if (kind === 'body') {
        chain.store.db
          .prepare('UPDATE blocks SET raw=? WHERE id=?')
          .run(Buffer.alloc(MAX_BLOCK + 1), entry.id);
        const row = chain.store.record(entry.id);
        assert.equal(row.raw, null);
        assert.equal(row.size, MAX_BLOCK + 1);
        assert.throws(
          () => entry.raw,
          (e) => e.code === 'local-storage-corrupt' && e.temporary,
        );
      } else {
        chain.store.db.prepare('UPDATE undo SET raw=? WHERE id=?').run(Buffer.from('{}'), entry.id);
        assert.throws(
          () => entry.delta,
          (e) => e.code === 'local-storage-corrupt' && e.temporary,
        );
      }
      assert.throws(
        () => chain.add(next),
        (e) => e.code === 'local-storage-corrupt' && e.temporary,
      );
      assert.equal(chain.tip.header.height, 4);
    } finally {
      chain.close();
    }
  }
});
