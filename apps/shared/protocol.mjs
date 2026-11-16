import { sha256 } from '@noble/hashes/sha2.js';
import { ed25519 } from '@noble/curves/ed25519.js';

export const CAP = 2099999997690000n;
export const networks = {
  mainnet: { id: 1, prefix: 'crn' },
  testnet: { id: 2, prefix: 'tcrn' },
  regtest: { id: 3, prefix: 'rcrn' },
};
export function check(ok, message) {
  if (!ok) {
    throw new Error(message);
  }
}
export const hex = (bytes) => Array.from(bytes, (x) => x.toString(16).padStart(2, '0')).join('');
export function bytes(value, size) {
  check(
    typeof value === 'string' &&
      /^(?:[0-9a-f]{2})*$/.test(value) &&
      (size === undefined || value.length === size * 2),
    'Invalid hexadecimal data',
  );
  return Uint8Array.from(value.match(/../g) || [], (x) => parseInt(x, 16));
}
export function join(...chunks) {
  const result = new Uint8Array(chunks.reduce((n, b) => n + b.length, 0));
  let offset = 0;
  for (const b of chunks) {
    result.set(b, offset);
    offset += b.length;
  }
  return result;
}
export function integer(value, width) {
  let n = BigInt(value);
  check(n >= 0n && n < 1n << BigInt(width * 8), 'Integer out of range');
  const b = new Uint8Array(width);
  for (let i = width - 1; i >= 0; i--) {
    b[i] = Number(n & 255n);
    n >>= 8n;
  }
  return b;
}
export const hash = (tag, data = new Uint8Array()) =>
  sha256(join(new TextEncoder().encode('CAIRN/1/' + tag + '\0'), data));
