import { observedComponents, queryBatch, requestOSV } from './native-exposure.mjs';
import fs from 'node:fs';

const inventoryPath = 'evidence/mobile/android-resolved-dependencies.json';
if (!fs.existsSync(inventoryPath)) {
  throw Error('Run Gradle :app:cairnDependencyInventory with tools/runtime-inventory.gradle first');
}
const inventory = JSON.parse(fs.readFileSync(inventoryPath));
const full = process.argv.includes('--full-observation')
  ? observedComponents(JSON.parse(fs.readFileSync('evidence/m15/android-full-resolution.json')))
  : null;
if (process.argv.includes('--audit') && !full) {
  throw new Error(
    'Use --full-observation with a successful complete observed native build for advisory qualification',
  );
}
const key = (value) => `${value.group}:${value.name}:${value.version}`;
const runtime = new Set(
  (full
    ? [...full.values()].filter((value) => value.scopes.includes('release-runtime'))
    : inventory.runtime
  ).map(key),
);
const build = new Set(
  (full
    ? [...full.values()].filter((value) => value.scopes.includes('build-classpath'))
    : inventory.build
  ).map(key),
);
const xml = fs.readFileSync('apps/mobile/android/gradle/verification-metadata.xml', 'utf8');
const components = [];
const licenseInventory = JSON.parse(fs.readFileSync('apps/mobile/runtime-licenses.json'));
if (licenseInventory.missing.length) {
  throw Error('Unreviewed native runtime licence');
}
const licensed = new Set(
  licenseInventory.licenses.map((value) => value.component + ':' + value.version),
);
for (const match of xml.matchAll(
  /<component group="([^"]+)" name="([^"]+)" version="([^"]+)">([\s\S]*?)<\/component>/g,
)) {
  const [, group, name, version, body] = match;
  const artifacts = [];
  for (const entry of body.matchAll(/<artifact name="([^"]+)">([\s\S]*?)<\/artifact>/g)) {
    artifacts.push({
      name: entry[1],
      sha256: [...entry[2].matchAll(/<sha256 value="([0-9a-f]{64})"/g)].map((value) => value[1]),
    });
  }
  const scopes = [];
  const coordinate = `${group}:${name}:${version}`;
  if (runtime.has(coordinate)) {
    scopes.push('release-runtime');
  }
  if (build.has(coordinate)) {
    scopes.push('build-classpath');
  }
  if (full) {
    scopes.splice(
      0,
      scopes.length,
      ...(full.get(coordinate)?.scopes || ['historical-checksum-only']),
    );
  } else if (!scopes.length) {
    scopes.push('test-lint-or-previous-checksum-record');
  }
  if (runtime.has(coordinate) && !licensed.has(coordinate)) {
    throw Error('Missing runtime licence: ' + coordinate);
  }
  components.push({
    type: 'library',
    group,
    name,
    version,
    purl: `pkg:maven/${group}/${name}@${version}`,
    ...(runtime.has(coordinate)
      ? {
          licenses: licenseInventory.licenses
            .find((value) => value.component + ':' + value.version === coordinate)
            .licenses.map((value) => ({
              license: { id: value.id, name: value.name, url: value.url },
            })),
        }
      : {}),
    properties: [
      { name: 'cairn:scopes', value: scopes.join(',') },
      { name: 'cairn:verified-artifacts', value: JSON.stringify(artifacts) },
    ],
  });
}
const recorded = new Set(components.map(key));
for (const component of full ? [...full.values()] : [...inventory.runtime, ...inventory.build]) {
  if (!recorded.has(key(component))) {
    throw Error('Resolved dependency is absent from verification metadata: ' + key(component));
  }
}
const bom = {
  bomFormat: 'CycloneDX',
  specVersion: '1.5',
  version: 1,
  metadata: {
    component: { type: 'application', name: 'Cairn Wallet native mobile', version: '0.3.1' },
  },
  components,
  properties: [
    {
      name: 'cairn:ios-runtime',
      value: fs.readFileSync('apps/mobile/swiftpm.lock.json', 'utf8').trim(),
    },
    {
      name: 'cairn:toolchains',
      value: fs.readFileSync('apps/mobile/toolchain.lock.json', 'utf8').trim(),
    },
    {
      name: 'cairn:limitations',
      value:
        'Includes retained historical checksum records. --full-observation assigns actual runtime/build/test/lint/auxiliary scopes from a complete observed build; otherwise runtime/build-only legacy scopes are incomplete. Runtime Maven licences reviewed from POMs; build-tool licences remain in upstream distributions. SDK/JDK/shaded/OS libraries are not comprehensively inventoried. npm components listed in apps/SBOM.json. iOS uncompiled here. Not an independent audit.',
    },
  ],
};
fs.writeFileSync('apps/mobile/NATIVE_SBOM.json', JSON.stringify(bom, null, 2) + '\n');
console.log(
  JSON.stringify({
    checksumComponents: components.length,
    runtimeComponents: runtime.size,
    buildComponents: build.size,
  }),
);
if (process.argv.includes('--audit')) {
  const pages = await queryBatch(components, (body) =>
    requestOSV('https://api.osv.dev/v1/querybatch', body),
  );
  const data = { results: pages.map((vulns) => ({ vulns })) };
  const findings = data.results.flatMap((result, index) =>
    (result.vulns || []).map((vulnerability) => ({
      component: components[index].group + ':' + components[index].name,
      version: components[index].version,
      scopes: components[index].properties[0].value.split(','),
      id: vulnerability.id,
    })),
  );
  const result = {
    source: 'https://api.osv.dev/v1/querybatch',
    componentsChecked: components.length,
    runtimeComponents: runtime.size,
    buildComponents: build.size,
    runtimeFindings: findings.filter((finding) => finding.scopes.includes('release-runtime'))
      .length,
    buildFindings: findings.filter((finding) => finding.scopes.includes('build-classpath')).length,
    findings,
    raw: data,
  };
  fs.mkdirSync('evidence/mobile', { recursive: true });
  fs.writeFileSync('evidence/mobile/maven-advisories.json', JSON.stringify(result, null, 2) + '\n');
  console.log(
    JSON.stringify({
      findings: findings.length,
      runtimeFindings: result.runtimeFindings,
      buildFindings: result.buildFindings,
    }),
  );
  if (findings.length) {
    process.exitCode = 1;
  }
}
