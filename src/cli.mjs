#!/usr/bin/env node
import { readResources } from './resources.mjs';
import fs from 'node:fs';
import path from 'node:path';
import readline from 'node:readline';
import { parseArgs } from 'node:util';
import {
  network,
  genesis,
  blockid,
  encodeBlock,
  decodeBlock,
  encodeTx,
  decodeTx,
  txid,
} from './consensus.mjs';
import { address, decodeAddress } from './crypto.mjs';
import { Chain, inspectTransaction } from './chain.mjs';
import { startNode } from './node.mjs';
import { rpc } from './api.mjs';
import {
  readWallet,
  createWallet,
  unlockWallet,
  backupWallet,
  restoreWallet,
  WalletState,
  transfer,
  reconcile,
  construct,
  walletBalance,
  walletOutputs,
  walletHistory,
  verifyInputProofs,
} from './wallet.mjs';
import { mineAsync } from './mining.mjs';
import { stable, hex, unhex, need, decimal, sleep } from './util.mjs';

const HELP = `Cairn 0.1.0-rc.2 — original experimental SHA-256 payment chain
Usage: node src/cli.mjs <group> <command> [options]
All results are JSON; failures use stderr and exit 1; usage errors exit 2.

node init|start|status|peers|shutdown    Chain node lifecycle
chain verify|integrity|reindex|export|import   Offline replay/recovery (stop node first)
wallet create|address|balance|history|backup|restore|rescan|unlock|lock
wallet intents|reconcile|cancel|rebroadcast   Durable send reservations
tx construct|inspect|sign|broadcast|transfer|status
mine status|template|submit|local|work    PoW templates and external/local miner
address validate                       Check canonical address and network
genesis show                            Reproduce genesis

--network mainnet|testnet|regtest (default mainnet)
--dir PATH (default .cairn/<network>) --wallet FILE (default <dir>/default.wallet)
--port N --rpc-port N --bind IP (P2P default 127.0.0.1)
--peer IP:PORT (repeatable) --allow-local (discovery of LAN/loopback peers)
--connect-only      Connect/accept only configured IP:port peers; suppress discovery
--resources FILE    Version1 local resource policy (not consensus rules)
--address ADDRESS --amount GRAINS --fee GRAINS (default 1000)
--count N (default 1) --file PATH --out PATH --txid HEX
--password-stdin    Read password from stdin, never argv; otherwise hidden TTY prompt
--yes               Required for noninteractive transfers/cancel/rebroadcast
--time UNIX_SECONDS Regtest mining/template timestamp only
--json              Explicit JSON output (also the default)

Examples (isolated development):
  node src/cli.mjs node start --network regtest --dir var/n1 --port 39371 --rpc-port 39372 --allow-local
  node src/cli.mjs mine local --network regtest --dir var/n1 --address <address> --count 4
  node src/cli.mjs tx transfer --network regtest --dir var/n1 --wallet var/alice.wallet --address <bob> --amount 100000000 --password-stdin --yes
  node tools/demo.mjs
wallet unlock is a local 60-second session: address, sign <fee-grains> <file>, lock. It has no network listener.
wallet lock deletes keys from that running session when entered there. Standalone wallet lock
rejects because separate CLI processes cannot erase each other's memory.
`;
function options(argv) {
  return parseArgs({
    args: argv,
    allowPositionals: true,
    strict: true,
    options: {
      help: { type: 'boolean', short: 'h' },
      json: { type: 'boolean' },
      network: { type: 'string', default: 'mainnet' },
      dir: { type: 'string' },
      wallet: { type: 'string' },
      port: { type: 'string' },
      'rpc-port': { type: 'string' },
      bind: { type: 'string' },
      resources: { type: 'string' },
      peer: { type: 'string', multiple: true },
      'allow-local': { type: 'boolean' },
      'connect-only': { type: 'boolean' },
      address: { type: 'string' },
      amount: { type: 'string' },
      fee: { type: 'string', default: '1000' },
      count: { type: 'string', default: '1' },
      file: { type: 'string' },
      out: { type: 'string' },
      txid: { type: 'string' },
      'password-stdin': { type: 'boolean' },
      yes: { type: 'boolean' },
      time: { type: 'string' },
    },
  });
}
function required(v, key) {
  need(typeof v[key] === 'string' && v[key].length > 0, `required--${key}`);
  return v[key];
}
async function password(v) {
  if (v['password-stdin']) {
    const chunks = [];
    let size = 0,
      b;
    try {
      for await (const c of process.stdin) {
        chunks.push(c);
        size += c.length;
        need(size <= 1026, 'password-size');
      }
      b = Buffer.concat(chunks);
      let end = b.length;
      if (b[end - 1] === 10) {
        end--;
      }
      if (b[end - 1] === 13) {
        end--;
      }
      return Buffer.from(b.subarray(0, end));
    } finally {
      b?.fill(0);
      for (const c of chunks) {
        c.fill(0);
      }
    }
  }
  need(process.stdin.isTTY && process.stdout.isTTY, 'password-stdin-required');
  process.stderr.write('Wallet password (12+ bytes): ');
  process.stdin.setRawMode(true);
  process.stdin.resume();
  return new Promise((resolve, reject) => {
    const bytes = [];
    const onData = (data) => {
      for (const c of data) {
        if (c === 3 || c === 13 || c === 10) {
          process.stdin.off('data', onData);
          process.stdin.setRawMode(false);
          process.stdin.pause();
          process.stderr.write('\n');
          const result = Buffer.from(bytes);
          bytes.fill(0);
          if (c === 3) {
            result.fill(0);
            reject(new Error('cancelled'));
          } else {
            resolve(result);
          }
          return;
        }
        if (c === 8 || c === 127) {
          bytes.pop();
        } else if (bytes.length < 1024) {
          bytes.push(c);
        }
      }
    };
    process.stdin.on('data', onData);
  });
}
async function withPassword(v, fn) {
  const secret = await password(v);
  try {
    return await fn(secret);
  } finally {
    secret.fill(0);
  }
}
function readRaw(file, max = 1048576) {
  const fd = fs.openSync(file, 'r');
  try {
    const stat = fs.fstatSync(fd);
    need(stat.isFile() && stat.size <= max, 'file-size');
    const bytes = Buffer.alloc(stat.size + 1);
    let size = 0;
    while (size < bytes.length) {
      const count = fs.readSync(fd, bytes, size, bytes.length - size, null);
      if (!count) {
        break;
      }
      size += count;
    }
    need(size === stat.size && fs.fstatSync(fd).size === stat.size, 'file-changed-or-size');
    return bytes.subarray(0, size);
  } finally {
    fs.closeSync(fd);
  }
}
function writeRaw(file, raw) {
  fs.writeFileSync(file, raw, { flag: 'wx', mode: 0o600 });
  return { file, bytes: raw.length };
}
function out(value) {
  process.stdout.write(stable(value) + '\n');
}

