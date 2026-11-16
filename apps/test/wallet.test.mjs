import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { randomBytes } from 'node:crypto';
import { encryptSeed, decryptSeed, describe } from '../shared/vault.mjs';
import {
  construct,
  signTransaction,
  grains,
  coins,
  canonical,
  bytes,
} from '../shared/protocol.mjs';
import { createWallet, readWallet, unlockWallet } from '../../src/wallet.mjs';
import { network, decodeTx, validateTx, outpoint } from '../../src/consensus.mjs';
import { publicFromSeed, signMessage } from '../../src/crypto.mjs';
import { temp } from '../../test/helpers.mjs';
const net = network('regtest');
test('browser backup format decrypts in CLI and CLI backup decrypts in browser', async () => {
  const dir = temp('app-interop'),
    password = randomBytes(24).toString('hex'),
    seed = randomBytes(32),
    envelope = await encryptSeed(seed, 'regtest', password),
    file = path.join(dir, 'browser.wallet');
  fs.writeFileSync(file, canonical(envelope));
  const session = unlockWallet(file, net, Buffer.from(password));
  try {
    assert(session.seed.equals(seed));
    assert.equal(session.address(), describe(envelope).address);
  } finally {
    session.lock();
    seed.fill(0);
  }
  const native = path.join(dir, 'native.wallet');
  const addr = createWallet(native, net, Buffer.from(password));
  const recovered = await decryptSeed(readWallet(native, net), password);
  assert.equal(describe(readWallet(native, net)).address, addr);
  assert.equal(publicFromSeed(recovered).toString('hex'), readWallet(native, net).pub);
  recovered.fill(0);
  await assert.rejects(decryptSeed(envelope, 'incorrect password'), /authentication/);
  await assert.rejects(
    decryptSeed({ ...envelope, tag: '00'.repeat(16) }, password),
    /authentication/,
  );
  await assert.rejects(
    decryptSeed({ ...envelope, kdf: { ...envelope.kdf, N: 1073741824 } }, password),
    /Unsupported/,
  );
});
test('browser payment signed bytes are accepted by unchanged Cairn consensus', () => {
  const seed = randomBytes(32),
    pub = publicFromSeed(seed).toString('hex'),
    destination = describe({
      format: 1,
      network: 3,
      kdf: { name: 'scrypt', N: 32768, r: 8, p: 1 },
      salt: '00'.repeat(16),
      nonce: '00'.repeat(12),
      pub: publicFromSeed(Buffer.alloc(32, 1)).toString('hex'),
      ciphertext: '00'.repeat(32),
      tag: '00'.repeat(16),
    }).address;
  const built = construct(
    'regtest',
    pub,
    [{ txid: '12'.repeat(32), index: 0, amount: '5000000000', mature: true, reserved: false }],
    destination,
    '100000000',
    '1000',
  );
  const signed = signTransaction(built.transaction, seed),
    transaction = decodeTx(Buffer.from(signed.raw, 'hex')),
    utxo = new Map([
      [
        outpoint(Buffer.alloc(32, 0x12), 0),
        { pub: Buffer.from(pub, 'hex'), amount: 5000000000n, coinbase: false, height: 1 },
      ],
    ]);
  assert.equal(validateTx(net, transaction, utxo, 5).fee, 1000n);
  assert.deepEqual(
    transaction.outputs.map((o) => o.amount),
    [100000000n, 4899999000n],
  );
  assert.equal(grains('1.00000001'), 100000001n);
  assert.equal(coins(100000001n), '1.00000001');
  assert.throws(() => grains('1e9'));
  assert.throws(() => grains('0.000000001'));
  assert.throws(
    () => construct('regtest', pub, [], destination, '100000000', '1000'),
    /Insufficient/,
  );
  seed.fill(0);
});
test('RFC8032 deterministic signing agrees with OpenSSL', async () => {
  const { ed25519 } = await import('@noble/curves/ed25519.js');
  const seed = bytes('9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60');
  assert(
    Buffer.from(ed25519.sign(new Uint8Array(), seed)).equals(signMessage(seed, Buffer.alloc(0))),
  );
});
