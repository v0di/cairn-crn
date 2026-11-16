import { test, expect } from '@playwright/test';
import fs from 'node:fs';
import path from 'node:path';
import https from 'node:https';
import { spawnSync } from 'node:child_process';
import { randomBytes } from 'node:crypto';
import { startNode } from '../../src/node.mjs';
import { startAccess } from '../server.mjs';
import { temp, reg } from '../../test/helpers.mjs';
import { pairingQR } from '../shared/qr.mjs';
import { createWallet, unlockWallet } from '../../src/wallet.mjs';

test('native adapter contract: offline creation, real TLS pairing/payment, OS-backup boundary and background lock', async ({
  browser,
}) => {
  const dir = temp('native-ui'),
    certDir = path.join(dir, 'tls'),
    backup = path.join(dir, 'export.wallet'),
    password = randomBytes(24).toString('hex');
  const generated = spawnSync(process.execPath, ['apps/tools/dev-cert.mjs', certDir], {
    encoding: 'utf8',
    windowsHide: true,
  });
  expect(generated.status).toBe(0);
  const node = await startNode(dir, reg, { port: 0, rpcPort: 0, allowLocal: true }),
    gateway = await startAccess({
      dir,
      port: 0,
      cert: path.join(certDir, 'wallet.crt'),
      key: path.join(certDir, 'wallet.key'),
    }),
    staticServer = await startAccess({ dir, port: 0, stateDir: temp('native-static') }),
    ca = fs.readFileSync(path.join(certDir, 'cairn-local-ca.crt'));
  const endpoint = 'https://localhost:' + gateway.port,
    web = 'http://127.0.0.1:' + staticServer.port,
    methods = [
      'info',
      'connect',
      'rpc',
      'disconnect',
      'secure',
      'copy',
      'share',
      'exportBackup',
      'importBackup',
      'scanQR',
    ],
    calls = [];
  let scanned = null;
  let scanError = null;
  let session = null,
    forgeAmount = false;
  const request = (route, body, token) =>
    new Promise((resolve, reject) => {
      const req = https.request(
        endpoint + route,
        {
          ca,
          method: body ? 'POST' : 'GET',
          headers: {
            'content-type': 'application/json',
            ...(token ? { authorization: 'Bearer ' + token } : {}),
          },
        },
        (res) => {
          let data = '';
          res.on('data', (chunk) => (data += chunk));
          res.on('end', () => {
            const value = JSON.parse(data);
            if (res.statusCode >= 400) {
              reject(new Error(value.error));
            } else {
              resolve(value);
            }
          });
        },
      );
      req.on('error', reject);
      req.end(body ? JSON.stringify(body) : undefined);
    });
  const createContext = async () => {
    const context = await browser.newContext({ viewport: { width: 390, height: 844 } });
    await context.exposeBinding('__cairnNativeContract', async (_, plugin, method, params = {}) => {
      if (plugin === 'CairnWallet' && method === 'scanQR') {
        expect(['address', 'pairing']).toContain(params.purpose);
        expect(Object.keys(params)).toEqual(['purpose']);
        if (scanError === 'User cancelled') {
          return { cancelled: true };
        }
        if (scanError) {
          throw Error(scanError);
        }
        return { ScanResult: scanned, format: 0 };
      }
      expect(plugin).toBe('CairnWallet');
      calls.push({ method, params });
      if (method === 'info') {
        return session
          ? { ...(await request('/api/session', null, session.token)), endpoint }
          : { authenticated: false };
      }
      if (method === 'connect') {
        expect(params.endpoint).toBe(endpoint);
        const paired = await request('/api/native/connect', { code: params.code });
        session = { token: paired.token };
        return { authenticated: true, network: paired.network };
      }
      if (method === 'rpc') {
        if (!session) {
          throw Error('Connect your own HTTPS node gateway first');
        }
        const result = (
          await request('/api/rpc', { method: params.method, params: params.params }, session.token)
        ).result;
        if (forgeAmount && params.method === 'utxos') {
          for (const output of result.outputs) {
            if (output.mature && !output.reserved) {
              output.amount = String(BigInt(output.amount) - 1000n);
            }
          }
        }
        return result;
      }
      if (method === 'exportBackup') {
        fs.writeFileSync(backup, params.data);
        return { saved: true };
      }
      if (method === 'importBackup') {
        return { data: fs.readFileSync(backup, 'utf8') };
      }
      if (['secure', 'copy', 'share'].includes(method)) {
        return {};
      }
      if (method === 'disconnect') {
        session = null;
        return { disconnected: true };
      }
      throw Error('Unsupported native test contract');
    });
    await context.addInitScript(
      ({ methods }) => {
        window.androidBridge = {};
        window.Capacitor = {
          PluginHeaders: [
            { name: 'CairnWallet', methods: methods.map((name) => ({ name, rtype: 'promise' })) },
          ],
          nativePromise: (plugin, method, params) =>
            window.__cairnNativeContract(plugin, method, params),
        };
      },
      { methods },
    );
    return context;
  };
  let context, restoredContext;
  try {
    context = await createContext();
    const page = await context.newPage();
    await page.goto(web);
    await page.getByRole('button', { name: 'Create a wallet', exact: true }).click();
    await page.getByLabel('Network', { exact: true }).selectOption('regtest');
    await page.getByLabel('Wallet name', { exact: true }).fill('Pocket wallet');
    await page.getByLabel('Choose a password').fill(password);
    await page.getByLabel('Confirm password').fill(password);
    await page.getByRole('button', { name: 'Create wallet', exact: true }).click();
    await expect(page.locator('.wallet-picker')).toContainText('Pocket wallet');
    await page.locator('.mobile-nav [data-route=receive]').click();
    const address = await page.locator('#receiving-address').innerText();
    expect(address).toMatch(/^rcrn1/);
    await node.api.call('mine', { address, count: 12 });
    await page.locator('.mobile-nav [data-route=settings]').click();
    await page.getByLabel('Color theme', { exact: true }).selectOption('dark');
    await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark');
    await page.getByRole('button', { name: 'Reconnect', exact: true }).click();
    scanned = 'https://untrusted.example/';
    await page.getByRole('button', { name: 'Scan desktop QR', exact: true }).click();
    await expect(page.getByLabel('HTTPS gateway URL')).toHaveValue('');
    expect(session).toBe(null);
    scanned = pairingQR(JSON.parse(fs.readFileSync(gateway.pairingFile)), 'regtest');
    await page.getByRole('button', { name: 'Scan desktop QR', exact: true }).click();
    await expect(page.getByLabel('HTTPS gateway URL')).toHaveValue(endpoint);
    await expect(page.getByLabel('Pairing code')).toHaveValue(
      JSON.parse(fs.readFileSync(gateway.pairingFile)).code,
    );
    await expect(page.locator('#pair-scan-note')).toContainText('REGTEST node');
    expect(session).toBe(null); // Scanning alone must never enroll the device.
    await page.getByRole('button', { name: 'Pair this phone' }).click();
    await page.locator('.mobile-nav [data-route=overview]').click();
    await expect(page.locator('.balance-number').first()).toContainText('500.00');
    await expect(page.locator('#toast')).not.toHaveClass(/visible/, { timeout: 7000 });
    await page.screenshot({ path: 'evidence/apps/native-contract-phone.png', fullPage: true });
    const recipient = createWallet(path.join(dir, 'recipient.wallet'), reg, randomBytes(24));
    await page.locator('.mobile-nav [data-route=send]').click();
    scanned = 'https://untrusted.example/';
    await page.getByRole('button', { name: 'Scan QR', exact: true }).click();
    await expect(page.getByLabel('Recipient address')).toHaveValue('');
    scanned = recipient;
    await page.getByRole('button', { name: 'Scan QR', exact: true }).click();
    await expect(page.getByLabel('Recipient address')).toHaveValue(recipient);
    scanError = 'User cancelled';
    await page.getByRole('button', { name: 'Scan QR', exact: true }).click();
    await expect(page.getByLabel('Recipient address')).toHaveValue(recipient);
    scanError = 'Camera permission denied';
    await page.getByRole('button', { name: 'Scan QR', exact: true }).click();
    await expect(page.locator('#toast')).toContainText('Camera access was denied');
    scanError = null;
    expect((await node.api.call('status', {})).mempool).toBe(0);
    await page.screenshot({ path: 'evidence/setup/qr-address-mobile.png', fullPage: true });
    await page.getByLabel('Amount', { exact: true }).fill('12.5');
    forgeAmount = true;
    await page.getByRole('button', { name: 'Review payment' }).click();
    await page.getByLabel('Wallet password').fill(password);
    await page.getByRole('button', { name: 'Unlock wallet', exact: true }).last().click();
    await expect(page.locator('#send-error')).toContainText('committed amount');
    expect((await node.api.call('status', {})).mempool).toBe(0);
    forgeAmount = false;
    await page.getByRole('button', { name: 'Review payment' }).click();
    await expect(page.getByRole('heading', { name: 'One last look.' })).toBeVisible();
    await page.getByRole('button', { name: 'Confirm & send' }).click();
    await expect(page.getByRole('heading', { name: 'Your Cairn is on its way.' })).toBeVisible();
    await page.getByRole('button', { name: 'View activity', exact: true }).click();
    await node.api.call('mine', { address, count: 1 });
    await page.getByRole('button', { name: 'Refresh wallet' }).click();
    expect((await node.api.call('balance', { address: recipient })).confirmed).toBe('1250000000');
    await page.evaluate(() => window.dispatchEvent(new Event('cairn-native-lock')));
    await expect(page.getByRole('button', { name: 'Unlock wallet', exact: true })).toBeVisible();
    await page.locator('.mobile-nav [data-route=settings]').click();
    await page.getByRole('button', { name: 'Download', exact: true }).click();
    const recovered = unlockWallet(backup, reg, Buffer.from(password));
    expect(recovered.address()).toBe(address);
    recovered.lock();
    restoredContext = await createContext();
    const restored = await restoredContext.newPage();
    await restored.goto(web);
    await restored.getByRole('button', { name: 'Import backup', exact: true }).click();
    await restored.getByRole('button', { name: 'Choose encrypted backup' }).click();
    await expect(restored.locator('#selected-backup')).toContainText('selected');
    await restored.getByLabel('Wallet password').fill(password);
    await restored.getByRole('button', { name: 'Restore wallet', exact: true }).click();
    await expect(restored.locator('.stat-value').first()).toContainText('637.50');
    expect(JSON.stringify(calls)).not.toContain(password);
    expect(JSON.stringify(calls)).not.toContain(session.token);
    expect(calls.some((call) => call.method === 'exportBackup')).toBe(true);
  } finally {
    await restoredContext?.close();
    await context?.close();
    await staticServer.stop();
    await gateway.stop();
    await node.stop();
  }
});
