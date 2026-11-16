import { check, CAP, hash, hex, bytes, inspect, networks } from './protocol.mjs';
const object = (value) => value && typeof value === 'object' && !Array.isArray(value);
const integer = (value) => Number.isInteger(value) && value >= 0 && value <= 0xffffffff;
const digest = (value) => typeof value === 'string' && /^[0-9a-f]{64}$/.test(value);
const money = (value, signed = false) =>
  typeof value === 'string' &&
  (signed ? /^-?(0|[1-9][0-9]{0,15})$/ : /^(0|[1-9][0-9]{0,15})$/).test(value) &&
  BigInt(value) <= CAP &&
  BigInt(value) >= -CAP;
const page = (value) => value === null || integer(value);
export function nodeData(method, value, params = {}) {
  check(object(value), 'Invalid node response');
  if (method === 'status') {
    check(
      value.version === 1 &&
        Object.hasOwn(networks, value.network) &&
        integer(value.height) &&
        digest(value.tip) &&
        typeof value.work === 'string' &&
        /^[0-9]{1,100}$/.test(value.work) &&
        integer(value.mempool),
      'Invalid node status',
    );
  } else if (method === 'balance' || method === 'utxos') {
    check(
      Object.hasOwn(networks, value.network) &&
        digest(value.tip) &&
        ['confirmed', 'immature', 'reserved', 'spendable'].every((key) => money(value[key])) &&
        money(value.unconfirmed, true),
      'Invalid node balance',
    );
    if (method === 'utxos') {
      check(
        Array.isArray(value.outputs) &&
          value.outputs.length <= 2048 &&
          page(value.next) &&
          value.outputs.every(
            (output) =>
              object(output) &&
              digest(output.txid) &&
              integer(output.index) &&
              money(output.amount) &&
              BigInt(output.amount) > 0n &&
              integer(output.height) &&
              typeof output.coinbase === 'boolean' &&
              typeof output.mature === 'boolean' &&
              typeof output.reserved === 'boolean',
          ),
        'Invalid node outputs',
      );
    }
  } else if (method === 'history') {
    check(
      digest(value.tip) &&
        page(value.next) &&
        Array.isArray(value.transactions) &&
        value.transactions.length <= 128 &&
        value.transactions.every(
          (tx) =>
            object(tx) &&
            digest(tx.txid) &&
            integer(tx.confirmations) &&
            (tx.height === null || integer(tx.height)) &&
            typeof tx.coinbase === 'boolean',
        ),
      'Invalid node history',
    );
  } else if (method === 'transaction') {
    check(
      digest(value.txid) &&
        value.txid === params.txid &&
        ['unknown', 'mempool', 'confirmed'].includes(value.state) &&
        integer(value.confirmations),
      'Invalid transaction status',
    );
    if (value.state === 'confirmed') {
      check(integer(value.height), 'Invalid transaction height');
    }
    if (value.state !== 'unknown') {
      check(
        typeof value.raw === 'string' &&
          value.raw.length <= 65536 &&
          hex(hash('tx', bytes(value.raw))) === value.txid,
        'Node transaction bytes do not match their ID',
      );
      inspect(value.raw);
    }
  } else if (method === 'submit-tx') {
    check(value.accepted === true && digest(value.txid), 'Invalid transaction acknowledgment');
  }
  return value;
}
export function committedOutput(output, transaction, pub, network) {
  check(
    transaction && transaction.network === networks[network].id,
    'Previous transaction uses another network',
  );
  const previous = transaction.outputs[output.index];
  check(
    previous && previous.pub === pub && previous.amount === output.amount,
    'Node output does not match the committed amount and owner',
  );
  return output;
}
