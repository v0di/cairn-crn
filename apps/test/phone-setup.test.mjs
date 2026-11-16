import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import net from 'node:net';
import https from 'node:https';
import { spawnSync } from 'node:child_process';
import { preparePhone } from '../desktop/phone.mjs';
import { control } from '../../tools/local-setup/control.mjs';
import { startNode } from '../../src/node.mjs';
import { rpc } from '../../src/api.mjs';
import { temp, reg } from '../../test/helpers.mjs';
import { atomicWrite, stable } from '../../src/util.mjs';

async function ports() {
  for (let attempt = 0; attempt < 8; attempt++) {
    const a = net.createServer(),
      b = net.createServer();
    try {
      await new Promise((resolve, reject) => {
        a.once('error', reject);
        a.listen(20000 + Math.floor(Math.random() * 10000), '127.0.0.1', resolve);
      });
      const port = a.address().port;
      if (port >= 65535) {
        continue;
      }
      await new Promise((resolve, reject) => {
        b.once('error', reject);
        b.listen(port + 1, '127.0.0.1', resolve);
      });
      return port;
    } catch {
      /* Reserve another adjacent pair. */
    } finally {
      await Promise.all(
        [a, b].map(
          (server) =>
            new Promise((resolve) => {
              if (server.listening) {
                server.close(resolve);
              } else {
                resolve();
              }
            }),
        ),
      );
    }
  }
  throw Error('No free adjacent test ports');
}
async function fixture() {
  const root = temp('auto-phone'),
    dir = temp('auto-phone-node'),
    profile = path.join(root, 'desktop-profile');
  fs.mkdirSync(profile);
  const generated = spawnSync(
    process.execPath,
    ['apps/tools/dev-cert.mjs', path.join(root, 'tls')],
    { encoding: 'utf8', windowsHide: true },
  );
  assert.equal(generated.status, 0, 'TLS fixture generation');
  const node = await startNode(dir, reg, { port: 0, rpcPort: 0, allowLocal: true });
  const port = await ports();
  atomicWrite(
    path.join(root, 'setup.json'),
    JSON.stringify(
      {
        format: 1,
        network: 'regtest',
        projectDirectory: process.cwd(),
        nodeDirectory: dir,
        manageNode: false,
        httpPort: port,
        httpsPort: port + 1,
      },
      null,
      2,
    ).replaceAll('\n', '\r\n'),
  );
  return {
    root,
    dir,
    profile,
    node,
    port,
    ca: fs.readFileSync(path.join(root, 'tls/cairn-local-ca.crt')),
  };
}
function request(f, route, body, token) {
  return new Promise((resolve, reject) => {
    const req = https.request(
      {
        hostname: '127.0.0.1',
        port: f.port + 1,
        path: route,
        method: body ? 'POST' : 'GET',
        ca: f.ca,
        rejectUnauthorized: true,
        headers: {
          ...(body ? { 'content-type': 'application/json' } : {}),
          ...(token ? { authorization: 'Bearer ' + token } : {}),
        },
        timeout: 5000,
      },
      (res) => {
        let raw = '';
        res.on('data', (chunk) => {
          raw += chunk;
        });
        res.on('end', () => resolve({ status: res.statusCode, body: JSON.parse(raw) }));
      },
    );
    req.on('error', reject);
    req.on('timeout', () => req.destroy(Error('Test request timed out')));
    req.end(body ? JSON.stringify(body) : undefined);
  });
}
async function cleanup(f) {
  try {
    const state = JSON.parse(fs.readFileSync(path.join(f.root, 'service.json')));
    if (state.running) {
      await control(f.root, 'stop');
    }
  } catch (error) {
    if (error.code !== 'ENOENT') {
      throw error;
    }
  } finally {
    await f.node.stop();
  }
}
test('desktop auto-prepares TLS, renews consumed/expired/missing codes and preserves node/session', async () => {
  const f = await fixture();
  try {
    const before = await rpc(f.dir, 'status');
    const nodePid = JSON.parse(fs.readFileSync(path.join(f.dir, 'node.json'))).pid;
    const first = await preparePhone(f.dir, f.profile);
    assert(
      first.expires > Date.now() && first.urls[0].startsWith('https://'),
      'ready HTTPS invitation',
    );
    assert.equal(JSON.parse(fs.readFileSync(path.join(f.root, 'service.json'))).manageNode, false);
    const paired = await request(f, '/api/native/connect', { code: first.code });
    assert.equal(paired.status, 200, 'real one-use enrollment');
    const a = preparePhone(f.dir, f.profile),
      b = preparePhone(f.dir, f.profile);
    assert(a === b, 'concurrent preparation is coalesced');
    const second = await a;
    assert(first.code !== second.code, 'consumed invitation was rotated');
    assert.equal(
      (await request(f, '/api/session', null, paired.body.token)).body.authenticated,
      true,
      'old session survives refresh',
    );
    const file = path.join(f.dir, 'wallet-access/pairing.json');
    atomicWrite(file, stable({ ...second, expires: Date.now() - 1000 }));
    const third = await preparePhone(f.dir, f.profile);
    assert(third.code !== second.code && third.expires > Date.now(), 'expired invitation renewed');
    atomicWrite(file, stable({ ...third, expires: Date.now() + 30000 }));
    const nearExpiry = await preparePhone(f.dir, f.profile);
    assert(nearExpiry.code !== third.code, 'near-expiry invitation renewed before display');
    fs.unlinkSync(file);
    const fourth = await preparePhone(f.dir, f.profile);
    assert(fourth.code !== third.code, 'missing invitation renewed');
    await control(f.root, 'stop');
    assert.equal(
      (await rpc(f.dir, 'status')).tip,
      before.tip,
      'gateway shutdown leaves full node running',
    );
    const restarted = await preparePhone(f.dir, f.profile);
    assert(restarted.expires > Date.now(), 'stopped gateway restarted');
    const after = await rpc(f.dir, 'status');
    assert.equal(after.tip, before.tip);
    assert.equal(after.height, before.height);
    assert.equal(
      JSON.parse(fs.readFileSync(path.join(f.dir, 'node.json'))).pid,
      nodePid,
      'the same full-node process remains running',
    );
    assert.equal(JSON.parse(fs.readFileSync(path.join(f.root, 'service.json'))).manageNode, false);
  } finally {
    await cleanup(f);
  }
});
test('desktop rejects wrong-node configuration and preserves existing unmanaged TLS invitations', async () => {
  const f = await fixture();
  try {
    const config = JSON.parse(fs.readFileSync(path.join(f.root, 'setup.json')));
    const setupFile = path.join(f.root, 'setup.json');
    atomicWrite(setupFile, 'x'.repeat(4097));
    await assert.rejects(preparePhone(f.dir, f.profile), /too large/);
    atomicWrite(setupFile, Buffer.from([0xff, 0xfe]));
    await assert.rejects(preparePhone(f.dir, f.profile));
    atomicWrite(setupFile, '{');
    await assert.rejects(preparePhone(f.dir, f.profile));
    atomicWrite(
      path.join(f.root, 'setup.json'),
      stable({ ...config, nodeDirectory: path.join(f.root, 'another-node') }),
    );
    await assert.rejects(preparePhone(f.dir, f.profile), /another node/);
    assert.equal(
      fs.existsSync(path.join(f.root, 'service.json')),
      false,
      'no wrong-node process started',
    );
    atomicWrite(path.join(f.root, 'setup.json'), stable(config));
    const invitation = await preparePhone(f.dir, f.profile);
    const standaloneProfile = temp('unmanaged-phone-profile');
    const preserved = await preparePhone(f.dir, standaloneProfile);
    assert(preserved.code === invitation.code, 'valid independently managed invitation preserved');
    await assert.rejects(
      preparePhone(path.join(f.root, 'offline-node'), f.profile),
      /not connected/,
    );
  } finally {
    await cleanup(f);
  }
});
