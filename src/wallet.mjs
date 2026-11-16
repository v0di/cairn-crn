import fs from 'node:fs';
import { KDF, validateWalletEnvelope } from './wallet-format.mjs';
import { randomBytes, scryptSync, createCipheriv, createDecipheriv } from 'node:crypto';
import { DatabaseSync } from 'node:sqlite';
import { newSeed, publicFromSeed, signMessage, address, decodeAddress } from './crypto.mjs';
import { encodeTx, decodeTx, signatureMessage, txid, MAX_MONEY } from './consensus.mjs';
import { atomicWrite, secureMode, stable, parseJSON, hex, unhex, need, decimal } from './util.mjs';
import { rpc } from './api.mjs';

function derive(password, salt) {
  need(
    Buffer.isBuffer(password) && password.length >= 12 && password.length <= 1024,
    'password-length-12-to-1024',
  );
  return scryptSync(password, salt, 32, { N: KDF.N, r: KDF.r, p: KDF.p, maxmem: 64 * 1024 * 1024 });
}
function metadata(v) {
  return {
    format: v.format,
    network: v.network,
    kdf: v.kdf,
    salt: v.salt,
    nonce: v.nonce,
    pub: v.pub,
  };
}
export function readWallet(file, net) {
  const fd = fs.openSync(file, fs.constants.O_RDONLY | (fs.constants.O_NOFOLLOW || 0));
  try {
    const stat = fs.fstatSync(fd);
    need(stat.isFile() && stat.size <= 4096, 'wallet-size');
    const bytes = Buffer.alloc(4097);
    let size = 0;
    while (size < bytes.length) {
      const count = fs.readSync(fd, bytes, size, bytes.length - size, null);
      if (!count) {
        break;
      }
      size += count;
    }
    need(size <= 4096, 'wallet-size');
    return validateWalletEnvelope(parseJSON(bytes.subarray(0, size), 4096), net);
  } finally {
    fs.closeSync(fd);
  }
}
export function createWallet(file, net, password) {
  const seed = newSeed();
  try {
    const v = {
      format: 1,
      network: net.id,
      kdf: KDF,
      salt: hex(randomBytes(16)),
      nonce: hex(randomBytes(12)),
      pub: hex(publicFromSeed(seed)),
    };
    const derived = derive(password, unhex(v.salt));
    try {
      const cipher = createCipheriv('aes-256-gcm', derived, unhex(v.nonce));
      cipher.setAAD(Buffer.from(stable(metadata(v))));
      v.ciphertext = hex(Buffer.concat([cipher.update(seed), cipher.final()]));
      v.tag = hex(cipher.getAuthTag());
      atomicWrite(file, stable(v), false);
      return address(net, unhex(v.pub));
    } finally {
      derived.fill(0);
    }
  } finally {
    seed.fill(0);
  }
}
export function unlockWallet(file, net, password) {
  return unlockEnvelope(readWallet(file, net), net, password);
}
function unlockEnvelope(v, net, password) {
  const key = derive(password, unhex(v.salt));
  let seed, partial;
  try {
    const cipher = createDecipheriv('aes-256-gcm', key, unhex(v.nonce));
    cipher.setAAD(Buffer.from(stable(metadata(v))));
    cipher.setAuthTag(unhex(v.tag));
    partial = cipher.update(unhex(v.ciphertext));
    seed = Buffer.concat([partial, cipher.final()]);
    need(hex(publicFromSeed(seed)) === v.pub, 'wallet-key-mismatch');
    return new WalletSession(net, seed);
  } catch {
    seed?.fill(0);
    throw new Error('wallet-authentication-failed');
  } finally {
    partial?.fill(0);
    key.fill(0);
  }
}
export class WalletSession {
  constructor(net, seed) {
    this.net = net;
    this.seed = seed;
    this.pub = publicFromSeed(seed);
    this.deadline = Date.now() + 60000;
  }
  address() {
    return address(this.net, this.pub);
  }
  sign(t) {
    if (Date.now() > this.deadline) {
      this.lock();
    }
    need(this.seed, 'wallet-locked');
    need(
      t.network === this.net.id && t.kind === 0 && t.inputs.every((i) => i.pub.equals(this.pub)),
      'wallet-input-owner',
    );
    for (let i = 0; i < t.inputs.length; i++) {
      t.inputs[i].sig = signMessage(this.seed, signatureMessage(t, i));
    }
    return t;
  }
  lock() {
    this.seed?.fill(0);
    this.seed = null;
  }
}
export function backupWallet(file, destination, net) {
  const envelope = readWallet(file, net);
  atomicWrite(destination, stable(envelope), false);
  return { backup: destination, encrypted: true };
}
export function restoreWallet(source, destination, net, password) {
  const envelope = readWallet(source, net);
  const session = unlockEnvelope(envelope, net, password);
  session.lock();
  atomicWrite(destination, stable(envelope), false);
  return { restored: destination, address: address(net, unhex(envelope.pub)) };
}

