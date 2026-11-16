import fs from 'node:fs';
import path from 'node:path';
import { createHash } from 'node:crypto';
import { fileURLToPath } from 'node:url';

const key = (component) => `${component.group}:${component.name}:${component.version}`;
const required = [
  ':app:assembleDebug',
  ':app:bundleRelease',
  ':app:testDebugUnitTest',
  ':app:lintRelease',
  ':app:assembleDebugAndroidTest',
];
function need(condition, message) {
  if (!condition) {
    throw new Error(message);
  }
}
export function observedComponents(inventory) {
  need(
    inventory?.format === 1 &&
      inventory.completed === true &&
      inventory.buildFailed === false &&
      inventory.pendingResolutions === 0,
    'Incomplete native build observation',
  );
  need(
    Array.isArray(inventory.requestedTasks) &&
      required.every((task) => inventory.requestedTasks.includes(task)),
    'Missing required native qualification tasks',
  );
  need(
    Array.isArray(inventory.configurations) &&
      inventory.configurations.length > 0 &&
      inventory.configurations.length <= 10000,
    'Native configuration inventory',
  );
  const selected = new Map();
  for (const record of inventory.configurations) {
    need(
      typeof record.configuration === 'string' &&
        record.configuration.length <= 512 &&
        record.unresolvedCount === 0 &&
        Array.isArray(record.components) &&
        record.components.length <= 10000,
      'Incomplete native resolution',
    );
    const name = record.configuration;
    const role =
      name === ':app:releaseRuntimeClasspath'
        ? 'release-runtime'
        : /releaseRuntimeClasspath$/.test(name)
          ? 'module-runtime'
          : /lint/i.test(name)
            ? 'lint'
            : /androidTest|unitTest|testFixtures|testRuntime|testCompile/i.test(name)
              ? 'tests'
              : /(?:^|:)classpath$/.test(name)
                ? 'build-classpath'
                : /debugRuntimeClasspath$/.test(name)
                  ? 'debug-runtime'
                  : 'auxiliary-build';
    for (const component of record.components) {
      need(
        ['group', 'name', 'version'].every(
          (field) =>
            typeof component[field] === 'string' &&
            /^[A-Za-z0-9_.+\-]{1,200}$/.test(component[field]),
        ),
        'Invalid native coordinate',
      );
      const coordinate = key(component);
      if (!selected.has(coordinate)) {
        selected.set(coordinate, {
          group: component.group,
          name: component.name,
          version: component.version,
          configurations: [],
          scopes: [],
        });
      }
      const item = selected.get(coordinate);
      if (!item.configurations.includes(name)) {
        item.configurations.push(name);
      }
      if (!item.scopes.includes(role)) {
        item.scopes.push(role);
      }
    }
  }
  need(selected.size > 0 && selected.size <= 10000, 'Empty/oversized native module inventory');
  return selected;
}
export async function queryBatch(components, request, limit = 100) {
  const findings = components.map(() => new Map());
  for (let start = 0; start < components.length; start += limit) {
    let pending = components.slice(start, start + limit).map((component, offset) => ({
      index: start + offset,
      query: {
        package: { ecosystem: 'Maven', name: component.group + ':' + component.name },
        version: component.version,
      },
      tokens: new Set(),
    }));
    for (let page = 0; pending.length; page++) {
      need(page < 20, 'OSV pagination incomplete');
      const data = await request({ queries: pending.map((item) => item.query) });
      need(
        Array.isArray(data?.results) && data.results.length === pending.length,
        'OSV response length',
      );
      const next = [];
      data.results.forEach((record, index) => {
        need(
          record &&
            typeof record === 'object' &&
            !Array.isArray(record) &&
            (record.vulns === undefined || Array.isArray(record.vulns)),
          'OSV result schema',
        );
        const current = pending[index];
        for (const vulnerability of record.vulns || []) {
          need(
            vulnerability &&
              typeof vulnerability.id === 'string' &&
              /^[A-Za-z0-9-]{5,100}$/.test(vulnerability.id),
            'OSV vulnerability ID',
          );
          findings[current.index].set(vulnerability.id, vulnerability);
        }
        if (record.next_page_token !== undefined) {
          need(
            typeof record.next_page_token === 'string' &&
              record.next_page_token.length > 0 &&
              record.next_page_token.length <= 4096 &&
              !current.tokens.has(record.next_page_token),
            'OSV pagination token',
          );
          current.tokens.add(record.next_page_token);
          next.push({
            ...current,
            query: { ...current.query, page_token: record.next_page_token },
          });
        }
      });
      pending = next;
    }
  }
  return findings.map((values) => [...values.values()]);
}
export async function requestOSV(url, body) {
  const response = await fetch(url, {
    method: body ? 'POST' : 'GET',
    headers: body ? { 'content-type': 'application/json' } : undefined,
    body: body ? JSON.stringify(body) : undefined,
    signal: AbortSignal.timeout(30000),
    redirect: 'error',
  });
  need(response.ok, 'OSV HTTP ' + response.status);
  let size = 0;
  const chunks = [];
  for await (const chunk of response.body) {
    size += chunk.length;
    need(size <= 16 * 1024 * 1024, 'OSV response size');
    chunks.push(chunk);
  }
  return JSON.parse(Buffer.concat(chunks).toString('utf8'));
}
async function main() {
  const directory = 'evidence/m15',
    inventoryBytes = fs.readFileSync(directory + '/android-full-resolution.json');
  const inventory = JSON.parse(inventoryBytes),
    current = observedComponents(inventory);
  const verificationBytes = fs.readFileSync('apps/mobile/android/gradle/verification-metadata.xml');
  const components = new Map(current);
  for (const match of verificationBytes
    .toString('utf8')
    .matchAll(/<component group="([^"]+)" name="([^"]+)" version="([^"]+)">/g)) {
    const component = {
      group: match[1],
      name: match[2],
      version: match[3],
      configurations: [],
      scopes: ['historical-checksum-only'],
    };
    if (!components.has(key(component))) {
      components.set(key(component), component);
    }
  }
  const list = [...components.values()].sort((a, b) => key(a).localeCompare(key(b), 'en'));
  const responses = await queryBatch(list, (body) =>
    requestOSV('https://api.osv.dev/v1/querybatch', body),
  );
  const matches = responses.flatMap((vulnerabilities, index) =>
    vulnerabilities.map((value) => ({
      component: key(list[index]),
      id: value.id,
      selected: current.has(key(list[index])),
      scopes: list[index].scopes,
      configurations: list[index].configurations,
    })),
  );
  const identifiers = [...new Set(matches.map((value) => value.id))].sort(),
    details = [];
  fs.mkdirSync(directory + '/advisory-details', { recursive: true });
  for (let start = 0; start < identifiers.length; start += 4) {
    details.push(
      ...(await Promise.all(
        identifiers.slice(start, start + 4).map(async (id) => {
          const detail = await requestOSV('https://api.osv.dev/v1/vulns/' + id);
          need(detail?.id === id && Array.isArray(detail.affected), 'OSV advisory schema');
          fs.writeFileSync(
            directory + '/advisory-details/' + id + '.json',
            JSON.stringify(detail, null, 2) + '\n',
          );
          return {
            id,
            summary: detail.summary || null,
            modified: detail.modified,
            withdrawn: detail.withdrawn || null,
            severity: detail.severity || [],
            source: 'https://osv.dev/vulnerability/' + id,
            references: detail.references || [],
          };
        }),
      )),
    );
  }
  const result = {
    format: 1,
    completed: true,
    queriedAt: new Date().toISOString(),
    source: 'https://api.osv.dev/v1/querybatch',
    inventorySha256: createHash('sha256').update(inventoryBytes).digest('hex'),
    verificationSha256: createHash('sha256').update(verificationBytes).digest('hex'),
    configurations: inventory.configurations.length,
    selectedComponents: current.size,
    allComponents: list.length,
    currentFindings: matches.filter((value) => value.selected).length,
    historicalFindings: matches.filter((value) => !value.selected).length,
    findings: matches,
    advisories: details,
    components: list,
    limitations:
      inventory.limitations +
      ' Current selected findings remain blockers pending remediation/assessment. Historical findings remain visible. No reachability or independent safety conclusion.',
  };
  fs.writeFileSync(directory + '/native-exposure.json', JSON.stringify(result, null, 2) + '\n');
  console.log(
    JSON.stringify({
      completed: true,
      configurations: result.configurations,
      selectedComponents: current.size,
      allComponents: list.length,
      currentFindings: result.currentFindings,
      historicalFindings: result.historicalFindings,
      advisories: identifiers.length,
    }),
  );
  if (matches.length) {
    process.exitCode = 1;
  }
}
if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  await main();
}
