import { desktopRuntime } from '../tools/electron-runtime.mjs';
import { test, expect, _electron } from '@playwright/test';
import fs from 'node:fs';
import path from 'node:path';
import { randomBytes } from 'node:crypto';
import { spawnSync } from 'node:child_process';
import { startNode } from '../../src/node.mjs';
import { startAccess } from '../server.mjs';
import { createWallet, unlockWallet } from '../../src/wallet.mjs';
import { network, encodeBlock } from '../../src/consensus.mjs';
import { temp, block } from '../../test/helpers.mjs';

const reg = network('regtest'),
  evidence = path.resolve('evidence/apps');
let node, gateway, dir, file, url, password, recipient, sender;
test.beforeAll(async () => {
  fs.mkdirSync(evidence, { recursive: true });
  dir = temp('wallet-ui');
  password = randomBytes(24).toString('hex');
  file = path.join(dir, 'source.wallet');
  sender = createWallet(file, reg, Buffer.from(password));
  recipient = createWallet(path.join(dir, 'recipient.wallet'), reg, randomBytes(24));
  node = await startNode(dir, reg, { port: 0, rpcPort: 0, allowLocal: true });
  await node.api.call('mine', { address: sender, count: 12 });
  gateway = await startAccess({ dir, port: 0 });
  url = 'http://127.0.0.1:' + gateway.port;
});
test.afterAll(async () => {
  await gateway?.stop();
  await node?.stop();
});

