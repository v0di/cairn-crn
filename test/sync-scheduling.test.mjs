import test from 'node:test';
import assert from 'node:assert/strict';
import { startNode } from '../src/node.mjs';
import { Chain } from '../src/chain.mjs';
import { Mempool } from '../src/mempool.mjs';
import { P2P } from '../src/p2p.mjs';
import { encodeBlock, txid } from '../src/consensus.mjs';
import { hex } from '../src/util.mjs';
import { block, reg, temp, signedSpend } from './helpers.mjs';
import { waitFor } from './harness.mjs';

test('a transaction mined before its requested reply cannot block real TCP history synchronization', async () => {
  const source = await startNode(temp('m16-mined-before-get-source'), reg, {
    port: 0,
    rpcPort: 0,
    allowLocal: true,
  });
  let follower,
    raced = false;
  const handle = source.p2p.handle;
  try {
    for (let height = 1; height <= 4; height++) {
      source.chain.add(
        encodeBlock(
          block(source.chain.tip.b, { time: reg.genesisTime + 500n + BigInt(height) * 10n }),
        ),
      );
    }
    const payment = signedSpend(txid(source.chain.mainPath[1].b.txs[0]), 5000000000n);
    const id = source.pool.add(payment);
    // Inject the real race at the wire request boundary. Every newly mined block
    // still passes production consensus and real TCP carries every response.
    source.p2p.handle = function (peer, message) {
      if (!raced && message.t === 'get' && message.kind === 't' && message.ids.includes(id)) {
        raced = true;
        for (let height = 5; height <= 12; height++) {
          source.chain.add(
            encodeBlock(
              block(source.chain.tip.b, {
                time: reg.genesisTime + 500n + BigInt(height) * 10n,
                txs: height === 5 ? [payment] : [],
                reward: height === 5 ? 5000001000n : 5000000000n,
              }),
            ),
          );
        }
        assert.equal(source.pool.txs.size, 0);
      }
      return handle.call(this, peer, message);
    };
    follower = await startNode(temp('m16-mined-before-get-follower'), reg, {
      port: 0,
      rpcPort: 0,
      allowLocal: true,
      peers: [`127.0.0.1:${source.p2p.port}`],
    });
    await waitFor(
      () => raced && follower.chain.tip.id === source.chain.tip.id,
      5000,
      'block-progress-with-unanswered-tx',
    );
    assert.equal(follower.chain.tip.header.height, 12);
    assert(follower.chain.state.ids.has(hex(txid(payment))));
    assert.equal(follower.chain.verify().supply, '60000000000');
    assert(
      [...follower.p2p.peers].some((peer) => peer.pending.has('t' + id)),
      'the unanswered transaction is still in flight while history catches up',
    );
    assert.equal(follower.p2p.metrics.rejected, 0);
  } finally {
    source.p2p.handle = handle;
    await follower?.stop();
    await source.stop();
  }
});

test('transaction requests reserve four block slots and repeated inventories respect cumulative per-kind bounds', async () => {
  const chain = new Chain(temp('m16-request-slots'), reg);
  const p2p = new P2P(chain, new Mempool(chain), { allowLocal: true });
  const messages = [];
  p2p.send = (peer, message) => messages.push(message);
  const peer = { ready: true, syncing: false, pending: new Map() };
  const ids = (from, count) =>
    Array.from({ length: count }, (_, index) => (from + index).toString(16).padStart(64, '0'));
  try {
    p2p.handle(peer, { t: 'inv', kind: 't', ids: ids(1, 32) });
    assert.equal(peer.pending.size, 28);
    p2p.handle(peer, { t: 'inv', kind: 't', ids: ids(33, 32) });
    assert.equal(peer.pending.size, 28);
    p2p.sync(peer);
    assert.equal(messages.at(-1).t, 'sync');
    p2p.handle(peer, { t: 'inv', kind: 'b', ids: ids(100, 8) });
    assert.equal(peer.pending.size, 32);
    assert.equal(messages.at(-1).ids.length, 4);
    const count = messages.length;
    p2p.handle(peer, { t: 'inv', kind: 'b', ids: ids(108, 8) });
    assert.equal(messages.length, count);
    assert.equal(peer.pending.size, 32);
  } finally {
    await p2p.stop();
    chain.close();
  }
});
