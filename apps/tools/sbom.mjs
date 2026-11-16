import fs from 'node:fs';
const lock = JSON.parse(fs.readFileSync('apps/package-lock.json')),
  allowed = new Set([
    'MIT',
    'ISC',
    'Apache-2.0',
    'BSD-2-Clause',
    'BSD-3-Clause',
    'OFL-1.1',
    'BlueOak-1.0.0',
    'Unlicense',
    '0BSD',
  ]);
const components = Object.entries(lock.packages)
  .filter(([key]) => key)
  .map(([key, p]) => {
    if (!allowed.has(p.license)) {
      throw new Error('Review license: ' + key + ' ' + p.license);
    }
    return {
      type: 'library',
      name: key.split('node_modules/').at(-1),
      version: p.version,
      scope: p.dev ? 'optional' : 'required',
      licenses: [{ license: { id: p.license } }],
      properties: [
        { name: 'npm:integrity', value: p.integrity || '' },
        { name: 'cairn:optional-platform', value: String(Boolean(p.optional)) },
      ],
    };
  });
const desktop = JSON.parse(fs.readFileSync('apps/electron-runtime.lock.json'));
components.push({
  type: 'application',
  name: 'Electron runtime',
  version: desktop.version,
  licenses: [{ license: { id: 'MIT' } }],
  properties: [
    { name: 'cairn:upstream-manifest', value: desktop.source },
    { name: 'cairn:platform-archive-checksums', value: JSON.stringify(desktop.platforms) },
    { name: 'cairn:embedded-node', value: desktop.node },
    { name: 'cairn:chromium', value: desktop.chromium },
    {
      name: 'cairn:native-notices',
      value:
        'Distribution LICENSE and LICENSES.chromium.html; native binaries downloaded, not independently rebuilt',
    },
  ],
});
fs.writeFileSync(
  'apps/SBOM.json',
  JSON.stringify(
    {
      bomFormat: 'CycloneDX',
      specVersion: '1.5',
      version: 1,
      metadata: { component: { type: 'application', name: 'cairn-wallet-apps', version: '0.3.1' } },
      components,
    },
    null,
    2,
  ) + '\n',
);
console.log(
  JSON.stringify({
    components: components.length,
    licenses: 'pass',
    nativeComponents:
      'Electron distribution LICENSE and LICENSES.chromium.html; core RUNTIME_SBOM.json',
  }),
);
