import fs from 'node:fs';
import { createHash } from 'node:crypto';
const lock = JSON.parse(fs.readFileSync('package-lock.json'));
const allowed = new Set([
  'MIT',
  'ISC',
  'BSD-2-Clause',
  'BSD-3-Clause',
  'Apache-2.0',
  '0BSD',
  '(MIT OR CC0-1.0)',
  'BlueOak-1.0.0',
]);
const components = [];
for (const [name, entry] of Object.entries(lock.packages)) {
  if (!name) {
    continue;
  }
  const metadata = JSON.parse(fs.readFileSync(name + '/package.json'));
  if (!allowed.has(metadata.license)) {
    throw new Error('unreviewed licence:' + metadata.name + ':' + metadata.license);
  }
  if (!entry.dev) {
    throw new Error('unexpected production npm dependency:' + name);
  }
  components.push({
    type: 'library',
    name: metadata.name,
    version: entry.version,
    scope: 'optional',
    licenses: [{ license: { id: metadata.license } }],
    properties: [
      { name: 'cairn:development-only', value: 'true' },
      { name: 'npm:integrity', value: entry.integrity || '' },
    ],
  });
}
const sbom = {
  bomFormat: 'CycloneDX',
  specVersion: '1.5',
  version: 1,
  metadata: {
    component: {
      type: 'application',
      name: 'cairn-pow',
      version: lock.version,
      licenses: [{ license: { id: 'MIT' } }],
    },
  },
  components,
};
fs.writeFileSync('SBOM.json', JSON.stringify(sbom, null, 2) + '\n');
const runtime = {
  runtime: process.version,
  platform: process.platform,
  architecture: process.arch,
  components: process.versions,
  executableSha256: createHash('sha256').update(fs.readFileSync(process.execPath)).digest('hex'),
  nativeBoundaryReview: 'SECURITY.md',
  officialWindowsArchiveSha256: 'e2edda75bfb089654705cf65a13b58933bfd5f57148e8ebda916f58a2474f1f7',
};
fs.writeFileSync('RUNTIME_SBOM.json', JSON.stringify(runtime, null, 2) + '\n');
console.log(
  JSON.stringify({
    npmDevelopmentPackages: components.length,
    productionNpmPackages: 0,
    licenceCheck: 'pass',
  }),
);
