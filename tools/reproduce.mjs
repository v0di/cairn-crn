import fs from 'node:fs';
import path from 'node:path';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { archive } from './release.mjs';
import { sourceFiles } from './files.mjs';

const root = path.resolve('var', 'clean-' + Date.now());
fs.mkdirSync(root, { recursive: true });
const hashes = [];
const checks = [];
const npmCli =
  process.env.npm_execpath ||
  path.join(path.dirname(process.execPath), 'node_modules', 'npm', 'bin', 'npm-cli.js');
assert(
  fs.existsSync(npmCli),
  'Run through npm run validate or use a Node distribution containing npm',
);
const cache = path.resolve('var/npm-cache');
const gitRoot = spawnSync('git', ['rev-parse', '--show-toplevel'], {
  encoding: 'utf8',
  windowsHide: true,
});
const checkout = gitRoot.status === 0 && path.resolve(gitRoot.stdout.trim()) === process.cwd();
let commit = null;
if (checkout) {
  const status = spawnSync('git', ['status', '--porcelain'], {
    encoding: 'utf8',
    windowsHide: true,
  });
  const changed = status.stdout
    .trim()
    .split(/\r?\n/)
    .filter(Boolean)
    .filter((line) => !/^\s*M (?:SBOM|RUNTIME_SBOM)\.json$/.test(line));
  assert.equal(changed.join('\n'), '', 'Commit reviewed source before clean checkout validation');
  commit = spawnSync('git', ['rev-parse', 'HEAD'], {
    encoding: 'utf8',
    windowsHide: true,
  }).stdout.trim();
}
for (const name of ['a', 'b']) {
  const dir = path.join(root, name);
  fs.mkdirSync(dir);
  if (checkout) {
    const clone = spawnSync(
      'git',
      ['clone', '--no-hardlinks', '--no-checkout', '--local', '.', dir],
      { encoding: 'utf8', windowsHide: true },
    );
    assert.equal(clone.status, 0, clone.stderr);
    const select = spawnSync(
      'git',
      ['-C', dir, '-c', 'core.autocrlf=false', 'checkout', '--detach', commit],
      { encoding: 'utf8', windowsHide: true },
    );
    assert.equal(select.status, 0, select.stderr);
  } else {
    for (const file of sourceFiles()) {
      const target = path.join(dir, file);
      fs.mkdirSync(path.dirname(target), { recursive: true });
      fs.copyFileSync(file, target);
    }
  }
  // Install locked dev tooling into each clean source directory. Prefer a local
  // cache; ordinary online registry fallback is controlled by npm configuration.
  const install = spawnSync(
    process.execPath,
    [npmCli, 'ci', '--ignore-scripts', '--no-fund', '--prefer-offline', '--cache', cache],
    { cwd: dir, encoding: 'utf8', windowsHide: true },
  );
  assert.equal(install.status, 0, install.stdout + install.stderr);
  const sbom = spawnSync(process.execPath, ['tools/sbom.mjs'], {
    cwd: dir,
    encoding: 'utf8',
    windowsHide: true,
  });
  assert.equal(sbom.status, 0, sbom.stdout + sbom.stderr);
  const build = spawnSync(process.execPath, ['tools/check.mjs'], {
    cwd: dir,
    encoding: 'utf8',
    windowsHide: true,
  });
  assert.equal(build.status, 0, build.stdout + build.stderr);
  const testArgs =
    name === 'a' ? ['--test', 'test/*.test.mjs'] : ['--test', 'test/consensus.test.mjs'];
  const result = spawnSync(process.execPath, testArgs, {
    cwd: dir,
    encoding: 'utf8',
    windowsHide: true,
  });
  assert.equal(result.status, 0, result.stdout + result.stderr);
  checks.push({
    directory: dir,
    installExit: install.status,
    buildExit: build.status,
    testExit: result.status,
    tests: testArgs,
  });
  fs.writeFileSync(path.join(root, name + '-test.log'), result.stdout + result.stderr);
  const built = archive(dir);
  hashes.push(createHash('sha256').update(built.tar).digest('hex'));
  fs.writeFileSync(path.join(root, name + '.tar'), built.tar);
}
assert.equal(hashes[0], hashes[1]);
const report = {
  root,
  sourceMode: checkout
    ? 'two local clean Git checkouts'
    : 'two clean source copies (no Git checkout available)',
  commit,
  checks,
  sourceArtifactSha256: hashes,
  byteIdentical: true,
  environments: 'two clean source directories on same Windows host and same verified runtime',
  limitations:
    'Not independent OS/compiler environments; runtime binary itself was downloaded, not rebuilt reproducibly. No claim of reproducible native runtime.',
};
fs.mkdirSync('evidence', { recursive: true });
fs.writeFileSync('evidence/reproducibility.json', JSON.stringify(report, null, 2));
console.log(JSON.stringify(report));
