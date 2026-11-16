import { scryptAsync } from '@noble/hashes/scrypt.js';
import { ed25519 } from '@noble/curves/ed25519.js';
import { address, bytes, hex, canonical, check, networks } from './protocol.mjs';

const kdf = { name: 'scrypt', N: 32768, r: 8, p: 1 };
export function validateEnvelope(v) {
  check(
    v &&
      Object.keys(v).sort().join(',') === 'ciphertext,format,kdf,network,nonce,pub,salt,tag' &&
      v.format === 1 &&
      Object.values(networks).some((n) => n.id === v.network) &&
      canonical(v.kdf) === canonical(kdf),
    'Unsupported Cairn backup',
  );
  for (const [key, size] of [
    ['ciphertext', 32],
    ['nonce', 12],
    ['pub', 32],
    ['salt', 16],
    ['tag', 16],
  ]) {
    bytes(v[key], size);
  }
  return v;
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
async function derive(password, salt) {
  const encoded = new TextEncoder().encode(password);
  check(encoded.length >= 12 && encoded.length <= 1024, 'Use a password of 12–1024 bytes');
  try {
    return await scryptAsync(encoded, salt, {
      N: 32768,
      r: 8,
      p: 1,
      dkLen: 32,
      maxmem: 64 * 1024 * 1024,
      asyncTick: 8,
    });
  } finally {
    encoded.fill(0);
  }
}
export async function encryptSeed(seed, network, password) {
  check(seed.length === 32 && networks[network], 'Invalid wallet seed or network');
  const random = (n) => crypto.getRandomValues(new Uint8Array(n));
  const v = {
    format: 1,
    network: networks[network].id,
    kdf,
    salt: hex(random(16)),
    nonce: hex(random(12)),
    pub: hex(ed25519.getPublicKey(seed)),
  };
  const key = await derive(password, bytes(v.salt));
  try {
    const imported = await crypto.subtle.importKey('raw', key, 'AES-GCM', false, ['encrypt']);
    const encrypted = new Uint8Array(
      await crypto.subtle.encrypt(
        {
          name: 'AES-GCM',
          iv: bytes(v.nonce),
          additionalData: new TextEncoder().encode(canonical(metadata(v))),
          tagLength: 128,
        },
        imported,
        seed,
      ),
    );
    return { ...v, ciphertext: hex(encrypted.slice(0, 32)), tag: hex(encrypted.slice(32)) };
  } finally {
    key.fill(0);
  }
}
export async function decryptSeed(envelope, password) {
  const v = validateEnvelope(envelope),
    key = await derive(password, bytes(v.salt));
  let seed;
  try {
    const imported = await crypto.subtle.importKey('raw', key, 'AES-GCM', false, ['decrypt']);
    const encrypted = bytes(v.ciphertext + v.tag);
    seed = new Uint8Array(
      await crypto.subtle.decrypt(
        {
          name: 'AES-GCM',
          iv: bytes(v.nonce),
          additionalData: new TextEncoder().encode(canonical(metadata(v))),
          tagLength: 128,
        },
        imported,
        encrypted,
      ),
    );
    check(hex(ed25519.getPublicKey(seed)) === v.pub, 'Wallet key mismatch');
    return seed;
  } catch {
    seed?.fill(0);
    throw new Error('Password or backup authentication failed');
  } finally {
    key.fill(0);
  }
}
export function describe(envelope) {
  validateEnvelope(envelope);
  const network = Object.keys(networks).find((n) => networks[n].id === envelope.network);
  return { network, pub: envelope.pub, address: address(network, bytes(envelope.pub)) };
}
