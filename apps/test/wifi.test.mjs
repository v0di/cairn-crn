import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import net from 'node:net';
import https from 'node:https';
import { spawnSync } from 'node:child_process';
import { privateIPv4, subnet, inSubnet } from '../shared/lan.mjs';
import { configureWifi, phoneNetwork, wifiSettings } from '../../tools/local-setup/wifi.mjs';
import { preparePhone } from '../desktop/phone.mjs';
import { control } from '../../tools/local-setup/control.mjs';
import { startNode } from '../../src/node.mjs';
import { startAccess, restrictToSubnet } from '../server.mjs';
import { rpc } from '../../src/api.mjs';
import { atomicWrite, stable } from '../../src/util.mjs';
import { temp, reg } from '../../test/helpers.mjs';

const lan = Object.values(os.networkInterfaces())
  .flat()
  .find((x) => x && !x.internal && x.family === 'IPv4' && privateIPv4(x.address));
test('private IPv4 and subnet policy reject public, noncanonical and overbroad addresses', () => {
  for (const address of ['10.2.3.4', '172.16.0.1', '172.31.255.254', '192.168.50.10']) {
    assert(privateIPv4(address));
  }
  for (const address of [
    '8.8.8.8',
    '172.32.0.1',
    '172.15.0.1',
    '127.0.0.1',
    '169.254.1.1',
    '0.0.0.0',
    '::1',
    '192.168.050.10',
    '192.168.1.999',
    '192.168.1.1/path',
  ]) {
    assert.equal(privateIPv4(address), false);
  }
  assert.equal(subnet('192.168.50.10', 24), '192.168.50.0/24');
  assert.equal(subnet('10.2.3.4', 16), '10.2.0.0/16');
  for (const [address, prefix] of [
    ['192.168.50.10', 8],
    ['192.168.50.0', 24],
    ['192.168.50.255', 24],
    ['10.1.2.3', 32],
    ['8.8.8.8', 24],
  ]) {
    assert.throws(() => subnet(address, prefix));
  }
  for (let i = 0; i < 256; i++) {
    assert.equal(inSubnet(`192.168.50.${i}`, '192.168.50.0/24'), true);
    assert.equal(inSubnet(`192.168.51.${i}`, '192.168.50.0/24'), false);
  }
  assert(inSubnet('::ffff:192.168.50.10', '192.168.50.0/24'));
  assert(!inSubnet('192.168.50.10', '192.168.50.1/24'));
});
test('Wi-Fi configuration fails closed for malformed, public, oversized and stale interfaces', () => {
  const root = temp('wifi-config');
  assert.equal(wifiSettings(root), null);
  for (const value of [
    { format: 2, enabled: true },
    { format: 1, enabled: true, address: '8.8.8.8', prefix: 24 },
    { format: 1, enabled: true, address: '192.168.50.10', prefix: 24, extra: 1 },
  ]) {
    atomicWrite(path.join(root, 'wifi.json'), stable(value));
    assert.throws(() => wifiSettings(root, {}));
  }
  atomicWrite(
    path.join(root, 'wifi.json'),
    stable({ format: 1, enabled: true, address: '192.168.50.10', prefix: 24 }),
  );
  assert.throws(() => wifiSettings(root, {}), /address changed/);
  atomicWrite(path.join(root, 'wifi.json'), 'x'.repeat(1025));
  assert.throws(() => wifiSettings(root), /control-size/);
  atomicWrite(path.join(root, 'wifi.json'), stable({ format: 1, enabled: false }));
  assert.equal(phoneNetwork(root, 39491).mode, 'usb');
  assert.throws(() => configureWifi(root, '8.8.8.8', 24), /private/);
});
async function pairPorts() {
  for (let i = 0; i < 10; i++) {
    const a = net.createServer(),
      b = net.createServer();
    try {
      const port = 20000 + Math.floor(Math.random() * 10000);
      await new Promise((yes, no) => {
        a.once('error', no);
        a.listen(port, '127.0.0.1', yes);
      });
      await new Promise((yes, no) => {
        b.once('error', no);
        b.listen(port + 1, '127.0.0.1', yes);
      });
      return port;
    } catch {
      /* Try another bounded pair. */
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
  throw Error('No free test port pair');
}
test(
  'actual LAN TLS pairing, renewal and persistent bearer sessions work without USB or admin RPC',
  { skip: !lan },
  async () => {
    const root = temp('wifi-real'),
      dir = temp('wifi-node'),
      profile = path.join(root, 'desktop-profile');
    fs.mkdirSync(profile);
    const generated = spawnSync(
      process.execPath,
      ['apps/tools/dev-cert.mjs', path.join(root, 'tls')],
      { encoding: 'utf8', windowsHide: true },
    );
    assert.equal(generated.status, 0, generated.stderr);
    const node = await startNode(dir, reg, { port: 0, rpcPort: 0, allowLocal: true }),
      port = await pairPorts();
    atomicWrite(
      path.join(root, 'setup.json'),
      JSON.stringify(
        {
          format: 1,
          network: 'regtest',
          nodeDirectory: dir,
          manageNode: false,
          httpPort: port,
          httpsPort: port + 1,
        },
        null,
        2,
      ),
    );
    configureWifi(root, lan.address, Number(lan.cidr?.split('/')[1] || 24));
    const ca = fs.readFileSync(path.join(root, 'tls/cairn-local-ca.crt'));
    const usbKey = fs.readFileSync(path.join(root, 'tls/wallet.key'));
    const request = (route, body, token, servername, caOverride) =>
      new Promise((resolve, reject) => {
        const req = https.request(
          {
            hostname: lan.address,
            port: port + 1,
            path: route,
            method: body ? 'POST' : 'GET',
            ca: caOverride || ca,
            servername,
            timeout: 5000,
            headers: {
              'content-type': 'application/json',
              ...(token ? { authorization: 'Bearer ' + token } : {}),
            },
          },
          (res) => {
            let raw = '';
            res.on('data', (chunk) => {
              raw += chunk;
              assert(raw.length < 2200000);
            });
            res.once('end', () => resolve({ status: res.statusCode, data: JSON.parse(raw) }));
          },
        );
        req.once('error', reject);
        req.once('timeout', () => req.destroy(Error('LAN test timed out')));
        req.end(body ? JSON.stringify(body) : undefined);
      });
    try {
      // Simulate a crash leaving a valid leaf alongside a different private key.
      atomicWrite(path.join(root, 'tls/wifi/wallet.key'), usbKey);
      assert.throws(() => phoneNetwork(root, port + 1), /TLS key/);
      configureWifi(root, lan.address, Number(lan.cidr?.split('/')[1] || 24));
      assert.equal(phoneNetwork(root, port + 1).mode, 'wifi');
      assert(fs.readFileSync(path.join(root, 'tls/cairn-local-ca.crt')).equals(ca));
      assert(fs.readFileSync(path.join(root, 'tls/wallet.key')).equals(usbKey));

      const before = await rpc(dir, 'status'),
        nodePid = JSON.parse(fs.readFileSync(path.join(dir, 'node.json'))).pid;
      const invitation = await preparePhone(dir, profile);
      assert.equal(invitation.urls[0], `https://${lan.address}:${port + 1}`);
      const state = JSON.parse(fs.readFileSync(path.join(root, 'service.json')));
      assert.equal(state.phoneMode, 'wifi');
      assert.equal(state.manageNode, false);
      assert.equal((await request('/api/rpc', { method: 'status', params: {} })).status, 400);
      await assert.rejects(
        request('/api/session', null, null, 'untrusted.invalid'),
        (error) => error.code === 'ERR_TLS_CERT_ALTNAME_INVALID',
      );
      await assert.rejects(request('/api/session', null, null, undefined, []), (error) =>
        /CERT|ISSUER|VERIFY|SELF_SIGNED/.test(error.code),
      );
      const connected = await request('/api/native/connect', { code: invitation.code });
      assert.equal(connected.status, 200);
      const token = connected.data.token;
      assert.equal((await request('/api/native/connect', { code: invitation.code })).status, 400);
      const renewed = await preparePhone(dir, profile);
      assert.notEqual(renewed.code, invitation.code);
      assert.equal(
        (await request('/api/rpc', { method: 'status', params: {} }, token)).data.result.network,
        'regtest',
      );
      assert.equal(
        (await request('/api/rpc', { method: 'shutdown', params: {} }, token)).status,
        400,
      );
      await control(root, 'stop');
      await preparePhone(dir, profile);
      assert.equal((await request('/api/session', null, token)).data.authenticated, true);
      assert.equal((await rpc(dir, 'status')).tip, before.tip);
      assert.equal(JSON.parse(fs.readFileSync(path.join(dir, 'node.json'))).pid, nodePid);
      // An off-subnet TCP source is dropped before processing TLS or HTTP.
      const restricted = await startAccess({
        dir,
        port: 0,
        bind: lan.address,
        cert: path.join(root, 'tls/wifi/wallet.crt'),
        key: path.join(root, 'tls/wifi/wallet.key'),
        stateDir: path.join(root, 'restricted'),
        remoteSubnet: subnet(lan.address, Number(lan.cidr?.split('/')[1] || 24)),
      });
      try {
        await new Promise((resolve, reject) => {
          const socket = net.connect({
            host: lan.address,
            port: restricted.port,
            localAddress: '127.0.0.1',
          });
          socket.setTimeout(3000, () => {
            socket.destroy();
            reject(Error('Off-subnet connection was not closed'));
          });
          socket.on('error', (error) => {
            if (
              ['ECONNRESET', 'ECONNABORTED', 'ENETUNREACH', 'EADDRNOTAVAIL'].includes(error.code)
            ) {
              resolve();
            } else {
              reject(error);
            }
          });
          socket.once('close', resolve);
        });
      } finally {
        await restricted.stop();
      }
      fs.mkdirSync('evidence/setup', { recursive: true });
      fs.writeFileSync(
        'evidence/setup/wifi-lan-test.json',
        JSON.stringify(
          {
            lanAddress: lan.address,
            tlsVerified: true,
            singleUseEnrollment: true,
            sessionSurvivesRestart: true,
            adminRpcRejected: true,
            wrongHostnameRejected: true,
            offSubnetSourceBlocked: true,
            offSubnetScope:
              'OS may reject loopback source; separate TCP test exercises actual gateway filter',
            usbUsed: false,
            nodePidPreserved: true,
          },
          null,
          2,
        ) + '\n',
      );
    } finally {
      try {
        const stateFile = path.join(root, 'service.json');
        const state = fs.existsSync(stateFile) ? JSON.parse(fs.readFileSync(stateFile)) : null;
        if (state?.running) {
          await control(root, 'stop');
        }
      } finally {
        await node.stop();
      }
    }
  },
);

test('gateway subnet filter closes a real off-subnet TCP stream before reading payload', async () => {
  let payloadRead = false;
  const server = net.createServer((socket) => {
    socket.on('data', () => {
      payloadRead = true;
    });
  });
  restrictToSubnet(server, '192.168.50.0/24');
  await new Promise((resolve) => {
    server.listen(0, '127.0.0.1', resolve);
  });
  try {
    await new Promise((resolve, reject) => {
      const socket = net.connect({ host: '127.0.0.1', port: server.address().port });
      socket.on('connect', () => {
        socket.write('untrusted payload');
      });
      socket.on('error', (error) => {
        if (error.code !== 'ECONNRESET') {
          reject(error);
        }
      });
      socket.setTimeout(3000, () => {
        socket.destroy();
        reject(Error('Filter did not close connection'));
      });
      socket.once('close', resolve);
    });
    assert.equal(payloadRead, false);
  } finally {
    await new Promise((resolve) => {
      server.close(resolve);
    });
  }
});

test(
  'Windows firewall verification accepts native CIM values and subnet masks, rejects broader rules',
  { skip: process.platform !== 'win32' },
  () => {
    const result = spawnSync(
      'powershell.exe',
      [
        '-NoProfile',
        '-NonInteractive',
        '-ExecutionPolicy',
        'Bypass',
        '-File',
        'tools/local-setup/test-firewall-scope.ps1',
      ],
      { encoding: 'utf8', windowsHide: true, timeout: 20000 },
    );
    assert.equal(result.status, 0, result.stdout + result.stderr);
    const report = JSON.parse(result.stdout);
    assert(report.allPassed && report.checked === 12);
  },
);
