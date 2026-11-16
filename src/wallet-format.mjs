import { fields, need, stable, unhex } from './util.mjs';
export const KDF = Object.freeze({ name: 'scrypt', N: 32768, r: 8, p: 1 });
export function validateWalletEnvelope(value, net) {
  fields(value, ['format', 'network', 'kdf', 'salt', 'nonce', 'pub', 'ciphertext', 'tag']);
  need(
    value.format === 1 &&
      [1, 2, 3].includes(value.network) &&
      value.network === net.id &&
      stable(value.kdf) === stable(KDF),
    'wallet-format-network-kdf',
  );
  unhex(value.salt, 16);
  unhex(value.nonce, 12);
  unhex(value.pub, 32);
  unhex(value.ciphertext, 32);
  unhex(value.tag, 16);
  return value;
}
