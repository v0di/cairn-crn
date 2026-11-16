import { PeerSendQueue } from './peer-send.mjs';
import net from 'node:net';
import { randomBytes } from 'node:crypto';
import { decodeTx, txid, decodeBlock, blockid } from './consensus.mjs';
import { hex, unhex, stable, parseJSON, fields, need } from './util.mjs';

export const MAX_FRAME = 2100000;
const MAGIC = Buffer.from('CRN1');
export function frame(v) {
  const b = Buffer.from(stable(v));
  need(b.length <= MAX_FRAME, 'frame-size');
  const head = Buffer.alloc(8);
  MAGIC.copy(head);
  head.writeUInt32BE(b.length, 4);
  return Buffer.concat([head, b]);
}
export class Framer {
  constructor(deliver) {
    this.deliver = deliver;
    this.header = Buffer.alloc(8);
    this.used = 0;
    this.payload = null;
    this.got = 0;
    this.started = 0;
  }
  feed(data) {
    let offset = 0;
    while (offset < data.length) {
      if (!this.started) {
        this.started = Date.now();
      }
      if (!this.payload) {
        const n = Math.min(8 - this.used, data.length - offset);
        data.copy(this.header, this.used, offset, offset + n);
        offset += n;
        this.used += n;
        if (this.used < 8) {
          continue;
        }
        need(this.header.subarray(0, 4).equals(MAGIC), 'frame-magic');
        const size = this.header.readUInt32BE(4);
        need(size > 0 && size <= MAX_FRAME, 'frame-size');
        this.payload = Buffer.alloc(size);
        this.got = 0;
      }
      const n = Math.min(this.payload.length - this.got, data.length - offset);
      data.copy(this.payload, this.got, offset, offset + n);
      offset += n;
      this.got += n;
      if (this.got === this.payload.length) {
        const payload = this.payload;
        this.payload = null;
        this.used = 0;
        this.got = 0;
        this.started = 0;
        this.deliver(parseJSON(payload));
      }
    }
  }
}
function host(ip) {
  return ip?.startsWith('::ffff:') ? ip.slice(7) : ip;
}
// Conservative discovery policy from the IANA special-purpose registries.
// Explicit manual/local peers retain operator-authorised private connectivity.
const nonPublic4 = new net.BlockList();
for (const [ip, bits] of [
  ['0.0.0.0', 8],
  ['10.0.0.0', 8],
  ['100.64.0.0', 10],
  ['127.0.0.0', 8],
  ['169.254.0.0', 16],
  ['172.16.0.0', 12],
  ['192.0.0.0', 24],
  ['192.0.2.0', 24],
  ['192.88.99.0', 24],
  ['192.168.0.0', 16],
  ['198.18.0.0', 15],
  ['198.51.100.0', 24],
  ['203.0.113.0', 24],
  ['224.0.0.0', 4],
  ['240.0.0.0', 4],
]) {
  nonPublic4.addSubnet(ip, bits, 'ipv4');
}
const global6 = new net.BlockList();
global6.addSubnet('2000::', 3, 'ipv6');
const nonPublic6 = new net.BlockList();
for (const [ip, bits] of [
  ['2001::', 23],
  ['2001:db8::', 32],
  ['2002::', 16],
  ['3fff::', 20],
]) {
  nonPublic6.addSubnet(ip, bits, 'ipv6');
}
export function endpoint(s, local = false) {
  need(typeof s === 'string' && s.length <= 80, 'peer-address');
  const m = /^(?:\[([0-9a-f:]+)\]|([0-9.]+)):([0-9]{1,5})$/.exec(s);
  need(m, 'peer-address');
  const ip = m[1] || m[2],
    port = Number(m[3]);
  need(net.isIP(ip) && port > 0 && port <= 65535, 'peer-address');
  if (net.isIP(ip) === 6) {
    need(new URL(`http://[${ip}]/`).hostname === `[${ip}]`, 'noncanonical-ip');
  }
  need(m[3] === String(port), 'peer-address');
  const publicIP =
    net.isIP(ip) === 4
      ? !nonPublic4.check(ip, 'ipv4')
      : global6.check(ip, 'ipv6') && !nonPublic6.check(ip, 'ipv6');
  need(local || publicIP, 'nonpublic-peer');
  return { ip, port };
}
function group(ip) {
  ip = host(ip);
  return net.isIP(ip) === 4
    ? ip.split('.').slice(0, 2).join('.')
    : ip
        .split(':')
        .slice(0, 2)
        .map((x) => parseInt(x || '0', 16).toString(16))
        .join(':');
}
function asAddress(ip, port) {
  return net.isIP(ip) === 6 ? `[${ip}]:${port}` : `${ip}:${port}`;
}
function ids(v, max = 32) {
  need(Array.isArray(v) && v.length <= max, 'inventory-count');
  for (const id of v) {
    unhex(id, 32);
  }
  need(new Set(v).size === v.length, 'inventory-duplicate');
}

