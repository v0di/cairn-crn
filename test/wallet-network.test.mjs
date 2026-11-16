import test from 'node:test';
import fs from 'node:fs';
import assert from 'node:assert/strict';
import path from 'node:path';
import { randomBytes } from 'node:crypto';
import { startNode } from '../src/node.mjs';
import {
  createWallet,
  transfer,
  WalletState,
  reconcile,
  walletBalance,
  walletOutputs,
  walletHistory,
  readWallet,
  construct,
} from '../src/wallet.mjs';
import { address } from '../src/crypto.mjs';
import { encodeBlock, decodeTx, encodeTx } from '../src/consensus.mjs';
import { temp, reg, bob, block } from './helpers.mjs';
import { cli } from './harness.mjs';
import { unhex } from '../src/util.mjs';

test('accepted broadcast with lost reply retains intent and reservation; reconcile recovers', async () => {
  const dir = temp('uncertain'),
    file = path.join(dir, 'alice.wallet'),
    password = Buffer.from(randomBytes(24).toString('hex')),
    addr = createWallet(file, reg, password),
    node = await startNode(path.join(dir, 'node'), reg, { port: 0, rpcPort: 0, allowLocal: true });
  try {
    await node.api.call('mine', { address: addr, count: 4 });
    const original = node.api.call.bind(node.api);
    node.api.call = async (method, params) => {
      const result = await original(method, params);
      if (method === 'submit-tx') {
        node.api.server.closeAllConnections();
      }
      return result;
    };
    await assert.rejects(
      transfer({
        file,
        net: reg,
        dir: path.join(dir, 'node'),
        destination: address(reg, bob),
        amount: '1000000',
        password,
      }),
      /broadcast-uncertain/,
    );
    const state = new WalletState(file);
    const intent = state.list()[0];
    assert.equal(intent.status, 'uncertain');
    assert.equal(state.points().size, 1);
    state.close();
    assert(node.pool.txs.has(intent.id));
    node.api.call = original;
    await reconcile(file, path.join(dir, 'node'));
    const check = new WalletState(file);
    assert.equal(check.list()[0].status, 'broadcast');
    check.close();
    await original('mine', { address: addr, count: 1 });
    const balance = await walletBalance(file, reg, path.join(dir, 'node'));
    assert.equal(balance.reserved, '0');
    const latePeer = {
      ready: true,
      socket: {
        destroyed: false,
        writableLength: 0,
        write() {},
        destroy() {
          throw new Error('honest-peer-must-not-disconnect');
        },
      },
      pending: new Map([['t' + intent.id, Date.now()]]),
    };
    assert.doesNotThrow(() =>
      node.p2p.handle(latePeer, { t: 'object', kind: 't', id: intent.id, data: intent.raw }),
    );
    const fork = block(node.chain.path()[4].b, { pub: bob });
    node.chain.add(encodeBlock(fork));
    node.chain.add(encodeBlock(block(fork, { pub: bob })));
    assert.equal((await original('transaction', { txid: intent.id })).state, 'mempool');
    await reconcile(file, path.join(dir, 'node'));
    const restoredReservation = new WalletState(file);
    assert.equal(restoredReservation.points().size, 1);
    restoredReservation.close();
    const wrong = await cli(
      ['node', 'status', '--network', 'testnet', '--dir', path.join(dir, 'node')],
      { expectFailure: true },
    );
    assert.equal(wrong.code, 1);
    assert.match(wrong.stderr, /node-network/);
  } finally {
    password.fill(0);
    await node.stop();
  }
});

test('shutdown releases sockets and database lease even if saving peers fails', async () => {
  const dir = temp('shutdown-full'),
    node = await startNode(dir, reg, { port: 0, rpcPort: 0, allowLocal: true });
  node.chain.store.savePeers = () => {
    throw new Error('injected-peer-storage-failure');
  };
  await assert.rejects(node.stop(), /injected-peer-storage/);
  assert.equal(node.p2p.server.listening, false);
  assert.equal(node.api.server.listening, false);
  assert.equal(node.chain.store.db, null);
});

test('independent simultaneous wallet CLI sends cannot reserve or spend the same outpoint', async () => {
  const dir = temp('concurrent'),
    file = path.join(dir, 'alice.wallet'),
    password = Buffer.from(randomBytes(24).toString('hex')),
    addr = createWallet(file, reg, password),
    nodeDir = path.join(dir, 'node'),
    node = await startNode(nodeDir, reg, { port: 0, rpcPort: 0, allowLocal: true });
  try {
    await node.api.call('mine', { address: addr, count: 4 });
    const args = [
      'tx',
      'transfer',
      '--network',
      'regtest',
      '--dir',
      nodeDir,
      '--wallet',
      file,
      '--address',
      address(reg, bob),
      '--amount',
      '1000000',
      '--yes',
      '--password-stdin',
    ];
    const results = await Promise.all([
      cli(args, { password, expectFailure: true }),
      cli(args, { password, expectFailure: true }),
    ]);
    assert(
      results.some((r) => r.code === 0),
      JSON.stringify(results.map((r) => ({ code: r.code, stderr: r.stderr }))),
    );
    const used = new Set();
    for (const result of results.filter((r) => r.code === 0)) {
      for (const input of decodeTx(unhex(result.value.raw)).inputs) {
        const point = input.txid.toString('hex') + ':' + input.index;
        assert(!used.has(point));
        used.add(point);
      }
    }
    await node.api.call('mine', { address: addr, count: 1 });
    assert.equal(node.chain.verify().supply, '25000000000');
  } finally {
    password.fill(0);
    await node.stop();
  }
});

