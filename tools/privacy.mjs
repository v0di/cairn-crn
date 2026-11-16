import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
import { fileURLToPath } from 'node:url';
import { sourceFiles } from './files.mjs';

export function contentFindings(file, data, context = {}) {
  const text = data.toString('utf8');
  const findings = [];
  const add = (kind) => findings.push({ file, kind });
  if (
    /[A-Za-z]:[\\/]+(?:Users|Documents and Settings)[\\/]+[^\s<>`"']+/i.test(text) ||
    /(?:^|[\s"'`(=])\/(?:home|Users)\/(?!<|\$|\{|%)[^/\s]+\//m.test(text)
  ) {
    add('operator-home-path');
  }
  if (
    /-----BEGIN (?:[A-Z ]*PRIVATE KEY|CERTIFICATE)-----\r?\n[A-Za-z0-9+/=\r\n]{32,}-----END /.test(
      text,
    )
  ) {
    add('private-key-or-personal-certificate');
  }
  for (const [kind, values] of Object.entries(context)) {
    if (
      values.some(
        (value) =>
          typeof value === 'string' && value.length >= 8 && data.includes(Buffer.from(value)),
      )
    ) {
      add(kind);
    }
  }
  return findings;
}
export function machineContext() {
  const ips = Object.values(os.networkInterfaces())
    .flat()
    .filter((value) => value && !value.internal)
    .map((value) => value.address);
  return {
    'local-home-path': [os.homedir()],
    'local-hostname': [os.hostname()],
    'local-interface-address': ips,
  };
}
export function publicSourceReport(root = '.', context = machineContext()) {
  const files = sourceFiles(root);
  const findings = [];
  for (const file of files) {
    findings.push(...contentFindings(file, fs.readFileSync(path.join(root, file)), context));
  }
  return { files: files.length, findings };
}
export function assertPublicSource(root = '.', context) {
  const report = publicSourceReport(root, context);
  if (report.findings.length) {
    // Report locations and categories only; never echo a matched secret or identifier.
    throw new Error('release-privacy: ' + JSON.stringify(report.findings));
  }
  return report;
}
if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const contextIndex = process.argv.indexOf('--context');
  let context = machineContext();
  if (contextIndex >= 0) {
    const file = process.argv[contextIndex + 1];
    if (!file || fs.statSync(file).size > 16384) {
      throw new Error('privacy-context-size');
    }
    const extra = JSON.parse(fs.readFileSync(file, 'utf8'));
    for (const [kind, values] of Object.entries(extra)) {
      if (
        !/^[a-z][a-z0-9-]{0,63}$/.test(kind) ||
        !Array.isArray(values) ||
        values.length > 64 ||
        !values.every(
          (value) => typeof value === 'string' && value.length >= 8 && value.length <= 1024,
        )
      ) {
        throw new Error('privacy-context');
      }
    }
    context = { ...context, ...extra };
  }
  const root = process.argv[2] && !process.argv[2].startsWith('--') ? process.argv[2] : '.';
  const report = publicSourceReport(root, context);
  console.log(JSON.stringify(report, null, 2));
  process.exitCode = report.findings.length ? 1 : 0;
}
