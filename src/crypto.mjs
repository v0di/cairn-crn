import {
  createHash,
  createPrivateKey,
  createPublicKey,
  sign,
  verify,
  randomBytes,
} from 'node:crypto';
import { need, hex, unhex } from './util.mjs';

export function hash(tag, b = Buffer.alloc(0)) {
  return createHash('sha256').update(`CAIRN/1/${tag}\0`, 'ascii').update(b).digest();
}
export const rawSHA256 = (b) => createHash('sha256').update(b).digest();
const PUB = Buffer.from('302a300506032b6570032100', 'hex');
const PRIV = Buffer.from('302e020100300506032b657004220420', 'hex');
const P = (1n << 255n) - 19n;
const L = (1n << 252n) + 27742317777372353535851937790883648493n;
function little(b) {
  return BigInt('0x' + hex(Buffer.from(b).reverse()));
}
const weak = new Set([
  '00'.repeat(32),
  '01' + '00'.repeat(31),
  'ec' + 'ff'.repeat(30) + '7f',
  '26e8958fc2b227b045c3f489f2ef98f0d5dfac05d3c63339b13802886d53fc05',
  'c7176a703d4dd84fba3c0b760d10670f2a2053fa2c39ccc64ec7fd7792ac037a',
]);
export function canonicalPoint(b) {
  if (!Buffer.isBuffer(b) || b.length !== 32) {
    return false;
  }
  const y = Buffer.from(b);
  y[31] &= 127;
  return little(y) < P && !weak.has(hex(y));
}
export function publicObject(b) {
  need(canonicalPoint(b), 'public-key');
  return createPublicKey({ key: Buffer.concat([PUB, b]), format: 'der', type: 'spki' });
}
export function privateObject(seed) {
  need(seed.length === 32, 'seed');
  const encoded = Buffer.concat([PRIV, seed]);
  try {
    return createPrivateKey({ key: encoded, format: 'der', type: 'pkcs8' });
  } finally {
    encoded.fill(0);
  }
}
export function publicFromSeed(seed) {
  return createPublicKey(privateObject(seed)).export({ format: 'der', type: 'spki' }).subarray(-32);
}
export function newSeed() {
  return randomBytes(32);
}
export function signMessage(seed, message) {
  return sign(null, message, privateObject(seed));
}
export function verifyMessage(pub, msg, sig) {
  if (
    !canonicalPoint(pub) ||
    !Buffer.isBuffer(sig) ||
    sig.length !== 64 ||
    !canonicalPoint(sig.subarray(0, 32)) ||
    little(sig.subarray(32)) >= L
  ) {
    return false;
  }
  try {
    return verify(null, msg, publicObject(pub), sig);
  } catch {
    return false;
  }
}
export function address(net, pub) {
  need(canonicalPoint(pub), 'public-key');
  const body = `${net.prefix}1${hex(pub)}`;
  return body + hex(hash('address', Buffer.from(body, 'ascii')).subarray(0, 4));
}
export function decodeAddress(net, s) {
  need(
    typeof s === 'string' && s.length === net.prefix.length + 73 && s.startsWith(net.prefix + '1'),
    'address-network',
  );
  const pub = unhex(s.slice(net.prefix.length + 1, -8), 32);
  need(address(net, pub) === s, 'address-checksum');
  return pub;
}
