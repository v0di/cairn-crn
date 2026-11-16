import fs from 'node:fs';
import path from 'node:path';
import net from 'node:net';
import { spawn } from 'node:child_process';
import { rpc } from '../src/api.mjs';
import { sleep, need } from '../src/util.mjs';

export async function cli(args, { password, expectFailure = false } = {}) {
  const child = spawn(process.execPath, ['src/cli.mjs', ...args], {
    windowsHide: true,
    stdio: ['pipe', 'pipe', 'pipe'],
  });
  let stdout = '',
    stderr = '';
  child.stdout.on('data', (c) => {
    stdout += c;
    if (stdout.length > 4 * 1024 * 1024) {
      child.kill();
    }
  });
  child.stderr.on('data', (c) => {
    stderr += c;
  });
  if (password) {
    child.stdin.end(Buffer.concat([password, Buffer.from('\n')]));
  } else {
    child.stdin.end();
  }
  const code = await new Promise((resolve, reject) => {
    child.once('error', reject);
    child.once('close', resolve);
  });
  if (!expectFailure) {
    need(code === 0, `cli-failed:${code}:${stderr}`);
  }
  return {
    code,
    stdout,
    stderr,
    value: code === 0 && stdout.trim() ? JSON.parse(stdout.trim().split('\n').at(-1)) : null,
  };
}
export async function freePort() {
  const s = net.createServer();
  await new Promise((resolve, reject) => {
    s.once('error', reject);
    s.listen(0, '127.0.0.1', resolve);
  });
  const port = s.address().port;
  await new Promise((resolve) => {
    s.close(resolve);
  });
  return port;
}
export async function waitFor(fn, timeout = 15000, label = 'condition') {
  const start = Date.now();
  let last;
  while (Date.now() - start < timeout) {
    try {
      const result = await fn();
      if (result) {
        return result;
      }
    } catch (e) {
      last = e;
    }
    await sleep(100);
  }
  throw new Error(`timeout:${label}:${last?.message || ''}`);
}
export class Cluster {
  constructor(root) {
    this.root = root;
    this.nodes = new Map();
    this.ports = new Map();
    this.logs = [];
    fs.mkdirSync(root, { recursive: true });
  }
  dir(i) {
    return path.join(this.root, 'n' + i);
  }
  async start(i, peers = [], connectOnly = false) {
    need(!this.nodes.has(i), 'node-already-running');
    if (!this.ports.has(i)) {
      this.ports.set(i, await freePort());
    }
    const port = this.ports.get(i),
      args = [
        'src/cli.mjs',
        'node',
        'start',
        '--network',
        'regtest',
        '--dir',
        this.dir(i),
        '--port',
        String(port),
        '--rpc-port',
        '0',
        '--allow-local',
      ];
    for (const peer of peers) {
      args.push('--peer', `127.0.0.1:${this.ports.get(peer)}`);
    }
    if (connectOnly) {
      args.push('--connect-only');
    }
    const child = spawn(process.execPath, args, {
      windowsHide: true,
      stdio: ['ignore', 'pipe', 'pipe'],
    });
    const record = { child, output: '', errors: '', exited: false, code: null };
    this.nodes.set(i, record);
    child.stdout.on('data', (c) => {
      record.output += c;
    });
    child.stderr.on('data', (c) => {
      record.errors += c;
    });
    child.on('exit', (code) => {
      record.exited = true;
      record.code = code;
    });
    await waitFor(
      async () => {
        if (record.exited) {
          throw new Error('node-exited:' + record.errors);
        }
        if (!record.output.includes('"started":true')) {
          return false;
        }
        return rpc(this.dir(i), 'status');
      },
      15000,
      'node-start-' + i,
    );
    return record;
  }
  call(i, method, params) {
    return rpc(this.dir(i), method, params);
  }
  async stop(i, crash = false) {
    const n = this.nodes.get(i);
    if (!n) {
      return;
    }
    if (crash) {
      n.child.kill('SIGKILL');
    } else {
      await this.call(i, 'shutdown');
    }
    await waitFor(() => n.exited, 10000, 'node-exit');
    this.logs.push({ node: i, code: n.code, stdout: n.output, stderr: n.errors, crash });
    this.nodes.delete(i);
  }
  async converge(indices = [...this.nodes.keys()], timeout = 15000) {
    return waitFor(
      async () => {
        const all = await Promise.all(indices.map((i) => this.call(i, 'status')));
        return all.every((x) => x.tip === all[0].tip) ? all : false;
      },
      timeout,
      'chain-convergence',
    );
  }
  async close() {
    for (const i of [...this.nodes.keys()]) {
      try {
        await this.stop(i);
      } catch {
        this.nodes.get(i)?.child.kill('SIGKILL');
      }
    }
    fs.writeFileSync(path.join(this.root, 'process-logs.json'), JSON.stringify(this.logs, null, 2));
  }
}
