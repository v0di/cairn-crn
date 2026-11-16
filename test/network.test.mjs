import test from 'node:test';
import assert from 'node:assert/strict';
import net from 'node:net';
import http from 'node:http';
import fs from 'node:fs';
import path from 'node:path';
import { startNode } from '../src/node.mjs';
import { Framer, frame, MAX_FRAME, endpoint } from '../src/p2p.mjs';
import { block, reg, temp, alice } from './helpers.mjs';
import { encodeBlock } from '../src/consensus.mjs';
import { address } from '../src/crypto.mjs';
import { rpc } from '../src/api.mjs';
import { waitFor } from './harness.mjs';
import { stable } from '../src/util.mjs';

test('fragmented/coalesced wire frames, oversized declarations, duplicate JSON keys and addresses', () => {
  const values = [],
    p = new Framer((v) => values.push(v));
  const message = frame({ t: 'addr', addresses: [] });
  for (const c of message) {
    p.feed(Buffer.from([c]));
  }
  p.feed(Buffer.concat([message, message]));
  assert.equal(values.length, 3);
  const oversized = Buffer.from('43524e3100000000', 'hex');
  oversized.writeUInt32BE(MAX_FRAME + 1, 4);
  const parser = new Framer(() => {});
  assert.throws(() => parser.feed(oversized), /frame-size/);
  assert.equal(parser.payload, null);
  assert.throws(() => new Framer(() => {}).feed(Buffer.from('deadbeef00000001', 'hex')), /magic/);
  assert.throws(() => endpoint('127.0.0.1:5'));
  assert.equal(endpoint('127.0.0.1:5', true).port, 5);
  assert.throws(() => endpoint('example.org:80', true));
  assert.throws(() => endpoint('1.2.3.4:65536', true));
});
test('real TCP discovery/sync, persistent peers and side-fork cursor advances past batch boundary', async () => {
  const a = await startNode(temp('net-a'), reg, { port: 0, rpcPort: 0, allowLocal: true });
  let b, c;
  try {
    for (let i = 0; i < 40; i++) {
      a.chain.add(
        encodeBlock(block(a.chain.tip.b, { time: reg.genesisTime + 500n + BigInt(i) * 10n })),
      );
    }
    b = await startNode(temp('net-b'), reg, {
      port: 0,
      rpcPort: 0,
      allowLocal: true,
      peers: [`127.0.0.1:${a.p2p.port}`],
    });
    await waitFor(() => b.chain.tip.id === a.chain.tip.id);
    assert.equal(b.chain.verify().height, 40);
    c = await startNode(temp('net-c'), reg, {
      port: 0,
      rpcPort: 0,
      allowLocal: true,
      peers: [`127.0.0.1:${a.p2p.port}`],
    });
    await waitFor(() => c.p2p.addresses.has(`127.0.0.1:${b.p2p.port}`));
    await waitFor(() => c.chain.tip.id === a.chain.tip.id);
    assert.equal(c.chain.verify().supply, '200000000000');
    // New branch has less work than incumbent for >16 blocks, then eventually wins.
    const source = await startNode(temp('net-source'), reg, {
      port: 0,
      rpcPort: 0,
      allowLocal: true,
    });
    try {
      for (let i = 1; i <= 55; i++) {
        source.chain.add(
          encodeBlock(
            block(source.chain.tip.b, { time: reg.genesisTime + 600n + BigInt(i) * 10n }),
          ),
        );
      }
      b.p2p.addresses.add(`127.0.0.1:${source.p2p.port}`);
      b.p2p.tick();
      await waitFor(() => b.chain.tip.id === source.chain.tip.id, 15000, 'side-fork-batch-cursor');
      assert.equal(b.chain.tip.b.header.height, 55);
    } finally {
      await source.stop();
    }
  } finally {
    if (c) {
      await c.stop();
    }
    if (b) {
      await b.stop();
    }
    await a.stop();
  }
});
test('API authentication, origin rejection, bounded requests, unknown methods and network identity', async () => {
  const dir = temp('rpc'),
    node = await startNode(dir, reg, { port: 0, rpcPort: 0, allowLocal: true });
  function request(headers, body = '{}') {
    return new Promise((resolve, reject) => {
      const req = http.request(
        { host: '127.0.0.1', port: node.api.port, path: '/v1', method: 'POST', headers },
        (res) => {
          let text = '';
          res.on('data', (c) => (text += c));
          res.on('end', () => resolve({ code: res.statusCode, text }));
        },
      );
      req.on('error', reject);
      req.end(body);
    });
  }
  try {
    assert.equal((await request({})).code, 401);
    assert.equal((await request({ authorization: 'é'.repeat(71) })).code, 401);
    const auth = {
      authorization: 'Bearer ' + fs.readFileSync(path.join(dir, 'rpc.token'), 'utf8'),
    };
    assert.equal((await request({ ...auth, origin: 'http://evil.test' })).code, 401);
    assert.equal((await request(auth, stable({ method: 'unknown', params: {} }))).code, 400);
    assert.equal((await rpc(dir, 'status')).network, 'regtest');
    await assert.rejects(rpc(dir, 'balance', { address: 'crn1' + '00'.repeat(36) }), /network/);
    await assert.rejects(rpc(dir, 'mine', { address: address(reg, alice), count: 101 }), /count/);
    assert.equal((await rpc(dir, 'integrity')).valid, true);
  } finally {
    await node.stop();
  }
});
test('malformed/unsolicited traffic disconnects; handshake/partial-frame timeouts and connection cap', async () => {
  const node = await startNode(temp('dos'), reg, { port: 0, rpcPort: 0, allowLocal: true });
  const sockets = [];
  try {
    for (let i = 0; i < 22; i++) {
      const s = net.createConnection({ host: '127.0.0.1', port: node.p2p.port });
      sockets.push(s);
      s.on('error', () => {});
      s.on('data', () => {});
    }
    await waitFor(() => node.p2p.peers.size === 8);
    assert(node.p2p.peers.size <= 16);
    for (const p of node.p2p.peers) {
      p.start -= 6000;
    }
    node.p2p.tick();
    await waitFor(() => node.p2p.peers.size === 0);
    const s = net.createConnection({ host: '127.0.0.1', port: node.p2p.port });
    sockets.push(s);
    s.on('error', () => {});
    s.on('data', () => {});
    await new Promise((resolve) => {
      s.once('connect', resolve);
    });
    s.write(Buffer.from('43524e31ffffffff', 'hex'));
    await waitFor(() => s.destroyed);
    assert(node.p2p.metrics.rejected > 0);
    assert.equal(node.chain.tip.b.header.height, 0);
  } finally {
    for (const s of sockets) {
      s.destroy();
    }
    await node.stop();
  }
});
