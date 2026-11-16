import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { archive } from '../tools/release.mjs';
import { sourceFiles } from '../tools/files.mjs';
import { temp } from './helpers.mjs';
import { contentFindings } from '../tools/privacy.mjs';

test('release refuses operator home paths and private certificate material', () => {
  const root = temp('m14-release-private');
  fs.writeFileSync(
    path.join(root, 'README.md'),
    'Host path: ' +
      'C:' +
      String.fromCharCode(92) +
      ['Users', 'operator', 'Desktop', 'wallet'].join(String.fromCharCode(92)),
  );
  assert.throws(() => archive(root), /release-privacy/);
  fs.writeFileSync(path.join(root, 'README.md'), 'Generic operator instructions.');
  fs.mkdirSync(path.join(root, 'configs'));
  fs.writeFileSync(path.join(root, 'configs', 'local.crt'), 'not a distributable certificate');
  assert.throws(() => sourceFiles(root), /private material/);
});

test('privacy scanner detects POSIX home paths, complete PEM material and contextual identifiers without echoing them', () => {
  for (const body of [
    '/' + ['home', 'operator', 'wallet'].join('/'),
    '/' + ['Users', 'operator', 'wallet'].join('/'),
  ]) {
    assert.equal(contentFindings('guide.md', Buffer.from(body))[0]?.kind, 'operator-home-path');
  }
  const certificate =
    '-----BEGIN ' + 'CERTIFICATE-----' + '\n' + 'A'.repeat(64) + '\n-----END ' + 'CERTIFICATE-----';
  assert.equal(
    contentFindings('guide.md', Buffer.from(certificate))[0]?.kind,
    'private-key-or-personal-certificate',
  );
  assert.deepEqual(
    contentFindings('code.mjs', Buffer.from("const marker = '-----BEGIN " + "CERTIFICATE-----';")),
    [],
  );
  const report = contentFindings('info.md', Buffer.from('host=operator-device'), {
    hostname: ['operator-device'],
  });
  assert.deepEqual(report, [{ file: 'info.md', kind: 'hostname' }]);
  assert(!JSON.stringify(report).includes('operator-device'));
});

test('source policy refuses uppercase secrets, SQLite sidecars, runtime sessions and environment files', () => {
  const root = temp('m14-release-private-names');
  fs.mkdirSync(path.join(root, 'configs'));
  for (const name of [
    'LOCAL.CRT',
    'wallet.sqlite3-journal',
    'wallet.db-wal',
    'sessions.json',
    'pairing.json',
    'connection.json',
    '.env',
  ]) {
    const file = path.join(root, 'configs', name);
    fs.writeFileSync(file, 'private operational data');
    assert.throws(() => sourceFiles(root), /private material/, name);
    fs.unlinkSync(file);
  }
});

test('compiled-folder privacy scan detects cross-window UTF8/UTF16 identifiers and private files', async () => {
  const { folderReport } = await import('../tools/artifact-privacy.mjs');
  const dir = temp('binary-privacy');
  const label = 'fixture-private-endpoint';
  const first = Buffer.concat([Buffer.alloc(1048576 - 5, 0), Buffer.from(label), Buffer.alloc(8)]);
  fs.writeFileSync(path.join(dir, 'fixture.bin'), first);
  fs.writeFileSync(
    path.join(dir, 'wide.bin'),
    Buffer.concat([Buffer.alloc(1048576 - 4), Buffer.from(label, 'utf16le')]),
  );
  fs.writeFileSync(path.join(dir, 'backup.WALLET'), 'encrypted fixture');
  const report = await folderReport(dir, { 'fixture-identifier': [label] });
  assert.equal(report.files, 3);
  assert.deepEqual(report.findings.map((value) => value.kind).sort(), [
    'fixture-identifier',
    'fixture-identifier',
    'private-runtime-file',
  ]);
  assert(!JSON.stringify(report).includes(label));
});

test('only exact primary-source public roots are classified as generic runtime certificates', async () => {
  const { onlyPublishedRoots, publishedRootSet } = await import('../tools/public-roots.mjs');
  const { rootCertificates } = await import('node:tls');
  const roots = publishedRootSet();
  assert(onlyPublishedRoots(Buffer.from(rootCertificates[0]), roots));
  assert.equal(onlyPublishedRoots(Buffer.from(rootCertificates[0]), new Set()), false);
  const marker =
    '-----BEGIN ' + 'PRIVATE KEY-----\n' + 'A'.repeat(64) + '\n-----END ' + 'PRIVATE KEY-----';
  assert.equal(onlyPublishedRoots(Buffer.from(rootCertificates[0] + '\n' + marker), roots), false);
});
