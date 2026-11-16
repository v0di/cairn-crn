// Isolated actual-rule qualification, never connected to or published on a network.
import fs from 'node:fs';
import os from 'node:os';
import assert from 'node:assert/strict';
import { performance } from 'node:perf_hooks';
import { parseArgs } from 'node:util';
import { Chain } from '../src/chain.mjs';
import { Mempool } from '../src/mempool.mjs';
import { network, encodeBlock, txid, signatureMessage, COIN } from '../src/consensus.mjs';
import { signMessage } from '../src/crypto.mjs';
import { block, temp, alice, bob, aliceSeed } from '../test/helpers.mjs';
const { values } = parseArgs({ options: { network: { type: 'string', default: 'testnet' } } });
assert(['mainnet', 'testnet'].includes(values.network));
const net = network(values.network),
  dir = temp('qualification-' + net.name);
let chain = new Chain(dir, net);
const follower = new Chain(temp('qualification-follower-' + net.name), net),
  pool = new Mempool(chain);
const started = performance.now();
try {
  for (let height = 1; height <= net.maturity; height++) {
    const raw = encodeBlock(
      block(chain.tip.b, { net, time: net.genesisTime + BigInt(height) * net.interval }),
    );
    chain.add(raw);
    follower.add(raw);
  }
  const source = chain.mainPath[1].b.txs[0];
  const transaction = {
    version: 1,
    network: net.id,
    kind: 0,
    height: 0,
    extra: 0n,
    inputs: [{ txid: txid(source), index: 0, pub: alice, sig: Buffer.alloc(64) }],
    outputs: [
      { amount: 10n * COIN, pub: bob },
      { amount: 40n * COIN - 1000n, pub: alice },
    ],
  };
  transaction.inputs[0].sig = signMessage(aliceSeed, signatureMessage(transaction, 0));
  pool.add(transaction);
  const raw = encodeBlock(
    block(chain.tip.b, {
      net,
      time: net.genesisTime + BigInt(net.maturity + 1) * net.interval,
      txs: [transaction],
      reward: 50n * COIN + 1000n,
    }),
  );
  chain.add(raw);
  follower.add(raw);
  assert.equal(pool.txs.size, 0);
  const expectedSupply = BigInt(net.maturity + 1) * 50n * COIN;
  const balances = { alice: 0n, bob: 0n };
  for (const output of chain.state.utxo.values()) {
    if (output.pub.equals(alice)) {
      balances.alice += output.amount;
    } else if (output.pub.equals(bob)) {
      balances.bob += output.amount;
    } else {
      assert.fail('unexpected owner');
    }
  }
  assert.equal(balances.bob, 10n * COIN);
  assert.equal(balances.alice, expectedSupply - 10n * COIN);
  const summary = chain.verify();
  assert.equal(summary.supply, String(expectedSupply));
  assert.deepEqual(follower.verify(), summary);
  chain.close();
  chain = new Chain(dir, net);
  assert.deepEqual(chain.verify(), summary);
  const report = {
    network: net.name,
    isolated: true,
    publicConnections: 0,
    consensusOverrides: false,
    blocks: summary.height,
    maturity: net.maturity,
    tip: summary.tip,
    work: String(chain.tip.work),
    supply: summary.supply,
    balances: { alice: String(balances.alice), bob: String(balances.bob) },
    transferConfirmed: true,
    changeAndFeeVerified: true,
    independentReplayAndRestart: true,
    elapsedMs: performance.now() - started,
    node: process.version,
    platform: process.platform,
    cpu: os.cpus()[0].model,
  };
  fs.mkdirSync('evidence/m14', { recursive: true });
  fs.writeFileSync(
    'evidence/m14/qualification-' + net.name + '.json',
    JSON.stringify(report, null, 2) + '\n',
  );
  console.log(JSON.stringify(report));
} finally {
  chain.close();
  follower.close();
}
