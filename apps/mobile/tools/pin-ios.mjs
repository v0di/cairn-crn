import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
const root = path.dirname(path.dirname(fileURLToPath(import.meta.url))),
  lock = JSON.parse(fs.readFileSync(path.join(root, 'swiftpm.lock.json'))),
  file = path.join(root, 'ios/App/CapApp-SPM/Package.swift');
if (!/^[0-9a-f]{40}$/.test(lock.revision)) {
  throw Error('Invalid pinned iOS runtime revision');
}
const source = fs.readFileSync(file, 'utf8');
const result = source.replace(
  /\.package\(url: "https:\/\/github.com\/ionic-team\/capacitor-swift-pm.git", (?:exact|revision): "[^"]+"\)/,
  `.package(url: "${lock.url}", revision: "${lock.revision}")`,
);
if (result === source && !source.includes(lock.revision)) {
  throw Error('Unexpected SwiftPM source');
}
fs.writeFileSync(file, result);
console.log('Pinned iOS runtime ' + lock.revision);
