import http from 'node:http';
import fs from 'node:fs';
import path from 'node:path';
import { randomBytes } from 'node:crypto';
import { decodeTx, encodeBlock, encodeTx, txid, outpoint } from './consensus.mjs';
import { decodeAddress } from './crypto.mjs';
import { template, mineAsync } from './mining.mjs';
import { atomicWrite, hex, unhex, need, safeEqual, parseJSON, stable, decimal } from './util.mjs';

export class API {
  constructor(chain, pool, p2p, options = {}) {
    this.chain = chain;
    this.pool = pool;
    this.p2p = p2p;
    this.options = options;
    this.mining = false;
    this.mined = 0;
    this.abortMining = new AbortController();
    this.stopped = false;
    const tokenFile = path.join(chain.store.dir, 'rpc.token');
    if (!fs.existsSync(tokenFile)) {
      atomicWrite(tokenFile, hex(randomBytes(32)), false);
    }
    this.token = fs.readFileSync(tokenFile, 'utf8');
    unhex(this.token, 32);
  }
  async start() {
    this.server = http.createServer(
      {
        maxHeaderSize: 4096,
        requestTimeout: 10000,
        headersTimeout: 5000,
        connectionsCheckingInterval: 1000,
      },
      (req, res) => this.receive(req, res),
    );
    this.server.maxConnections = 8;
    this.server.keepAliveTimeout = 1000;
    await new Promise((resolve, reject) => {
      this.server.once('error', reject);
      this.server.listen(this.options.port ?? this.chain.net.rpc, '127.0.0.1', resolve);
    });
    this.port = this.server.address().port;
    atomicWrite(
      path.join(this.chain.store.dir, 'node.json'),
      stable({ version: 1, network: this.chain.net.name, port: this.port, pid: process.pid }),
    );
    return this.port;
  }
  async receive(req, res) {
    const reply = (status, value) => {
      if (!res.destroyed) {
        let raw = stable(value);
        if (Buffer.byteLength(raw) > 2100000) {
          status = 400;
          raw = stable({ error: 'response-size' });
        }
        res.writeHead(status, { 'content-type': 'application/json', 'cache-control': 'no-store' });
        res.end(raw);
      }
    };
    if (
      req.method !== 'POST' ||
      req.url !== '/v1' ||
      !safeEqual(req.headers.authorization || '', 'Bearer ' + this.token) ||
      req.headers.origin !== undefined
    ) {
      reply(401, { error: 'unauthorised' });
      req.resume();
      return;
    }
    try {
      const declared = req.headers['content-length'];
      if (declared !== undefined) {
        need(/^[0-9]{1,7}$/.test(declared) && Number(declared) <= 2100000, 'request-size');
      }
      const chunks = [];
      let bytes = 0;
      req.setTimeout(5000, () => req.destroy());
      for await (const chunk of req) {
        bytes += chunk.length;
        need(bytes <= 2100000, 'request-size');
        chunks.push(chunk);
      }
      const body = parseJSON(Buffer.concat(chunks));
      need(
        body &&
          typeof body.method === 'string' &&
          body.params &&
          typeof body.params === 'object' &&
          Object.keys(body).sort().join(',') === 'method,params',
        'request',
      );
      const result = await this.call(body.method, body.params);
      reply(200, { result });
    } catch (e) {
      reply(400, { error: e.code || e.message || 'request-failed' });
    }
  }
  async call(method, p) {
    need(!this.stopped, 'node-stopping');
    const chain = this.chain;
    switch (method) {
      case 'status':
        return {
          version: 1,
          network: chain.net.name,
          height: chain.tip.b.header.height,
          tip: chain.tip.id,
          work: String(chain.tip.work),
          mempool: this.pool.txs.size,
          utxos: chain.state.utxo.size,
          diskBytes: chain.store.bytes(),
          rssBytes: process.memoryUsage().rss,
          mining: this.mining,
          mined: this.mined,
          storageError: chain.storageError || null,
          storageFormat: chain.store.meta('format'),
          resources: {
            limits: chain.limits,
            used: {
              blocks: chain.entries.size,
              rawBlockBytes: chain.totalBytes,
              utxos: chain.state.utxo.size,
              transactionIds: chain.state.ids.size,
            },
            caches: { bodies: chain.bodyCache.stats(), undo: chain.undoCache.stats() },
          },
        };
      case 'peers':
        return this.p2p.status();
      case 'shutdown':
        setImmediate(() => {
          Promise.resolve(this.options.shutdown?.()).catch((e) => {
            process.stderr.write(stable({ shutdownError: e.code || e.message }) + '\n');
            process.exitCode = 1;
          });
        });
        return { shuttingDown: true };
      case 'verify':
        return chain.verify();
      case 'integrity':
        return { valid: chain.store.integrity() };
      case 'balance':
      case 'utxos':
      case 'history': {
        const pub = decodeAddress(chain.net, p.address),
          height = chain.tip.b.header.height + 1;
        const offset = p.offset ?? 0;
        need(Number.isInteger(offset) && offset >= 0 && offset <= 200000, 'page-offset');
        if (method === 'history') {
          const confirmed = chain.history(pub);
          const pending = [...this.pool.txs]
            .filter(
              ([, x]) =>
                x.t.outputs.some((o) => o.pub.equals(pub)) ||
                x.t.inputs.some((i) => i.pub.equals(pub)),
            )
            .map(([id]) => ({
              txid: id,
              confirmations: 0,
              height: null,
              coinbase: false,
            }));
          const transactions = [];
          let index = 0;
          for (const record of (function* () {
            yield* confirmed;
            yield* pending;
          })()) {
            if (index++ < offset) {
              continue;
            }
            if (transactions.length === 128) {
              return { tip: chain.tip.id, transactions, next: offset + 128 };
            }
            transactions.push(record);
          }
          return { tip: chain.tip.id, transactions, next: null };
        }
        const outputs = [];
        let confirmed = 0n,
          immature = 0n,
          reserved = 0n,
          unconfirmed = 0n;
        let matched = 0;
        for (const [point, o] of chain.state.utxo) {
          if (o.pub.equals(pub)) {
            const mature = !o.coinbase || height - o.height >= chain.net.maturity,
              held = this.pool.spent.has(point);
            confirmed += o.amount;
            if (!mature) {
              immature += o.amount;
            }
            if (held) {
              reserved += o.amount;
            }
            const [id, index] = point.split(':');
            if (method === 'utxos' && matched >= offset && outputs.length < 2048) {
              outputs.push({
                txid: id,
                index: Number(index),
                amount: String(o.amount),
                height: o.height,
                coinbase: o.coinbase,
                mature,
                reserved: held,
              });
            }
            matched++;
          }
        }
        for (const x of this.pool.txs.values()) {
          for (const o of x.t.outputs) {
            if (o.pub.equals(pub)) {
              unconfirmed += o.amount;
            }
          }
          for (const i of x.t.inputs) {
            if (i.pub.equals(pub)) {
              unconfirmed -= chain.state.utxo.get(outpoint(i.txid, i.index))?.amount || 0n;
            }
          }
        }
        return {
          network: chain.net.name,
          tip: chain.tip.id,
          confirmed: String(confirmed),
          unconfirmed: String(unconfirmed),
          immature: String(immature),
          reserved: String(reserved),
          spendable: String(confirmed - immature - reserved),
          ...(method === 'utxos'
            ? { outputs, next: offset + outputs.length < matched ? offset + outputs.length : null }
            : {}),
        };
      }
      case 'submit-tx': {
        const t = decodeTx(unhex(p.raw));
        const id = this.pool.add(t);
        this.p2p.announce('t', id);
        return { txid: id, accepted: true };
      }
      case 'transaction': {
        unhex(p.txid, 32);
        const pending = this.pool.txs.get(p.txid);
        if (pending) {
          return { txid: p.txid, state: 'mempool', confirmations: 0, raw: hex(pending.raw) };
        }
        for (const e of chain.path()) {
          for (const t of e.b.txs) {
            if (hex(txid(t)) === p.txid) {
              return {
                txid: p.txid,
                state: 'confirmed',
                height: e.b.header.height,
                confirmations: chain.tip.b.header.height - e.b.header.height + 1,
                raw: hex(encodeTx(t)),
              };
            }
          }
        }
        return { txid: p.txid, state: 'unknown', confirmations: 0 };
      }
      case 'template': {
        need(p.time === undefined || chain.net.name === 'regtest', 'time-regtest-only');
        const b = template(
          chain,
          this.pool,
          decodeAddress(chain.net, p.address),
          p.time === undefined ? undefined : decimal(p.time),
        );
        return {
          network: chain.net.name,
          raw: hex(encodeBlock(b)),
          target: b.header.target.toString(16).padStart(64, '0'),
          height: b.header.height,
        };
      }
      case 'submit-block':
        return chain.add(unhex(p.raw));
      case 'mine': {
        need(chain.net.name === 'regtest', 'local-mining-regtest-only');
        need(!this.mining, 'miner-busy');
        need(Number.isInteger(p.count) && p.count > 0 && p.count <= 100, 'mining-count');
        const pub = decodeAddress(chain.net, p.address);
        this.mining = true;
        try {
          const blocks = [];
          for (let i = 0; i < p.count; i++) {
            const time =
              p.time === undefined ? undefined : decimal(p.time) + BigInt(i) * chain.net.interval;
            const b = await mineAsync(
              template(chain, this.pool, pub, time),
              5000000,
              this.abortMining.signal,
            );
            need(!this.stopped, 'node-stopping');
            blocks.push(chain.add(encodeBlock(b)));
            this.mined++;
          }
          return { blocks, height: chain.tip.b.header.height };
        } finally {
          this.mining = false;
        }
      }
      default:
        throw new Error('unknown-method');
    }
  }
  async stop() {
    this.stopped = true;
    this.abortMining.abort();
    if (this.server) {
      this.server.closeAllConnections();
      await new Promise((resolve) => {
        this.server.close(resolve);
      });
    }
    this.token = '';
  }
}
export async function rpc(dir, method, params = {}, timeout = 60000) {
  const info = parseJSON(fs.readFileSync(path.join(dir, 'node.json')), 4096);
  const token = fs.readFileSync(path.join(dir, 'rpc.token'), 'utf8');
  unhex(token, 32);
  need(
    info.version === 1 && Number.isInteger(info.port) && info.port > 0 && info.port <= 65535,
    'node-info',
  );
  const raw = Buffer.from(stable({ method, params }));
  return new Promise((resolve, reject) => {
    const req = http.request(
      {
        host: '127.0.0.1',
        port: info.port,
        path: '/v1',
        method: 'POST',
        headers: {
          authorization: 'Bearer ' + token,
          'content-type': 'application/json',
          'content-length': raw.length,
        },
        timeout,
      },
      (res) => {
        const chunks = [];
        let size = 0;
        res.on('data', (c) => {
          size += c.length;
          if (size > 2100000) {
            res.destroy();
            reject(new Error('response-size'));
          } else {
            chunks.push(c);
          }
        });
        res.on('error', reject);
        res.on('end', () => {
          try {
            const v = parseJSON(Buffer.concat(chunks));
            if (v.error) {
              reject(new Error(v.error));
            } else {
              resolve(v.result);
            }
          } catch (e) {
            reject(e);
          }
        });
      },
    );
    req.on('timeout', () => req.destroy(new Error('rpc-timeout-uncertain')));
    req.on('error', reject);
    req.end(raw);
  });
}
