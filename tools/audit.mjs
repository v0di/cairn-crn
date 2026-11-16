import fs from 'node:fs';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
const npmCli =
  process.env.npm_execpath ||
  path.join(path.dirname(process.execPath), 'node_modules', 'npm', 'bin', 'npm-cli.js');
const result = spawnSync(
  process.execPath,
  [npmCli, 'audit', '--json', '--cache', 'var/npm-cache'],
  { encoding: 'utf8', windowsHide: true },
);
fs.mkdirSync('evidence', { recursive: true });
fs.writeFileSync('evidence/npm-audit.json', result.stdout);
fs.writeFileSync('evidence/npm-audit-stderr.log', result.stderr);
if (result.status !== 0) {
  throw new Error('npm audit failed or has advisories; inspect evidence/npm-audit.json');
}
const report = JSON.parse(result.stdout);
if (report.metadata.vulnerabilities.total !== 0) {
  throw new Error('dependency advisory');
}
console.log(
  JSON.stringify({
    npmAudit: 'pass',
    advisories: 0,
    developmentPackages: report.metadata.dependencies.dev,
    limitation: 'Registry snapshot; excludes runtime/native advisories.',
  }),
);
