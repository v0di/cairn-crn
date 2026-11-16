import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { randomBytes } from 'node:crypto';
import { chromium, expect } from '@playwright/test';
import { encryptSeed, decryptSeed, describe } from '../shared/vault.mjs';
import { startNode } from '../../src/node.mjs';
import { network } from '../../src/consensus.mjs';
import { startAccess } from '../server.mjs';
import { temp } from '../../test/helpers.mjs';
const seed = randomBytes(32),
  password = randomBytes(24).toString('hex');
let start = performance.now();
const envelope = await encryptSeed(seed, 'regtest', password),
  encryptMs = performance.now() - start;
start = performance.now();
const recovered = await decryptSeed(envelope, password),
  decryptMs = performance.now() - start;
seed.fill(0);
recovered.fill(0);
const dir = temp('app-bench'),
  node = await startNode(dir, network('regtest'), { port: 0, rpcPort: 0, allowLocal: true });
let access, browser;
try {
  await node.api.call('mine', { address: describe(envelope).address, count: 12 });
  access = await startAccess({ dir, port: 0 });
  browser = await chromium.launch({ headless: true });
  const page = await browser.newPage();
  const url = 'http://127.0.0.1:' + access.port;
  start = performance.now();
  await page.goto(url);
  await page.getByRole('button', { name: 'Connect your node', exact: true }).waitFor();
  const firstPaintMs = performance.now() - start;
  await page.getByRole('button', { name: 'Connect your node', exact: true }).click();
  await page.getByLabel('Pairing code').fill(JSON.parse(fs.readFileSync(access.pairingFile)).code);
  await page.getByRole('button', { name: 'Pair this device' }).click();
  const backup = path.join(dir, 'bench.wallet');
  fs.writeFileSync(backup, JSON.stringify(envelope));
  await page.getByRole('button', { name: 'Import backup', exact: true }).click();
  await page.getByLabel('Encrypted backup', { exact: true }).setInputFiles(backup);
  await page.getByLabel('Wallet password').fill(password);
  start = performance.now();
  await page.getByRole('button', { name: 'Restore wallet', exact: true }).click();
  await expect(page.locator('.balance-number').first()).toContainText('500.00');
  const dashboardWithDecryptMs = performance.now() - start;
  const assets = Object.fromEntries(
    ['app.js', 'crypto-worker.js', 'app.css', 'manrope.woff2'].map((f) => [
      f,
      fs.statSync(path.join('apps/dist', f)).size,
    ]),
  );
  const result = {
    environment: {
      node: process.version,
      os: os.release(),
      arch: process.arch,
      cpu: os.cpus()[0].model,
      logicalCpus: os.cpus().length,
    },
    workload:
      'Single Chromium page, loopback gateway, 12-block regtest; noble KDF in host Node; dashboard restore includes browser worker decryption (not physical phone)',
    encryptMs,
    decryptMs,
    firstPaintMs,
    dashboardWithDecryptMs,
    assets,
    targets: {
      firstPaintUnder3000ms: firstPaintMs < 3000,
      dashboardUnder3000ms: dashboardWithDecryptMs < 3000,
      kdfUnder3000ms: Math.max(encryptMs, decryptMs) < 3000,
      bundlesUnder600KiB: assets['app.js'] + assets['crypto-worker.js'] < 600 * 1024,
    },
  };
  fs.mkdirSync('evidence/apps', { recursive: true });
  fs.writeFileSync('evidence/apps/performance.json', JSON.stringify(result, null, 2) + '\n');
  console.log(JSON.stringify(result));
  if (Object.values(result.targets).some((v) => !v)) {
    process.exitCode = 1;
  }
} finally {
  await browser?.close();
  await access?.stop();
  await node.stop();
}
