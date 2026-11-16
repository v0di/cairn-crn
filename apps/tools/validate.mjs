import fs from 'node:fs';
import path from 'node:path';
import { spawn } from 'node:child_process';
const npm = path.join(path.dirname(process.execPath), 'node_modules/npm/bin/npm-cli.js');
fs.mkdirSync('evidence/apps', { recursive: true });
const commands = [
  ['tools/check.mjs'],
  ['apps/tools/build.mjs'],
  ['--test', 'apps/test/*.test.mjs'],
  ['apps/node_modules/@playwright/test/cli.js', 'test', '--config', 'apps/playwright.config.mjs'],
  ['apps/tools/sbom.mjs'],
  [npm, '--prefix', 'apps', 'audit', '--json'],
  ['apps/tools/verify-package.mjs'],
];
const results = [];
for (const [index, args] of commands.entries()) {
  const begin = Date.now(),
    log = 'evidence/apps/check-' + index + '.log',
    output = fs.createWriteStream(log);
  console.log('Running node ' + args.join(' '));
  const child = spawn(process.execPath, args, {
    windowsHide: true,
    stdio: ['ignore', 'pipe', 'pipe'],
  });
  for (const stream of [child.stdout, child.stderr]) {
    stream.on('data', (chunk) => {
      output.write(chunk);
      process.stdout.write(chunk);
    });
  }
  const exitCode = await new Promise((resolve, reject) => {
    child.once('error', reject);
    child.once('close', resolve);
  });
  output.end();
  results.push({ command: ['node', ...args], exitCode, milliseconds: Date.now() - begin, log });
  fs.writeFileSync(
    'evidence/apps/validation.json',
    JSON.stringify({ node: process.version, results }, null, 2) + '\n',
  );
  if (exitCode !== 0) {
    process.exitCode = exitCode || 1;
    break;
  }
}
