import { app, BrowserWindow, protocol, ipcMain, dialog, session, clipboard } from 'electron';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { rpc } from '../../src/api.mjs';
import { validateWalletEnvelope } from '../../src/wallet-format.mjs';
import { atomicWrite, stable, need, parseJSON } from '../../src/util.mjs';
import { methods, CSP } from '../server.mjs';
import { preparePhone } from './phone.mjs';
const root = path.dirname(path.dirname(fileURLToPath(import.meta.url))),
  argv = process.argv;
const runtimeLock = JSON.parse(
  fs.readFileSync(path.join(root, 'electron-runtime.lock.json'), 'utf8'),
);
need(
  process.versions.electron === runtimeLock.version && process.versions.node === runtimeLock.node,
  'This wallet requires the pinned patched desktop runtime. Run node apps/tools/install-desktop-runtime.mjs, then npm --prefix apps run desktop.',
);
const argument = (key) => argv[argv.indexOf(key) + 1];
if (argv.includes('--profile')) {
  fs.mkdirSync(path.resolve(argument('--profile')), { recursive: true });
  app.setPath('userData', path.resolve(argument('--profile')));
}
app.setName('Cairn Wallet');
protocol.registerSchemesAsPrivileged([
  { scheme: 'cairn', privileges: { standard: true, secure: true, supportFetchAPI: true } },
]);
const configPath = path.join(app.getPath('userData'), 'connection.json');
let nodeDir = argv.includes('--node-dir')
  ? path.resolve(argument('--node-dir'))
  : fs.existsSync(configPath)
    ? JSON.parse(fs.readFileSync(configPath, 'utf8')).nodeDir
    : null;
let window;
function trusted(event) {
  need(
    event.senderFrame === window.webContents.mainFrame &&
      event.senderFrame.url === 'cairn://wallet/index.html',
    'Untrusted wallet frame',
  );
}
async function main() {
  await app.whenReady();
  protocol.handle('cairn', (request) => {
    const url = new URL(request.url),
      file = path.basename(url.pathname);
    if (url.host !== 'wallet' || url.pathname !== '/' + file || !file) {
      return new Response('Not found', { status: 404 });
    }
    const target = path.join(root, 'dist', file);
    if (!fs.existsSync(target) || !fs.statSync(target).isFile()) {
      return new Response('Not found', { status: 404 });
    }
    const mime = {
      '.html': 'text/html',
      '.js': 'text/javascript',
      '.css': 'text/css',
      '.woff2': 'font/woff2',
      '.png': 'image/png',
      '.svg': 'image/svg+xml',
      '.webmanifest': 'application/manifest+json',
    };
    return new Response(fs.readFileSync(target), {
      headers: {
        'content-type': mime[path.extname(file)] || 'application/octet-stream',
        'Content-Security-Policy': CSP,
        'X-Content-Type-Options': 'nosniff',
      },
    });
  });
  session.defaultSession.setPermissionRequestHandler((_contents, _permission, callback) =>
    callback(false),
  );
  ipcMain.handle('cairn:info', async (event) => {
    trusted(event);
    if (!nodeDir) {
      return { authenticated: false };
    }
    try {
      const result = await rpc(nodeDir, 'status');
      return { authenticated: true, network: result.network };
    } catch {
      return { authenticated: false };
    }
  });
  ipcMain.handle('cairn:copy', (event, value) => {
    trusted(event);
    need(
      typeof value === 'string' && /^(?:[0-9a-f]{64}|(?:crn|tcrn|rcrn)1[0-9a-f]{72})$/.test(value),
      'Only a public address or transaction ID can be copied',
    );
    clipboard.writeText(value);
    return { copied: true };
  });
  ipcMain.handle('cairn:connect', async (event) => {
    trusted(event);
    const result = await dialog.showOpenDialog(window, {
      title: 'Choose your Cairn node data folder',
      properties: ['openDirectory'],
    });
    if (result.canceled) {
      return { cancelled: true };
    }
    const selected = result.filePaths[0],
      status = await rpc(selected, 'status');
    nodeDir = selected;
    atomicWrite(configPath, stable({ nodeDir }));
    return { authenticated: true, network: status.network };
  });
  ipcMain.handle('cairn:rpc', async (event, data) => {
    trusted(event);
    need(Buffer.byteLength(stable(data)) <= 70000, 'Wallet request too large');
    need(
      nodeDir && data && methods.has(data.method) && data.params && typeof data.params === 'object',
      'Unsupported wallet request',
    );
    return rpc(nodeDir, data.method, data.params, 8000);
  });
  ipcMain.handle('cairn:backup', async (event, data) => {
    trusted(event);
    need(typeof data === 'string' && Buffer.byteLength(data) < 4096, 'Invalid encrypted backup');
    const value = parseJSON(Buffer.from(data), 4096);
    validateWalletEnvelope(value, { id: value.network });
    const chosen = await dialog.showSaveDialog(window, {
      title: 'Save encrypted wallet backup',
      defaultPath: 'Cairn.wallet',
      filters: [{ name: 'Cairn encrypted wallet', extensions: ['wallet'] }],
    });
    if (chosen.canceled) {
      return { cancelled: true };
    }
    atomicWrite(chosen.filePath, stable(value));
    return { saved: true };
  });
  ipcMain.handle('cairn:pairing', async (event) => {
    trusted(event);
    const selected = nodeDir;
    const result = await preparePhone(selected, app.getPath('userData'));
    need(nodeDir === selected, 'Your node changed. Open phone pairing again.');
    return result;
  });
  window = new BrowserWindow({
    width: 1380,
    height: 940,
    minWidth: 390,
    minHeight: 640,
    title: 'Cairn Wallet',
    backgroundColor: '#f6f6f9',
    autoHideMenuBar: true,
    icon: path.join(root, 'dist', 'icon-512.png'),
    webPreferences: {
      preload: path.join(root, 'desktop', 'preload.cjs'),
      nodeIntegration: false,
      contextIsolation: true,
      sandbox: true,
      webSecurity: true,
      allowRunningInsecureContent: false,
    },
  });
  window.webContents.on('will-navigate', (event) => event.preventDefault());
  window.webContents.setWindowOpenHandler(() => ({ action: 'deny' }));
  await window.loadURL('cairn://wallet/index.html');
  app.on('window-all-closed', () => app.quit());
}
main().catch((error) => {
  dialog.showErrorBox('Cairn Wallet could not start', error.message);
  app.quit();
});
