import fs from 'node:fs';
import { spawnSync } from 'node:child_process';
import { sourceFiles } from './files.mjs';

const pinned = fs.readFileSync('.node-version', 'utf8').trim();
if (process.versions.node !== pinned) {
  throw new Error(`Use pinned Node ${pinned}; running ${process.versions.node}`);
}
function run(args) {
  const r = spawnSync(process.execPath, args, { encoding: 'utf8', windowsHide: true });
  if (r.status !== 0) {
    throw new Error(r.stdout + r.stderr);
  }
}
const files = sourceFiles();
for (const f of files.filter((f) => /\.(mjs|cjs)$/.test(f))) {
  run(['--check', f]);
}
run(['node_modules/eslint/bin/eslint.js', '.', '--max-warnings', '0']);
run(['node_modules/prettier/bin/prettier.cjs', '--check', '.']);
run(['tools/privacy.mjs']);
run(['tools/review-manifest.mjs']);
const patterns = [
  /-----BEGIN (?:RSA |EC |OPENSSH )?PRIVATE KEY-----/,
  /AKIA[0-9A-Z]{16}/,
  /gh[pousr]_[A-Za-z0-9]{30,}/,
  /(?:password|token|secret)\s*[:=]\s*['"][A-Za-z0-9+/_-]{24,}['"]/i,
];
for (const file of files.filter((f) => /\.(mjs|cjs|json|ya?ml|md|ps1|sh)$/.test(f))) {
  const text = fs.readFileSync(file, 'utf8');
  for (const pattern of patterns) {
    if (pattern.test(text)) {
      throw new Error('potential secret: ' + file);
    }
  }
}
console.log(
  JSON.stringify({
    syntaxFiles: files.filter((f) => /\.(mjs|cjs)$/.test(f)).length,
    eslint: 'zero warnings',
    prettier: 'pass',
    secretScan: 'pass (limited local patterns; not an independent secret scanner)',
    node: process.version,
  }),
);
