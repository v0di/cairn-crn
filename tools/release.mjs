import fs from 'node:fs';
import path from 'node:path';
import { createHash } from 'node:crypto';
import { fileURLToPath } from 'node:url';
import { sourceFiles } from './files.mjs';
import { assertPublicSource } from './privacy.mjs';

// Deterministic POSIX ustar source distribution: no host paths, clocks, owners or compressor metadata.
export function archive(root = '.') {
  assertPublicSource(root);
  const parts = [],
    manifest = [];
  for (const file of sourceFiles(root)) {
    const data = fs.readFileSync(path.join(root, file)),
      header = Buffer.alloc(512);
    if (Buffer.byteLength(file) > 100) {
      throw new Error('ustar path too long:' + file);
    }
    header.write(file, 0, 100, 'utf8');
    const octal = (x, at, n) =>
      header.write(x.toString(8).padStart(n - 1, '0') + '\0', at, n, 'ascii');
    octal(0o644, 100, 8);
    octal(0, 108, 8);
    octal(0, 116, 8);
    octal(data.length, 124, 12);
    octal(0, 136, 12);
    header.fill(32, 148, 156);
    header[156] = 48;
    header.write('ustar\0', 257, 6);
    header.write('00', 263, 2);
    const sum = header.reduce((n, b) => n + b, 0);
    header.write(sum.toString(8).padStart(6, '0') + '\0 ', 148, 8);
    parts.push(header, data, Buffer.alloc((512 - (data.length % 512)) % 512));
    manifest.push({
      file,
      bytes: data.length,
      sha256: createHash('sha256').update(data).digest('hex'),
    });
  }
  parts.push(Buffer.alloc(1024));
  return { tar: Buffer.concat(parts), manifest };
}
if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const { tar, manifest } = archive();
  fs.mkdirSync('dist', { recursive: true });
  const name = 'cairn-0.1.0-rc.4-source.tar';
  fs.writeFileSync(path.join('dist', name), tar);
  fs.writeFileSync('dist/MANIFEST.json', JSON.stringify(manifest, null, 2) + '\n');
  const hash = createHash('sha256').update(tar).digest('hex');
  fs.writeFileSync('dist/SHA256SUMS', hash + '  ' + name + '\n');
  console.log(
    JSON.stringify({
      artifact: path.join('dist', name),
      bytes: tar.length,
      sha256: hash,
      files: manifest.length,
    }),
  );
}
