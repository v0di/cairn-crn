import fs from 'node:fs';
import path from 'node:path';
import { createHash } from 'node:crypto';
import { spawnSync } from 'node:child_process';
import { archive } from '../../../tools/release.mjs';

const release = path.resolve('apps/release/mobile/0.3.1');
const name = 'Cairn-Wallet-0.3.1-source.tar';
const digest = (bytes) => createHash('sha256').update(bytes).digest('hex');
const first = archive();
if (!first.tar.equals(archive().tar)) {
  throw Error('Source archive is nondeterministic');
}
fs.mkdirSync(release, { recursive: true });
fs.writeFileSync(path.join(release, name), first.tar);
fs.writeFileSync(
  path.join(release, 'SOURCE_MANIFEST.json'),
  JSON.stringify(first.manifest, null, 2) + '\n',
);
fs.mkdirSync('var', { recursive: true });
const destination = fs.mkdtempSync(path.resolve('var/mobile-source-check-'));
const unpack = spawnSync('tar', ['-xf', path.join(release, name), '-C', destination], {
  encoding: 'utf8',
  windowsHide: true,
});
if (unpack.status !== 0) {
  throw Error(unpack.stdout + unpack.stderr);
}
let total = 0;
function count(directory) {
  for (const entry of fs.readdirSync(directory, { withFileTypes: true })) {
    const file = path.join(directory, entry.name);
    if (entry.isSymbolicLink()) {
      throw Error('Unexpected archive symlink');
    }
    if (entry.isDirectory()) {
      count(file);
    } else {
      total++;
    }
  }
}
count(destination);
if (total !== first.manifest.length) {
  throw Error('Unexpected archive file count');
}
for (const entry of first.manifest) {
  const bytes = fs.readFileSync(path.join(destination, entry.file));
  if (bytes.length !== entry.bytes || digest(bytes) !== entry.sha256) {
    throw Error('Extracted source differs: ' + entry.file);
  }
  if (/\.(wallet|sqlite|token|pem|key|p8|p12|jks|keystore|mobileprovision)$/.test(entry.file)) {
    throw Error('Private file in source release');
  }
}
const result = {
  sourceArchive: name,
  files: total,
  allHashesMatch: true,
  repeatedArchiveIdentical: true,
  destination: path.relative('.', destination).replaceAll('\\', '/'),
};
fs.mkdirSync('evidence/mobile', { recursive: true });
fs.writeFileSync(
  'evidence/mobile/source-package-verification.json',
  JSON.stringify(result, null, 2) + '\n',
);
const artifacts = fs
  .readdirSync(release)
  .filter((file) => /\.(apk|aab|zip|tar)$/.test(file))
  .sort();
fs.writeFileSync(
  path.join(release, 'SHA256SUMS'),
  artifacts
    .map((file) => `${digest(fs.readFileSync(path.join(release, file)))}  ${file}`)
    .join('\n') + '\n',
);
console.log(JSON.stringify(result));
