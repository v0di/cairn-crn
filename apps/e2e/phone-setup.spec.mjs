import { desktopRuntime } from '../tools/electron-runtime.mjs';
import { test, expect, _electron } from '@playwright/test';
import fs from 'node:fs';
import path from 'node:path';
import net from 'node:net';
import https from 'node:https';
import { spawnSync } from 'node:child_process';
import { randomBytes } from 'node:crypto';
import { startNode } from '../../src/node.mjs';
import { rpc } from '../../src/api.mjs';
import { control } from '../../tools/local-setup/control.mjs';
import { configureWifi } from '../../tools/local-setup/wifi.mjs';
import { atomicWrite } from '../../src/util.mjs';
import { temp, reg } from '../../test/helpers.mjs';
async function pairPorts() {
  for (let i = 0; i < 8; i++) {
    const a = net.createServer(),
      b = net.createServer();
    try {
      await new Promise((ok, no) => {
        a.once('error', no);
        a.listen(20000 + Math.floor(Math.random() * 10000), '127.0.0.1', ok);
      });
      const port = a.address().port;
      if (port === 65535) {
        continue;
      }
      await new Promise((ok, no) => {
        b.once('error', no);
        b.listen(port + 1, '127.0.0.1', ok);
      });
      return port;
    } catch {
    } finally {
      await Promise.all(
        [a, b].map(
          (server) =>
            new Promise((ok) => {
              if (server.listening) {
                server.close(ok);
              } else {
                ok();
              }
            }),
        ),
      );
    }
  }
  throw Error('No adjacent ports');
}
test('Set up phone automatically starts and renews pairing under the real Electron runtime', async () => {
  const root = temp('electron-auto-phone'),
    dir = temp('electron-auto-phone-node'),
    profile = path.join(root, 'desktop-profile');
  fs.mkdirSync(profile);
  const certs = spawnSync(process.execPath, ['apps/tools/dev-cert.mjs', path.join(root, 'tls')], {
    encoding: 'utf8',
    windowsHide: true,
  });
  expect(certs.status).toBe(0);
  const node = await startNode(dir, reg, { port: 0, rpcPort: 0, allowLocal: true });
  const nodePid = JSON.parse(fs.readFileSync(path.join(dir, 'node.json'))).pid;
  const port = await pairPorts();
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
  const wifiAddress = process.env.CAIRN_TEST_WIFI;
  if (wifiAddress) {
    configureWifi(root, wifiAddress, 24);
  }
  const packaged = process.env.CAIRN_TEST_DESKTOP_PACKAGE;
  let electron;
  try {
    electron = await _electron.launch({
      executablePath: packaged
        ? path.resolve(packaged, 'CairnWallet.exe')
        : desktopRuntime().executable,
      args: [...(packaged ? [] : [path.resolve('apps')]), '--profile', profile, '--node-dir', dir],
      timeout: 20000,
    });
    const page = await electron.firstWindow();
    await page.getByRole('button', { name: 'Create a wallet', exact: true }).click();
    const password = randomBytes(24).toString('hex');
    await page.getByLabel('Choose a password').fill(password);
    await page.getByLabel('Confirm password').fill(password);
    await page.getByRole('button', { name: 'Create wallet', exact: true }).click();
    await expect(page.locator('.balance-number').first()).toContainText('0.00');
    const open = async () => {
      await page.getByRole('button', { name: 'Set up the phone app', exact: true }).click();
      await expect(page.locator('#pairing-qr')).toBeVisible({ timeout: 20000 });
      await expect
        .poll(() => page.locator('#pairing-qr').evaluate((img) => img.naturalWidth))
        .toBeGreaterThan(0);
    };
    await open();
    const state = JSON.parse(fs.readFileSync(path.join(root, 'service.json')));
    expect(state.manageNode).toBe(false);
    const codeFile = path.join(dir, 'wallet-access/pairing.json'),
      first = JSON.parse(fs.readFileSync(codeFile));
    const paired = await new Promise((resolve, reject) => {
      const request = https.request(
        {
          hostname: wifiAddress || '127.0.0.1',
          port: port + 1,
          path: '/api/native/connect',
          method: 'POST',
          ca: fs.readFileSync(path.join(root, 'tls/cairn-local-ca.crt')),
          rejectUnauthorized: true,
          headers: { 'content-type': 'application/json' },
        },
        (res) => {
          res.resume();
          res.once('end', () => resolve(res.statusCode));
        },
      );
      request.on('error', reject);
      request.end(JSON.stringify({ code: first.code }));
    });
    expect(paired).toBe(200);
    await page.getByRole('button', { name: 'Close dialog', exact: true }).click();
    await open();
    const renewed = JSON.parse(fs.readFileSync(codeFile));
    expect(renewed.code !== first.code && renewed.expires > Date.now()).toBe(true);
    await page.getByRole('button', { name: 'Close dialog', exact: true }).click();
    await control(root, 'stop');
    await open();
    expect(JSON.parse(fs.readFileSync(path.join(dir, 'node.json'))).pid).toBe(nodePid);
    expect((await rpc(dir, 'status')).height).toBe(0);
    expect(JSON.parse(fs.readFileSync(path.join(root, 'service.json'))).manageNode).toBe(false);
    const appPid = await electron.evaluate(() => process.pid);
    await page.close();
    await expect
      .poll(
        () => {
          try {
            process.kill(appPid, 0);
            return true;
          } catch {
            return false;
          }
        },
        { timeout: 10000 },
      )
      .toBe(false);
    const background = JSON.parse(fs.readFileSync(path.join(root, 'service.json')));
    expect(background.running).toBe(true);
    const gatewayVersion = spawnSync(background.executable, ['--version'], {
      encoding: 'utf8',
      windowsHide: true,
      timeout: 5000,
    });
    expect(gatewayVersion.status).toBe(0);
    expect(gatewayVersion.stdout.trim()).toBe('v26.13.1');
    expect(path.basename(background.executable).toLowerCase()).not.toContain('electron');
    expect(() => process.kill(background.pid, 0)).not.toThrow();
    expect((await rpc(dir, 'status')).height).toBe(0);
    if (process.platform === 'win32') {
      const shutdown = spawnSync(
        'powershell.exe',
        [
          '-NoProfile',
          '-NonInteractive',
          '-ExecutionPolicy',
          'Bypass',
          '-File',
          'tools/local-setup/stop-wallet.ps1',
          '-DataDirectory',
          root,
        ],
        { encoding: 'utf8', windowsHide: true, timeout: 30000 },
      );
      expect(shutdown.status, shutdown.stderr).toBe(0);
      expect(JSON.parse(fs.readFileSync(path.join(root, 'service.json'))).running).toBe(false);
      expect((await rpc(dir, 'status')).height).toBe(0);
    }
    fs.writeFileSync(
      wifiAddress
        ? 'evidence/setup/wifi-electron-result.json'
        : packaged
          ? 'evidence/setup/auto-phone-packaged-result.json'
          : 'evidence/setup/auto-phone-electron-result.json',
      JSON.stringify(
        {
          packagedRuntime: Boolean(packaged),
          wifiMode: Boolean(wifiAddress),
          initialGatewayAutomatic: true,
          consumedCodeRenewed: true,
          stoppedGatewayRecovered: true,
          nodePidPreserved: true,
          desktopExitedWithGatewayAlive: true,
          gracefulWindowsHelperTested: process.platform === 'win32',
          codeLogged: false,
        },
        null,
        2,
      ) + '\n',
    );
  } finally {
    // Playwright launches Electron through cmd.exe on Windows. Its process-close
    // event can wait for detached descendants. Assert real app exit above first,
    // then stop the fixture gateway before awaiting launcher cleanup.
    try {
      if (
        fs.existsSync(path.join(root, 'service.json')) &&
        JSON.parse(fs.readFileSync(path.join(root, 'service.json'))).running
      ) {
        await control(root, 'stop');
      }
    } finally {
      try {
        await electron?.close();
      } finally {
        await node.stop();
      }
    }
  }
});
