import fs from 'node:fs';
import path from 'node:path';
import { createHash } from 'node:crypto';
import { fileURLToPath } from 'node:url';
import { need, fields } from '../../src/util.mjs';
export const projectRoot = path.dirname(path.dirname(path.dirname(fileURLToPath(import.meta.url))));
export function runtimePin() {
  const file = path.join(projectRoot, 'apps/electron-runtime.lock.json');
  need(fs.statSync(file).size <= 16384, 'desktop-runtime-lock-size');
  const lock = JSON.parse(fs.readFileSync(file, 'utf8'));
  need(
    lock.format === 1 && /^\d+\.\d+\.\d+$/.test(lock.version) && /^\d+\.\d+\.\d+$/.test(lock.node),
    'desktop-runtime-lock',
  );
  const pin = lock.platforms[process.platform + '-' + process.arch];
  need(pin && /^[0-9a-f]{64}$/.test(pin.sha256), 'desktop-runtime-platform');
  return { ...pin, version: lock.version, node: lock.node };
}
export function fileDigest(file) {
  const fd = fs.openSync(file, 'r'),
    hash = createHash('sha256');
  try {
    const buffer = Buffer.alloc(1048576);
    let count;
    while ((count = fs.readSync(fd, buffer, 0, buffer.length, null)) > 0) {
      hash.update(buffer.subarray(0, count));
    }
    return hash.digest('hex');
  } finally {
    fs.closeSync(fd);
  }
}
function inside(root, relative) {
  need(
    typeof relative === 'string' &&
      relative.length <= 512 &&
      !relative.includes('\\') &&
      !path.posix.isAbsolute(relative) &&
      !relative.split('/').some((part) => !part || part === '.' || part === '..') &&
      !relative.includes(':'),
    'desktop-runtime-path',
  );
  const file = path.resolve(root, ...relative.split('/'));
  need(file.startsWith(path.resolve(root) + path.sep), 'desktop-runtime-path');
  return file;
}
export function payloadManifest(directory) {
  const files = [];
  let bytes = 0,
    objects = 0;
  function walk(location) {
    need(++objects <= 4096, 'desktop-runtime-count');
    const stat = fs.lstatSync(location),
      relative = path.relative(directory, location).replaceAll('\\', '/');
    if (relative === 'cairn-runtime.json') {
      return;
    }
    if (stat.isSymbolicLink()) {
      const target = fs.readlinkSync(location),
        resolved = fs.realpathSync(location);
      need(
        resolved.startsWith(path.resolve(directory) + path.sep) && !path.isAbsolute(target),
        'desktop-runtime-symlink',
      );
      files.push({ file: relative, link: target });
      return;
    }
    if (stat.isDirectory()) {
      for (const name of fs.readdirSync(location).sort()) {
        walk(path.join(location, name));
      }
      return;
    }
    need(
      stat.isFile() && stat.size <= 268435456 && bytes + stat.size <= 1073741824,
      'desktop-runtime-bytes',
    );
    bytes += stat.size;
    files.push({ file: relative, bytes: stat.size, sha256: fileDigest(location) });
  }
  walk(directory);
  return files.sort((a, b) => (a.file < b.file ? -1 : a.file > b.file ? 1 : 0));
}
export function verifyRuntime(directory, pin) {
  const file = path.join(directory, 'cairn-runtime.json');
  need(
    !fs.lstatSync(file).isSymbolicLink() && fs.statSync(file).size <= 1048576,
    'desktop-runtime-receipt-size',
  );
  const receipt = JSON.parse(fs.readFileSync(file, 'utf8'));
  fields(receipt, ['format', 'version', 'archiveSha256', 'files']);
  need(
    receipt.format === 1 &&
      receipt.version === pin.version &&
      receipt.archiveSha256 === pin.sha256 &&
      Array.isArray(receipt.files) &&
      receipt.files.length > 0 &&
      receipt.files.length <= 4096,
    'desktop-runtime-receipt',
  );
  for (const entry of receipt.files) {
    inside(directory, entry.file);
  }
  need(
    JSON.stringify(payloadManifest(directory)) === JSON.stringify(receipt.files),
    'desktop-runtime-payload-corrupt',
  );
  need(
    fs.readFileSync(path.join(directory, 'version'), 'utf8').trim().replace(/^v/, '') ===
      pin.version,
    'desktop-runtime-version',
  );
  return {
    directory,
    executable: inside(directory, pin.executable),
    version: pin.version,
    node: pin.node,
  };
}
export function desktopRuntime() {
  const pin = runtimePin(),
    directory = path.join(
      projectRoot,
      'var/runtime/electron-' + pin.version + '-' + process.platform + '-' + process.arch,
    );
  need(
    fs.existsSync(path.join(directory, 'cairn-runtime.json')),
    'Install the pinned desktop runtime: node apps/tools/install-desktop-runtime.mjs',
  );
  return verifyRuntime(directory, pin);
}
if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  console.log(JSON.stringify(desktopRuntime()));
}
