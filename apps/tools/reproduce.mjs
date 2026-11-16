import fs from 'node:fs';
import path from 'node:path';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { sourceFiles } from '../../tools/files.mjs';
import { temp } from '../../test/helpers.mjs';
const root = temp('clean-apps'),
  npm = path.join(path.dirname(process.execPath), 'node_modules/npm/bin/npm-cli.js'),
  cache = path.resolve('var/npm-cache'),
  runs = [];
function run(cwd, args) {
  const result = spawnSync(process.execPath, args, {
    cwd,
    encoding: 'utf8',
    windowsHide: true,
    timeout: 120000,
    maxBuffer: 4 * 1024 * 1024,
  });
  assert.equal(result.status, 0, result.stdout + result.stderr);
  return { command: ['node', ...args], exitCode: result.status };
}
for (const name of ['a', 'b']) {
  const dir = path.join(root, name);
  fs.mkdirSync(dir);
  for (const file of sourceFiles()) {
    const target = path.join(dir, file);
    fs.mkdirSync(path.dirname(target), { recursive: true });
    fs.copyFileSync(file, target);
  }
  const commands = [];
  commands.push(
    run(dir, [
      npm,
      '--prefix',
      'apps',
      'ci',
      '--ignore-scripts',
      '--prefer-offline',
      '--cache',
      cache,
      '--no-fund',
    ]),
  );
  commands.push(run(dir, ['apps/tools/build.mjs']));
  commands.push(run(dir, ['--test', 'apps/test/*.test.mjs']));
  const assets = fs
    .readdirSync(path.join(dir, 'apps/dist'))
    .sort()
    .map((file) => ({
      file,
      sha256: createHash('sha256')
        .update(fs.readFileSync(path.join(dir, 'apps/dist', file)))
        .digest('hex'),
    }));
  runs.push({ dir, commands, assets });
}
assert.deepEqual(runs[0].assets, runs[1].assets);
const result = {
  kind: 'two clean allowlisted source copies, independent locked npm installs, browser asset builds and full app tests per copy',
  sameHost: true,
  byteIdenticalAssets: true,
  runs,
};
fs.writeFileSync('evidence/apps/clean-build.json', JSON.stringify(result, null, 2) + '\n');
console.log(
  JSON.stringify({
    byteIdenticalAssets: true,
    assets: runs[0].assets.length,
    runs: 2,
    testsPerRun: 'full apps/test suite; inspect command logs for count',
    evidence: 'evidence/apps/clean-build.json',
  }),
);