export class WalletState {
  constructor(file) {
    this.db = new DatabaseSync(file + '.state.sqlite');
    try {
      secureMode(file + '.state.sqlite');
      // Keep SQLite's existing journal mode. Simultaneous wallet processes must
      // not race a DELETE-to-WAL transition before installing the busy timeout.
      this.db.exec(`PRAGMA busy_timeout=5000; PRAGMA synchronous=FULL; PRAGMA max_page_count=32768;
      CREATE TABLE IF NOT EXISTS meta(version INTEGER); INSERT INTO meta SELECT 1 WHERE NOT EXISTS(SELECT 1 FROM meta);
      CREATE TABLE IF NOT EXISTS intents(id TEXT PRIMARY KEY,raw TEXT NOT NULL,status TEXT NOT NULL,created INTEGER NOT NULL) STRICT;
      CREATE TABLE IF NOT EXISTS reserved(point TEXT PRIMARY KEY,id TEXT NOT NULL) STRICT;`);
      need(this.db.prepare('SELECT version FROM meta').get().version === 1, 'wallet-state-version');
    } catch (e) {
      this.db.close();
      throw e;
    }
  }
  list() {
    return this.db
      .prepare('SELECT * FROM intents ORDER BY created,id')
      .all()
      .map((x) => ({ ...x }));
  }
  reserve(id, t) {
    this.db.exec('BEGIN IMMEDIATE');
    try {
      need(
        this.db.prepare('SELECT COUNT(*) AS n FROM intents').get().n < 10000,
        'wallet-intent-capacity',
      );
      this.db
        .prepare('INSERT INTO intents VALUES (?,?,?,?)')
        .run(id, hex(encodeTx(t)), 'prepared', Date.now());
      const q = this.db.prepare('INSERT INTO reserved VALUES (?,?)');
      for (const i of t.inputs) {
        q.run(`${hex(i.txid)}:${i.index}`, id);
      }
      this.db.exec('COMMIT');
    } catch (e) {
      this.db.exec('ROLLBACK');
      throw e;
    }
  }
  points() {
    return new Set(
      this.db
        .prepare('SELECT point FROM reserved')
        .all()
        .map((x) => x.point),
    );
  }
  renew(id, t) {
    this.db.exec('BEGIN IMMEDIATE');
    try {
      const q = this.db.prepare('INSERT OR IGNORE INTO reserved VALUES (?,?)');
      for (const i of t.inputs) {
        q.run(`${hex(i.txid)}:${i.index}`, id);
      }
      this.status(id, 'reorg-unknown');
      this.db.exec('COMMIT');
    } catch (e) {
      this.db.exec('ROLLBACK');
      throw e;
    }
  }
  status(id, status) {
    this.db.prepare('UPDATE intents SET status=? WHERE id=?').run(status, id);
  }
  release(id, reason) {
    this.db.exec('BEGIN IMMEDIATE');
    try {
      this.db.prepare('DELETE FROM reserved WHERE id=?').run(id);
      this.status(id, reason);
      this.db.exec('COMMIT');
    } catch (e) {
      this.db.exec('ROLLBACK');
      throw e;
    }
  }
  close() {
    this.db.close();
  }
}
export function construct(net, pub, outputs, destination, amount, fee, reserved = new Set()) {
  const recipient = decodeAddress(net, destination);
  amount = decimal(String(amount), MAX_MONEY);
  fee = decimal(String(fee), MAX_MONEY);
  need(amount >= 1000n && fee >= 1000n && amount + fee <= MAX_MONEY, 'amount-fee-dust');
  const inputs = [];
  let sum = 0n;
  const candidates = outputs
    .filter((o) => o.mature && !o.reserved && !reserved.has(`${o.txid}:${o.index}`))
    .sort((a, b) => (a.txid < b.txid ? -1 : a.txid > b.txid ? 1 : a.index - b.index));
  for (const o of candidates) {
    if (sum >= amount + fee) {
      break;
    }
    need(inputs.length < 128, 'too-many-inputs');
    inputs.push({ txid: unhex(o.txid, 32), index: o.index, pub, sig: Buffer.alloc(64) });
    sum += decimal(o.amount, MAX_MONEY);
    need(sum <= MAX_MONEY, 'input-overflow');
  }
  need(sum >= amount + fee, 'insufficient-funds');
  const change = sum - amount - fee,
    txOutputs = [{ amount, pub: recipient }];
  if (change >= 1000n) {
    txOutputs.push({ amount: change, pub });
  } else {
    fee += change;
  }
  return {
    t: { version: 1, network: net.id, kind: 0, height: 0, extra: 0n, inputs, outputs: txOutputs },
    fee,
  };
}
// Verify immutable previous-output commitments before authorising a fee.
// Node-reported balances/maturity are advisory; they cannot redefine input values.
export async function verifyInputProofs(dir, net, transaction, claimedOutputs) {
  need(
    transaction.version === 1 &&
      transaction.network === net.id &&
      transaction.kind === 0 &&
      transaction.height === 0 &&
      transaction.extra === 0n &&
      transaction.inputs.length > 0 &&
      transaction.inputs.length <= 128 &&
      transaction.outputs.length > 0 &&
      transaction.outputs.length <= 128,
    'input-proof-identity',
  );
  const parents = new Map(),
    seen = new Set();
  const deadline = Date.now() + 30000;
  let input = 0n,
    output = 0n;
  for (const item of transaction.inputs) {
    const id = hex(item.txid),
      point = id + ':' + item.index;
    need(!seen.has(point), 'input-proof-duplicate');
    seen.add(point);
    if (!parents.has(id)) {
      const remaining = deadline - Date.now();
      need(remaining > 0, 'input-proof-timeout');
      const result = await rpc(dir, 'transaction', { txid: id }, Math.min(8000, remaining));
      need(
        result.txid === id &&
          result.state === 'confirmed' &&
          typeof result.raw === 'string' &&
          result.raw.length <= 65536,
        'input-proof-unavailable',
      );
      const previous = decodeTx(unhex(result.raw));
      need(hex(txid(previous)) === id && previous.network === net.id, 'input-proof-id-network');
      parents.set(id, previous);
    }
    const previous = parents.get(id).outputs[item.index];
    need(
      previous &&
        previous.pub.equals(item.pub) &&
        previous.amount > 0n &&
        previous.amount <= MAX_MONEY,
      'previous-output-owner',
    );
    if (claimedOutputs) {
      const claimed = claimedOutputs.find(
        (value) => value.txid === id && value.index === item.index,
      );
      need(
        claimed && decimal(claimed.amount, MAX_MONEY) === previous.amount,
        'previous-output-amount',
      );
    }
    input += previous.amount;
    need(input <= MAX_MONEY, 'input-proof-overflow');
  }
  for (const item of transaction.outputs) {
    need(item.amount > 0n && item.amount <= MAX_MONEY, 'input-proof-output');
    output += item.amount;
    need(output <= MAX_MONEY, 'input-proof-output-overflow');
  }
  need(input >= output, 'input-proof-overspend');
  return { input, output, fee: input - output };
}
export async function transfer({
  file,
  net,
  dir,
  destination,
  amount,
  fee = '1000',
  password,
  prepareOnly = false,
}) {
  const session = unlockWallet(file, net, password);
  let state;
  try {
    state = new WalletState(file);
    await reconcileState(state, dir);
    const result = await walletOutputs(dir, session.address());
    need(result.network === net.name, 'node-network');
    const built = construct(
      net,
      session.pub,
      result.outputs,
      destination,
      amount,
      fee,
      state.points(),
    );
    const proof = await verifyInputProofs(dir, net, built.t, result.outputs);
    need(proof.fee === built.fee, 'input-proof-fee');
    session.sign(built.t);
    const id = hex(txid(built.t));
    state.reserve(id, built.t);
    const summary = {
      network: net.name,
      destination,
      amount: String(amount),
      fee: String(built.fee),
      txid: id,
      raw: hex(encodeTx(built.t)),
    };
    if (prepareOnly) {
      return { ...summary, state: 'prepared' };
    }
    state.status(id, 'broadcasting');
    try {
      await rpc(dir, 'submit-tx', { raw: summary.raw });
      state.status(id, 'broadcast');
      return { ...summary, state: 'broadcast' };
    } catch (e) {
      state.status(id, 'uncertain');
      throw new Error(
        `broadcast-uncertain:${id}:${e.message}; reservation retained; inspect or rebroadcast intent`,
      );
    }
  } finally {
    session.lock();
    state?.close();
  }
}
export async function reconcile(file, dir) {
  const state = new WalletState(file);
  try {
    return await reconcileState(state, dir);
  } finally {
    state.close();
  }
}
async function reconcileState(state, dir) {
  const list = state.list();
  for (const intent of list) {
    const result = await rpc(dir, 'transaction', { txid: intent.id });
    if (result.state === 'confirmed') {
      if (intent.status !== 'confirmed') {
        state.release(intent.id, 'confirmed');
      }
    } else if (result.state === 'mempool') {
      state.renew(intent.id, decodeTx(unhex(intent.raw)));
      state.status(intent.id, 'broadcast');
    } else if (intent.status === 'confirmed') {
      state.renew(intent.id, decodeTx(unhex(intent.raw)));
    }
    // Unknown outcomes retain reservations until explicit operator cancellation.
  }
  return state.list();
}
export async function walletBalance(file, net, dir) {
  await reconcile(file, dir);
  const pub = unhex(readWallet(file, net).pub),
    result = await walletOutputs(dir, address(net, pub)),
    state = new WalletState(file);
  try {
    const points = state.points();
    let local = 0n;
    for (const o of result.outputs) {
      if (o.mature && !o.reserved && points.has(`${o.txid}:${o.index}`)) {
        local += BigInt(o.amount);
      }
    }
    const { outputs: ignored, ...summary } = result;
    void ignored;
    return {
      ...summary,
      reserved: String(BigInt(result.reserved) + local),
      spendable: String(BigInt(result.spendable) - local),
      walletReserved: String(local),
    };
  } finally {
    state.close();
  }
}
export async function walletOutputs(dir, addr) {
  const first = await rpc(dir, 'utxos', { address: addr });
  need(Array.isArray(first.outputs) && first.outputs.length <= 2048, 'wallet-page');
  let offset = 0,
    next = first.next;
  while (next !== null) {
    need(
      Number.isInteger(next) && next > offset && next <= 200000 && first.outputs.length <= 100000,
      'wallet-page',
    );
    offset = next;
    const page = await rpc(dir, 'utxos', { address: addr, offset: next });
    need(page.tip === first.tip && page.next !== next, 'rescan-chain-changed-retry');
    need(
      page.network === first.network &&
        Array.isArray(page.outputs) &&
        page.outputs.length <= 2048 &&
        first.outputs.length + page.outputs.length <= 100000,
      'wallet-page',
    );
    first.outputs.push(...page.outputs);
    next = page.next;
  }
  first.next = null;
  return first;
}
export async function walletHistory(dir, addr) {
  const first = await rpc(dir, 'history', { address: addr });
  need(Array.isArray(first.transactions) && first.transactions.length <= 128, 'wallet-page');
  let offset = 0,
    next = first.next;
  while (next !== null) {
    need(
      Number.isInteger(next) &&
        next > offset &&
        next <= 200000 &&
        first.transactions.length <= 200000,
      'wallet-page',
    );
    offset = next;
    const page = await rpc(dir, 'history', { address: addr, offset: next });
    need(page.tip === first.tip && page.next !== next, 'rescan-chain-changed-retry');
    need(
      Array.isArray(page.transactions) &&
        page.transactions.length <= 128 &&
        first.transactions.length + page.transactions.length <= 200000,
      'wallet-page',
    );
    first.transactions.push(...page.transactions);
    next = page.next;
  }
  first.next = null;
  return first;
}
