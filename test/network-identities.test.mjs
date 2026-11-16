import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import { startNode } from '../src/node.mjs';
import { Chain } from '../src/chain.mjs';
import {
  network,
  genesis,
  blockid,
  encodeBlock,
  decodeBlock,
  MAX_MONEY,
} from '../src/consensus.mjs';
import { address, decodeAddress } from '../src/crypto.mjs';
import { temp, alice } from './helpers.mjs';
import { waitFor } from './harness.mjs';

test('mainnet/testnet/regtest identities, configurations, storage and templates remain separate', async () => {
  const names = ['mainnet', 'testnet', 'regtest'];
  const nodes = [];
  try {
    for (const name of names) {
      const net = network(name);
      const config = JSON.parse(fs.readFileSync('configs/' + name + '.json', 'utf8'));
      const dir = temp('m14-' + name);
      assert.equal(config.network, name);
      assert.equal(config.genesis, blockid(genesis(net)).toString('hex'));
      assert.equal(config.port, net.port);
      assert.equal(config.rpcPort, net.rpc);
      assert.equal(config.dir, '.cairn/' + name);
      const node = await startNode(dir, net, {
        port: 0,
        rpcPort: 0,
        bind: '127.0.0.1',
        allowLocal: true,
      });
      nodes.push(node);
      const receiving = address(net, alice);
      const result = await node.api.call('template', { address: receiving });
      const candidate = decodeBlock(Buffer.from(result.raw, 'hex'));
      assert.equal(candidate.header.network, net.id);
      assert.equal(candidate.header.height, 1);
      assert.equal(candidate.header.target, net.initial);
      assert.equal(candidate.txs[0].outputs[0].amount, 5000000000n);
      assert.equal(node.chain.verify().supply, '0');
      if (name !== 'regtest') {
        await assert.rejects(
          node.api.call('mine', { address: receiving, count: 1 }),
          /local-mining-regtest-only/,
        );
      }
      for (const other of names.filter((value) => value !== name)) {
        const foreign = network(other);
        assert.throws(() => decodeAddress(foreign, receiving), /address-network/);
        assert.throws(() => node.chain.add(encodeBlock(genesis(foreign))), /block-identity/);
      }
    }
    assert.equal(new Set(nodes.map((node) => node.chain.tip.id)).size, 3);
    assert.equal(new Set(names.map((name) => network(name).port)).size, 3);
    assert.equal(MAX_MONEY, 2099999997690000n);
    // Real TCP wrong-network handshakes, restricted to loopback only.
    for (let i = 0; i < nodes.length; i++) {
      nodes[i].p2p.addresses.add('127.0.0.1:' + nodes[(i + 1) % nodes.length].p2p.port);
      nodes[i].p2p.tick();
    }
    await waitFor(
      () => nodes.every((node) => node.p2p.metrics.rejected > 0),
      10000,
      'network-isolation',
    );
    assert(nodes.every((node) => [...node.p2p.peers].every((peer) => !peer.ready)));
    const dir = nodes[0].chain.store.dir;
    await nodes[0].stop();
    assert.throws(() => new Chain(dir, network('testnet')), /database-network-format/);
    const reopened = new Chain(dir, network('mainnet'));
    try {
      assert.equal(reopened.verify().height, 0);
    } finally {
      reopened.close();
    }
  } finally {
    await Promise.allSettled(nodes.map((node) => node.stop()));
  }
});
