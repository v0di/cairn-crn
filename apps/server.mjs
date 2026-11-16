import { assertNetworkRuntime } from '../src/runtime-policy.mjs';
import http from 'node:http';
import https from 'node:https';
import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
import { randomBytes, createHash, X509Certificate } from 'node:crypto';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';
import { rpc } from '../src/api.mjs';
import { inSubnet, privateIPv4, subnet } from './shared/lan.mjs';
import { atomicWrite, privateDir, parseJSON, stable, safeEqual, need } from '../src/util.mjs';

export const methods = new Set([
  'status',
  'balance',
  'utxos',
  'history',
  'transaction',
  'submit-tx',
]);
export const CSP =
  "default-src 'none'; script-src 'self'; style-src 'self'; font-src 'self'; img-src 'self' data:; connect-src 'self'; worker-src 'self'; manifest-src 'self'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'; object-src 'none'";
const digest = (s) => createHash('sha256').update(s).digest('hex');
export function restrictToSubnet(server, network) {
  server.prependListener('connection', (socket) => {
    if (!inSubnet(socket.remoteAddress, network)) {
      socket.destroy();
    }
  });
}
export async function startAccess({
  dir,
  port = 39380,
  bind = '127.0.0.1',
  cert,
  key,
  stateDir = path.join(dir, 'wallet-access'),
  hostnames = [],
  advertiseHost,
  remoteSubnet,
}) {
  assertNetworkRuntime();
  need(
    ['127.0.0.1', '::1'].includes(bind) || (cert && key),
    'LAN access requires TLS certificate and key',
  );
  need(Boolean(cert) === Boolean(key), 'Supply both TLS certificate and key');
  need(
    !remoteSubnet ||
      (cert &&
        key &&
        privateIPv4(bind) &&
        inSubnet(bind, remoteSubnet) &&
        subnet(bind, Number(remoteSubnet.split('/')[1])) === remoteSubnet),
    'Invalid restricted LAN binding',
  );
  const info = await rpc(dir, 'status');
  privateDir(stateDir);
  const sessionFile = path.join(stateDir, 'sessions.json'),
    pairingFile = path.join(stateDir, 'pairing.json');
  const sessions = new Map();
  if (fs.existsSync(sessionFile)) {
    need(fs.statSync(sessionFile).size <= 16384, 'Session file too large');
    const stored = parseJSON(fs.readFileSync(sessionFile), 16384);
    need(Array.isArray(stored) && stored.length <= 32, 'Invalid session file');
    for (const s of stored) {
      need(
        s &&
          typeof s.hash === 'string' &&
          /^[0-9a-f]{64}$/.test(s.hash) &&
          Number.isSafeInteger(s.expires),
        'Invalid session record',
      );
    }
    for (const s of stored) {
      if (s.expires > Date.now()) {
        sessions.set(s.hash, s.expires);
      }
    }
  }
  const persist = () =>
    atomicWrite(
      sessionFile,
      stable([...sessions].slice(-32).map(([hash, expires]) => ({ hash, expires }))),
    );
  const code = randomBytes(16).toString('hex'),
    expires = Date.now() + 10 * 60 * 1000;
  let used = false,
    active = 0;
  const limits = new Map(),
    mime = {
      '.html': 'text/html',
      '.js': 'text/javascript',
      '.css': 'text/css',
      '.json': 'application/json',
      '.webmanifest': 'application/manifest+json',
      '.png': 'image/png',
      '.svg': 'image/svg+xml',
      '.woff2': 'font/woff2',
    };
  const staticDir = path.join(path.dirname(fileURLToPath(import.meta.url)), 'dist');
  const assets = new Map(
    fs
      .readdirSync(staticDir)
      .filter((f) => fs.statSync(path.join(staticDir, f)).isFile())
      .map((f) => ['/' + f, fs.readFileSync(path.join(staticDir, f))]),
  );
  assets.set('/', assets.get('/index.html'));
  const localIPs = Object.values(os.networkInterfaces())
    .flat()
    .filter(Boolean)
    .map((x) => x.address);
  need(
    Array.isArray(hostnames) &&
      hostnames.length <= 16 &&
      hostnames.every(
        (host) => typeof host === 'string' && /^[a-z0-9](?:[a-z0-9.-]{0,251}[a-z0-9])?$/.test(host),
      ),
    'Invalid gateway hostname allowlist',
  );
  if (advertiseHost !== undefined) {
    need(
      cert &&
        typeof advertiseHost === 'string' &&
        /^[a-z0-9](?:[a-z0-9.-]{0,251}[a-z0-9])?$/.test(advertiseHost),
      'Advertised gateway requires TLS and a hostname',
    );
    need(fs.statSync(cert).size <= 65536, 'TLS certificate too large');
    need(
      Boolean(new X509Certificate(fs.readFileSync(cert)).checkHost(advertiseHost)),
      'Advertised gateway hostname does not match its TLS certificate',
    );
  }
  const allowedHosts = new Set([
    ...hostnames,
    ...(advertiseHost ? [advertiseHost] : []),
    'localhost',
    '127.0.0.1',
    '[::1]',
    ...localIPs.map((ip) => (ip.includes(':') ? '[' + ip + ']' : ip)),
  ]);
  function limited(id, max) {
    const time = Date.now();
    let bucket = limits.get(id);
    if (!bucket || time - bucket.start > 60000) {
      bucket = { start: time, count: 0 };
      limits.set(id, bucket);
    }
    if (limits.size > 256) {
      limits.delete(limits.keys().next().value);
    }
    return ++bucket.count <= max;
  }
  const handler = async (req, res) => {
    const reply = (status, body) => {
      if (!res.destroyed) {
        res.writeHead(status, { 'content-type': 'application/json', 'cache-control': 'no-store' });
        res.end(stable(body));
      }
    };
    res.setHeader('Content-Security-Policy', CSP);
    res.setHeader('X-Content-Type-Options', 'nosniff');
    res.setHeader('Referrer-Policy', 'no-referrer');
    res.setHeader('Permissions-Policy', 'camera=(), microphone=(), geolocation=()');
    res.setHeader('Cross-Origin-Opener-Policy', 'same-origin');
    res.setHeader('X-Frame-Options', 'DENY');
    try {
      const host = req.headers.host || '';
      const parsedHost = new URL((cert ? 'https://' : 'http://') + host);
      need(
        !parsedHost.username &&
          !parsedHost.password &&
          parsedHost.pathname === '/' &&
          !parsedHost.search &&
          !parsedHost.hash &&
          allowedHosts.has(parsedHost.hostname) &&
          Number(parsedHost.port || (cert ? 443 : 80)) === server.address().port,
        'Invalid host',
      );
      const origin = (cert ? 'https://' : 'http://') + host;
      if (req.method === 'GET' && assets.has(req.url)) {
        res.writeHead(200, {
          'content-type':
            mime[path.extname(req.url === '/' ? '/index.html' : req.url)] ||
            'application/octet-stream',
          'cache-control': 'no-cache',
        });
        res.end(assets.get(req.url));
        return;
      }
      const cookie = /(?:^|;\s*)cairn_session=([0-9a-f]{64})(?:;|$)/.exec(req.headers.cookie || '');
      const bearer = /^Bearer ([0-9a-f]{64})$/.exec(req.headers.authorization || '');
      const nativeRequest = Boolean(req.headers.authorization) || req.url === '/api/native/connect';
      if (nativeRequest) {
        need(
          Boolean(cert) && req.headers.origin === undefined,
          'Native access requires TLS and no browser origin',
        );
      }
      const session = bearer ? digest(bearer[1]) : cookie ? digest(cookie[1]) : '';
      const authorised = (sessions.get(session) || 0) > Date.now();
      if (req.method === 'GET' && req.url === '/api/session') {
        reply(200, { authenticated: authorised, network: info.network, appVersion: '0.2.0' });
        return;
      }
      need(
        req.method === 'POST' &&
          (nativeRequest || req.headers.origin === origin) &&
          req.headers['content-type'] === 'application/json',
        'Same-origin JSON required',
      );
      need(Number(req.headers['content-length'] || 0) <= 70000, 'Request too large');
      req.setTimeout(5000, () => req.destroy());
      let size = 0;
      const chunks = [];
      for await (const c of req) {
        size += c.length;
        need(size <= 70000, 'Request too large');
        chunks.push(c);
      }
      const data = parseJSON(Buffer.concat(chunks), 70000);
      if (req.url === '/api/connect' || req.url === '/api/native/connect') {
        if (!limited('pair:' + req.socket.remoteAddress, 6)) {
          reply(429, { error: 'Too many attempts. Wait a minute.' });
          return;
        }
        need(
          !used &&
            Date.now() < expires &&
            typeof data.code === 'string' &&
            safeEqual(data.code.replace(/[\s-]/g, '').toLowerCase(), code),
          'Pairing code is invalid or expired',
        );
        const token = randomBytes(32).toString('hex');
        sessions.set(digest(token), Date.now() + 8 * 60 * 60 * 1000);
        if (sessions.size > 32) {
          sessions.delete(sessions.keys().next().value);
        }
        persist();
        used = true;
        atomicWrite(pairingFile, stable({ code: null, expires: 0, urls: [], consumed: true }));
        if (nativeRequest) {
          reply(200, { paired: true, network: info.network, token });
          return;
        }
        res.setHeader(
          'Set-Cookie',
          `cairn_session=${token}; HttpOnly; SameSite=Strict; Path=/; Max-Age=28800${cert ? '; Secure' : ''}`,
        );
        reply(200, { paired: true, network: info.network });
        return;
      }
      if (!authorised) {
        reply(401, { error: 'Pair this device with your node to continue.' });
        return;
      }
      if (!limited(session, 120)) {
        reply(429, { error: 'Too many requests. Try again shortly.' });
        return;
      }
      if (req.url === '/api/disconnect') {
        sessions.delete(session);
        persist();
        res.setHeader('Set-Cookie', 'cairn_session=; HttpOnly; SameSite=Strict; Path=/; Max-Age=0');
        reply(200, { disconnected: true });
        return;
      }
      need(
        req.url === '/api/rpc' &&
          methods.has(data.method) &&
          data.params &&
          !Array.isArray(data.params) &&
          typeof data.params === 'object',
        'Unsupported wallet request',
      );
      if (active >= 8) {
        reply(429, { error: 'Node is busy. Try again shortly.' });
        return;
      }
      active++;
      try {
        const result = await rpc(dir, data.method, data.params, 8000);
        reply(200, { result });
      } finally {
        active--;
      }
    } catch (e) {
      reply(400, { error: e.message || 'Wallet request failed' });
    }
  };
  const options = { maxHeaderSize: 4096, requestTimeout: 10000, headersTimeout: 5000 };
  const server = cert
    ? https.createServer(
        {
          ...options,
          cert: fs.readFileSync(cert),
          key: fs.readFileSync(key),
          minVersion: 'TLSv1.3',
          handshakeTimeout: 8000,
        },
        handler,
      )
    : http.createServer(options, handler);
  if (remoteSubnet) {
    restrictToSubnet(server, remoteSubnet);
  }
  server.maxConnections = 16;
  server.keepAliveTimeout = 1000;
  await new Promise((resolve, reject) => {
    server.once('error', reject);
    server.listen(port, bind, resolve);
  });
  const actual = server.address().port,
    scheme = cert ? 'https' : 'http',
    urls = [
      ...(advertiseHost ? [`https://${advertiseHost}:${actual}`] : []),
      `${scheme}://${privateIPv4(bind) ? bind : 'localhost'}:${actual}`,
      ...(['0.0.0.0', '::'].includes(bind)
        ? localIPs
            .filter((ip) => !ip.includes(':') && ip !== '127.0.0.1')
            .map((ip) => `${scheme}://${ip}:${actual}`)
        : []),
    ];
  atomicWrite(pairingFile, stable({ code, expires, urls, consumed: false }));
  return {
    server,
    urls,
    pairingFile,
    port: actual,
    stop: () =>
      new Promise((resolve) => {
        server.closeAllConnections();
        server.close(resolve);
      }),
  };
}
if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const { values } = parseArgs({
    options: {
      dir: { type: 'string', default: '.cairn/regtest' },
      port: { type: 'string', default: '39380' },
      bind: { type: 'string', default: '127.0.0.1' },
      cert: { type: 'string' },
      key: { type: 'string' },
      host: { type: 'string', multiple: true },
      'advertise-host': { type: 'string' },
    },
  });
  const access = await startAccess({
    hostnames: values.host || [],
    advertiseHost: values['advertise-host'],
    ...values,
    dir: path.resolve(values.dir),
    port: Number(values.port),
  });
  console.log(stable({ urls: access.urls, pairingFile: access.pairingFile }));
  process.once('SIGINT', () => access.stop());
  process.once('SIGTERM', () => access.stop());
}
