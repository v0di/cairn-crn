import fs from 'node:fs';
import path from 'node:path';
import { createHash } from 'node:crypto';
import { fileURLToPath } from 'node:url';
import { need } from '../src/util.mjs';
import { NETWORK_NODE_VERSION } from '../src/runtime-policy.mjs';
export function verifiedGatewayRuntime() {
  const root = path.dirname(path.dirname(fileURLToPath(import.meta.url)));
  const lock = JSON.parse(fs.readFileSync(path.join(root, 'NODE_RUNTIME.lock.json'), 'utf8'));
  need(
    lock.format === 1 &&
      lock.version === NETWORK_NODE_VERSION &&
      lock.platform === process.platform &&
      lock.arch === process.arch &&
      /^[0-9a-f]{64}$/.test(lock.sha256),
    'No verified gateway runtime for this platform; run the gateway independently with the pinned Node release',
  );
  const candidates = [
    path.join(root, 'runtime/node.exe'),
    path.join(root, 'var/runtime/node-v' + lock.version + '-win-x64/node.exe'),
  ];
  const file = candidates.find((candidate) => fs.existsSync(candidate));
  need(file, 'Patched Node gateway runtime is missing; follow BUILD.md');
  need(
    fs.statSync(file).size <= 134217728 && !fs.lstatSync(file).isSymbolicLink(),
    'gateway-runtime-file',
  );
  need(
    createHash('sha256').update(fs.readFileSync(file)).digest('hex') === lock.sha256,
    'gateway-runtime-checksum',
  );
  return file;
}
