import { resourceLimits } from './resources.mjs';
import { decodeBlock, blockid, MAX_BLOCK } from './consensus.mjs';
import { MAX_UNDO } from './undo.mjs';
import { changedCoins } from './state.mjs';
import fs from 'node:fs';
import path from 'node:path';
import { DatabaseSync } from 'node:sqlite';
import { privateDir, need, stable, hex } from './util.mjs';

export class Store {
  constructor(dir, net, options = {}) {
    const { maxDbBytes } = resourceLimits(options);
    privateDir(dir);
    this.dir = dir;
    const databaseFile = path.join(dir, 'chain.sqlite'),
      leaseFile = path.join(dir, 'lease.sqlite');
    const databaseExists = fs.existsSync(databaseFile);
    // Check before SQLite can create/open an empty replacement. The separate
    // persistent lease file (or journal sidecars) witnesses an existing store.
    const priorStore =
      fs.existsSync(leaseFile) ||
      ['-wal', '-shm', '-journal'].some((suffix) => fs.existsSync(databaseFile + suffix));
    need(!priorStore || databaseExists, 'database-history-lost');
    need(!databaseExists || fs.statSync(databaseFile).size >= 100, 'database-truncated');
    // A separate SQLite write lease is released by the OS on process death.
    this.lease = new DatabaseSync(leaseFile);
    try {
      this.lease.exec(
        'PRAGMA busy_timeout=0; CREATE TABLE IF NOT EXISTS lease(id INTEGER); BEGIN EXCLUSIVE;',
      );
      this.db = new DatabaseSync(databaseFile);
      this.db.exec(`PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL; PRAGMA busy_timeout=1000;
        PRAGMA max_page_count=${Math.floor(maxDbBytes / this.db.prepare('PRAGMA page_size').get().page_size)}; PRAGMA wal_autocheckpoint=256;
        CREATE TABLE IF NOT EXISTS meta(key TEXT PRIMARY KEY,value TEXT NOT NULL) STRICT;
        CREATE TABLE IF NOT EXISTS blocks(id TEXT PRIMARY KEY,parent TEXT NOT NULL,height INTEGER NOT NULL,work TEXT NOT NULL,raw BLOB NOT NULL) STRICT;
        CREATE TABLE IF NOT EXISTS utxo(point TEXT PRIMARY KEY,pub TEXT NOT NULL,amount TEXT NOT NULL,height INTEGER NOT NULL,coinbase INTEGER NOT NULL) STRICT;
        CREATE TABLE IF NOT EXISTS peers(address TEXT PRIMARY KEY) STRICT;
        CREATE TABLE IF NOT EXISTS undo(id TEXT PRIMARY KEY,raw BLOB NOT NULL) STRICT;
        CREATE INDEX IF NOT EXISTS blocks_height ON blocks(height,id);`);
      const format = this.meta('format');
      if (format === undefined) {
        this.setMeta('format', '1');
        this.setMeta('network', String(net.id));
      }
      need(
        ['1', '2'].includes(this.meta('format')) && this.meta('network') === String(net.id),
        'database-network-format',
      );
      this.integrity();
    } catch (e) {
      this.close();
      throw e;
    }
  }
  meta(k) {
    return this.db.prepare('SELECT value FROM meta WHERE key=?').get(k)?.value;
  }
  setMeta(k, v) {
    this.db.prepare('INSERT OR REPLACE INTO meta VALUES (?,?)').run(k, v);
  }
  integrity() {
    need(
      this.db.prepare('PRAGMA integrity_check').get().integrity_check === 'ok',
      'database-corrupt',
    );
    return true;
  }
  blockCount() {
    return this.db.prepare('SELECT COUNT(*) AS n FROM blocks').get().n;
  }
  record(id) {
    return this.db
      .prepare(
        'SELECT rowid AS position,id,parent,height,work,length(raw) AS size,CASE WHEN length(raw)<=? THEN raw ELSE NULL END AS raw FROM blocks WHERE id=?',
      )
      .get(MAX_BLOCK, id);
  }
  recordAt(position) {
    return this.db
      .prepare(
        'SELECT rowid AS position,id,parent,height,work,length(raw) AS size,CASE WHEN length(raw)<=? THEN raw ELSE NULL END AS raw FROM blocks WHERE rowid=?',
      )
      .get(MAX_BLOCK, position);
  }
  checkRecord(row) {
    need(
      row && Number.isSafeInteger(row.size) && row.size > 0 && row.size <= MAX_BLOCK && row.raw,
      'stored-block-size',
    );
    return row;
  }
  *iterateRows(reindex = false) {
    if (reindex) {
      // Only sorting metadata is retained here, never all raw block bodies.
      const order = new DatabaseSync(':memory:');
      try {
        order.exec(
          'CREATE TABLE ordering(height INTEGER,id TEXT PRIMARY KEY,position INTEGER) STRICT',
        );
        const insert = order.prepare('INSERT INTO ordering VALUES (?,?,?)');
        let position = 0;
        for (;;) {
          const batch = this.db
            .prepare(
              'SELECT rowid AS position,id,parent,height,work,length(raw) AS size,CASE WHEN length(raw)<=? THEN raw ELSE NULL END AS raw FROM blocks WHERE rowid>? ORDER BY rowid LIMIT 16',
            )
            .all(MAX_BLOCK, position);
          if (!batch.length) {
            break;
          }
          for (const row of batch) {
            this.checkRecord(row);
            const block = decodeBlock(Buffer.from(row.raw));
            insert.run(block.header.height, hex(blockid(block)), row.position);
            position = row.position;
          }
        }
        for (const item of order
          .prepare('SELECT position FROM ordering ORDER BY height,id')
          .iterate()) {
          yield this.checkRecord(this.recordAt(item.position));
        }
      } finally {
        order.close();
      }
      return;
    }
    let height = -1,
      id = '';
    for (;;) {
      const batch = this.db
        .prepare(
          'SELECT rowid AS position,id,parent,height,work,length(raw) AS size,CASE WHEN length(raw)<=? THEN raw ELSE NULL END AS raw FROM blocks WHERE height>? OR (height=? AND id>?) ORDER BY height,id LIMIT 16',
        )
        .all(MAX_BLOCK, height, height, id);
      if (!batch.length) {
        break;
      }
      for (const row of batch) {
        yield this.checkRecord(row);
        height = row.height;
        id = row.id;
      }
    }
  }
  rows() {
    return [...this.iterateRows()];
  }
  undoRecord(id) {
    const row = this.db
      .prepare(
        'SELECT length(raw) AS size,CASE WHEN length(raw)<=? THEN raw ELSE NULL END AS raw FROM undo WHERE id=?',
      )
      .get(MAX_UNDO, id);
    if (!row) {
      return null;
    }
    need(row.size > 0 && row.size <= MAX_UNDO && row.raw, 'stored-undo-size');
    return Buffer.from(row.raw);
  }
  writeUndo(id, raw) {
    need(raw.length <= MAX_UNDO, 'stored-undo-size');
    this.db.prepare('INSERT OR REPLACE INTO undo VALUES (?,?)').run(id, raw);
  }
  snapshot() {
    return this.db
      .prepare('SELECT * FROM utxo ORDER BY point')
      .all()
      .map((r) => ({ ...r }));
  }
  static snapshot(state) {
    return [...state.utxo]
      .sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0))
      .map(([point, o]) => ({
        point,
        pub: hex(o.pub),
        amount: String(o.amount),
        height: o.height,
        coinbase: o.coinbase ? 1 : 0,
      }));
  }
  commit(entry, tip, state, previous) {
    this.db.exec('BEGIN IMMEDIATE');
    try {
      if (entry) {
        this.db
          .prepare('INSERT INTO blocks VALUES (?,?,?,?,?)')
          .run(
            entry.id,
            hex(entry.b.header.parent),
            entry.b.header.height,
            String(entry.work),
            entry.raw,
          );
        if (entry.undoRaw) {
          this.writeUndo(entry.id, entry.undoRaw);
        }
      }
      if (tip) {
        const updates = previous && changedCoins(state.utxo, previous.utxo);
        const remove = this.db.prepare('DELETE FROM utxo WHERE point=?');
        const insert = this.db.prepare('INSERT OR REPLACE INTO utxo VALUES (?,?,?,?,?)');
        if (updates) {
          for (const [point, output] of updates) {
            if (!output) {
              remove.run(point);
            } else {
              insert.run(
                point,
                hex(output.pub),
                String(output.amount),
                output.height,
                output.coinbase ? 1 : 0,
              );
            }
          }
        } else {
          if (!previous) {
            this.db.exec('DELETE FROM utxo');
          } else {
            for (const point of previous.utxo.keys()) {
              if (!state.utxo.has(point)) {
                remove.run(point);
              }
            }
          }
          for (const [point, output] of state.utxo) {
            const old = previous?.utxo.get(point);
            if (
              old &&
              old.pub.equals(output.pub) &&
              old.amount === output.amount &&
              old.height === output.height &&
              old.coinbase === output.coinbase
            ) {
              continue;
            }
            insert.run(
              point,
              hex(output.pub),
              String(output.amount),
              output.height,
              output.coinbase ? 1 : 0,
            );
          }
        }
        this.setMeta('tip', tip);
      }
      if (process.env.CAIRN_FAULT === 'before-commit') {
        throw new Error('injected-before-commit');
      }
      this.db.exec('COMMIT');
    } catch (e) {
      if (this.db.isTransaction) {
        this.db.exec('ROLLBACK');
      }
      throw e;
    }
  }
  compare(state) {
    need(stable(this.snapshot()) === stable(Store.snapshot(state)), 'utxo-corrupt');
  }
  rebuild(entries, tip, state) {
    this.db.exec('BEGIN IMMEDIATE');
    try {
      this.db.exec(
        'CREATE TABLE blocks_rebuild(id TEXT PRIMARY KEY,parent TEXT NOT NULL,height INTEGER NOT NULL,work TEXT NOT NULL,raw BLOB NOT NULL) STRICT; CREATE TABLE undo_rebuild(id TEXT PRIMARY KEY,raw BLOB NOT NULL) STRICT; DELETE FROM utxo',
      );
      const blocks = this.db.prepare('INSERT INTO blocks_rebuild VALUES (?,?,?,?,?)'),
        undo = this.db.prepare('INSERT INTO undo_rebuild VALUES (?,?)'),
        coins = this.db.prepare('INSERT INTO utxo VALUES (?,?,?,?,?)');
      for (const e of entries) {
        blocks.run(e.id, hex(e.b.header.parent), e.b.header.height, String(e.work), e.raw);
        if (e.undoRaw) {
          undo.run(e.id, e.undoRaw);
        }
      }
      for (const o of Store.snapshot(state)) {
        coins.run(o.point, o.pub, o.amount, o.height, o.coinbase);
      }
      this.db.exec(
        'DROP TABLE blocks; ALTER TABLE blocks_rebuild RENAME TO blocks; DROP TABLE undo; ALTER TABLE undo_rebuild RENAME TO undo; CREATE INDEX blocks_height ON blocks(height,id)',
      );
      this.setMeta('tip', tip);
      this.setMeta('format', '2');
      this.db.exec('COMMIT');
    } catch (e) {
      if (this.db.isTransaction) {
        this.db.exec('ROLLBACK');
      }
      throw e;
    }
  }
  peers() {
    return this.db
      .prepare('SELECT address FROM peers ORDER BY address LIMIT 256')
      .all()
      .map((r) => r.address);
  }
  savePeers(addresses) {
    this.db.exec('BEGIN IMMEDIATE');
    try {
      this.db.exec('DELETE FROM peers');
      const q = this.db.prepare('INSERT INTO peers VALUES (?)');
      for (const a of [...addresses].sort().slice(0, 256)) {
        q.run(a);
      }
      this.db.exec('COMMIT');
    } catch (e) {
      if (this.db.isTransaction) {
        this.db.exec('ROLLBACK');
      }
      throw e;
    }
  }
  bytes() {
    return fs
      .readdirSync(this.dir)
      .filter((x) => x.startsWith('chain.sqlite'))
      .reduce((n, x) => n + fs.statSync(path.join(this.dir, x)).size, 0);
  }
  close() {
    if (this.db) {
      this.db.close();
      this.db = null;
    }
    if (this.lease) {
      this.lease.close();
      this.lease = null;
    }
  }
}
