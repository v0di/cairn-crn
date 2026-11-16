import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { createHash } from 'node:crypto';
import { deflateSync } from 'node:zlib';
import { build } from 'esbuild';
const root = path.dirname(path.dirname(fileURLToPath(import.meta.url))),
  dist = path.join(root, process.argv.includes('--mobile') ? 'mobile-dist' : 'dist');
fs.mkdirSync(dist, { recursive: true });
const notices = ['Cairn Wallet original source: MIT. See root LICENSE.\n'];
for (const file of [
  '@noble/curves/LICENSE',
  '@noble/hashes/LICENSE',
  'qrcode/license',
  '@fontsource-variable/manrope/LICENSE',
]) {
  notices.push(
    '\n--- ' + file + ' ---\n' + fs.readFileSync(path.join(root, 'node_modules', file), 'utf8'),
  );
}
if (process.argv.includes('--mobile')) {
  notices.push(fs.readFileSync(path.join(root, 'mobile/THIRD_PARTY_NOTICES.txt'), 'utf8'));
}
fs.writeFileSync(path.join(dist, 'THIRD_PARTY_NOTICES.txt'), notices.join('\n'));
await build({
  entryPoints: [path.join(root, 'ui/theme.mjs')],
  bundle: true,
  format: 'iife',
  platform: 'browser',
  target: ['chrome120', 'safari17'],
  outfile: path.join(dist, 'theme.js'),
  minify: true,
});
await build({
  entryPoints: [path.join(root, 'ui/app.mjs')],
  bundle: true,
  format: 'esm',
  platform: 'browser',
  target: ['chrome120', 'safari17'],
  outfile: path.join(dist, 'app.js'),
  minify: true,
  legalComments: 'eof',
});
await build({
  entryPoints: [path.join(root, 'ui/crypto-worker.mjs')],
  bundle: true,
  format: 'esm',
  platform: 'browser',
  target: ['chrome120', 'safari17'],
  outfile: path.join(dist, 'crypto-worker.js'),
  minify: true,
  legalComments: 'eof',
});
for (const [source, target] of [
  ['ui/index.html', 'index.html'],
  ['ui/unsupported.html', 'unsupported.html'],
  ['ui/style.css', 'app.css'],
  [
    'node_modules/@fontsource-variable/manrope/files/manrope-latin-wght-normal.woff2',
    'manrope.woff2',
  ],
]) {
  fs.copyFileSync(path.join(root, source), path.join(dist, target));
}
const svg =
  '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><rect width="64" height="64" rx="17" fill="#7755df"/><g fill="#fff"><ellipse cx="32" cy="49" rx="20" ry="7"/><ellipse cx="33" cy="37" rx="16" ry="6"/><ellipse cx="31" cy="26" rx="12" ry="5"/><ellipse cx="33" cy="16" rx="8" ry="5"/></g></svg>';
fs.writeFileSync(path.join(dist, 'icon.svg'), svg);
// Original code-drawn app icon, encoded as standard PNG. CRC32 is image framing,
// unrelated to Cairn's consensus or cryptography.
function crc32(data) {
  let c = 0xffffffff;
  for (const b of data) {
    c ^= b;
    for (let k = 0; k < 8; k++) {
      c = (c >>> 1) ^ (c & 1 ? 0xedb88320 : 0);
    }
  }
  return (c ^ 0xffffffff) >>> 0;
}
function chunk(type, data) {
  const t = Buffer.from(type),
    n = Buffer.alloc(4),
    crc = Buffer.alloc(4);
  n.writeUInt32BE(data.length);
  crc.writeUInt32BE(crc32(Buffer.concat([t, data])));
  return Buffer.concat([n, t, data, crc]);
}
function icon(size) {
  const raw = Buffer.alloc((size * 4 + 1) * size);
  for (let y = 0; y < size; y++) {
    for (let x = 0; x < size; x++) {
      const px = (x / size) * 64,
        py = (y / size) * 64;
      let white = false;
      for (const [cx, cy, rx, ry] of [
        [32, 49, 20, 7],
        [33, 37, 16, 6],
        [31, 26, 12, 5],
        [33, 16, 8, 5],
      ]) {
        if (((px - cx) / rx) ** 2 + ((py - cy) / ry) ** 2 <= 1) {
          white = true;
        }
      }
      const at = y * (size * 4 + 1) + 1 + x * 4;
      raw[at] = white ? 255 : 119;
      raw[at + 1] = white ? 255 : 85;
      raw[at + 2] = white ? 255 : 223;
      raw[at + 3] = 255;
    }
  }
  const header = Buffer.alloc(13);
  header.writeUInt32BE(size);
  header.writeUInt32BE(size, 4);
  header[8] = 8;
  header[9] = 6;
  return Buffer.concat([
    Buffer.from('89504e470d0a1a0a', 'hex'),
    chunk('IHDR', header),
    chunk('IDAT', deflateSync(raw)),
    chunk('IEND', Buffer.alloc(0)),
  ]);
}
for (const n of [180, 192, 512, 1024]) {
  fs.writeFileSync(path.join(dist, `icon-${n}.png`), icon(n));
}
fs.writeFileSync(
  path.join(dist, 'manifest.webmanifest'),
  JSON.stringify(
    {
      id: '/',
      name: 'Cairn Wallet',
      short_name: 'Cairn',
      description: 'Your keys. Your coins. A private CRN wallet.',
      start_url: '/',
      scope: '/',
      display: 'standalone',
      background_color: '#f7f8fb',
      theme_color: '#7755df',
      icons: [
        { src: 'icon-192.png', sizes: '192x192', type: 'image/png', purpose: 'any maskable' },
        { src: 'icon-512.png', sizes: '512x512', type: 'image/png', purpose: 'any maskable' },
      ],
      shortcuts: [
        { name: 'Send CRN', url: '/' },
        { name: 'Receive CRN', url: '/' },
      ],
    },
    null,
    2,
  ),
);
const assets = fs
  .readdirSync(dist)
  .filter((f) => f !== 'service-worker.js' && f !== 'build.json')
  .sort();
const version = createHash('sha256')
  .update(Buffer.concat(assets.map((f) => fs.readFileSync(path.join(dist, f)))))
  .digest('hex')
  .slice(0, 16);
fs.writeFileSync(
  path.join(dist, 'service-worker.js'),
  `const CACHE='cairn-${version}';const ASSETS=${JSON.stringify(assets.map((f) => '/' + f))};self.addEventListener('install',e=>{e.waitUntil(caches.open(CACHE).then(c=>c.addAll(ASSETS)));});self.addEventListener('activate',e=>{e.waitUntil(caches.keys().then(keys=>Promise.all(keys.filter(k=>k!==CACHE).map(k=>caches.delete(k)))));});self.addEventListener('fetch',e=>{const u=new URL(e.request.url);if(e.request.method!=='GET'||u.origin!==self.location.origin||u.pathname.startsWith('/api/'))return;if(e.request.mode==='navigate'){e.respondWith(fetch(e.request).catch(()=>caches.match('/index.html')));return;}if(ASSETS.includes(u.pathname))e.respondWith(caches.match(e.request).then(r=>r||fetch(e.request)));});`,
);
fs.writeFileSync(
  path.join(dist, 'build.json'),
  JSON.stringify(
    {
      version: process.argv.includes('--mobile') ? '0.3.0' : '0.2.0',
      revision: version,
      assets: fs.readdirSync(dist).filter((f) => f !== 'build.json'),
    },
    null,
    2,
  ),
);
console.log(JSON.stringify({ built: dist, revision: version, assets: assets.length }));
