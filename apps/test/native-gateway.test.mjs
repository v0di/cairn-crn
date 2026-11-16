import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import https from 'node:https';
import { spawnSync } from 'node:child_process';
import { startNode } from '../../src/node.mjs';
import { startAccess } from '../server.mjs';
import { temp, reg } from '../../test/helpers.mjs';
test('native TLS pairing returns a bounded bearer session and preserves browser/admin boundaries', async () => {
  const dir = temp('native-access'),
    certDir = path.join(dir, 'cert');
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
    hostnames: ['node.operator.test'],
  });
  const ca = fs.readFileSync(path.join(certDir, 'cairn-local-ca.crt'));
  const request = (route, body, token, origin, host) =>
    new Promise((resolve, reject) => {
      const headers = { 'content-type': 'application/json' };
      if (token) {
        headers.authorization = 'Bearer ' + token;
      }
      if (origin) {
        headers.origin = origin;
      }
      if (host) {
        headers.host = host;
      }
      const req = https.request(
        {
          hostname: '127.0.0.1',
          servername: 'localhost',
          port: gateway.port,
          path: route,
          method: body ? 'POST' : 'GET',
          ca,
          headers,
        },
        (res) => {
          let text = '';
          res.on('data', (chunk) => (text += chunk));
          res.on('end', () =>
            resolve({ status: res.statusCode, headers: res.headers, data: JSON.parse(text) }),
          );
        },
      );
      req.on('error', reject);
      req.end(body ? JSON.stringify(body) : undefined);
    });
  try {
    const code = JSON.parse(fs.readFileSync(gateway.pairingFile)).code;
    assert.equal(
      (await request('/api/native/connect', { code }, null, 'https://evil.test')).status,
      400,
    );
    const paired = await request('/api/native/connect', { code });
    assert.equal(paired.status, 200);
    assert.match(paired.data.token, /^[0-9a-f]{64}$/);
    assert.equal(paired.headers['set-cookie'], undefined);
    assert.equal(paired.data.network, 'regtest');
    const token = paired.data.token;
    assert.equal((await request('/api/native/connect', { code })).status, 400);
    assert.equal((await request('/api/session', null, token)).data.authenticated, true);
    const status = await request('/api/rpc', { method: 'status', params: {} }, token);
    assert.equal(status.data.result.network, 'regtest');
    assert(!JSON.stringify(status.data).includes(token));
    assert.equal(
      (await request('/api/rpc', { method: 'shutdown', params: {} }, token)).status,
      400,
    );
    assert.equal(
      (await request('/api/rpc', { method: 'status', params: {} }, token, 'https://evil.test'))
        .status,
      400,
    );
    assert.equal(
      (await request('/api/rpc', { method: 'status', params: {} }, '00'.repeat(32))).status,
      401,
    );
    assert.equal(
      (await request('/api/session', null, token, undefined, 'evil.test:' + gateway.port)).status,
      400,
    );
    assert.equal(
      (await request('/api/session', null, token, undefined, 'node.operator.test:' + gateway.port))
        .status,
      200,
    );
    assert.equal((await request('/api/disconnect', {}, token)).status, 200);
    assert.equal((await request('/api/rpc', { method: 'status', params: {} }, token)).status, 401);
  } finally {
    await gateway.stop();
    await node.stop();
  }
});
test('native enrollment is rejected over HTTP', async () => {
  const dir = temp('native-http'),
    node = await startNode(dir, reg, { port: 0, rpcPort: 0, allowLocal: true }),
    access = await startAccess({ dir, port: 0 });
  try {
    const code = JSON.parse(fs.readFileSync(access.pairingFile)).code;
    const response = await fetch('http://127.0.0.1:' + access.port + '/api/native/connect', {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify({ code }),
    });
    assert.equal(response.status, 400);
    assert.match((await response.json()).error, /TLS/);
  } finally {
    await access.stop();
    await node.stop();
  }
});

test('testnet and mainnet pairing advertise a certificate-checked origin without mixing identities', async () => {
  const certDir = temp('network-gateway-cert');
  const generated = spawnSync(process.execPath, ['apps/tools/dev-cert.mjs', certDir], {
    encoding: 'utf8',
    windowsHide: true,
  });
  assert.equal(generated.status, 0, generated.stderr);
  const { network } = await import('../../src/consensus.mjs');
  const { preparePhone } = await import('../desktop/phone.mjs');
  const cert = path.join(certDir, 'wallet.crt'),
    key = path.join(certDir, 'wallet.key');
  for (const name of ['mainnet', 'testnet']) {
    const dir = temp('gateway-' + name),
      node = await startNode(dir, network(name), { port: 0, rpcPort: 0, allowLocal: true });
    let access;
    try {
      await assert.rejects(
        startAccess({ dir, port: 0, cert, key, advertiseHost: 'wrong.invalid' }),
        /hostname/,
      );
      access = await startAccess({ dir, port: 0, cert, key, advertiseHost: 'localhost' });
      const invitation = await preparePhone(dir, temp('independent-' + name));
      assert.equal(invitation.network, name);
      assert.equal(invitation.urls[0], 'https://localhost:' + access.port);
      const paired = await new Promise((resolve, reject) => {
        const req = https.request(
          {
            hostname: 'localhost',
            port: access.port,
            method: 'POST',
            path: '/api/native/connect',
            ca: fs.readFileSync(path.join(certDir, 'cairn-local-ca.crt')),
            headers: { 'content-type': 'application/json' },
          },
          (res) => {
            let data = '';
            res.on('data', (chunk) => (data += chunk));
            res.on('end', () => resolve({ status: res.statusCode, body: JSON.parse(data) }));
          },
        );
        req.on('error', reject);
        req.end(JSON.stringify({ code: invitation.code }));
      });
      assert.equal(paired.status, 200);
      assert.equal(paired.body.network, name);
      assert.match(paired.body.token, /^[0-9a-f]{64}$/);
      assert.equal(node.chain.verify().supply, '0');
    } finally {
      await access?.stop();
      await node.stop();
    }
  }
});