test('real wallet: pairing, CLI restore, responsive screens, signed send, recovery and reservation', async ({
  page,
  browser,
}) => {
  const errors = [],
    requests = [];
  page.on('pageerror', (e) => errors.push(e.message));
  page.on('request', (r) => {
    if (r.url().includes('/api/')) {
      requests.push(r.postData() || '');
    }
  });
  await page.setViewportSize({ width: 1440, height: 1000 });
  await page.goto(url);
  await page.getByRole('button', { name: 'Connect your node', exact: true }).click();
  await page.getByLabel('Pairing code').fill(JSON.parse(fs.readFileSync(gateway.pairingFile)).code);
  await page.getByRole('button', { name: 'Pair this device' }).click();
  await page.getByRole('button', { name: 'Import backup', exact: true }).click();
  await page.getByLabel('Encrypted backup', { exact: true }).setInputFiles(file);
  await page.getByLabel('Wallet password').fill(password);
  await page.getByRole('button', { name: 'Restore wallet', exact: true }).click();
  await expect(page.locator('.balance-number').first()).toContainText('500.00');
  await expect(page.locator('.stat-value').first()).toContainText('600.00');
  await expect(page.locator('#toast')).not.toHaveClass(/visible/, { timeout: 7000 });
  await page.screenshot({ path: path.join(evidence, 'desktop.png'), fullPage: true });
  for (const width of [768, 390, 320]) {
    await page.setViewportSize({ width, height: 900 });
    await expect(page.locator('h1')).toHaveText('Overview');
    expect(
      await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth),
    ).toBe(true);
    await page.screenshot({ path: path.join(evidence, `wallet-${width}.png`), fullPage: true });
  }
  await page.locator('.mobile-nav [data-route=receive]').click();
  await expect(page.locator('#receive-qr')).toBeVisible();
  await page.screenshot({ path: path.join(evidence, 'phone-receive.png'), fullPage: true });
  await page.locator('.mobile-nav [data-route=send]').click();
  await page.getByLabel('Recipient address').fill(recipient);
  await page.getByLabel('Amount', { exact: true }).fill('12.5');
  await page.getByRole('button', { name: 'Review payment' }).click();
  await page.getByLabel('Wallet password').fill('this is a wrong password');
  await page.getByRole('button', { name: 'Unlock wallet', exact: true }).last().click();
  await expect(page.locator('#modal-error')).toContainText('authentication failed');
  await page.getByLabel('Wallet password').fill(password);
  await page.getByRole('button', { name: 'Unlock wallet', exact: true }).last().click();
  await expect(page.getByRole('heading', { name: 'One last look.' })).toBeVisible();
  await expect(page.locator('.modal-content')).toContainText(recipient);
  await expect(page.locator('.modal-content')).toContainText('0.00001000 CRN');
  await page.screenshot({ path: path.join(evidence, 'phone-send.png'), fullPage: true });
  await page.getByRole('button', { name: 'Confirm & send' }).click();
  await expect(page.getByRole('heading', { name: 'Your Cairn is on its way.' })).toBeVisible();
  expect((await node.api.call('status', {})).mempool).toBe(1);
  await page.getByRole('button', { name: 'View activity', exact: true }).click();
  await expect(page.locator('.activity-row').first()).toContainText('Sent CRN');
  await node.api.call('mine', { address: sender, count: 1 });
  await page.getByRole('button', { name: 'Refresh wallet' }).click();
  await expect(page.locator('.activity-row').filter({ hasText: 'Sent CRN' })).toContainText(
    'Confirmed',
  );
  expect((await node.api.call('balance', { address: recipient })).confirmed).toBe('1250000000');
  expect((await node.api.call('balance', { address: sender })).confirmed).toBe('63750000000');
  // Fees return through the next public mining reward; two wallets reconcile all issued coins.
  expect(
    BigInt((await node.api.call('balance', { address: sender })).confirmed) +
      BigInt((await node.api.call('balance', { address: recipient })).confirmed),
  ).toBe(65000000000n);
  await page.reload();
  await expect(page.locator('h1')).toHaveText('Overview');
  await expect(page.locator('.stat-value').first()).toContainText('637.50');
  await page.context().setOffline(true);
  await page.reload();
  await expect(page.locator('.stat-value').first()).toContainText('637.50');
  await expect(page.locator('.error-banner')).toContainText('offline');
  await page.context().setOffline(false);
  await page.getByRole('button', { name: 'Refresh wallet' }).click();
  const downloadPromise = page.waitForEvent('download');
  await page.locator('.mobile-nav [data-route=settings]').click();
  await page.getByRole('button', { name: 'Download', exact: true }).click();
  const downloaded = await downloadPromise,
    backup = await downloaded.path();
  const restored = unlockWallet(backup, reg, Buffer.from(password));
  expect(restored.address()).toBe(sender);
  restored.lock();
  const other = await browser.newContext({
      storageState: await page.context().storageState(),
      viewport: { width: 390, height: 844 },
    }),
    fresh = await other.newPage();
  await fresh.goto(url);
  await fresh.getByRole('button', { name: 'Import backup', exact: true }).click();
  await fresh.getByLabel('Encrypted backup', { exact: true }).setInputFiles(backup);
  await fresh.getByLabel('Wallet password').fill(password);
  await fresh.getByRole('button', { name: 'Restore wallet', exact: true }).click();
  await expect(fresh.locator('.stat-value').first()).toContainText('637.50');
  await other.close();
  const parent = node.chain.path().find((entry) => entry.b.header.height === 12).b;
  const alternative = block(parent),
    winning = block(alternative);
  node.chain.add(encodeBlock(alternative));
  node.chain.add(encodeBlock(winning));
  await page.locator('.mobile-nav [data-route=activity]').click();
  await page.getByRole('button', { name: 'Refresh wallet' }).click();
  await expect(page.locator('.activity-row').filter({ hasText: 'Sent CRN' })).toContainText(
    'Pending',
  );
  expect((await node.api.call('balance', { address: recipient })).confirmed).toBe('0');
  await node.api.call('mine', { address: sender, count: 1 });
  await page.getByRole('button', { name: 'Refresh wallet' }).click();
  await expect(page.locator('.activity-row').filter({ hasText: 'Sent CRN' })).toContainText(
    'Confirmed',
  );
  expect((await node.api.call('balance', { address: recipient })).confirmed).toBe('1250000000');
  expect(errors).toEqual([]);
  expect(requests.join('')).not.toContain(password);
  expect(requests.join('')).not.toContain('ciphertext');
});

