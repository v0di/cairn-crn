import { onlyPublishedRoots, publishedRootSet } from './public-roots.mjs';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { contentFindings, machineContext } from './privacy.mjs';
import { need } from '../src/util.mjs';
export async function folderReport(directory, context = machineContext()) {
  const root = path.resolve(directory),
    findings = new Map();
  const roots = publishedRootSet();
  let publicRootWindows = 0;
  let files = 0,
    bytes = 0,
    objects = 0;
  const record = (finding) => findings.set(finding.file + '\0' + finding.kind, finding);
  async function walk(location) {
    need(++objects <= 20000, 'artifact-object-bound');
    const stat = fs.lstatSync(location);
    need(!stat.isSymbolicLink(), 'artifact-symlink');
    const relative = path.relative(root, location).replaceAll('\\', '/');
    need(!relative.startsWith('../') && !path.isAbsolute(relative), 'artifact-path');
    if (stat.isDirectory()) {
      for (const name of fs.readdirSync(location)) {
        await walk(path.join(location, name));
      }
      return;
    }
    need(
      stat.isFile() && stat.size <= 268435456 && bytes + stat.size <= 1073741824,
      'artifact-byte-bound',
    );
    files++;
    bytes += stat.size;
    if (
      /\.(?:wallet|sqlite3?|db)(?:-(?:wal|shm|journal))?$|\.(?:token|pem|key|crt|cer|der|p8|p12|pfx|jks|keystore|mobileprovision)$|(?:^|\/)(?:\.env(?:\.[^/]*)?|pairing\.json|sessions\.json|wifi\.json|service\.json|connection\.json)$/i.test(
        relative,
      )
    ) {
      record({ file: relative, kind: 'private-runtime-file' });
    }
    let tail = Buffer.alloc(0),
      read = 0;
    for await (const chunk of fs.createReadStream(location, { highWaterMark: 1048576 })) {
      read += chunk.length;
      need(read <= stat.size, 'artifact-file-changed');
      const data = Buffer.concat([tail, chunk]);
      for (const value of [
        data,
        Buffer.from(data.toString('utf16le')),
        Buffer.from(data.subarray(1).toString('utf16le')),
      ]) {
        for (const finding of contentFindings(relative, value, context)) {
          if (
            finding.kind === 'private-key-or-personal-certificate' &&
            onlyPublishedRoots(value, roots)
          ) {
            publicRootWindows++;
          } else {
            record(finding);
          }
        }
      }
      tail = Buffer.from(data.subarray(Math.max(0, data.length - 32768)));
    }
    need(read === stat.size, 'artifact-file-changed');
  }
  await walk(root);
  return {
    artifact: path.basename(root),
    files,
    decodedBytes: bytes,
    findings: [...findings.values()],
    publicRootWindowsRecognized: publicRootWindows,
    limitations:
      'Bounded UTF8/UTF16 string and filename scan; not an independent secret detector or privacy proof',
  };
}
if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  need(process.argv[2], 'artifact-directory');
  let context = machineContext();
  const index = process.argv.indexOf('--context');
  if (index >= 0) {
    const file = process.argv[index + 1];
    need(file && fs.statSync(file).size <= 16384, 'privacy-context-size');
    const extra = JSON.parse(fs.readFileSync(file, 'utf8'));
    for (const [kind, values] of Object.entries(extra)) {
      need(
        /^[a-z][a-z0-9-]{0,63}$/.test(kind) &&
          Array.isArray(values) &&
          values.length <= 64 &&
          values.every(
            (value) => typeof value === 'string' && value.length >= 8 && value.length <= 1024,
          ),
        'privacy-context',
      );
    }
    context = { ...context, ...extra };
  }
  const result = await folderReport(process.argv[2], context);
  console.log(JSON.stringify(result, null, 2));
  process.exitCode = result.findings.length ? 1 : 0;
}
