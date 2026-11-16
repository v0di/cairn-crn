import fs from 'node:fs';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import { downloadArtifact } from '@electron/get';
import { extract } from '@electron-internal/extract-zip';
import {
  projectRoot,
  runtimePin,
  fileDigest,
  payloadManifest,
  verifyRuntime,
} from './electron-runtime.mjs';
import { need } from '../../src/util.mjs';
const pin = runtimePin(),
  runtimeRoot = path.join(projectRoot, 'var/runtime');
fs.mkdirSync(runtimeRoot, { recursive: true });
const directory = path.join(
  runtimeRoot,
  'electron-' + pin.version + '-' + process.platform + '-' + process.arch,
);
if (fs.existsSync(directory)) {
  console.log(JSON.stringify(verifyRuntime(directory, pin)));
} else {
  const zip = await downloadArtifact({
    version: pin.version,
    artifactName: 'electron',
    platform: process.platform,
    arch: process.arch,
    cacheRoot: path.join(projectRoot, 'var/electron-cache'),
    checksums: { [pin.file]: pin.sha256 },
  });
  need(
    fs.statSync(zip).size <= 268435456 && fileDigest(zip) === pin.sha256,
    'desktop-runtime-archive-checksum',
  );
  const temporary = fs.mkdtempSync(path.join(runtimeRoot, 'electron-install-'));
  // Only the exact publisher-checksummed archive reaches the vendor extractor.
  // A failed/interrupted staging directory is retained, never used as a runtime.
  await extract(zip, { dir: temporary });
  const receipt = {
    format: 1,
    version: pin.version,
    archiveSha256: pin.sha256,
    files: payloadManifest(temporary),
  };
  fs.writeFileSync(
    path.join(temporary, 'cairn-runtime.json'),
    JSON.stringify(receipt, null, 2) + '\n',
    { flag: 'wx' },
  );
  const staged = verifyRuntime(temporary, pin);
  const environment = { ...process.env, ELECTRON_RUN_AS_NODE: '1' };
  const result = spawnSync(staged.executable, ['-p', 'JSON.stringify(process.versions)'], {
    env: environment,
    encoding: 'utf8',
    windowsHide: true,
    timeout: 15000,
  });
  need(result.status === 0, 'desktop-runtime-probe');
  const versions = JSON.parse(result.stdout.trim());
  need(
    versions.electron === pin.version && versions.node === pin.node,
    'desktop-runtime-probe-version',
  );
  fs.renameSync(temporary, directory);
  console.log(
    JSON.stringify({ ...verifyRuntime(directory, pin), officialArchiveChecksumMatched: true }),
  );
}