test('native Electron desktop runs sandboxed and uses authenticated local RPC', async () => {
  const tlsDir = temp('qr-desktop-tls');
  const generated = spawnSync(process.execPath, ['apps/tools/dev-cert.mjs', tlsDir], {
    encoding: 'utf8',
    windowsHide: true,
  });
  expect(generated.status).toBe(0);
  const phone = await startAccess({
    dir,
    port: 0,
    cert: path.join(tlsDir, 'wallet.crt'),
    key: path.join(tlsDir, 'wallet.key'),
  });
  const electron = await _electron.launch({
    timeout: 60000,
    executablePath: desktopRuntime().executable,
    args: [path.resolve('apps'), '--profile', temp('electron-profile'), '--node-dir', dir],
  });
  try {
    const page = await electron.firstWindow();
    await expect(page.getByRole('button', { name: 'Create a wallet', exact: true })).toBeVisible({
      timeout: 30000,
    });
    expect(await page.evaluate(() => typeof window.require)).toBe('undefined');
    expect(await page.evaluate(() => typeof window.process)).toBe('undefined');
    const prefs = await electron.evaluate(({ BrowserWindow }) =>
      BrowserWindow.getAllWindows()[0].webContents.getLastWebPreferences(),
    );
    expect(prefs.sandbox).toBe(true);
    expect(prefs.contextIsolation).toBe(true);
    expect(prefs.nodeIntegration).toBe(false);
    expect((await page.evaluate(() => window.cairnDesktop.call('status', {}))).network).toBe(
      'regtest',
    );
    await expect(page.evaluate(() => window.cairnDesktop.call('shutdown', {}))).rejects.toThrow(
      'Unsupported wallet request',
    );
    await page.getByRole('button', { name: 'Create a wallet', exact: true }).click();
    await page.getByLabel('Wallet name', { exact: true }).fill('Daily wallet');
    const localPassword = randomBytes(24).toString('hex');
    await page.getByLabel('Choose a password').fill(localPassword);
    await page.getByLabel('Confirm password').fill(localPassword);
    await page.getByRole('button', { name: 'Create wallet', exact: true }).click();
    await expect(page.locator('.balance-number').first()).toContainText('0.00');
    await expect(page.locator('.wallet-picker')).toContainText('Daily wallet');
    await page.locator('.sidebar [data-route=settings]').click();
    await page.getByLabel('Color theme', { exact: true }).selectOption('dark');
    await page.reload();
    await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark');
    await page.locator('.sidebar [data-route=overview]').click();
    await page.screenshot({ path: path.join(evidence, 'native-desktop.png') });
    await page.getByRole('button', { name: 'Set up the phone app', exact: true }).click();
    await expect(page.locator('#pairing-qr')).toBeVisible();
    await expect
      .poll(async () => page.locator('#pairing-qr').evaluate((image) => image.naturalWidth))
      .toBeGreaterThan(0);
    expect((await page.locator('.pair-code').innerText()).replace(/\s/g, '')).toBe(
      JSON.parse(fs.readFileSync(phone.pairingFile)).code,
    );
    await page.screenshot({ path: 'evidence/setup/qr-desktop-pairing.png' });
  } finally {
    await electron.close();
    await phone.stop();
  }
});

