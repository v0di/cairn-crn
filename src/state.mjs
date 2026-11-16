// Internal copy-on-write views. Validation never changes its base state.
const DELETED = Symbol('deleted');

export class OverlayMap {
  constructor(base) {
    this.base = base;
    this.local = new Map();
    this.count = base.size;
  }
  get size() {
    return this.count;
  }
  get(key) {
    let view = this;
    while (view instanceof OverlayMap) {
      if (view.local.has(key)) {
        const value = view.local.get(key);
        return value === DELETED ? undefined : value;
      }
      view = view.base;
    }
    return view.get(key);
  }
  has(key) {
    let view = this;
    while (view instanceof OverlayMap) {
      if (view.local.has(key)) {
        return view.local.get(key) !== DELETED;
      }
      view = view.base;
    }
    return view.has(key);
  }
  set(key, value) {
    if (!this.has(key)) {
      this.count++;
    }
    this.local.set(key, value);
    return this;
  }
  delete(key) {
    const present = this.has(key);
    if (present) {
      this.count--;
    }
    this.local.set(key, DELETED);
    return present;
  }
  patch() {
    const layers = [];
    let base = this;
    while (base instanceof OverlayMap) {
      layers.push(base.local);
      base = base.base;
    }
    const updates = new Map();
    for (const layer of layers.reverse()) {
      for (const [key, value] of layer) {
        updates.set(key, value);
      }
    }
    return { base, updates };
  }
  *entries() {
    const { base, updates } = this.patch();
    for (const [key, value] of base) {
      if (!updates.has(key)) {
        yield [key, value];
      }
    }
    for (const [key, value] of updates) {
      if (value !== DELETED) {
        yield [key, value];
      }
    }
  }
  *keys() {
    for (const [key] of this.entries()) {
      yield key;
    }
  }
  *values() {
    for (const [, value] of this.entries()) {
      yield value;
    }
  }
  [Symbol.iterator]() {
    return this.entries();
  }
  applyTo(target) {
    const { base, updates } = this.patch();
    if (base !== target) {
      throw new Error('state-base-mismatch');
    }
    for (const [key, value] of updates) {
      if (value === DELETED) {
        target.delete(key);
      } else {
        target.set(key, value);
      }
    }
  }
}
export class OverlaySet {
  constructor(base) {
    this.base = base;
    this.local = new Map();
    this.count = base.size;
  }
  get size() {
    return this.count;
  }
  has(key) {
    let view = this;
    while (view instanceof OverlaySet) {
      if (view.local.has(key)) {
        return view.local.get(key);
      }
      view = view.base;
    }
    return view.has(key);
  }
  add(key) {
    if (!this.has(key)) {
      this.count++;
    }
    this.local.set(key, true);
    return this;
  }
  delete(key) {
    const present = this.has(key);
    if (present) {
      this.count--;
    }
    this.local.set(key, false);
    return present;
  }
  patch() {
    const layers = [];
    let base = this;
    while (base instanceof OverlaySet) {
      layers.push(base.local);
      base = base.base;
    }
    const updates = new Map();
    for (const layer of layers.reverse()) {
      for (const [key, present] of layer) {
        updates.set(key, present);
      }
    }
    return { base, updates };
  }
  *values() {
    const { base, updates } = this.patch();
    for (const key of base) {
      if (!updates.has(key)) {
        yield key;
      }
    }
    for (const [key, present] of updates) {
      if (present) {
        yield key;
      }
    }
  }
  keys() {
    return this.values();
  }
  *entries() {
    for (const key of this.values()) {
      yield [key, key];
    }
  }
  [Symbol.iterator]() {
    return this.values();
  }
  applyTo(target) {
    const { base, updates } = this.patch();
    if (base !== target) {
      throw new Error('state-base-mismatch');
    }
    for (const [key, present] of updates) {
      if (present) {
        target.add(key);
      } else {
        target.delete(key);
      }
    }
  }
}
export const forkState = (state) => ({
  utxo: new OverlayMap(state.utxo),
  ids: new OverlaySet(state.ids),
});
export function assertStateBase(base, validated) {
  if (validated === base) {
    return;
  }
  if (!(validated.utxo instanceof OverlayMap) || !(validated.ids instanceof OverlaySet)) {
    throw new Error('state-overlay-required');
  }
  if (validated.utxo.patch().base !== base.utxo || validated.ids.patch().base !== base.ids) {
    throw new Error('state-base-mismatch');
  }
}
export function materialize(base, validated) {
  assertStateBase(base, validated);
  if (validated === base) {
    return base;
  }
  validated.utxo.applyTo(base.utxo);
  validated.ids.applyTo(base.ids);
  return base;
}
export function changedCoins(value, base) {
  if (!(value instanceof OverlayMap)) {
    return null;
  }
  const patch = value.patch();
  if (patch.base !== base) {
    throw new Error('state-base-mismatch');
  }
  return [...patch.updates].map(([key, output]) => [key, output === DELETED ? null : output]);
}
