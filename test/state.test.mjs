import test from 'node:test';
import assert from 'node:assert/strict';
import { OverlayMap, OverlaySet, forkState, materialize } from '../src/state.mjs';
import { rng } from './helpers.mjs';

test('copy-on-write map/set operations agree with native reference collections and preserve the base', () => {
  const choose = rng(0x53544154),
    base = { utxo: new Map([['original', 7]]), ids: new Set(['original']) };
  let view = forkState(base);
  const reference = { utxo: new Map(base.utxo), ids: new Set(base.ids) };
  for (let i = 0; i < 5000; i++) {
    const key = 'key-' + (choose() % 128);
    if (choose() % 2) {
      view.utxo.set(key, i);
      view.ids.add(key);
      reference.utxo.set(key, i);
      reference.ids.add(key);
    } else {
      assert.equal(view.utxo.delete(key), reference.utxo.delete(key));
      assert.equal(view.ids.delete(key), reference.ids.delete(key));
    }
    assert.equal(view.utxo.size, reference.utxo.size);
    assert.equal(view.ids.size, reference.ids.size);
    if (i % 100 === 0) {
      view = forkState(view);
    }
  }
  assert.deepEqual([...base.utxo], [['original', 7]]);
  assert.deepEqual([...base.ids], ['original']);
  assert.deepEqual([...view.utxo].sort(), [...reference.utxo].sort());
  assert.deepEqual([...view.ids].sort(), [...reference.ids].sort());
  materialize(base, view);
  assert.deepEqual([...base.utxo].sort(), [...reference.utxo].sort());
  assert.deepEqual([...base.ids].sort(), [...reference.ids].sort());
  assert.throws(() => materialize({ utxo: new Map(), ids: new Set() }, view), /base-mismatch/);
});

test('deep overlays avoid recursive lookup and preserve tombstones, undefined map values and set membership', () => {
  let map = new OverlayMap(
    new Map([
      ['removed', 1],
      ['undefined', undefined],
    ]),
  );
  let set = new OverlaySet(new Set(['removed']));
  map.delete('removed');
  set.delete('removed');
  for (let i = 0; i < 3000; i++) {
    map = new OverlayMap(map);
    set = new OverlaySet(set);
  }
  assert.equal(map.has('removed'), false);
  assert.equal(set.has('removed'), false);
  assert.equal(map.has('undefined'), true);
  assert.equal(map.get('undefined'), undefined);
  assert.deepEqual([...map], [['undefined', undefined]]);
  assert.deepEqual([...set], []);
});