test('concurrent tabs reserve atomically and a lost broadcast reply remains recoverable', async ({
  page,
  context,
}) => {
  const access = await startAccess({ dir, port: 0, stateDir: temp('ui-session') }),
    origin = 'http://127.0.0.1:' + access.port;
  try {
    await page.goto(origin);
    await page.getByRole('button', { name: 'Connect your node', exact: true }).click();
    await page
      .getByLabel('Pairing code')
      .fill(JSON.parse(fs.readFileSync(access.pairingFile)).code);
    await page.getByRole('button', { name: 'Pair this device' }).click();
    await page.getByRole('button', { name: 'Import backup', exact: true }).click();
    await page.getByLabel('Encrypted backup', { exact: true }).setInputFiles(file);
    await page.getByLabel('Wallet password').fill(password);
    await page.getByRole('button', { name: 'Restore wallet', exact: true }).click();
    await expect(page.locator('.balance-number').first()).not.toContainText('—');
    const second = await context.newPage();
    await second.goto(origin);
    await expect(second.locator('.balance-number').first()).not.toContainText('—');
    for (const tab of [page, second]) {
      await tab.locator('.sidebar [data-route=send]').click();
      await tab.getByLabel('Recipient address').fill(recipient);
      await tab.getByLabel('Amount', { exact: true }).fill('1');
      await tab.getByRole('button', { name: 'Review payment' }).click();
      await tab.getByLabel('Wallet password').fill(password);
      await tab.getByRole('button', { name: 'Unlock wallet', exact: true }).last().click();
      await expect(tab.getByRole('heading', { name: 'One last look.' })).toBeVisible({
        timeout: 20000,
      });
    }
    let lost = false;
    await page.route('**/api/rpc', async (route) => {
      if (!lost && JSON.parse(route.request().postData()).method === 'submit-tx') {
        lost = true;
        await route.fetch();
        await route.abort('failed');
      } else {
        await route.continue();
      }
    });
    await page.getByRole('button', { name: 'Confirm & send' }).click();
    await expect(page.getByRole('heading', { name: 'Let’s check that payment.' })).toBeVisible();
    await second.getByRole('button', { name: 'Confirm & send' }).click();
    await expect(second.locator('#modal-error')).toContainText(/reserved/);
    expect((await node.api.call('status', {})).mempool).toBe(1);
    await second.close();
    await page.unroute('**/api/rpc');
    await page.reload();
    await expect(page.locator('.balance-number').first()).not.toContainText('—');
    await page.locator('.sidebar [data-route=activity]').click();
    await page.locator('.activity-row').filter({ hasText: 'Sent CRN' }).first().click();
    await expect(page.getByRole('button', { name: 'Rebroadcast same transaction' })).toBeVisible();
    await page.getByRole('button', { name: 'Rebroadcast same transaction' }).click();
    await expect(page.locator('#dialog')).not.toBeVisible();
    expect((await node.api.call('status', {})).mempool).toBe(1);
  } finally {
    await access.stop();
  }
});

