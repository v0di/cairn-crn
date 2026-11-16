import { resourceLimits } from './resources.mjs';
import { createHash } from 'node:crypto';
import { ByteCache } from './cache.mjs';
import { encodeUndo, decodeUndo } from './undo.mjs';
import { forkState, materialize, assertStateBase } from './state.mjs';
import { EventEmitter } from 'node:events';
import { Store } from './storage.mjs';
import {
  genesis,
  encodeBlock,
  decodeBlock,
  blockid,
  validateBlock,
  validateHeader,
  pow,
  work,
  txid,
  decodeTx,
  outpoint,
} from './consensus.mjs';
import { need, hex, now, RuleError } from './util.mjs';

// Derived only from fully validated transitions, never from peer metadata.
function changes(before, after, block) {
  const removed = new Map(),
    added = new Map(),
    ids = [];
  for (const transaction of block.txs) {
    const id = hex(txid(transaction));
    ids.push(id);
    for (const input of transaction.inputs) {
      const point = outpoint(input.txid, input.index);
      if (added.has(point)) {
        added.delete(point);
      } else {
        need(before.utxo.has(point), 'undo-input');
        removed.set(point, before.utxo.get(point));
      }
    }
    transaction.outputs.forEach((output, index) => {
      if (output.amount > 0n) {
        const point = id + ':' + index;
        added.set(point, after.utxo.get(point));
      }
    });
  }
  need([...added.values()].every(Boolean), 'undo-output');
  return { removed, added, ids };
}
export class Chain extends EventEmitter {
  constructor(dir, net, options = {}) {
    super();
    const { reindex = false } = options;
    this.limits = resourceLimits(options);
    const { maxBlocks, maxBytes, cacheEntries, bodyCacheBytes, undoCacheBytes } = this.limits;
    this.net = net;
    this.maxBlocks = maxBlocks;
    this.maxBytes = maxBytes;
    this.entries = new Map();
    this.bodyCache = new ByteCache(cacheEntries, bodyCacheBytes);
    this.undoCache = new ByteCache(cacheEntries, undoCacheBytes);
    this.future = new Map();
    this.orphans = new Map();
    this.totalBytes = 0;
    this.store = new Store(dir, net, this.limits);
    try {
      const g = genesis(net),
        raw = encodeBlock(g),
        id = hex(blockid(g));
      const e = this.makeEntry(g, raw, work(g.header.target), {
        removed: new Map(),
        added: new Map(),
        ids: [],
      });
      this.entries.set(id, e);
      this.tip = e;
      this.mainPath = [e];
      this.state = { utxo: new Map(), ids: new Set() };
      const count = this.store.blockCount(),
        format = this.store.meta('format');
      if (count > maxBlocks) {
        throw new RuleError('local-capacity', true);
      }
      let loadedBytes = 0;
      if (!count) {
        need(
          this.store.meta('tip') === undefined && this.store.snapshot().length === 0,
          'stored-genesis-missing',
        );
        this.store.commit(e, id, this.state);
        e.committed();
        this.store.setMeta('format', '2');
      } else {
        let foundGenesis = false;
        for (const row of this.store.iterateRows(reindex)) {
          loadedBytes += row.size;
          if (loadedBytes > maxBytes) {
            throw new RuleError('local-capacity', true);
          }
          const bytes = Buffer.from(row.raw),
            b = decodeBlock(bytes),
            decodedID = hex(blockid(b));
          if (!reindex) {
            need(
              decodedID === row.id &&
                row.parent === hex(b.header.parent) &&
                row.height === b.header.height,
              'block-index-corrupt',
            );
          }
          let entry;
          if (decodedID === id) {
            need(
              !foundGenesis && raw.equals(bytes) && (reindex || row.work === String(e.work)),
              'genesis-corrupt',
            );
            foundGenesis = true;
            entry = e;
          } else {
            need(foundGenesis && !this.entries.has(decodedID), 'stored-genesis-missing');
            const parent = this.entries.get(hex(b.header.parent));
            need(parent, 'stored-parent');
            const state = this.stateAt(parent.id);
            const next = validateBlock(
              net,
              b,
              this.headerAncestry(parent.id),
              state,
              (1n << 63n) - 1n,
            );
            if (next.utxo.size > this.limits.maxUtxos || next.ids.size > this.limits.maxTxids) {
              throw new RuleError('local-state-capacity', true);
            }
            entry = this.makeEntry(
              b,
              bytes,
              parent.work + work(b.header.target),
              changes(state, next, b),
            );
            if (!reindex) {
              need(row.work === String(entry.work), 'stored-work-corrupt');
            }
            this.entries.set(decodedID, entry);
            if (entry.work > this.tip.work) {
              materialize(this.state, next);
              this.tip = entry;
            }
          }
          // Undo is a cache of validated history, never an authority for validity.
          const derived = entry.undoRaw;
          if (!reindex) {
            const stored = this.store.undoRecord(entry.id);
            need(
              (stored && stored.equals(derived)) || (!stored && format === '1'),
              'stored-undo-corrupt',
            );
            if (!stored) {
              this.store.writeUndo(entry.id, derived);
            }
          } else {
            this.store.writeUndo(entry.id, derived);
            entry.source(row.position);
          }
          entry.committed();
        }
        need(foundGenesis && this.entries.size === count, 'stored-genesis-missing');
        let tip = this.entries.get(this.store.meta('tip'));
        if (reindex) {
          for (const entry of this.entries.values()) {
            if (!tip || entry.work > tip.work) {
              tip = entry;
            }
          }
        }
        need(tip, 'stored-tip');
        need(
          [...this.entries.values()].every((x) => x.work <= tip.work),
          'stored-chain-choice',
        );
        materialize(this.state, this.stateAt(tip.id));
        this.tip = tip;
        if (reindex) {
          this.store.rebuild(this.entries.values(), tip.id, this.state);
          for (const entry of this.entries.values()) {
            entry.source(null);
          }
        } else {
          this.store.compare(this.state);
          // Last migration step; crashes before this retain a resumable format1 database.
          this.store.setMeta('format', '2');
        }
      }
      this.mainPath = this.path();
      this.totalBytes = [...this.entries.values()].reduce((n, x) => n + x.size, 0);
    } catch (error) {
      this.store.close();
      throw error;
    }
  }
  makeEntry(b, raw, cumulativeWork, delta) {
    const digest = (bytes) => createHash('sha256').update(bytes).digest();
    const id = hex(blockid(b));
    const header = {
      ...b.header,
      parent: Buffer.from(b.header.parent),
      merkle: Buffer.from(b.header.merkle),
    };
    const undoRaw = encodeUndo(id, hex(header.parent), delta);
    const entry = {
      id,
      header,
      work: cumulativeWork,
      size: raw.length,
      rawDigest: digest(raw),
      undoDigest: digest(undoRaw),
    };
    let pendingBody = { raw, b },
      pendingUndo = { raw: undoRaw, delta },
      position = null;
    const read = (operation) => {
      try {
        return operation();
      } catch (cause) {
        this.storageError = cause.code || 'stored-record-corrupt';
        this.corrupt = true;
        throw new RuleError('local-storage-corrupt', true);
      }
    };
    const body = () => {
      const hit = pendingBody || this.bodyCache.get(id);
      if (hit) {
        return hit;
      }
      return read(() => {
        const row = this.store.checkRecord(
          position === null ? this.store.record(id) : this.store.recordAt(position),
        );
        const bytes = Buffer.from(row.raw);
        need(digest(bytes).equals(entry.rawDigest), 'stored-block-digest');
        const value = { raw: bytes, b: decodeBlock(bytes) };
        this.bodyCache.set(id, value, bytes.length);
        return value;
      });
    };
    const undo = () => {
      const hit = pendingUndo || this.undoCache.get(id);
      if (hit) {
        return hit;
      }
      return read(() => {
        const bytes = this.store.undoRecord(id);
        need(bytes && digest(bytes).equals(entry.undoDigest), 'stored-undo-digest');
        const value = { raw: bytes, delta: decodeUndo(bytes, id, hex(header.parent)) };
        this.undoCache.set(id, value, bytes.length);
        return value;
      });
    };
    Object.defineProperties(entry, {
      raw: { get: () => body().raw },
      b: { get: () => body().b },
      delta: { get: () => undo().delta },
      undoRaw: { get: () => undo().raw },
    });
    entry.source = (value) => {
      position = value;
    };
    entry.committed = () => {
      if (pendingBody) {
        this.bodyCache.set(id, pendingBody, pendingBody.raw.length);
      }
      if (pendingUndo) {
        this.undoCache.set(id, pendingUndo, pendingUndo.raw.length);
      }
      pendingBody = null;
      pendingUndo = null;
    };
    return entry;
  }
  headerAncestry(id) {
    const list = [];
    while (id && list.length < 11) {
      const entry = this.entries.get(id);
      need(entry, 'unknown-block');
      list.push({ header: entry.header });
      id = entry.header.height ? hex(entry.header.parent) : null;
    }
    return list.reverse();
  }
  selectPath(previous, selected) {
    const { disconnected, connected } = this.branchDiff(previous, selected);
    this.mainPath.length -= disconnected.length;
    for (const entry of connected) {
      this.mainPath.push(entry);
    }
  }
  path(id = this.tip.id) {
    const list = [];
    while (id) {
      const e = this.entries.get(id);
      need(e, 'unknown-block');
      list.push(e);
      id = e.header.height === 0 ? null : hex(e.header.parent);
    }
    return list.reverse();
  }
  branchDiff(fromID, toID) {
    let from = this.entries.get(fromID),
      to = this.entries.get(toID);
    need(from && to, 'unknown-block');
    const disconnected = [],
      connected = [];
    while (from.id !== to.id) {
      if (from.header.height >= to.header.height) {
        disconnected.push(from);
        from = this.entries.get(hex(from.header.parent));
      } else {
        connected.push(to);
        to = this.entries.get(hex(to.header.parent));
      }
      need(from && to, 'unknown-block');
    }
    return { disconnected, connected: connected.reverse() };
  }
  stateAt(id) {
    if (id === this.tip.id) {
      return this.state;
    }
    const state = forkState(this.state);
    const { disconnected, connected } = this.branchDiff(this.tip.id, id);
    for (const entry of disconnected) {
      need(entry.delta, 'undo-missing');
      for (const point of entry.delta.added.keys()) {
        state.utxo.delete(point);
      }
      for (const [point, output] of entry.delta.removed) {
        state.utxo.set(point, output);
      }
      for (const transaction of entry.delta.ids) {
        state.ids.delete(transaction);
      }
    }
    for (const entry of connected) {
      need(entry.delta, 'undo-missing');
      for (const point of entry.delta.removed.keys()) {
        state.utxo.delete(point);
      }
      for (const [point, output] of entry.delta.added) {
        state.utxo.set(point, output);
      }
      for (const transaction of entry.delta.ids) {
        state.ids.add(transaction);
      }
    }
    return state;
  }
  replay(id = this.tip.id) {
    let state = { utxo: new Map(), ids: new Set() };
    const ancestry = [];
    for (const e of this.path(id)) {
      if (ancestry.length) {
        materialize(state, validateBlock(this.net, e.b, ancestry, state, (1n << 63n) - 1n));
      }
      ancestry.push({ header: e.header });
      if (ancestry.length > 11) {
        ancestry.shift();
      }
    }
    return state;
  }
  verify() {
    this.store.integrity();
    need(
      this.store.blockCount() === this.entries.size && this.store.meta('tip') === this.tip.id,
      'index-corrupt',
    );
    for (const row of this.store.iterateRows()) {
      const entry = this.entries.get(row.id);
      need(
        entry &&
          entry.raw.equals(Buffer.from(row.raw)) &&
          encodeBlock(entry.b).equals(entry.raw) &&
          row.parent === hex(entry.header.parent) &&
          row.height === entry.header.height &&
          row.work === String(entry.work),
        'block-index-corrupt',
      );
      const undo = this.store.undoRecord(entry.id);
      need(
        undo && createHash('sha256').update(undo).digest().equals(entry.undoDigest),
        'stored-undo-corrupt',
      );
    }
    const state = this.replay();
    this.store.compare(state);
    this.store.compare(this.state);
    need(
      state.ids.size === this.state.ids.size &&
        [...state.ids].every((id) => this.state.ids.has(id)),
      'transaction-index-corrupt',
    );
    let supply = 0n;
    for (const o of state.utxo.values()) {
      supply += o.amount;
    }
    return {
      valid: true,
      height: this.tip.header.height,
      tip: this.tip.id,
      utxos: state.utxo.size,
      supply: String(supply),
      blocks: this.entries.size,
    };
  }
  add(input, clock = now()) {
    if (this.corrupt) {
      throw new RuleError('local-storage-corrupt', true);
    }
    const raw = Buffer.from(input);
    const b = decodeBlock(raw),
      id = hex(blockid(b));
    if (this.entries.has(id)) {
      return { id, selected: false, duplicate: true };
    }
    need(b.header.network === this.net.id && b.header.version === 1, 'block-identity');
    const parent = this.entries.get(hex(b.header.parent));
    if (!parent) {
      need(b.header.target >= 1n && b.header.target <= this.net.limit && pow(b), 'pow');
      if (this.orphans.size < 16) {
        this.orphans.set(id, Buffer.from(raw));
      }
      throw new RuleError('orphan', true);
    }
    const ancestors = this.headerAncestry(parent.id);
    let next;
    try {
      validateHeader(this.net, b, ancestors, clock);
      const state = this.stateAt(parent.id);
      next = validateBlock(this.net, b, ancestors, state, clock);
    } catch (e) {
      if (e.code === 'future' && this.future.size < 16) {
        this.future.set(id, Buffer.from(raw));
      }
      throw e;
    }
    if (this.entries.size >= this.maxBlocks || this.totalBytes + raw.length > this.maxBytes) {
      throw new RuleError('local-capacity', true);
    }
    if (next.utxo.size > this.limits.maxUtxos || next.ids.size > this.limits.maxTxids) {
      throw new RuleError('local-state-capacity', true);
    }
    const entry = this.makeEntry(
      b,
      raw,
      parent.work + work(b.header.target),
      changes(this.stateAt(parent.id), next, b),
    );
    const selected = entry.work > this.tip.work;
    const previous = this.tip.id;
    if (selected) {
      assertStateBase(this.state, next);
    }
    try {
      this.store.commit(entry, selected ? id : null, next, this.state);
      this.storageError = null;
    } catch (e) {
      if (e.code?.startsWith('ERR_SQLITE') || e.code === 'ENOSPC') {
        this.storageError = e.message;
        throw new RuleError('storage-unavailable', true);
      }
      throw e;
    }
    entry.committed();
    this.entries.set(id, entry);
    this.totalBytes += raw.length;
    this.future.delete(id);
    this.orphans.delete(id);
    if (selected) {
      materialize(this.state, next);
      this.selectPath(previous, id);
      this.tip = entry;
      this.emit('tip', { previous, id });
    }
    this.emit('block', { id, selected });
    return { id, selected };
  }
  reconsider(clock = now()) {
    for (const [id, raw] of [...this.future, ...this.orphans]) {
      try {
        this.add(raw, clock);
        this.future.delete(id);
        this.orphans.delete(id);
      } catch (e) {
        if (!e.temporary) {
          this.future.delete(id);
          this.orphans.delete(id);
        }
      }
    }
  }
  locator() {
    const list = this.mainPath,
      out = [];
    let step = 1;
    for (let i = list.length - 1; i >= 0 && out.length < 63; i -= step) {
      out.push(list[i].id);
      if (out.length > 10) {
        step *= 2;
      }
    }
    if (out.at(-1) !== list[0].id) {
      out.push(list[0].id);
    }
    return out;
  }
  after(locator, count = 16) {
    const match = locator.find((id) => {
      const height = this.entries.get(id)?.header.height;
      return height !== undefined && this.mainPath[height]?.id === id;
    });
    need(match, 'no-common-genesis');
    const position = this.entries.get(match).header.height;
    return this.mainPath.slice(position + 1, position + 1 + count).map((entry) => entry.id);
  }
  txHistory(pub) {
    return [...this.history(pub)];
  }
  *history(pub) {
    for (const e of this.mainPath) {
      for (const t of e.b.txs) {
        if (t.outputs.some((o) => o.pub.equals(pub)) || t.inputs.some((i) => i.pub.equals(pub))) {
          yield {
            txid: hex(txid(t)),
            height: e.header.height,
            confirmations: this.tip.header.height - e.header.height + 1,
            coinbase: t.kind === 1,
          };
        }
      }
    }
  }
  close() {
    this.store.close();
  }
}

export function inspectTransaction(raw) {
  const t = decodeTx(raw);
  return {
    txid: hex(txid(t)),
    network: t.network,
    kind: t.kind,
    inputs: t.inputs.map((i) => ({ txid: hex(i.txid), index: i.index, publicKey: hex(i.pub) })),
    outputs: t.outputs.map((o) => ({ amount: String(o.amount), publicKey: hex(o.pub) })),
  };
}
