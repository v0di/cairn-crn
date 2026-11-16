import fs from 'node:fs';
import { fields, parseJSON, need } from './util.mjs';
export const DEFAULT_RESOURCES = Object.freeze({
  maxBlocks: 10000,
  maxBytes: 268435456,
  maxUtxos: 100000,
  maxTxids: 200000,
  maxDbBytes: 536870912,
  cacheEntries: 128,
  bodyCacheBytes: 16777216,
  undoCacheBytes: 8388608,
});
const ceilings = Object.freeze({
  maxBlocks: 1000000,
  maxBytes: 68719476736,
  maxUtxos: 2000000,
  maxTxids: 4000000,
  maxDbBytes: 137438953472,
  cacheEntries: 4096,
  bodyCacheBytes: 536870912,
  undoCacheBytes: 268435456,
});
export function resourceLimits(options = {}) {
  const limits = {};
  for (const [name, fallback] of Object.entries(DEFAULT_RESOURCES)) {
    const value = options[name] ?? fallback;
    need(
      Number.isSafeInteger(value) &&
        value >= (name === 'maxDbBytes' ? 1048576 : 1) &&
        value <= ceilings[name],
      'resource-limit-' + name,
    );
    limits[name] = value;
  }
  return Object.freeze(limits);
}
export function readResources(file) {
  const fd = fs.openSync(file, 'r');
  let bytes;
  try {
    need(fs.fstatSync(fd).isFile(), 'resource-file');
    bytes = Buffer.alloc(4097);
    let size = 0;
    while (size < bytes.length) {
      const count = fs.readSync(fd, bytes, size, bytes.length - size, null);
      if (!count) {
        break;
      }
      size += count;
    }
    need(size <= 4096, 'resource-file-size');
    bytes = bytes.subarray(0, size);
  } finally {
    fs.closeSync(fd);
  }
  const value = parseJSON(bytes, 4096);
  fields(value, ['version', 'limits']);
  need(
    value.version === 1 &&
      value.limits &&
      typeof value.limits === 'object' &&
      !Array.isArray(value.limits),
    'resource-format',
  );
  need(
    Object.keys(value.limits).every((key) => Object.hasOwn(DEFAULT_RESOURCES, key)),
    'resource-field',
  );
  return resourceLimits(value.limits);
}
