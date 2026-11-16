import { verifiedGatewayRuntime } from '../../tools/runtime.mjs';
import fs from 'node:fs';
import path from 'node:path';
import { spawn } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { rpc } from '../../src/api.mjs';
import { need, privateDir, sleep } from '../../src/util.mjs';
import { boundedJSON, control } from '../../tools/local-setup/control.mjs';
import { phoneNetwork } from '../../tools/local-setup/wifi.mjs';

const pending = new Map();
const samePath = (a, b) =>
  typeof a === 'string' &&
  typeof b === 'string' &&
  (process.platform === 'win32'
    ? path.resolve(a).toLowerCase() === path.resolve(b).toLowerCase()
    : path.resolve(a) === path.resolve(b));
function alive(pid) {
  if (!Number.isSafeInteger(pid) || pid < 1) {
    return false;
  }
  try {
    process.kill(pid, 0);
    return true;
  } catch {
    return false;
  }
}
function pairingFile(dir, network) {
  try {
    const value = boundedJSON(path.join(dir, 'wallet-access/pairing.json'), 8192);
    need(
      value.consumed === false &&
        typeof value.code === 'string' &&
        /^[0-9a-f]{32}$/.test(value.code),
      'pairing',
    );
    need(
      Number.isSafeInteger(value.expires) &&
        value.expires > Date.now() + 60000 &&
        value.expires <= Date.now() + 660000,
      'pairing-expiry',
    );
    need(
      Array.isArray(value.urls) && value.urls.length > 0 && value.urls.length <= 16,
      'pairing-urls',
    );
    const urls = value.urls.map((value) => {
      need(typeof value === 'string' && value.length <= 256, 'pairing-url');
      const url = new URL(value);
      need(
        url.protocol === 'https:' &&
          !url.username &&
          !url.password &&
          !url.search &&
          !url.hash &&
          url.pathname === '/',
        'pairing-tls',
      );
      return url.origin;
    });
    return { code: value.code, expires: value.expires, urls, consumed: false, network };
  } catch {
    return null;
  } // Invalid/used/expired enrollment data can be safely regenerated; no ledger state changes.
}
function localSetupConfig(file) {
  // PowerShell writes indented JSON with ordinary key order. This private local
  // configuration is not the canonical control-message or consensus format.
  const fd = fs.openSync(file, 'r');
  try {
    need(fs.fstatSync(fd).isFile(), 'Invalid local setup file.');
    const bytes = Buffer.alloc(4097);
    const count = fs.readSync(fd, bytes, 0, bytes.length, 0);
    need(count <= 4096, 'Local setup configuration is too large.');
    const config = JSON.parse(
      new TextDecoder('utf-8', { fatal: true }).decode(bytes.subarray(0, count)),
    );
    need(
      config && typeof config === 'object' && !Array.isArray(config),
      'Invalid local setup configuration.',
    );
    return config;
  } finally {
    fs.closeSync(fd);
  }
}
function setupFor(dir, profile) {
  const root = path.dirname(path.resolve(profile));
  if (
    path.basename(path.resolve(profile)) !== 'desktop-profile' ||
    !fs.existsSync(path.join(root, 'setup.json'))
  ) {
    return null;
  }
  const config = localSetupConfig(path.join(root, 'setup.json'));
  need(
    config.format === 1 && config.network === 'regtest',
    'This local phone setup supports Regtest.',
  );
  need(
    samePath(config.nodeDirectory || path.join(root, 'node'), dir),
    'The phone connection is configured for another node. Reopen through Start Wallet after selecting your node.',
  );
  need(
    Number.isInteger(config.httpPort) &&
      config.httpPort >= 1024 &&
      Number.isInteger(config.httpsPort) &&
      config.httpsPort === config.httpPort + 1 &&
      config.httpsPort <= 65535,
    'Invalid local phone connection ports.',
  );
  need(
    fs.existsSync(path.join(root, 'tls/wallet.crt')) &&
      fs.existsSync(path.join(root, 'tls/wallet.key')),
    'The secure phone connection is not configured. Open the app through Start Wallet first.',
  );
  return { root, config };
}
function serviceState(root, dir) {
  try {
    const state = boundedJSON(path.join(root, 'service.json'), 4096);
    return state.format === 1 &&
      state.control === 1 &&
      state.running === true &&
      samePath(state.nodeDirectory, dir) &&
      alive(state.pid)
      ? state
      : null;
  } catch {
    return null;
  }
}
async function startGateway(root, dir) {
  privateDir(root);
  let output, errors;
  const environment = { ...process.env };
  const executable = process.versions.electron ? verifiedGatewayRuntime() : process.execPath;
  delete environment.ELECTRON_RUN_AS_NODE;
  delete environment.ELECTRON_NO_ATTACH_CONSOLE;
  let child, launchError;
  try {
    output = fs.openSync(path.join(root, 'service.stdout.log'), 'a', 0o600);
    errors = fs.openSync(path.join(root, 'service.stderr.log'), 'a', 0o600);
    child = spawn(
      executable,
      [
        fileURLToPath(new URL('../../tools/local-setup/service.mjs', import.meta.url)),
        root,
        '--gateway-only',
      ],
      { env: environment, windowsHide: true, detached: true, stdio: ['ignore', output, errors] },
    );
    child.once('error', (error) => {
      launchError = error;
    });
    child.unref();
  } finally {
    if (output !== undefined) {
      fs.closeSync(output);
    }
    if (errors !== undefined) {
      fs.closeSync(errors);
    }
  }
  const deadline = Date.now() + 15000;
  while (Date.now() < deadline) {
    if (launchError || child.exitCode !== null) {
      throw new Error(
        'The phone connection could not start. Check the local setup service log, then retry.',
      );
    }
    const state = serviceState(root, dir);
    if (state?.pid === child.pid) {
      return;
    }
    await sleep(150);
  }
  throw new Error('The phone connection is still starting. Wait a moment and retry.');
}
async function prepare(dir, profile) {
  need(dir, 'Connect your desktop node first.');
  let status;
  try {
    status = await rpc(dir, 'status', {}, 3000);
  } catch {
    throw new Error(
      'Your desktop node is not connected. Start your full node, then retry phone setup.',
    );
  }
  const setup = setupFor(dir, profile);
  if (!setup) {
    const ready = pairingFile(dir, status.network);
    need(
      ready,
      'Phone pairing is not ready for this node. Open through Start Wallet, or refresh your independently managed HTTPS gateway.',
    );
    return ready;
  }
  need(status.network === 'regtest', 'Your local phone connection requires Regtest.');
  const transport = phoneNetwork(setup.root, setup.config.httpsPort);
  let state = serviceState(setup.root, dir);
  if (!state) {
    await startGateway(setup.root, dir);
    state = serviceState(setup.root, dir);
  }
  need(state, 'The phone connection is not ready. Retry in a moment.');
  let ready = pairingFile(dir, status.network);
  if (!ready || ready.urls[0] !== transport.endpoint) {
    try {
      await control(setup.root, 'refresh-phone');
    } catch {
      throw new Error(
        'The phone connection did not respond. Retry, or reopen through Start Wallet.',
      );
    }
    ready = pairingFile(dir, status.network);
  }
  need(
    ready && ready.urls[0] === transport.endpoint,
    'The gateway needs to load the new connection settings. Reopen through Start Wallet.',
  );
  return ready;
}
export function preparePhone(dir, profile) {
  const key = path.resolve(profile) + '\0' + (dir ? path.resolve(dir) : '');
  if (!pending.has(key)) {
    const request = prepare(dir, profile).finally(() => pending.delete(key));
    pending.set(key, request);
  }
  return pending.get(key);
}
