import fs from 'node:fs';
import { createHash, X509Certificate } from 'node:crypto';
import { rootCertificates } from 'node:tls';
import { fileURLToPath } from 'node:url';
import path from 'node:path';
import { need } from '../src/util.mjs';
const inventoryFile = fileURLToPath(new URL('./public-trust-roots.json', import.meta.url));
const pemPattern =
  /-----BEGIN ([A-Z ]*PRIVATE KEY|CERTIFICATE)-----\r?\n[A-Za-z0-9+/=\r\n]{32,}-----END [A-Z ]+-----/g;
const fingerprint = (certificate) => createHash('sha256').update(certificate.raw).digest('hex');
export function publishedRootSet() {
  const value = JSON.parse(fs.readFileSync(inventoryFile, 'utf8'));
  need(
    value.format === 1 &&
      Array.isArray(value.fingerprints) &&
      value.fingerprints.length <= 1000 &&
      value.fingerprints.every(
        (entry, index) =>
          /^[0-9a-f]{64}$/.test(entry) && (!index || entry > value.fingerprints[index - 1]),
      ),
    'public-root-inventory',
  );
  return new Set(value.fingerprints);
}
export function onlyPublishedRoots(data, roots) {
  const matches = [...data.toString('utf8').matchAll(pemPattern)];
  if (!matches.length) {
    return false;
  }
  for (const match of matches) {
    if (match[1] !== 'CERTIFICATE') {
      return false;
    }
    try {
      if (!roots.has(fingerprint(new X509Certificate(match[0])))) {
        return false;
      }
    } catch {
      return false;
    }
  }
  return true;
}
if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  if (!process.argv.includes('--write')) {
    console.log(JSON.stringify({ publishedRoots: publishedRootSet().size }));
  } else {
    const fingerprints = new Set(),
      sources = [];
    for (const version of ['v24.22.2', 'v24.22.3', 'v26.13.1']) {
      const url =
        'https://raw.githubusercontent.com/nodejs/node/' + version + '/src/node_root_certs.h';
      const response = await fetch(url, { signal: AbortSignal.timeout(30000) });
      need(response.ok, 'public-root-source');
      const text = await response.text();
      need(text.length <= 1048576, 'public-root-source-size');
      const strings = [...text.matchAll(/"((?:\\.|[^"\\])*)"/g)]
        .map((match) => JSON.parse('"' + match[1] + '"'))
        .join('');
      const certificates = [
        ...strings.matchAll(/-----BEGIN CERTIFICATE-----[\s\S]+?-----END CERTIFICATE-----/g),
      ];
      need(certificates.length >= 100 && certificates.length <= 500, 'public-root-source-count');
      for (const match of certificates) {
        fingerprints.add(fingerprint(new X509Certificate(match[0])));
      }
      sources.push({
        version,
        url,
        sha256: createHash('sha256').update(text).digest('hex'),
        certificates: certificates.length,
      });
    }
    need(
      rootCertificates.every((value) => fingerprints.has(fingerprint(new X509Certificate(value)))),
      'bundled-roots-differ-from-primary-source',
    );
    fs.writeFileSync(
      inventoryFile,
      JSON.stringify(
        {
          format: 1,
          sources,
          fingerprints: [...fingerprints].sort(),
          purpose:
            'Classify exact published Node bundled public trust roots in generic runtime binaries; never permit a private key or an unlisted certificate',
        },
        null,
        2,
      ) + '\n',
    );
    console.log(
      JSON.stringify({
        publishedRoots: fingerprints.size,
        sources: sources.map((value) => ({
          version: value.version,
          certificates: value.certificates,
        })),
      }),
    );
  }
}
