import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { scryptSync, createCipheriv } from 'node:crypto';
import {
  createWallet,
  unlockWallet,
  backupWallet,
  restoreWallet,
  readWallet,
  WalletState,
  construct,
} from '../src/wallet.mjs';
import { network, txid } from '../src/consensus.mjs';
import { decodeAddress, address } from '../src/crypto.mjs';
import { stable, hex } from '../src/util.mjs';
import { temp, reg, alice, bob, signedSpend } from './helpers.mjs';

test('encrypted random wallet, password authentication, backup/restore, network binding and lock', () => {
  const dir = temp('wallet'),
    file = path.join(dir, 'alice.wallet'),
    backup = path.join(dir, 'backup.wallet'),
    restored = path.join(dir, 'restored.wallet');
  const password = Buffer.from('test isolated wallet password');
  try {
    const addr = createWallet(file, reg, password);
    const publicKey = decodeAddress(reg, addr);
    assert(!fs.readFileSync(file).includes(Buffer.from('PRIVATE KEY')));
    assert.throws(() => createWallet(file, reg, password), /already-exists/);
    assert.throws(
      () => unlockWallet(file, reg, Buffer.from('wrong wallet password')),
      /authentication/,
    );
    assert.throws(() => readWallet(file, network('testnet')), /network/);
    const session = unlockWallet(file, reg, password),
      copy = session.seed;
    assert(session.pub.equals(publicKey));
    backupWallet(file, backup, reg);
    restoreWallet(backup, restored, reg, password);
    const recovered = unlockWallet(restored, reg, password);
    assert(recovered.pub.equals(session.pub));
    recovered.lock();
    session.lock();
    assert(copy.every((b) => b === 0));
    const expired = unlockWallet(file, reg, password),
      expiredCopy = expired.seed;
    expired.deadline = 0;
    assert.throws(() => expired.sign(signedSpend(Buffer.alloc(32, 1), 10000n)), /locked/);
    assert(expiredCopy.every((b) => b === 0));
    assert.throws(() => session.sign(signedSpend(Buffer.alloc(32, 1), 10000n)), /locked/);
    const v = readWallet(file, reg);
    v.ciphertext = '00'.repeat(32);
    fs.writeFileSync(file, stable(v));
    assert.throws(() => unlockWallet(file, reg, password), /authentication/);
    v.kdf.N = 1073741824;
    fs.writeFileSync(file, stable(v));
    assert.throws(() => readWallet(file, reg), /kdf/);
  } finally {
    password.fill(0);
  }
});
test('RFC7914 scrypt vector and NIST AES-GCM vector through native crypto', () => {
  const key = scryptSync(Buffer.alloc(0), Buffer.alloc(0), 64, { N: 16, r: 1, p: 1 });
  assert.equal(
    hex(key),
    '77d6576238657b203b19ca42c18a0497f16b4844e3074ae8dfdffa3fede21442fcd0069ded0948f8326a753a0fc81f17e8d3e0fb2e0d3628cf35e20c38d18906',
  );
  key.fill(0);
  const cipher = createCipheriv('aes-256-gcm', Buffer.alloc(32), Buffer.alloc(12));
  assert.equal(cipher.final().length, 0);
  assert.equal(hex(cipher.getAuthTag()), '530f8afbc74536b9a963b4f1c4cb738b');
});
test('coin selection, change, dust and reservation contention use independent arithmetic', () => {
  const dir = temp('reservation'),
    state1 = new WalletState(path.join(dir, 'wallet')),
    state2 = new WalletState(path.join(dir, 'wallet'));
  try {
    const outputs = [
      { txid: '11'.repeat(32), index: 0, amount: '10000', mature: true, reserved: false },
    ];
    const built = construct(reg, alice, outputs, address(reg, bob), '5000', '1000');
    assert.deepEqual(
      built.t.outputs.map((x) => x.amount),
      [5000n, 4000n],
    );
    const dust = construct(reg, alice, outputs, address(reg, bob), '8500', '1000');
    assert.equal(dust.fee, 1500n);
    assert.equal(dust.t.outputs.length, 1);
    const id = hex(txid(built.t));
    state1.reserve(id, built.t);
    assert.throws(
      () => construct(reg, alice, outputs, address(reg, bob), '5000', '1000', state2.points()),
      /insufficient/,
    );
    const other = signedSpend(Buffer.alloc(32, 0x11), 10000n);
    assert.throws(() => state2.reserve(hex(txid(other)), other), /UNIQUE/);
    assert.equal(state2.list().length, 1);
    state1.status(id, 'uncertain');
    assert.equal(state2.points().size, 1);
    state2.release(id, 'cancelled-user-risk');
    assert.equal(state1.points().size, 0);
    assert.throws(() =>
      construct(reg, alice, outputs, address(reg, bob), '9999999999999999', '1000'),
    );
    assert.throws(() => construct(reg, alice, outputs, address(reg, bob), '0', '1000'));
  } finally {
    state1.close();
    state2.close();
  }
});

test('backup and restore use the exact envelope captured before a source replacement', () => {
  const dir = temp('wallet-race'),
    source = path.join(dir, 'source.wallet');
  const password = Buffer.from('isolated encrypted backup race password');
  const expected = createWallet(source, reg, password);
  const captured = fs.readFileSync(source),
    originalOpen = fs.openSync,
    originalClose = fs.closeSync;
  try {
    for (const operation of ['backup', 'restore']) {
      fs.writeFileSync(source, captured);
      let targetFD,
        swapped = false;
      fs.openSync = function (file, ...args) {
        const fd = originalOpen.call(fs, file, ...args);
        if (file === source) {
          targetFD = fd;
        }
        return fd;
      };
      fs.closeSync = function (fd) {
        const result = originalClose.call(fs, fd);
        if (fd === targetFD && !swapped) {
          swapped = true;
          fs.writeFileSync(source, '{"format":999,"seed":"untrusted replacement"}');
        }
        return result;
      };
      const destination = path.join(dir, operation + '.wallet');
      try {
        if (operation === 'backup') {
          backupWallet(source, destination, reg);
        } else {
          restoreWallet(source, destination, reg, password);
        }
      } finally {
        fs.openSync = originalOpen;
        fs.closeSync = originalClose;
      }
      assert(swapped);
      const restored = unlockWallet(destination, reg, password);
      try {
        assert.equal(restored.address(), expected);
      } finally {
        restored.lock();
      }
    }
    fs.writeFileSync(source, Buffer.alloc(4097));
    assert.throws(() => readWallet(source, reg), /wallet-size/);
  } finally {
    fs.openSync = originalOpen;
    fs.closeSync = originalClose;
    password.fill(0);
  }
});
