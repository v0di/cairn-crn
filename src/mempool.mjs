import { validateTx, encodeTx, decodeTx, txid, outpoint, MAX_BLOCK } from './consensus.mjs';
import { hex, need } from './util.mjs';

export class Mempool {
  constructor(chain) {
    this.chain = chain;
    this.txs = new Map();
    this.spent = new Set();
    this.bytes = 0;
    chain.on('tip', ({ previous }) => {
      const pending = [...this.txs.values()].map((x) => x.t);
      let recoveryBytes = this.bytes;
      // Reaccept recent disconnected payments as bounded policy. Deeper history
      // remains valid and available for wallet reconciliation/rebroadcast.
      for (const e of chain
        .branchDiff(previous, chain.tip.id)
        .disconnected.slice(0, 256)
        .reverse()) {
        if (pending.length >= 1024 || recoveryBytes >= 8 * 1024 * 1024) {
          break;
        }
        for (const t of e.b.txs.slice(1)) {
          if (!chain.state.ids.has(hex(txid(t)))) {
            const raw = encodeTx(t);
            if (pending.length >= 1024 || recoveryBytes + raw.length > 8 * 1024 * 1024) {
              break;
            }
            recoveryBytes += raw.length;
            // Own transaction-sized bytes; do not pin a historical block buffer.
            pending.push(decodeTx(raw));
          }
        }
      }
      this.txs.clear();
      this.spent.clear();
      this.bytes = 0;
      for (const t of pending) {
        try {
          this.add(t);
        } catch {
          /* Reorg policy drops confirmed/conflicting/immature objects. */
        }
      }
    });
  }
  add(t) {
    const raw = encodeTx(t),
      id = hex(txid(t));
    if (this.txs.has(id)) {
      return id;
    }
    need(!this.chain.state.ids.has(id), 'confirmed');
    need(this.txs.size < 1024 && this.bytes + raw.length <= 8 * 1024 * 1024, 'mempool-full');
    const result = validateTx(
      this.chain.net,
      t,
      this.chain.state.utxo,
      this.chain.tip.b.header.height + 1,
    );
    need(result.fee >= 1000n && t.outputs.every((o) => o.amount >= 1000n), 'fee-dust-policy');
    for (const i of t.inputs) {
      need(!this.spent.has(outpoint(i.txid, i.index)), 'mempool-conflict');
    }
    for (const i of t.inputs) {
      this.spent.add(outpoint(i.txid, i.index));
    }
    this.txs.set(id, { t, raw, fee: result.fee });
    this.bytes += raw.length;
    return id;
  }
  templateTxs() {
    const list = [];
    let bytes = 1024;
    for (const x of this.txs.values()) {
      if (list.length >= 1023 || bytes + x.raw.length + 4 > MAX_BLOCK) {
        break;
      }
      list.push(x);
      bytes += x.raw.length + 4;
    }
    return list;
  }
}
