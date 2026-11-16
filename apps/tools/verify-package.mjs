import fs from 'node:fs';
import path from 'node:path';
import { createHash } from 'node:crypto';
import { _electron, expect } from '@playwright/test';
import { startNode } from '../../src/node.mjs';
import { network } from '../../src/consensus.mjs';
import { temp } from '../../test/helpers.mjs';
const dir = path.resolve(process.argv[2] || 'apps/release/Cairn-Wallet-0.3.1-win32-x64');
const manifest = JSON.parse(fs.readFileSync(path.join(dir, 'CHECKSUMS.json')));
for (const entry of manifest) {
  const resolved = path.resolve(dir, entry.file);
  if (!resolved.startsWith(dir + path.sep)) {
    throw new Error('Invalid manifest path');
  }
  const hash = createHash('sha256');
  for await (const chunk of fs.createReadStream(resolved)) {
    hash.update(chunk);
  }
  if (hash.digest('hex') !== entry.sha256) {
    throw new Error('Package checksum mismatch: ' + entry.file);
  }
}
for (const file of [
  ...fs.readdirSync('src').map((name) => 'src/' + name),
  'apps/desktop/main.mjs',
  'apps/electron-runtime.lock.json',
  'src/mempool.mjs',
  'src/chain.mjs',
  'src/storage.mjs',
  'src/wallet-format.mjs',
  'src/runtime-policy.mjs',
  'tools/runtime.mjs',
  'NODE_RUNTIME.lock.json',
  'apps/desktop/phone.mjs',
  'tools/local-setup/control.mjs',
  'tools/local-setup/service.mjs',
  'tools/local-setup/wifi.mjs',
  'apps/shared/lan.mjs',
]) {
  if (!fs.readFileSync(file).equals(fs.readFileSync(path.join(dir, 'resources/app', file)))) {
    throw new Error('Packaged source differs: ' + file);
  }
}
const data = temp('packaged-node'),
  node = await startNode(data, network('regtest'), { port: 0, rpcPort: 0, allowLocal: true });
let electron;
try {
  electron = await _electron.launch({
    executablePath: path.join(dir, 'CairnWallet.exe'),
    args: ['--profile', temp('packaged-profile'), '--node-dir', data],
    timeout: 20000,
  });
  const page = await electron.firstWindow();
  await expect(page.getByRole('button', { name: 'Create a wallet', exact: true })).toBeVisible();
  const status = await page.evaluate(() => window.cairnDesktop.call('status', {}));
  if (status.network !== 'regtest' || status.height !== 0) {
    throw new Error('Wrong packaged RPC response');
  }
  await page.screenshot({ path: 'evidence/apps/packaged-desktop.png' });
  const result = {
    directory: dir,
    filesVerified: manifest.length,
    executableLaunched: true,
    authenticatedRPC: true,
    electronVersion: await electron.evaluate(() => process.versions.electron),
    embeddedNodeVersion: await electron.evaluate(() => process.versions.node),
    network: status.network,
    signed: false,
  };
  fs.writeFileSync(
    'evidence/apps/package-verification.json',
    JSON.stringify(result, null, 2) + '\n',
  );
  console.log(JSON.stringify(result));
} finally {
  await electron?.close();
  await node.stop();
}