export function canonical(value) {
  if (value === null || typeof value !== 'object') {
    return JSON.stringify(value);
  }
  if (Array.isArray(value)) {
    return '[' + value.map(canonical).join(',') + ']';
  }
  return (
    '{' +
    Object.keys(value)
      .sort()
      .map((k) => JSON.stringify(k) + ':' + canonical(value[k]))
      .join(',') +
    '}'
  );
}
export function address(network, publicKey) {
  const net = networks[network];
  check(net && publicKey.length === 32, 'Unsupported network');
  const body = net.prefix + '1' + hex(publicKey);
  return body + hex(hash('address', new TextEncoder().encode(body)).slice(0, 4));
}
export function decodeAddress(network, input) {
  let value = input.trim();
  if (value.startsWith('cairn:')) {
    value = value.slice(6).split('?')[0];
  }
  const net = networks[network];
  check(
    net && value.startsWith(net.prefix + '1') && value.length === net.prefix.length + 73,
    'Use a ' + network + ' Cairn address',
  );
  const pub = bytes(value.slice(net.prefix.length + 1, -8), 32);
  check(address(network, pub) === value, 'Address checksum does not match');
  check(ed25519.Point.fromBytes(pub).isSmallOrder() === false, 'Invalid receiving key');
  return pub;
}
export function grains(value) {
  check(
    typeof value === 'string' && /^(0|[1-9][0-9]{0,8})(\.[0-9]{1,8})?$/.test(value),
    'Enter an amount with up to 8 decimal places',
  );
  const [whole, fraction = ''] = value.split('.');
  const n = BigInt(whole) * 100000000n + BigInt(fraction.padEnd(8, '0'));
  check(n > 0n && n <= CAP, 'Amount out of range');
  return n;
}
export function coins(value, minimum = 2) {
  const n = BigInt(value || '0'),
    sign = n < 0n ? '−' : '',
    abs = n < 0n ? -n : n,
    decimal = (abs % 100000000n)
      .toString()
      .padStart(8, '0')
      .replace(/0+$/, '')
      .padEnd(minimum, '0');
  return (
    sign +
    (abs / 100000000n).toString().replace(/\B(?=(\d{3})+(?!\d))/g, ',') +
    (decimal ? '.' + decimal : '')
  );
}
export function encodeTransaction(t, unsigned = false) {
  check(
    t.inputs.length > 0 &&
      t.inputs.length <= 128 &&
      t.outputs.length > 0 &&
      t.outputs.length <= 128,
    'Transaction size limit',
  );
  const parts = [
    integer(1, 2),
    integer(t.network, 4),
    integer(0, 1),
    integer(0, 4),
    integer(0, 8),
    integer(t.inputs.length, 2),
  ];
  for (const i of t.inputs) {
    parts.push(
      bytes(i.txid, 32),
      integer(i.index, 4),
      bytes(i.pub, 32),
      unsigned ? new Uint8Array(64) : bytes(i.sig, 64),
    );
  }
  parts.push(integer(t.outputs.length, 2));
  for (const o of t.outputs) {
    parts.push(integer(o.amount, 8), bytes(o.pub, 32));
  }
  return join(...parts);
}
export function construct(network, pub, utxos, destination, amount, fee = '1000', reserved = []) {
  const recipient = decodeAddress(network, destination);
  amount = BigInt(amount);
  fee = BigInt(fee);
  check(
    amount >= 1000n && fee >= 1000n && amount + fee <= CAP,
    'Amount or fee is outside wallet policy',
  );
  const held = new Set(reserved),
    inputs = [];
  let total = 0n;
  const eligible = utxos
    .filter((o) => o.mature && !o.reserved && !held.has(o.txid + ':' + o.index))
    .sort((a, b) => (a.txid < b.txid ? -1 : a.txid > b.txid ? 1 : a.index - b.index));
  for (const o of eligible) {
    if (total >= amount + fee) {
      break;
    }
    check(inputs.length < 128, 'Too many small outputs. Consolidate funds first.');
    inputs.push({ txid: o.txid, index: o.index, pub, sig: '00'.repeat(64) });
    total += BigInt(o.amount);
    check(total <= CAP, 'Input sum out of range');
  }
  check(total >= amount + fee, 'Insufficient spendable balance');
  const change = total - amount - fee,
    outputs = [{ amount: String(amount), pub: hex(recipient) }];
  if (change >= 1000n) {
    outputs.push({ amount: String(change), pub });
  } else {
    fee += change;
  }
  return {
    transaction: { network: networks[network].id, inputs, outputs },
    fee: String(fee),
    amount: String(amount),
    destination: address(network, recipient),
  };
}
export function signTransaction(transaction, seed) {
  const unsigned = encodeTransaction(transaction, true);
  for (let i = 0; i < transaction.inputs.length; i++) {
    transaction.inputs[i].sig = hex(
      ed25519.sign(hash('signature', join(unsigned, integer(i, 4))), seed),
    );
  }
  const raw = encodeTransaction(transaction);
  return {
    raw: hex(raw),
    txid: hex(hash('tx', raw)),
    points: transaction.inputs.map((i) => i.txid + ':' + i.index),
  };
}
export function inspect(raw) {
  const b = bytes(raw);
  check(b.length <= 32768, 'Transaction too large');
  let at = 0;
  const take = (n) => {
    check(at + n <= b.length, 'Truncated transaction');
    const v = b.slice(at, at + n);
    at += n;
    return v;
  };
  const number = (n) => {
    let v = 0n;
    for (const c of take(n)) {
      v = v * 256n + BigInt(c);
    }
    return v;
  };
  check(number(2) === 1n, 'Unsupported transaction');
  const network = Number(number(4)),
    kind = Number(number(1));
  number(4);
  number(8);
  const ni = Number(number(2));
  check(ni <= 128, 'Too many inputs');
  const inputs = [];
  for (let i = 0; i < ni; i++) {
    inputs.push({ txid: hex(take(32)), index: Number(number(4)), pub: hex(take(32)) });
    take(64);
  }
  const no = Number(number(2));
  check(no <= 128, 'Too many outputs');
  const outputs = [];
  for (let i = 0; i < no; i++) {
    outputs.push({ amount: String(number(8)), pub: hex(take(32)) });
  }
  check(at === b.length, 'Trailing transaction data');
  return { network, kind, inputs, outputs };
}