async function main() {
  let parsed;
  try {
    parsed = options(process.argv.slice(2));
  } catch (e) {
    process.stderr.write(e.message + '\n');
    process.exitCode = 2;
    return;
  }
  const { values: v, positionals: pos } = parsed;
  if (v.help || pos.length === 0) {
    process.stdout.write(HELP);
    return;
  }
  const commands = {
    node: ['init', 'start', 'status', 'peers', 'shutdown'],
    chain: ['verify', 'integrity', 'reindex', 'export', 'import'],
    wallet: [
      'create',
      'address',
      'balance',
      'history',
      'backup',
      'restore',
      'rescan',
      'unlock',
      'lock',
      'intents',
      'reconcile',
      'cancel',
      'rebroadcast',
    ],
    tx: ['construct', 'inspect', 'sign', 'broadcast', 'transfer', 'status'],
    mine: ['status', 'template', 'submit', 'local', 'work'],
    address: ['validate'],
    genesis: ['show'],
  };
  if (pos.length !== 2 || !Object.hasOwn(commands, pos[0]) || !commands[pos[0]].includes(pos[1])) {
    process.stderr.write(HELP);
    process.exitCode = 2;
    return;
  }
  const [group, command] = pos;
  const net = network(v.network),
    dir = path.resolve(v.dir || path.join('.cairn', net.name)),
    file = path.resolve(v.wallet || path.join(dir, 'default.wallet'));
  const walletAddress = () => address(net, unhex(readWallet(file, net).pub, 32));
  if (
    (group === 'node' && !['init', 'start'].includes(command)) ||
    group === 'mine' ||
    (group === 'tx' &&
      ['construct', 'sign', 'transfer', 'broadcast', 'status'].includes(command)) ||
    (group === 'wallet' &&
      ['balance', 'history', 'rescan', 'reconcile', 'rebroadcast'].includes(command))
  ) {
    const info = JSON.parse(fs.readFileSync(path.join(dir, 'node.json'), 'utf8'));
    need(info.network === net.name, 'node-network');
  }
  if (group === 'genesis' && command === 'show') {
    const b = genesis(net);
    out({
      network: net.name,
      id: hex(blockid(b)),
      nonce: String(b.header.nonce),
      raw: hex(encodeBlock(b)),
    });
    return;
  }
  if (group === 'address' && command === 'validate') {
    const pub = decodeAddress(net, required(v, 'address'));
    out({ valid: true, network: net.name, publicKey: hex(pub) });
    return;
  }
  if (group === 'node') {
    if (command === 'init') {
      const c = new Chain(dir, net, v.resources ? readResources(v.resources) : {});
      try {
        out(c.verify());
      } finally {
        c.close();
      }
      return;
    }
    if (command === 'start') {
      const node = await startNode(dir, net, {
        ...(v.resources ? readResources(v.resources) : {}),
        port: v.port === undefined ? undefined : Number(decimal(v.port, 65535n)),
        rpcPort: v['rpc-port'] === undefined ? undefined : Number(decimal(v['rpc-port'], 65535n)),
        bind: v.bind,
        peers: v.peer || [],
        allowLocal: v['allow-local'],
        connectOnly: v['connect-only'],
        onStop: () => {
          process.exitCode = 0;
        },
      });
      const stop = () =>
        node.stop().catch((e) => {
          process.stderr.write(e.message + '\n');
          process.exitCode = 1;
        });
      process.once('SIGINT', stop);
      process.once('SIGTERM', stop);
      out({ started: true, network: net.name, p2p: node.p2p.port, rpc: node.api.port, dir });
      return;
    }
    if (['status', 'peers', 'shutdown'].includes(command)) {
      out(await rpc(dir, command));
      return;
    }
  }
  if (group === 'chain') {
    if (['verify', 'integrity', 'reindex', 'export', 'import'].includes(command)) {
      const chain = new Chain(dir, net, {
        ...(v.resources ? readResources(v.resources) : {}),
        reindex: command === 'reindex',
      });
      try {
        if (command === 'export') {
          fs.mkdirSync(required(v, 'out'), { recursive: true });
          for (const e of chain.entries.values()) {
            fs.writeFileSync(path.join(v.out, e.id + '.block'), e.raw, { flag: 'wx' });
          }
          out({ exported: chain.entries.size, directory: v.out });
        } else if (command === 'import') {
          const files = fs
            .readdirSync(required(v, 'file'))
            .filter((x) => /^[0-9a-f]{64}\.block$/.test(x));
          need(files.length <= chain.limits.maxBlocks, 'import-count');
          let total = 0;
          const blocks = files
            .map((file) => {
              const location = path.join(v.file, file),
                raw = readRaw(location),
                decoded = decodeBlock(raw);
              total += raw.length;
              need(total <= chain.limits.maxBytes, 'import-byte-capacity');
              const id = hex(blockid(decoded));
              need(id + '.block' === file, 'import-filename-id');
              return { location, height: decoded.header.height, id };
            })
            .sort((a, b) => a.height - b.height || (a.id < b.id ? -1 : a.id > b.id ? 1 : 0));
          for (const record of blocks) {
            const raw = readRaw(record.location);
            need(hex(blockid(decodeBlock(raw))) === record.id, 'import-file-changed');
            chain.add(raw);
          }
          out(chain.verify());
        } else if (command === 'integrity') {
          out({ valid: chain.store.integrity() });
        } else {
          out(chain.verify());
        }
      } finally {
        chain.close();
      }
      return;
    }
  }
  if (group === 'wallet') {
    if (command === 'create') {
      out(
        await withPassword(v, (p) => ({
          network: net.name,
          address: createWallet(file, net, p),
          wallet: file,
        })),
      );
      return;
    }
    if (command === 'address') {
      out({ network: net.name, address: walletAddress() });
      return;
    }
    if (command === 'backup') {
      out(backupWallet(file, required(v, 'out'), net));
      return;
    }
    if (command === 'restore') {
      out(await withPassword(v, (p) => restoreWallet(required(v, 'file'), file, net, p)));
      return;
    }
    if (command === 'balance') {
      out(await walletBalance(file, net, dir));
      return;
    }
    if (command === 'history' || command === 'rescan') {
      out(await walletHistory(dir, walletAddress()));
      return;
    }
    if (command === 'reconcile') {
      out({ intents: await reconcile(file, dir) });
      return;
    }
    if (['intents', 'cancel', 'rebroadcast'].includes(command)) {
      const state = new WalletState(file);
      try {
        if (command === 'intents') {
          out({ intents: state.list(), reserved: [...state.points()] });
        } else {
          need(v.yes, 'explicit--yes-required');
          const id = required(v, 'txid');
          unhex(id, 32);
          const intent = state.list().find((x) => x.id === id);
          need(intent, 'unknown-intent');
          if (command === 'cancel') {
            state.release(id, 'cancelled-user-risk');
            out({
              cancelled: id,
              warning: 'signed transaction remains valid; cancellation cannot revoke a broadcast',
            });
          } else {
            const r = await rpc(dir, 'submit-tx', { raw: intent.raw });
            state.status(id, 'broadcast');
            out(r);
          }
        }
      } finally {
        state.close();
      }
      return;
    }
    if (command === 'unlock') {
      need(process.stdin.isTTY, 'unlock-session-requires-tty');
      const session = await withPassword(v, (p) => unlockWallet(file, net, p));
      out({ unlocked: true, address: session.address(), expiresSeconds: 60 });
      const rl = readline.createInterface({ input: process.stdin, output: process.stdout });
      const timer = setTimeout(() => {
        session.lock();
        rl.close();
      }, 60000);
      try {
        for await (const line of rl) {
          if (line === 'lock') {
            break;
          }
          if (line === 'address') {
            out({ address: session.address() });
          } else if (line.startsWith('sign ')) {
            const match = /^sign ([0-9]+) (.+)$/.exec(line);
            need(match, 'session-sign-usage: sign <fee-grains> <binary-file>');
            const t = decodeTx(readRaw(match[2], 32768));
            const proof = await verifyInputProofs(dir, net, t);
            need(proof.fee === decimal(match[1]), 'signing-fee-mismatch');
            out({
              network: net.name,
              fee: String(proof.fee),
              raw: hex(encodeTx(session.sign(t))),
              txid: hex(txid(t)),
            });
          } else {
            out({ error: 'commands: address, sign <fee-grains> <path>, lock' });
          }
        }
      } finally {
        clearTimeout(timer);
        session.lock();
        rl.close();
        out({ locked: true });
      }
      return;
    }
    if (command === 'lock') {
      throw new Error(
        'enter lock inside wallet unlock session; one-shot commands erase keys before exit',
      );
    }
  }
  if (group === 'tx') {
    if (command === 'construct') {
      const pub = unhex(readWallet(file, net).pub),
        result = await walletOutputs(dir, address(net, pub)),
        state = new WalletState(file);
      try {
        need(result.network === net.name, 'node-network');
        const built = construct(
          net,
          pub,
          result.outputs,
          required(v, 'address'),
          required(v, 'amount'),
          v.fee,
          state.points(),
        );
        const proof = await verifyInputProofs(dir, net, built.t, result.outputs);
        need(proof.fee === built.fee, 'input-proof-fee');
        const raw = encodeTx(built.t);
        if (v.out) {
          writeRaw(v.out, raw);
        }
        out({
          network: net.name,
          destination: v.address,
          amount: v.amount,
          fee: String(built.fee),
          raw: hex(raw),
          signed: false,
          reserved: false,
        });
      } finally {
        state.close();
      }
      return;
    }
    if (command === 'transfer') {
      need(v.yes, 'explicit--yes-required');
      out(
        await withPassword(v, (p) =>
          transfer({
            file,
            net,
            dir,
            destination: required(v, 'address'),
            amount: required(v, 'amount'),
            fee: v.fee,
            password: p,
          }),
        ),
      );
      return;
    }
    if (command === 'inspect') {
      out(inspectTransaction(readRaw(required(v, 'file'), 32768)));
      return;
    }
    if (command === 'sign') {
      const unsigned = decodeTx(readRaw(required(v, 'file'), 32768));
      const proof = await verifyInputProofs(dir, net, unsigned);
      need(proof.fee === decimal(v.fee), 'signing-fee-mismatch-specify--fee');
      out(
        await withPassword(v, (p) => {
          const s = unlockWallet(file, net, p);
          try {
            const t = s.sign(unsigned);
            const raw = encodeTx(t);
            if (v.out) {
              writeRaw(v.out, raw);
            }
            return { network: net.name, fee: String(proof.fee), raw: hex(raw), txid: hex(txid(t)) };
          } finally {
            s.lock();
          }
        }),
      );
      return;
    }
    if (command === 'broadcast') {
      out(await rpc(dir, 'submit-tx', { raw: hex(readRaw(required(v, 'file'), 32768)) }));
      return;
    }
    if (command === 'status') {
      out(await rpc(dir, 'transaction', { txid: required(v, 'txid') }));
      return;
    }
  }
  if (group === 'mine') {
    if (command === 'status') {
      out(await rpc(dir, 'status'));
      return;
    }
    if (command === 'template') {
      const r = await rpc(dir, 'template', {
        address: required(v, 'address'),
        ...(v.time ? { time: v.time } : {}),
      });
      if (v.out) {
        writeRaw(v.out, unhex(r.raw));
      }
      out(r);
      return;
    }
    if (command === 'submit') {
      out(await rpc(dir, 'submit-block', { raw: hex(readRaw(required(v, 'file'))) }));
      return;
    }
    if (command === 'local') {
      out(
        await rpc(dir, 'mine', {
          address: required(v, 'address'),
          count: Number(decimal(v.count, 100n)),
          ...(v.time ? { time: v.time } : {}),
        }),
      );
      return;
    }
    if (command === 'work') {
      const count = Number(decimal(v.count, 100n));
      need(count > 0, 'count');
      for (let i = 0; i < count; i++) {
        const t = await rpc(dir, 'template', { address: required(v, 'address') });
        const b = await mineAsync(decodeBlock(unhex(t.raw)));
        out(await rpc(dir, 'submit-block', { raw: hex(encodeBlock(b)) }));
        await sleep(1);
      }
      return;
    }
  }
  process.stderr.write(HELP);
  process.exitCode = 2;
}
main().catch((e) => {
  process.stderr.write(
    stable({ error: e.code || e.message, ...(e.code ? { detail: e.message } : {}) }) + '\n',
  );
  process.exitCode = 1;
});