test('appearance persists, follows the OS, keeps CRN intact and hides Send balances', async ({
  page,
  context,
}) => {
  const access = await startAccess({ dir, port: 0, stateDir: temp('appearance-access') });
  const origin = 'http://127.0.0.1:' + access.port;
  try {
    const errors = [];
    page.on('pageerror', (error) => errors.push(error.message));
    await page.emulateMedia({ colorScheme: 'light' });
    await page.setViewportSize({ width: 1440, height: 1000 });
    await page.goto(origin);
    await page.getByRole('button', { name: 'Connect your node', exact: true }).click();
    await page
      .getByLabel('Pairing code')
      .fill(JSON.parse(fs.readFileSync(access.pairingFile)).code);
    await page.getByRole('button', { name: 'Pair this device' }).click();
    await page.getByRole('button', { name: 'Import backup', exact: true }).click();
    await page.getByLabel('Encrypted backup', { exact: true }).setInputFiles(file);
    await page.getByLabel('Wallet password').fill(password);
    await page.getByRole('button', { name: 'Restore wallet', exact: true }).click();
    await expect(page.locator('.balance-number').first()).not.toContainText('—');
    await expect(page.locator('.tx-icon.mined').first()).toBeVisible();
    await page.locator('.sidebar [data-route=settings]').click();
    const theme = page.getByLabel('Color theme', { exact: true });
    await expect(theme).toHaveValue('system');
    await theme.selectOption('dark');
    await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark');
    await expect(page.locator('body')).toHaveCSS('color', 'rgb(240, 237, 247)');
    await page.screenshot({
      path: path.join(evidence, 'appearance-desktop-settings.png'),
      fullPage: true,
    });
    await page.reload();
    await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark');
    await page.locator('.sidebar [data-route=settings]').click();
    await expect(theme).toHaveValue('dark');
    await theme.selectOption('light');
    await page.emulateMedia({ colorScheme: 'dark' });
    await expect(page.locator('html')).toHaveAttribute('data-theme', 'light');
    await theme.selectOption('system');
    await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark');
    await page.emulateMedia({ colorScheme: 'light' });
    await expect(page.locator('html')).toHaveAttribute('data-theme', 'light');
    const second = await context.newPage();
    await second.goto(origin);
    await theme.selectOption('dark');
    await expect(second.locator('html')).toHaveAttribute('data-theme', 'dark');
    await second.close();
    await page.locator('.sidebar [data-route=overview]').click();
    await page.getByRole('button', { name: 'Hide balances', exact: true }).click();
    await page.locator('.sidebar [data-route=send]').click();
    await expect(page.locator('[data-private-balance]')).toHaveText('••••••');
    await expect(page.locator('.info-card .balance-number')).toContainText('••••••');
    await page.getByRole('button', { name: 'Show balances', exact: true }).click();
    await expect(page.locator('[data-private-balance]')).not.toContainText('•');
    await expect(page.locator('.info-card .balance-number')).not.toContainText('•');
    // Explicit display-only maximum-supply fixture. It never signs or submits a payment.
    await page.route('**/api/rpc', async (route) => {
      const request = route.request().postDataJSON();
      const response = await route.fetch();
      if (request.method !== 'utxos') {
        await route.fulfill({ response });
        return;
      }
      const body = await response.json();
      Object.assign(body.result, {
        confirmed: '2099999997690000',
        spendable: '2099999997690000',
        reserved: '0',
        immature: '0',
        unconfirmed: '0',
      });
      await route.fulfill({ response, json: body });
    });
    await page.getByRole('button', { name: 'Refresh wallet' }).click();
    await page.locator('.sidebar [data-route=overview]').click();
    await expect(page.locator('.balance-number').first()).toContainText('20,999,999.9769');
    for (const width of [320, 360, 390, 432, 768, 1440]) {
      await page.setViewportSize({ width, height: 1000 });
      expect(
        await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth),
      ).toBe(true);
      const labels = await page.evaluate(() =>
        Array.from(document.querySelectorAll('.currency'))
          .map((element) => {
            const range = document.createRange();
            range.selectNodeContents(element);
            const rect = element.getBoundingClientRect();
            return {
              text: element.textContent.trim(),
              lines: range.getClientRects().length,
              right: rect.right,
              left: rect.left,
              width: rect.width,
              height: rect.height,
            };
          })
          .filter((label) => label.width > 0 && label.height > 0),
      );
      expect(labels.length).toBeGreaterThan(0);
      for (const label of labels) {
        expect(label, `CRN layout at ${width}px`).toMatchObject({ text: 'CRN', lines: 1 });
        expect(label.left).toBeGreaterThanOrEqual(0);
        expect(label.right).toBeLessThanOrEqual(width);
      }
      if ([320, 390, 1440].includes(width)) {
        await page.screenshot({
          path: path.join(evidence, `appearance-dark-${width}.png`),
          fullPage: true,
        });
      }
    }
    await page.setViewportSize({ width: 390, height: 844 });
    await page.locator('.mobile-nav [data-route=receive]').click();
    await expect(page.locator('.qr-wrap')).toHaveCSS('background-color', 'rgb(255, 255, 255)');
    await page.screenshot({
      path: path.join(evidence, 'appearance-dark-receive.png'),
      fullPage: true,
    });
    await page.locator('.mobile-nav [data-route=overview]').click();
    await page.getByRole('button', { name: 'Hide balances', exact: true }).click();
    await page.locator('.mobile-nav [data-route=send]').click();
    await expect(page.locator('[data-private-balance]')).toHaveText('••••••');
    await expect(page.locator('#send-form')).not.toContainText('20,999,999.9769');
    await page.screenshot({
      path: path.join(evidence, 'appearance-dark-private-send.png'),
      fullPage: true,
    });
    await page.unroute('**/api/rpc');
    await page.evaluate(() => window.localStorage.setItem('cairn-appearance', 'invalid'));
    await page.reload();
    await expect(page.locator('html')).toHaveAttribute('data-theme', 'light');
    await page.evaluate(() => {
      const storage = window.localStorage;
      Object.getPrototypeOf(storage).setItem = () => {
        throw Error('Storage blocked');
      };
    });
    await page.locator('.mobile-nav [data-route=settings]').click();
    await theme.selectOption('dark');
    await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark');
    await expect(page.locator('#toast')).toContainText('session');
    expect(errors).toEqual([]);
  } finally {
    await access.stop();
  }
});