test('bounded API pagination and write queue saturation, null message regression', async () => {
  const node = await startNode(temp('bounds'), reg, { port: 0, rpcPort: 0, allowLocal: true });
  try {
    for (let i = 0; i < 130; i++) {
      node.chain.add(
        encodeBlock(block(node.chain.tip.b, { time: reg.genesisTime + BigInt(i + 1) * 10n })),
      );
    }
    const addr = address(reg, node.chain.tip.b.txs[0].outputs[0].pub),
      first = await node.api.call('history', { address: addr });
    assert.equal(first.transactions.length, 128);
    assert.equal(first.next, 128);
    assert.equal(
      (await node.api.call('history', { address: addr, offset: first.next })).transactions.length,
      2,
    );
    let destroyed = false;
    const socket = {
      destroyed: false,
      writableLength: 4 * 1024 * 1024,
      write() {
        throw new Error('must-not-write');
      },
      destroy() {
        destroyed = true;
      },
    };
    node.p2p.send({ socket }, { t: 'inv', kind: 'b', ids: [] });
    assert(destroyed);
    assert.throws(() => node.p2p.handle({}, null), /message-object/);
  } finally {
    await node.stop();
  }
});

test('dishonest UTXO amounts cannot turn a displayed fee into an excessive signed fee', async () => {
  const dir = temp('m14-dishonest-node');
  const file = path.join(dir, 'sender.wallet');
  const password = randomBytes(24);
  const owner = createWallet(file, reg, password);
  const nodeDir = path.join(dir, 'node');
  const node = await startNode(nodeDir, reg, { port: 0, rpcPort: 0, allowLocal: true });
  try {
    await node.api.call('mine', { address: owner, count: 4 });
    const original = node.api.call.bind(node.api);
    node.api.call = async (method, params) => {
      const result = await original(method, params);
      if (method === 'utxos') {
        for (const output of result.outputs) {
          output.amount = '100000000';
        }
      }
      return result;
    };
    await assert.rejects(
      transfer({
        file,
        net: reg,
        dir: nodeDir,
        destination: address(reg, bob),
        amount: '1000000',
        fee: '1000',
        password,
      }),
      /previous-output|committed|input-proof/,
    );
    assert.equal(node.pool.txs.size, 0);
    const state = new WalletState(file);
    try {
      assert.equal(state.list().length, 0);
      assert.equal(state.points().size, 0);
    } finally {
      state.close();
    }
  } finally {
    password.fill(0);
    await node.stop();
  }
});

test('two-step CLI signing enforces the committed fee and hostile pagination terminates', async () => {
  const dir = temp('m14-signing-proof'),
    file = path.join(dir, 'sender.wallet'),
    password = randomBytes(24);
  const owner = createWallet(file, reg, password),
    nodeDir = path.join(dir, 'node');
  const node = await startNode(nodeDir, reg, { port: 0, rpcPort: 0, allowLocal: true });
  try {
    await node.api.call('mine', { address: owner, count: 4 });
    const result = await walletOutputs(nodeDir, owner);
    const built = construct(
      reg,
      Buffer.from(readWallet(file, reg).pub, 'hex'),
      result.outputs,
      address(reg, bob),
      '1000000',
      '1000',
    );
    const unsigned = path.join(dir, 'unsigned.tx');
    fs.writeFileSync(unsigned, encodeTx(built.t));
    const args = [
      'tx',
      'sign',
      '--network',
      'regtest',
      '--dir',
      nodeDir,
      '--wallet',
      file,
      '--file',
      unsigned,
      '--password-stdin',
    ];
    const signed = await cli([...args, '--fee', '1000'], { password });
    assert.equal(signed.value.fee, '1000');
    assert.equal(node.pool.add(decodeTx(unhex(signed.value.raw))), signed.value.txid);
    const wrongFee = await cli([...args, '--fee', '2000'], { password, expectFailure: true });
    assert.equal(wrongFee.code, 1);
    assert.match(wrongFee.stderr, /signing-fee-mismatch/);
    const original = node.api.call.bind(node.api);
    let pages = 0;
    node.api.call = async (method, params) => {
      const page = await original(method, params);
      if (method === 'utxos' || method === 'history') {
        pages++;
        page.next = params.offset === undefined ? 1 : params.offset === 1 ? 2 : 1;
      }
      return page;
    };
    await assert.rejects(walletOutputs(nodeDir, owner), /wallet-page/);
    assert.equal(pages, 3);
    pages = 0;
    await assert.rejects(walletHistory(nodeDir, owner), /wallet-page/);
    assert.equal(pages, 3);
  } finally {
    password.fill(0);
    await node.stop();
  }
});
