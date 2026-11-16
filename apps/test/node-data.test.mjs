import test from 'node:test';
import assert from 'node:assert/strict';
import { nodeData, committedOutput } from '../shared/node-data.mjs';
import { inspect } from '../shared/protocol.mjs';
import { coinbase, encodeTx, txid } from '../../src/consensus.mjs';
import { reg, alice } from '../../test/helpers.mjs';
test('node display data rejects injected/wrong numeric types before HTML rendering', () => {
  const status = {
    version: 1,
    network: 'regtest',
    height: 3,
    tip: '12'.repeat(32),
    work: '7',
    mempool: 0,
  };
  assert.equal(nodeData('status', status).height, 3);
  assert.throws(() => nodeData('status', { ...status, height: '<img src=x>' }));
  assert.throws(() => nodeData('status', { ...status, height: 1.5 }));
  assert.throws(() => nodeData('status', { ...status, network: 'unknown' }));
});
test('wallet verifies source transaction ID, committed amount and owner before signing', () => {
  const transaction = coinbase(reg, 1, alice, 5000000000n, 0n),
    raw = encodeTx(transaction).toString('hex'),
    id = txid(transaction).toString('hex'),
    response = { txid: id, state: 'confirmed', height: 1, confirmations: 4, raw };
  nodeData('transaction', response, { txid: id });
  assert.throws(() =>
    nodeData('transaction', { ...response, raw: raw.slice(0, -2) + '00' }, { txid: id }),
  );
  const decoded = inspect(raw),
    output = { txid: id, index: 0, amount: '5000000000' };
  assert.equal(committedOutput(output, decoded, alice.toString('hex'), 'regtest'), output);
  assert.throws(() =>
    committedOutput({ ...output, amount: '4999999000' }, decoded, alice.toString('hex'), 'regtest'),
  );
  assert.throws(() => committedOutput(output, decoded, 'ff'.repeat(32), 'regtest'));
  assert.throws(() => committedOutput(output, decoded, alice.toString('hex'), 'mainnet'));
});