function pendingCount(peer, kind) {
  let count = 0;
  for (const key of peer.pending.keys()) {
    if (key[0] === kind) {
      count++;
    }
  }
  return count;
}

export class P2P {
  constructor(chain, pool, options = {}) {
    this.chain = chain;
    this.pool = pool;
    this.options = options;
    this.port = options.port ?? chain.net.port;
    this.bind = options.bind ?? '127.0.0.1';
    this.local = options.allowLocal ?? false;
    this.manual = new Set(options.peers || []);
    need(this.manual.size <= 256, 'manual-peer-count');
    for (const p of this.manual) {
      endpoint(p, true);
    }
    this.addresses = new Set(this.manual);
    if (!options.connectOnly) {
      for (const address of chain.store.peers()) {
        this.learn(address);
      }
    }
    this.peers = new Set();
    this.retry = new Map();
    this.bans = new Map();
    this.session = hex(randomBytes(16));
    this.stopped = false;
    this.metrics = {
      connected: 0,
      rejected: 0,
      received: 0,
      sent: 0,
      highWaterBytes: 0,
      errors: 0,
    };
    // Coalesce history-download announcements; peers use locators for the rest.
    this.blockListener = ({ id }) => {
      this.pendingAnnouncement = id;
    };
    chain.on('block', this.blockListener);
  }
  async start() {
    this.server = net.createServer((socket) => this.attach(socket, false));
    this.server.maxConnections = 16;
    await new Promise((resolve, reject) => {
      this.server.once('error', reject);
      this.server.listen(this.port, this.bind, resolve);
    });
    this.port = this.server.address().port;
    this.timer = setInterval(() => this.tick(), 1000);
    this.tick();
    return this.port;
  }
  send(p, v) {
    if (p.socket.destroyed) {
      return;
    }
    const raw = frame(v);
    if (p.socket.writableLength + raw.length > 4 * 1024 * 1024) {
      p.socket.destroy();
      return;
    }
    p.delivery.enqueue(raw);
  }
  attach(socket, outbound, address) {
    const ip = host(socket.remoteAddress || (address ? endpoint(address, true).ip : ''));
    const g = group(ip || '0.0.0.0');
    if (
      this.peers.size >= 16 ||
      (!outbound && [...this.peers].filter((p) => !p.outbound).length >= 8) ||
      (this.bans.get(ip) || 0) > Date.now() ||
      (!this.local && [...this.peers].filter((p) => p.group === g).length >= 4)
    ) {
      socket.destroy();
      return;
    }
    const p = {
      socket,
      outbound,
      address,
      ip,
      group: g,
      ready: false,
      start: Date.now(),
      last: Date.now(),
      epoch: Date.now(),
      frames: 0,
      bytes: 0,
      pending: new Map(),
      syncing: false,
      syncAt: 0,
    };
    p.txAnnouncements = new Set();
    p.responses = [];
    p.delivery = new PeerSendQueue(
      socket,
      (bytes) => {
        this.metrics.highWaterBytes = Math.max(this.metrics.highWaterBytes, bytes);
      },
      undefined,
      (bytes) => {
        this.metrics.sent += bytes;
      },
    );
    this.peers.add(p);
    this.metrics.connected++;
    socket.setTimeout(30000, () => socket.destroy());
    socket.setNoDelay(true);
    const parser = new Framer((v) => {
      p.frames++;
      need(p.frames <= 128, 'frame-rate');
      p.last = Date.now();
      this.handle(p, v);
    });
    p.parser = parser;
    socket.on('data', (chunk) => {
      // Enforce actual receive windows even when the maintenance tick is late.
      if (Date.now() - p.epoch >= 10000) {
        p.frames = 0;
        p.bytes = 0;
        p.epoch = Date.now();
      }
      this.metrics.received += chunk.length;
      p.bytes += chunk.length;
      try {
        need(p.bytes <= 4 * 1024 * 1024, 'byte-rate');
        parser.feed(chunk);
      } catch (error) {
        this.metrics.rejected++;
        if (!error.temporary) {
          this.bans.set(ip, Date.now() + 30000);
          if (this.bans.size > 256) {
            this.bans.delete(this.bans.keys().next().value);
          }
        }
        socket.destroy();
      }
    });
    socket.on('error', () => {
      this.metrics.errors++;
    });
    socket.on('close', () => {
      this.peers.delete(p);
      if (address) {
        this.retry.set(address, Date.now() + 3000);
      }
    });
    this.send(p, {
      t: 'hello',
      version: 1,
      network: this.chain.net.id,
      genesis: this.chain.mainPath[0].id,
      listen: this.port,
      nonce: this.session,
    });
    return p;
  }
  handle(p, v) {
    need(v && typeof v === 'object' && !Array.isArray(v), 'message-object');
    need(typeof v.t === 'string', 'message-type');
    if (!p.ready) {
      fields(v, ['t', 'version', 'network', 'genesis', 'listen', 'nonce']);
      need(
        v.t === 'hello' &&
          v.version === 1 &&
          v.network === this.chain.net.id &&
          v.genesis === this.chain.mainPath[0].id,
        'handshake-network',
      );
      unhex(v.nonce, 16);
      need(v.nonce !== this.session, 'self');
      need(Number.isInteger(v.listen) && v.listen > 0 && v.listen <= 65535, 'listen');
      p.ready = true;
      p.nonce = v.nonce;
      p.address = asAddress(p.ip, v.listen);
      need(!this.options.connectOnly || this.manual.has(p.address), 'peer-not-configured');
      this.learn(p.address);
      this.send(p, { t: 'addr', addresses: this.advertisedAddresses() });
      this.sync(p);
      this.poolInventory(p);
      return;
    }
    switch (v.t) {
      case 'addr': {
        fields(v, ['t', 'addresses']);
        need(Array.isArray(v.addresses) && v.addresses.length <= 32, 'addr-count');
        for (const a of v.addresses) {
          this.learn(a);
        }
        break;
      }
      case 'sync': {
        fields(v, ['t', 'locator']);
        ids(v.locator, 64);
        this.send(p, { t: 'inv', kind: 'b', ids: this.chain.after(v.locator) });
        break;
      }
      case 'inv': {
        fields(v, ['t', 'kind', 'ids']);
        need(v.kind === 'b' || v.kind === 't', 'kind');
        ids(v.ids);
        if (v.kind === 'b') {
          p.syncing = false;
        }
        if (v.kind === 'b' && v.ids.length && this.chain.entries.has(v.ids.at(-1))) {
          p.cursor = v.ids.at(-1);
        }
        const want = v.ids
          .filter(
            (id) =>
              !(v.kind === 'b'
                ? this.chain.entries.has(id)
                : this.pool.txs.has(id) || this.chain.state.ids.has(id)),
          )
          .filter((id) => !p.pending.has(v.kind + id))
          .slice(
            0,
            Math.max(
              0,
              Math.min((v.kind === 'b' ? 4 : 28) - pendingCount(p, v.kind), 32 - p.pending.size),
            ),
          );
        if (want.length) {
          for (const id of want) {
            p.pending.set(v.kind + id, Date.now());
          }
          this.send(p, { t: 'get', kind: v.kind, ids: want });
        }
        break;
      }
      case 'get': {
        fields(v, ['t', 'kind', 'ids']);
        need(v.kind === 'b' || v.kind === 't', 'kind');
        ids(v.ids);
        need(p.responses.length + v.ids.length <= 64, 'response-request-cap');
        for (const id of v.ids) {
          p.responses.push({ kind: v.kind, id });
        }
        this.flushResponses(p);
        break;
      }
      case 'object': {
        fields(v, ['t', 'kind', 'id', 'data']);
        need(v.kind === 'b' || v.kind === 't', 'kind');
        unhex(v.id, 32);
        need(p.pending.has(v.kind + v.id), 'unsolicited');
        p.pending.delete(v.kind + v.id);
        need(
          typeof v.data === 'string' && v.data.length <= (v.kind === 'b' ? 1048576 : 32768) * 2,
          'object-size',
        );
        const raw = unhex(v.data);
        if (v.kind === 'b') {
          need(hex(blockid(decodeBlock(raw))) === v.id, 'object-id');
          try {
            const r = this.chain.add(raw);
            need(r.id === v.id, 'object-id');
            p.cursor = r.id;
          } catch (e) {
            if (!e.temporary) {
              throw e;
            }
          }
        } else {
          const transaction = decodeTx(raw),
            id = hex(txid(transaction));
          need(id === v.id, 'object-id');
          try {
            this.pool.add(transaction);
            this.announce('t', id, p);
          } catch (e) {
            if (
              ![
                'confirmed',
                'mempool-full',
                'mempool-conflict',
                'fee-dust-policy',
                'missing-input',
                'immature',
              ].includes(e.code)
            ) {
              throw e;
            }
          }
        }
        if (v.kind === 'b') {
          this.sync(p);
        }
        break;
      }
      default:
        throw new Error('unknown-message');
    }
  }
  flushResponses(p) {
    while (p.responses.length && !p.socket.destroyed && p.delivery.queue.length < 64) {
      const { kind, id } = p.responses[0];
      const raw = kind === 'b' ? this.chain.entries.get(id)?.raw : this.pool.txs.get(id)?.raw;
      if (!raw) {
        p.responses.shift();
        continue;
      }
      // Retain bounded identifiers until space exists; never pre-encode an
      // arbitrary batch of maximum-sized block bodies into the outbound queue.
      if (p.delivery.bytes + p.socket.writableLength + raw.length * 2 + 256 > 4 * 1024 * 1024) {
        break;
      }
      p.responses.shift();
      this.send(p, { t: 'object', kind, id, data: hex(raw) });
    }
  }
  advertisedAddresses() {
    const addresses = [];
    for (const address of this.addresses) {
      try {
        // Manual private connectivity is not permission to publish LAN topology.
        endpoint(address, this.local);
        addresses.push(address);
      } catch {
        continue;
      }
      if (addresses.length === 32) {
        break;
      }
    }
    return addresses;
  }
  learn(address) {
    if (this.options.connectOnly && !this.manual.has(address)) {
      return;
    }
    try {
      endpoint(address, this.local || this.manual.has(address));
    } catch {
      return;
    }
    const ep = endpoint(address, true);
    if (!this.local && !this.manual.has(address)) {
      const addressGroup = group(ep.ip);
      const sameGroup = [...this.addresses].filter(
        (value) => group(endpoint(value, true).ip) === addressGroup,
      ).length;
      if (sameGroup >= 8) {
        return;
      }
    }
    if (this.addresses.size < 256 && !(ep.ip === this.bind && ep.port === this.port)) {
      this.addresses.add(address);
    }
  }
  sync(p) {
    // Transactions can disappear from a peer's mempool between announcement
    // and request. Their unanswered replies must never block history download.
    if (p.ready && !p.syncing && pendingCount(p, 'b') === 0 && p.pending.size < 32) {
      p.syncing = true;
      p.syncAt = Date.now();
      const locator = [
        ...new Set([
          ...(p.cursor && this.chain.entries.has(p.cursor) ? [p.cursor] : []),
          ...this.chain.locator(),
        ]),
      ].slice(0, 64);
      this.send(p, { t: 'sync', locator });
    }
  }
  announce(kind, id, except) {
    for (const p of this.peers) {
      if (p.ready && p !== except) {
        if (kind === 't') {
          // Bounded hints; periodic pool inventory recovers any dropped hint.
          if (p.txAnnouncements.size < 1024) {
            p.txAnnouncements.add(id);
          }
        } else {
          this.send(p, { t: 'inv', kind, ids: [id] });
        }
      }
    }
  }
  poolInventory(p) {
    const list = [...this.pool.txs.keys()];
    if (!list.length) {
      return;
    }
    const start = (p.poolCursor || 0) % list.length;
    const batch = list.slice(start, start + 32);
    p.poolCursor = start + batch.length;
    this.send(p, { t: 'inv', kind: 't', ids: batch });
  }
  tick() {
    if (this.stopped) {
      return;
    }
    this.chain.reconsider();
    if (this.pendingAnnouncement) {
      this.announce('b', this.pendingAnnouncement);
      this.pendingAnnouncement = null;
    }
    for (const p of this.peers) {
      p.delivery.flush();
      this.flushResponses(p);
      if (p.ready && p.txAnnouncements.size) {
        const batch = [...p.txAnnouncements].slice(0, 32);
        for (const id of batch) {
          p.txAnnouncements.delete(id);
        }
        this.send(p, { t: 'inv', kind: 't', ids: batch });
      }
      const time = Date.now();
      if (time - p.epoch >= 10000) {
        p.frames = 0;
        p.bytes = 0;
        p.epoch = time;
      }
      if (
        (!p.ready && time - p.start > 5000) ||
        (p.parser.started && time - p.parser.started > 15000) ||
        [...p.pending].some(([id, t]) => time - t > (id.startsWith('b') ? 45000 : 15000)) ||
        (p.syncing && time - p.syncAt > 15000)
      ) {
        p.socket.destroy();
      } else if (time - p.syncAt > 3000) {
        this.sync(p);
        this.poolInventory(p);
      }
    }
    const outgoing = [...this.peers].filter((p) => p.outbound).length;
    if (outgoing < 8) {
      // Randomise learned peers; explicitly configured sources remain independently useful.
      const candidates = [...this.addresses]
        .map((a) => ({ a, rank: randomBytes(4).readUInt32BE() }))
        .sort((a, b) => a.rank - b.rank);
      for (const { a } of candidates) {
        if (this.peers.size >= 16 || [...this.peers].filter((p) => p.outbound).length >= 8) {
          break;
        }
        if ([...this.peers].some((p) => p.address === a) || (this.retry.get(a) || 0) > Date.now()) {
          continue;
        }
        try {
          const { ip, port } = endpoint(a, this.local || this.manual.has(a));
          const socket = net.createConnection({ host: ip, port });
          this.attach(socket, true, a);
        } catch {
          this.retry.set(a, Date.now() + 30000);
        }
      }
    }
  }
  status() {
    return {
      addresses: [...this.addresses],
      connections: [...this.peers].map((p) => ({
        address: p.address || '',
        ready: p.ready,
        outbound: p.outbound,
        pending: p.pending.size,
        pendingBlocks: pendingCount(p, 'b'),
        pendingTransactions: pendingCount(p, 't'),
        queuedObjectRequests: p.responses.length,
        queuedFrames: p.delivery.queue.length,
        queuedBytes: p.delivery.bytes,
      })),
      metrics: this.metrics,
    };
  }
  async stop() {
    this.stopped = true;
    clearInterval(this.timer);
    this.chain.off('block', this.blockListener);
    try {
      this.chain.store.savePeers(this.addresses);
    } finally {
      for (const p of this.peers) {
        p.socket.destroy();
      }
      if (this.server) {
        await new Promise((resolve) => {
          this.server.close(resolve);
        });
      }
    }
  }
}
