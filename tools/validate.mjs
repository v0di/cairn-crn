import fs from 'node:fs';
import { spawn } from 'node:child_process';

fs.mkdirSync('evidence', { recursive: true });
const commands = [
  ['tools/check.mjs'],
  ['--test', 'test/*.test.mjs'],
  ['tools/demo.mjs'],
  ['tools/fuzz.mjs', '--seconds', '30'],
  ['tools/bench.mjs'],
  ['tools/workload.mjs', '--seconds', '60'],
  ['tools/sbom.mjs'],
  ['tools/audit.mjs'],
  ['tools/reproduce.mjs'],
];
const results = [];
for (const args of commands) {
  const begin = Date.now(),
    file = 'evidence/validation-' + results.length + '.log',
    stream = fs.createWriteStream(file);
  process.stdout.write('Running ' + process.execPath + ' ' + args.join(' ') + '\n');
  const child = spawn(process.execPath, args, {
    windowsHide: true,
    stdio: ['ignore', 'pipe', 'pipe'],
  });
  child.stdout.on('data', (c) => {
    stream.write(c);
    process.stdout.write(c);
  });
  child.stderr.on('data', (c) => {
    stream.write(c);
    process.stderr.write(c);
  });
  const code = await new Promise((resolve, reject) => {
    child.once('error', reject);
    child.once('close', resolve);
  });
  stream.end();
  results.push({
    command: [process.execPath, ...args],
    exitCode: code,
    milliseconds: Date.now() - begin,
    log: file,
  });
  fs.writeFileSync(
    'evidence/validation.json',
    JSON.stringify({ runtime: process.version, results }, null, 2),
  );
  if (code !== 0) {
    process.exitCode = 1;
    break;
  }
}
