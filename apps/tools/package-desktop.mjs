import { desktopRuntime } from './electron-runtime.mjs';
import { verifiedGatewayRuntime } from '../../tools/runtime.mjs';
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { createHash } from 'node:crypto';
const root = path.dirname(path.dirname(fileURLToPath(import.meta.url))),
  workspace = path.dirname(root),
  platform = process.platform,
  arch = process.arch;
if (platform !== 'win32') {
  throw new Error(
    'This packaging script currently produces the tested Windows portable app. Electron source supports other platforms; their packaging is not validated here.',
  );
}
const output = path.resolve(
  process.argv[2] || path.join(root, 'release', `Cairn-Wallet-0.3.1-${platform}-${arch}`),
);
if (fs.existsSync(output)) {
  throw new Error('Choose a new output directory; an existing release will not be overwritten.');
}
fs.mkdirSync(output, { recursive: true });
fs.cpSync(desktopRuntime().directory, output, {
  recursive: true,
  filter: (file) => path.basename(file) !== 'cairn-runtime.json',
});
const app = path.join(output, 'resources/app');
fs.mkdirSync(path.join(app, 'apps'), { recursive: true });
for (const dir of ['desktop', 'dist']) {
  fs.cpSync(path.join(root, dir), path.join(app, 'apps', dir), { recursive: true });
}
fs.copyFileSync(path.join(root, 'server.mjs'), path.join(app, 'apps/server.mjs'));
fs.copyFileSync(
  path.join(root, 'electron-runtime.lock.json'),
  path.join(app, 'apps/electron-runtime.lock.json'),
);
fs.mkdirSync(path.join(app, 'apps/shared'), { recursive: true });
fs.copyFileSync(path.join(root, 'shared/lan.mjs'), path.join(app, 'apps/shared/lan.mjs'));
fs.mkdirSync(path.join(app, 'tools'), { recursive: true });
fs.copyFileSync(path.join(workspace, 'tools/runtime.mjs'), path.join(app, 'tools/runtime.mjs'));
const setupTools = path.join(app, 'tools/local-setup');
fs.mkdirSync(setupTools, { recursive: true });
for (const file of ['control.mjs', 'service.mjs', 'wifi.mjs']) {
  fs.copyFileSync(path.join(workspace, 'tools/local-setup', file), path.join(setupTools, file));
}
fs.cpSync(path.join(workspace, 'src'), path.join(app, 'src'), { recursive: true });
fs.copyFileSync(path.join(workspace, 'LICENSE'), path.join(app, 'LICENSE'));
fs.copyFileSync(
  path.join(workspace, 'NODE_RUNTIME.lock.json'),
  path.join(app, 'NODE_RUNTIME.lock.json'),
);
fs.mkdirSync(path.join(app, 'runtime'), { recursive: true });
const gatewayNode = verifiedGatewayRuntime();
fs.copyFileSync(gatewayNode, path.join(app, 'runtime/node.exe'));
fs.copyFileSync(path.join(path.dirname(gatewayNode), 'LICENSE'), path.join(app, 'runtime/LICENSE'));
fs.writeFileSync(
  path.join(app, 'package.json'),
  JSON.stringify({
    name: 'cairn-wallet',
    version: '0.3.1',
    type: 'module',
    main: 'apps/desktop/main.mjs',
  }),
);
fs.renameSync(path.join(output, 'electron.exe'), path.join(output, 'CairnWallet.exe'));
const files = [];
function walk(dir) {
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const file = path.join(dir, entry.name);
    if (entry.isDirectory()) {
      walk(file);
    } else {
      files.push(file);
    }
  }
}
walk(output);
const privacy = spawnSync(
  process.execPath,
  [
    path.join(workspace, 'tools/artifact-privacy.mjs'),
    output,
    ...(process.env.CAIRN_PRIVACY_CONTEXT ? ['--context', process.env.CAIRN_PRIVACY_CONTEXT] : []),
  ],
  { encoding: 'utf8', windowsHide: true, timeout: 120000, maxBuffer: 1048576 },
);
if (privacy.status !== 0) {
  throw new Error(
    'Package privacy gate failed: ' +
      privacy.stdout +
      privacy.stderr +
      (privacy.error?.message || ''),
  );
}
const privacyDirectory = path.join(workspace, 'evidence/apps');
fs.mkdirSync(privacyDirectory, { recursive: true });
fs.writeFileSync(
  path.join(privacyDirectory, 'desktop-package-privacy-' + path.basename(output) + '.json'),
  privacy.stdout,
);
const manifest = [];
for (const file of files) {
  const hash = createHash('sha256');
  const stream = fs.createReadStream(file);
  for await (const c of stream) {
    hash.update(c);
  }
  manifest.push({
    file: path.relative(output, file).replaceAll('\\', '/'),
    sha256: hash.digest('hex'),
    bytes: fs.statSync(file).size,
  });
}
fs.writeFileSync(path.join(output, 'CHECKSUMS.json'), JSON.stringify(manifest, null, 2));
console.log(
  JSON.stringify({
    directory: output,
    executable: path.join(output, 'CairnWallet.exe'),
    files: manifest.length,
    signed: false,
  }),
);
