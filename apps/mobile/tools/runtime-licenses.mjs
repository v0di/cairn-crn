import fs from 'node:fs';
import { createHash } from 'node:crypto';
const inventory = JSON.parse(fs.readFileSync('evidence/mobile/android-resolved-dependencies.json'));
const licenses = [],
  missing = [];
const text = (s) =>
  s.replaceAll('&amp;', '&').replaceAll('&lt;', '<').replaceAll('&gt;', '>').trim();
const cache = new Map();
async function pom(group, name, version, depth = 0) {
  if (depth > 4 || ![group, name, version].every((value) => /^[A-Za-z0-9_.-]+$/.test(value))) {
    throw Error('Invalid Maven parent/coordinate');
  }
  const key = group + ':' + name + ':' + version;
  if (cache.has(key)) {
    return cache.get(key);
  }
  const suffix =
    group.replaceAll('.', '/') + '/' + name + '/' + version + '/' + name + '-' + version + '.pom';
  const roots =
    group.startsWith('androidx.') || group.startsWith('com.google.android.')
      ? ['https://dl.google.com/dl/android/maven2/', 'https://repo.maven.apache.org/maven2/']
      : ['https://repo.maven.apache.org/maven2/', 'https://dl.google.com/dl/android/maven2/'];
  let raw, source;
  for (const root of roots) {
    try {
      const response = await fetch(root + suffix, { signal: AbortSignal.timeout(15000) });
      if (!response.ok) {
        await response.body?.cancel();
        continue;
      }
      const chunks = [];
      let size = 0;
      for await (const chunk of response.body) {
        size += chunk.length;
        if (size > 1048576) {
          throw Error('POM size');
        }
        chunks.push(chunk);
      }
      raw = Buffer.concat(chunks);
      source = root + suffix;
      break;
    } catch {
      /* Try the other primary repository. */
    }
  }
  if (!raw) {
    throw Error('Primary POM unavailable');
  }
  const xml = raw.toString('utf8');
  const section = xml.match(/<licenses>([\s\S]*?)<\/licenses>/)?.[1] || '';
  let found = [...section.matchAll(/<license>([\s\S]*?)<\/license>/g)].map((match) => {
    const name = text(match[1].match(/<name>([\s\S]*?)<\/name>/)?.[1] || '');
    const url = text(match[1].match(/<url>([\s\S]*?)<\/url>/)?.[1] || '');
    const combined = (name + ' ' + url).toLowerCase();
    let id = null;
    if (combined.includes('apache') && /2[._-]0|version 2|2\.0/.test(combined)) {
      id = 'Apache-2.0';
    } else if (/\bmit\b|opensource.org\/licenses\/mit/.test(combined)) {
      id = 'MIT';
    } else if (
      combined.includes('bsd-3-clause') ||
      url === 'https://chromium.googlesource.com/libyuv/libyuv/+/refs/heads/main/README.chromium'
    ) {
      id = 'BSD-3-Clause';
    }
    return { name, url, id };
  });
  const evidence = [{ source, sha256: createHash('sha256').update(raw).digest('hex') }];
  if (!found.length) {
    const parent = xml.match(/<parent>([\s\S]*?)<\/parent>/)?.[1];
    if (parent) {
      const get = (tag) =>
        text(parent.match(new RegExp('<' + tag + '>([\\s\\S]*?)</' + tag + '>'))?.[1] || '');
      const inherited = await pom(get('groupId'), get('artifactId'), get('version'), depth + 1);
      found = inherited.licenses;
      evidence.push(...inherited.evidence);
    }
  }
  const result = { licenses: found, evidence };
  cache.set(key, result);
  return result;
}
for (const { group, name, version } of inventory.runtime) {
  const component = group + ':' + name;
  try {
    const result = await pom(group, name, version);
    if (!result.licenses.length || result.licenses.some((value) => !value.id)) {
      missing.push({
        component,
        version,
        reason: 'Review upstream licence',
        licenses: result.licenses,
        evidence: result.evidence,
      });
    }
    licenses.push({
      component,
      version,
      licenses: result.licenses,
      pomSha256: result.evidence[0].sha256,
      source: result.evidence[0].source,
      evidence: result.evidence,
    });
  } catch (error) {
    missing.push({ component, version, reason: error.message });
  }
}
const result = { components: inventory.runtime.length, missing, licenses };
fs.writeFileSync('apps/mobile/runtime-licenses.json', JSON.stringify(result, null, 2) + '\n');
console.log(
  JSON.stringify({
    components: result.components,
    reviewed: licenses.length,
    missing: missing.length,
  }),
);
if (missing.length) {
  console.log(JSON.stringify(missing, null, 2));
  process.exitCode = 1;
}
