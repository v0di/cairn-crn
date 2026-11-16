import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import { startNode } from '../../src/node.mjs';
import { startAccess } from '../server.mjs';
import { reg, temp, alice } from '../../test/helpers.mjs';
import { address } from '../../src/crypto.mjs';
import { canonical } from '../shared/protocol.mjs';
import https from 'node:https';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
test('paired gateway uses bounded same-origin sessions and never exposes administrative RPC', async () => {
  const dir = temp('access'),
    node = await startNode(dir, reg, { port: 0, rpcPort: 0, allowLocal: true }),
    gateway = await startAccess({ dir, port: 0 });
  const url = 'http://127.0.0.1:' + gateway.port;
  const post = (route, data, cookie = '', origin = url) =>
    fetch(url + route, {
      method: 'POST',
      headers: { 'content-type': 'application/json', origin, cookie },
      body: canonical(data),
    });
  try {
    assert.equal((await fetch(url + '/')).status, 200);
    assert.equal((await fetch(url + '/api/session')).status, 200);
    assert.equal((await post('/api/rpc', { method: 'status', params: {} })).status, 401);
    const pairing = JSON.parse(fs.readFileSync(gateway.pairingFile, 'utf8'));
    const connected = await post('/api/connect', { code: pairing.code });
    assert.equal(connected.status, 200);
    const cookie = connected.headers.get('set-cookie').split(';')[0];
    assert.match(connected.headers.get('set-cookie'), /HttpOnly/);
    assert.match(connected.headers.get('set-cookie'), /SameSite=Strict/);
    assert.equal((await post('/api/connect', { code: pairing.code })).status, 400);
    assert.equal(
      (await post('/api/rpc', { method: 'status', params: {} }, cookie, 'https://evil.invalid'))
        .status,
      400,
    );
    assert.equal((await post('/api/rpc', { method: 'shutdown', params: {} }, cookie)).status, 400);
    const status = await (await post('/api/rpc', { method: 'status', params: {} }, cookie)).json();
    assert.equal(status.result.network, 'regtest');
    const balance = await (
      await post(
        '/api/rpc',
        { method: 'balance', params: { address: address(reg, alice) } },
        cookie,
      )
    ).json();
    assert.equal(balance.result.confirmed, '0');
    assert.equal(
      (await post('/api/rpc', { method: 'submit-tx', params: { raw: '0'.repeat(70000) } }, cookie))
        .status,
      400,
    );
    assert.equal((await post('/api/disconnect', {}, cookie)).status, 200);
    assert.equal((await post('/api/rpc', { method: 'status', params: {} }, cookie)).status, 401);
    assert.equal(node.chain.verify().height, 0);
    assert(!fs.readFileSync(gateway.pairingFile, 'utf8').includes(pairing.code));
  } finally {
    await gateway.stop();
    await node.stop();
  }
});
test('gateway refuses insecure non-loopback binding', async () => {
  await assert.rejects(startAccess({ dir: temp('badaccess'), bind: '0.0.0.0', port: 0 }), /TLS/);
});

test('pairing sessions survive restart but expired sessions lose access', async () => {
  const dir = temp('sessions'),
    node = await startNode(dir, reg, { port: 0, rpcPort: 0, allowLocal: true });
  let access = await startAccess({ dir, port: 0 });
  const post = (url, route, data, cookie = '') =>
    fetch(url + route, {
      method: 'POST',
      headers: { 'content-type': 'application/json', origin: url, cookie },
      body: canonical(data),
    });
  try {
    let url = 'http://127.0.0.1:' + access.port;
    const code = JSON.parse(fs.readFileSync(access.pairingFile)).code,
      result = await post(url, '/api/connect', { code }),
      cookie = result.headers.get('set-cookie').split(';')[0];
    await access.stop();
    access = await startAccess({ dir, port: 0 });
    url = 'http://127.0.0.1:' + access.port;
    assert.equal(
      (await post(url, '/api/rpc', { method: 'status', params: {} }, cookie)).status,
      200,
    );
    await access.stop();
    const file = path.join(dir, 'wallet-access/sessions.json'),
      stored = JSON.parse(fs.readFileSync(file));
    stored[0].expires = Date.now() - 1;
    fs.writeFileSync(file, canonical(stored));
    access = await startAccess({ dir, port: 0 });
    url = 'http://127.0.0.1:' + access.port;
    assert.equal(
      (await post(url, '/api/rpc', { method: 'status', params: {} }, cookie)).status,
      401,
    );
  } finally {
    await access.stop();
    await node.stop();
  }
});

test('phone gateway validates TLS chain, rejects a wrong CA and sets a Secure session', async () => {
  const dir = temp('tls-access'),
    certDir = path.join(dir, 'tls');
  const generated = spawnSync(process.execPath, ['apps/tools/dev-cert.mjs', certDir], {
    encoding: 'utf8',
    windowsHide: true,
  });
  assert.equal(generated.status, 0, generated.stderr);
  const node = await startNode(dir, reg, { port: 0, rpcPort: 0, allowLocal: true });
  const gateway = await startAccess({
    dir,
    port: 0,
    cert: path.join(certDir, 'wallet.crt'),
    key: path.join(certDir, 'wallet.key'),
  });
  const req = (ca, route = '/', body) =>
    new Promise((resolve, reject) => {
      const r = https.request(
        {
          hostname: '127.0.0.1',
          port: gateway.port,
          path: route,
          method: body ? 'POST' : 'GET',
          ca,
          minVersion: 'TLSv1.3',
          headers: body
            ? { origin: 'https://127.0.0.1:' + gateway.port, 'content-type': 'application/json' }
            : {},
        },
        (res) => {
          res.resume();
          res.on('end', () =>
            resolve({
              status: res.statusCode,
              headers: res.headers,
              tls: res.socket?.getProtocol(),
            }),
          );
        },
      );
      r.on('error', reject);
      r.end(body);
    });
  try {
    await assert.rejects(req(undefined), /certificate|issuer/i);
    assert.equal(
      (await req(fs.readFileSync(path.join(certDir, 'cairn-local-ca.crt')))).status,
      200,
    );
    const code = JSON.parse(fs.readFileSync(gateway.pairingFile)).code;
    const connected = await req(
      fs.readFileSync(path.join(certDir, 'cairn-local-ca.crt')),
      '/api/connect',
      canonical({ code }),
    );
    assert.equal(connected.status, 200);
    assert.match(connected.headers['set-cookie'][0], /; Secure/);
  } finally {
    await gateway.stop();
    await node.stop();
  }
});
