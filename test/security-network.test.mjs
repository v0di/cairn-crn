import fs from 'node:fs';
import test from 'node:test';
import assert from 'node:assert/strict';
import { endpoint, P2P } from '../src/p2p.mjs';
import { startNode } from '../src/node.mjs';
import { Chain } from '../src/chain.mjs';
import { Mempool } from '../src/mempool.mjs';
import { reg, temp, block } from './helpers.mjs';
import { encodeBlock } from '../src/consensus.mjs';
import { DatabaseSync } from 'node:sqlite';
import path from 'node:path';

test('public discovery rejects shared, documentation, benchmark and transition addresses', () => {
  const rejected = [
    '0.1.2.3',
    '10.0.0.1',
    '100.64.0.1',
    '100.127.255.254',
    '127.0.0.1',
    '169.254.1.1',
    '172.16.0.1',
    '192.0.0.8',
    '192.0.2.1',
    '192.88.99.1',
    '192.168.1.1',
    '198.18.0.1',
    '198.51.100.1',
    '203.0.113.1',
    '224.0.0.1',
    '255.255.255.255',
  ];
  for (const ip of rejected) {
    assert.throws(() => endpoint(ip + ':19371'), /nonpublic-peer/, ip);
    assert.equal(endpoint(ip + ':19371', true).ip, ip);
  }
  for (const ip of [
    '::',
    '::1',
    '::ffff:7f00:1',
    '64:ff9b::7f00:1',
    '100::1',
    '2001::1',
    '2001:db8::1',
    '2002:7f00:1::',
    '3fff::1',
    'fc00::1',
    'fe80::1',
    'ff02::1',
  ]) {
    assert.throws(() => endpoint('[' + ip + ']:19371'), /nonpublic-peer/, ip);
  }
  for (const ip of [
    '8.8.8.8',
    '100.128.0.1',
    '172.32.0.1',
    '192.169.0.1',
    '198.17.0.1',
    '223.255.255.254',
  ]) {
    assert.equal(endpoint(ip + ':19371').ip, ip);
  }
  assert.equal(endpoint('[2606:4700:4700::1111]:19371').port, 19371);
  assert.throws(() => endpoint('8.8.8.8:01937'), /peer-address/);
});

test('failed node construction releases its database lease for corrected startup', async () => {
  const dir = temp('m14-startup-failure');
  await assert.rejects(startNode(dir, reg, { peers: ['invalid-peer'] }), /peer-address/);
  const reopened = new Chain(dir, reg);
  try {
    assert.equal(reopened.verify().height, 0);
  } finally {
    reopened.close();
  }
});

test('missing stored block records cannot silently reset an existing chain to genesis', () => {
  const dir = temp('m14-lost-blocks');
  const chain = new Chain(dir, reg);
  chain.add(encodeBlock(block(chain.tip.b)));
  chain.close();
  const damaged = new DatabaseSync(path.join(dir, 'chain.sqlite'));
  damaged.exec('DELETE FROM blocks');
  damaged.close();
  assert.throws(() => new Chain(dir, reg), /stored-genesis-missing/);
});

test('learned peer tables revalidate persisted addresses and bound concentration without overriding manual peers', async () => {
  const chain = new Chain(temp('m14-peer-diversity'), reg);
  let p2p;
  try {
    chain.store.savePeers(['100.64.0.1:19371', '127.0.0.1:19371', '8.8.1.1:19371']);
    p2p = new P2P(chain, new Mempool(chain), { peers: ['127.0.0.1:10001'] });
    assert(!p2p.addresses.has('100.64.0.1:19371'));
    assert(!p2p.addresses.has('127.0.0.1:19371'));
    assert(p2p.addresses.has('127.0.0.1:10001'));
    for (let i = 1; i <= 20; i++) {
      p2p.learn('8.8.2.' + i + ':19371');
    }
    assert.equal([...p2p.addresses].filter((value) => value.startsWith('8.8.')).length, 8);
    p2p.learn('9.9.9.9:19371');
    assert(p2p.addresses.has('9.9.9.9:19371'));
  } finally {
    await p2p?.stop();
    chain.close();
  }
});

test('public address gossip never discloses manually configured private topology', async () => {
  const chain = new Chain(temp('m14-private-gossip'), reg);
  let p2p;
  try {
    p2p = new P2P(chain, new Mempool(chain), {
      peers: ['127.0.0.1:10001', '192.168.50.10:10002', '8.8.8.8:19371'],
    });
    const sent = [];
    p2p.send = (_peer, message) => sent.push(message);
    const peer = { ip: '9.9.9.9', ready: false, pending: new Map(), syncing: false };
    const nonce = p2p.session === '00'.repeat(16) ? '01'.repeat(16) : '00'.repeat(16);
    p2p.handle(peer, {
      t: 'hello',
      version: 1,
      network: reg.id,
      genesis: chain.tip.id,
      listen: 19371,
      nonce,
    });
    const addresses = sent.find((message) => message.t === 'addr').addresses;
    assert(addresses.length > 0);
    assert(!addresses.includes('127.0.0.1:10001'));
    assert(!addresses.includes('192.168.50.10:10002'));
    for (const value of addresses) {
      assert.doesNotThrow(() => endpoint(value));
    }
  } finally {
    await p2p?.stop();
    chain.close();
  }
});

test('lost or zero-length chain database cannot silently reinitialize an existing data directory', () => {
  for (const mode of ['zero', 'missing']) {
    const directory = temp('m14-whole-database-' + mode);
    const original = new Chain(directory, reg);
    original.add(encodeBlock(block(original.tip.b)));
    assert.equal(original.verify().supply, '5000000000');
    original.close();
    const database = path.join(directory, 'chain.sqlite');
    if (mode === 'zero') {
      fs.truncateSync(database, 0);
    } else {
      fs.unlinkSync(database);
    }
    let reopened;
    try {
      assert.throws(() => {
        reopened = new Chain(directory, reg);
      }, /database-history-lost|database-truncated/);
    } finally {
      reopened?.close();
    }
  }
});
